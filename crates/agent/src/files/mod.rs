//! Transfert de fichiers (lot 6 ; CDC §4.3 mécanisme 3, §7.1 ; `docs/adr/0008-transfert-de-fichiers.md`).
//!
//! Deux points d'entrée, communs à Linux, macOS et Windows :
//! - [`handle_request`] : liste d'un répertoire, création d'un répertoire, suppression, par le canal
//!   de contrôle ;
//! - [`run_transfer`] : un transfert, par une jambe du relais ouverte avec le connecteur **épinglé**
//!   du canal de contrôle (S3). L'agent annonce `Ready` (décalage de reprise, taille), les octets
//!   passent en trames `Data`, puis l'agent conclut par `Done` ou `Failed`.
//!
//! Le disque n'est touché qu'hors de la boucle asynchrone ([`disk`], dans `spawn_blocking`) : une
//! tâche d'écriture (ou de lecture) dédiée reçoit (ou produit) les morceaux par une file bornée, ce
//! qui transmet la contre-pression du disque au relais.
//!
//! Seul le contexte `System` est pris en charge : `LoggedOnUser` est refusé explicitement.
//!
//! **Reprise juste après une coupure** : une nouvelle demande sous le même `transfer_id` supplante
//! l'exécution en cours de ce transfert (sa jambe peut sembler vivante longtemps après la coupure du
//! navigateur) : l'ancienne est annulée, rend `interrupted` en gardant son fichier temporaire, et la
//! nouvelle reprend ensuite ([`take_turn`]). Chaque résultat nomme sa session du relais.
//!
//! **Fin par l'utilisateur du poste** (icône des sessions, ADR 0021) : un abandon définitif, pas une
//! coupure. Le fichier temporaire est supprimé, la console reçoit `failed` (`cancelled_by_user`), et
//! une reprise du même `transfer_id` est refusée ([`remember_ended`]).

mod disk;
#[cfg(unix)]
mod rights;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use rmm_protocol::command::ExecContext;
use rmm_protocol::files::path::PathFlavor;
use rmm_protocol::files::{
    FileTransfer, FileTransferResult, FilesControl, FilesError, FilesErrorCode, FilesRequest,
    FilesResponse, TransferDirection, TransferStatus,
};
use rmm_protocol::ids::{SessionId, TransferId};
use rmm_protocol::relay::{LegRole, RelayFrame};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::platform::{ChannelContext, CloseOrigin};
use crate::relay::{close_leg, connect_leg};
use crate::tls::WsStream;

pub use disk::OpenKept;
#[cfg(unix)]
pub use disk::open_sole;

use disk::{CommitError, Download, Upload, remove_part};

/// Morceaux en attente entre la jambe du relais et la tâche disque.
const CHUNK_QUEUE: usize = 8;
/// Délai laissé à l'exécution supplantée d'un transfert pour s'arrêter (garder son temporaire,
/// fermer sa jambe) avant que la reprise ne renonce (`busy`).
const SUPERSEDE_WAIT: Duration = Duration::from_secs(10);
/// Délai de fermeture de la jambe en fin de transfert : celle d'une exécution supplantée peut ne
/// plus rien accepter (le relais attend un spectateur disparu).
const CLOSE_WAIT: Duration = Duration::from_secs(2);
/// Délai laissé au dernier contrôle (`done`, `failed`) pour partir. Large : sur une liaison lente, il
/// attend derrière les derniers octets du fichier. Voir [`conclude`].
const CONCLUDE_WAIT: Duration = Duration::from_secs(30);
/// Transferts arrêtés par l'utilisateur du poste retenus pour refuser leur reprise (les plus anciens
/// sont oubliés au-delà).
const MAX_ENDED: usize = 256;

/// Place d'un transfert : une seule exécution à la fois, la plus récente demandée l'emporte.
struct Slot {
    turn: Arc<tokio::sync::Mutex<()>>,
    /// Annulation de la dernière exécution demandée.
    holder: CancellationToken,
    generation: u64,
}

#[derive(Default)]
struct Turns {
    slots: HashMap<TransferId, Slot>,
    next: u64,
    /// Transferts arrêtés par l'utilisateur du poste, du plus ancien au plus récent.
    ended: VecDeque<TransferId>,
}

static TURNS: LazyLock<Mutex<Turns>> = LazyLock::new(Mutex::default);

fn turns() -> std::sync::MutexGuard<'static, Turns> {
    TURNS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tour d'une exécution de transfert, rendu à la destruction.
struct Turn {
    transfer_id: TransferId,
    generation: u64,
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        release(self.transfer_id, self.generation);
    }
}

/// Retire la place si aucune exécution plus récente ne l'a reprise.
fn release(transfer_id: TransferId, generation: u64) {
    let mut turns = turns();
    if turns
        .slots
        .get(&transfer_id)
        .is_some_and(|slot| slot.generation == generation)
    {
        turns.slots.remove(&transfer_id);
    }
}

/// Retient que l'utilisateur du poste a mis fin à `transfer_id` : la console peut ne pas avoir reçu
/// `failed` (jambe pas encore ouverte, ou relais qui ne lit plus) et redemander le transfert.
fn remember_ended(transfer_id: TransferId) {
    let mut turns = turns();
    if turns.ended.contains(&transfer_id) {
        return;
    }
    if turns.ended.len() >= MAX_ENDED {
        turns.ended.pop_front();
    }
    turns.ended.push_back(transfer_id);
}

fn ended_by_user(transfer_id: TransferId) -> bool {
    turns().ended.contains(&transfer_id)
}

/// Prend le tour du transfert `transfer_id` pour une exécution annulable par `holder`.
///
/// Une exécution du même transfert en cours est **supplantée** : c'est une reprise demandée par le
/// technicien, et l'ancienne jambe n'a peut-être pas encore vu la coupure (TCP sans fermeture
/// propre). Elle est annulée ; on attend qu'elle ait rendu la main (temporaire gardé, résultat
/// `interrupted`), au plus [`SUPERSEDE_WAIT`] (sinon `busy`).
async fn take_turn(
    transfer_id: TransferId,
    holder: CancellationToken,
    wait: Duration,
) -> Result<Turn, FilesError> {
    let (turn, generation) = {
        let mut turns = turns();
        turns.next = turns.next.wrapping_add(1);
        let generation = turns.next;
        let turn = match turns.slots.get_mut(&transfer_id) {
            Some(slot) => {
                tracing::info!(%transfer_id, "reprise : l'exécution en cours cède la place");
                slot.holder.cancel();
                slot.holder = holder;
                slot.generation = generation;
                Arc::clone(&slot.turn)
            }
            None => {
                let turn = Arc::new(tokio::sync::Mutex::new(()));
                let slot = Slot {
                    turn: Arc::clone(&turn),
                    holder,
                    generation,
                };
                turns.slots.insert(transfer_id, slot);
                turn
            }
        };
        (turn, generation)
    };
    match tokio::time::timeout(wait, turn.lock_owned()).await {
        Ok(guard) => Ok(Turn {
            transfer_id,
            generation,
            _guard: guard,
        }),
        Err(_) => {
            release(transfer_id, generation);
            Err(FilesError::new(
                FilesErrorCode::Busy,
                "ce transfert est déjà en cours : l'exécution précédente ne s'est pas arrêtée",
            ))
        }
    }
}

fn unsupported_context() -> FilesError {
    FilesError::new(
        FilesErrorCode::Unsupported,
        "accès aux fichiers en tant qu'utilisateur connecté non pris en charge : seul le compte du \
         service est disponible",
    )
}

fn interrupted_task(error: &tokio::task::JoinError) -> FilesError {
    FilesError::new(
        FilesErrorCode::Io,
        format!("tâche disque interrompue : {error}"),
    )
}

/// Traite une opération courte (liste, création de répertoire, suppression).
pub async fn handle_request(context: ExecContext, request: FilesRequest) -> FilesResponse {
    handle_request_as(PathFlavor::native(), context, request).await
}

async fn handle_request_as(
    flavor: PathFlavor,
    context: ExecContext,
    request: FilesRequest,
) -> FilesResponse {
    if context != ExecContext::System {
        return FilesResponse::Failed(unsupported_context());
    }
    let work = tokio::task::spawn_blocking(move || match request {
        FilesRequest::List { path } => {
            disk::list(flavor, path.as_deref()).map(FilesResponse::Listing)
        }
        FilesRequest::CreateDirectory { path } => {
            disk::create_directory(flavor, &path).map(|path| FilesResponse::Created { path })
        }
        FilesRequest::Delete { path } => {
            disk::delete(flavor, &path).map(|path| FilesResponse::Deleted { path })
        }
    });
    match work.await {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => FilesResponse::Failed(error),
        Err(error) => FilesResponse::Failed(interrupted_task(&error)),
    }
}

/// Jambe du relais vue par le transfert : trames reçues et envoyées.
#[async_trait]
pub(crate) trait Leg: Send {
    /// Envoie une trame ; une erreur signifie que le relais est perdu.
    async fn send(&mut self, frame: RelayFrame) -> Result<(), LegLost>;
    /// Trame suivante ; `None` quand la jambe est fermée ou perdue. Annulable sans perte.
    async fn recv(&mut self) -> Option<RelayFrame>;
    /// Annonce la fin et ferme la jambe, en un temps borné.
    async fn close(&mut self, reason: &str);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LegLost;

struct WsLeg<'a> {
    ws: &'a mut WsStream,
    session_id: SessionId,
}

#[async_trait]
impl Leg for WsLeg<'_> {
    async fn send(&mut self, frame: RelayFrame) -> Result<(), LegLost> {
        self.ws
            .send(Message::binary(frame.encode()))
            .await
            .map_err(|_| LegLost)
    }

    async fn recv(&mut self) -> Option<RelayFrame> {
        loop {
            match self.ws.next().await {
                Some(Ok(Message::Binary(bytes))) => match RelayFrame::decode(&bytes) {
                    Ok(frame) => return Some(frame),
                    Err(error) => tracing::debug!(%error, "trame du relais illisible"),
                },
                Some(Ok(Message::Close(_))) | None => return None,
                Some(Ok(_)) => {}
                Some(Err(error)) => {
                    tracing::debug!(%error, "jambe de transfert en erreur");
                    return None;
                }
            }
        }
    }

    async fn close(&mut self, reason: &str) {
        let session_id = self.session_id;
        let closing = close_leg(self.ws, session_id, reason);
        if tokio::time::timeout(CLOSE_WAIT, closing).await.is_err() {
            tracing::debug!(%session_id, "jambe du transfert abandonnée sans fermeture");
        }
    }
}

/// Préparation d'un transfert, faite avant d'ouvrir la jambe du relais.
enum Prepared {
    Upload(Upload),
    Download(Download),
    Refused(FilesError),
}

impl Prepared {
    /// Fichier temporaire d'une réception.
    fn part(&self) -> Option<PathBuf> {
        match self {
            Self::Upload(upload) => Some(upload.part().to_owned()),
            Self::Download(_) | Self::Refused(_) => None,
        }
    }
}

async fn prepare(flavor: PathFlavor, order: &FileTransfer, open_kept: OpenKept) -> Prepared {
    if order.context != ExecContext::System {
        return Prepared::Refused(unsupported_context());
    }
    let order = order.clone();
    let work = tokio::task::spawn_blocking(move || match order.direction {
        TransferDirection::ToAgent => {
            Upload::prepare(flavor, &order, open_kept).map(Prepared::Upload)
        }
        TransferDirection::FromAgent => Download::open(flavor, &order).map(Prepared::Download),
    });
    match work.await {
        Ok(Ok(prepared)) => prepared,
        Ok(Err(error)) => Prepared::Refused(error),
        Err(error) => Prepared::Refused(interrupted_task(&error)),
    }
}

fn failed(error: FilesError) -> TransferStatus {
    TransferStatus::Failed {
        reason: error.message,
        code: Some(error.code),
    }
}

/// Fait un transfert de bout en bout : préparation, jambe du relais, échange, résultat. Annulé par
/// `context.cancel` (`CloseChannel`, arrêt de l'agent) ou par une nouvelle demande du même
/// transfert (reprise, [`take_turn`]) : vers le poste, le fichier temporaire est gardé pour la
/// reprise, sauf si c'est l'utilisateur du poste qui a mis fin au transfert. `open_kept` rouvre ce
/// temporaire à la reprise, avec les contrôles propres au système.
pub async fn run_transfer(
    order: FileTransfer,
    context: ChannelContext,
    open_kept: OpenKept,
) -> FileTransferResult {
    run_transfer_with(order, context, open_kept, SUPERSEDE_WAIT).await
}

async fn run_transfer_with(
    order: FileTransfer,
    context: ChannelContext,
    open_kept: OpenKept,
    supersede_wait: Duration,
) -> FileTransferResult {
    let transfer_id = order.transfer_id;
    let session_id = order.relay.session_id;
    let cancel = context.cancel.child_token();
    let context = ChannelContext {
        cancel: cancel.clone(),
        ..context
    };
    // Gardé jusqu'au retour : la reprise suivante attend que cette exécution ait tout rendu.
    let turn = take_turn(transfer_id, cancel.clone(), supersede_wait).await;
    let prepared = match &turn {
        Ok(_) if ended_by_user(transfer_id) => Prepared::Refused(ended_error()),
        Ok(_) => prepare(PathFlavor::native(), &order, open_kept).await,
        // Le refus passe quand même par la jambe : le spectateur reçoit `failed` et son motif.
        Err(error) => Prepared::Refused(error.clone()),
    };
    let mut ws = match connect_leg(order.relay, &context).await {
        Ok(Some(ws)) => ws,
        Ok(None) | Err(_) => {
            let part = prepared.part();
            let status = match prepared {
                Prepared::Upload(upload) => keep(upload).await,
                Prepared::Download(download) => TransferStatus::Interrupted {
                    received: download.position(),
                },
                Prepared::Refused(error) => failed(error),
            };
            let status = settle(status, transfer_id, &context.origin, part.as_deref()).await;
            tracing::warn!(%transfer_id, "jambe du transfert non ouverte");
            return FileTransferResult {
                transfer_id,
                session_id: Some(session_id),
                status,
            };
        }
    };
    tracing::info!(%transfer_id, %session_id, direction = ?order.direction, "transfert ouvert");
    let mut leg = WsLeg {
        ws: &mut ws,
        session_id,
    };
    let status = run_on_leg(prepared, &mut leg, transfer_id, &cancel, &context.origin).await;
    drop(turn);
    FileTransferResult {
        transfer_id,
        session_id: Some(session_id),
        status,
    }
}

/// Échange, puis ferme la jambe. L'utilisateur du poste peut mettre fin au transfert jusqu'au bout :
/// son origine est relue après l'échange, puis après la fermeture (qui peut durer [`CLOSE_WAIT`]).
async fn run_on_leg(
    prepared: Prepared,
    leg: &mut dyn Leg,
    transfer_id: TransferId,
    cancel: &CancellationToken,
    origin: &CloseOrigin,
) -> TransferStatus {
    let part = prepared.part();
    let status = drive(prepared, leg, cancel, origin).await;
    let status = settle(status, transfer_id, origin, part.as_deref()).await;
    tracing::info!(%transfer_id, status = ?status, "transfert terminé");
    // Le motif suit l'issue : un fichier déjà en place n'a pas été interrompu.
    let reason = if is_ended(&status) {
        "transfert interrompu par l'utilisateur du poste"
    } else {
        "transfert terminé"
    };
    leg.close(reason).await;
    settle(status, transfer_id, origin, part.as_deref()).await
}

/// Applique une fin demandée par l'utilisateur du poste après l'arrêt de l'échange (sans elle, rend
/// `status` tel quel). À appeler avant de rendre le tour : la reprise est refusée, et le temporaire
/// gardé pour elle est supprimé.
async fn settle(
    status: TransferStatus,
    transfer_id: TransferId,
    origin: &CloseOrigin,
    part: Option<&Path>,
) -> TransferStatus {
    // Un fichier déjà en place (ou entièrement lu) n'a pas été arrêté : une reprise ne doit pas
    // s'entendre dire que l'utilisateur a mis fin au transfert.
    if !origin.by_user() || matches!(status, TransferStatus::Completed { .. }) {
        return status;
    }
    remember_ended(transfer_id);
    if let Some(part) = part.map(Path::to_owned)
        && let Err(error) = tokio::task::spawn_blocking(move || remove_part(&part)).await
    {
        tracing::warn!(%error, "fichier temporaire non supprimé");
    }
    match status {
        TransferStatus::Interrupted { .. } => failed(ended_error()),
        status => status,
    }
}

fn is_ended(status: &TransferStatus) -> bool {
    matches!(
        status,
        TransferStatus::Failed {
            code: Some(FilesErrorCode::CancelledByUser),
            ..
        }
    )
}

/// Échange les trames d'un transfert préparé et rend son issue.
async fn drive(
    prepared: Prepared,
    leg: &mut dyn Leg,
    cancel: &CancellationToken,
    origin: &CloseOrigin,
) -> TransferStatus {
    match prepared {
        Prepared::Refused(error) => {
            conclude(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
                cancel,
            )
            .await;
            failed(error)
        }
        Prepared::Upload(upload) => receive(upload, leg, cancel, origin).await,
        Prepared::Download(download) => send(download, leg, cancel, origin).await,
    }
}

/// Envoie un contrôle au spectateur. `false` : relais perdu (en fin de transfert, cela ne change
/// plus l'issue).
async fn report(leg: &mut dyn Leg, control: FilesControl) -> bool {
    match serde_json::to_vec(&control) {
        Ok(json) => {
            let sent = leg.send(RelayFrame::Control(json)).await.is_ok();
            if !sent {
                tracing::debug!("contrôle de transfert non remis au relais");
            }
            sent
        }
        Err(error) => {
            tracing::warn!(%error, "contrôle de transfert non encodé");
            false
        }
    }
}

/// Envoie le dernier contrôle d'un transfert, sans rester bloqué sur un relais qui ne lit plus : au
/// plus [`CONCLUDE_WAIT`], et [`CLOSE_WAIT`] après une annulation (clic de l'utilisateur du poste,
/// reprise, `CloseChannel`, arrêt). L'issue du transfert ne dépend pas de cet envoi.
async fn conclude(leg: &mut dyn Leg, control: FilesControl, cancel: &CancellationToken) {
    let cancelled = async {
        cancel.cancelled().await;
        tokio::time::sleep(CLOSE_WAIT).await;
    };
    tokio::select! {
        biased;
        sent = tokio::time::timeout(CONCLUDE_WAIT, report(leg, control)) => if sent.is_err() {
            tracing::debug!("dernier contrôle non remis au relais dans le délai");
        },
        () = cancelled => tracing::debug!("dernier contrôle abandonné : transfert annulé"),
    }
}

/// Ce qui arrête l'échange avant son terme normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Toutes les données sont passées.
    Complete,
    /// Coupure : relais perdu, fermé, ou session annulée.
    Interrupted,
    /// Abandon demandé par le spectateur.
    Aborted,
    /// Fin demandée par l'utilisateur du poste : définitive.
    EndedByUser,
    /// Trame inattendue.
    Protocol,
    /// La tâche disque s'est arrêtée (son erreur suit).
    DiskStopped,
}

impl Stop {
    /// Une fin demandée par l'utilisateur du poste n'est pas une coupure à reprendre ; elle vaut aussi
    /// quand toutes les données sont passées mais que rien n'est encore conclu.
    fn attributed_to(self, origin: &CloseOrigin) -> Self {
        match self {
            Self::Interrupted | Self::Complete if origin.by_user() => Self::EndedByUser,
            stop => stop,
        }
    }
}

/// Lit un contrôle du spectateur : seul `Abort` arrête l'échange ; un contrôle illisible ou qui
/// n'est pas le sien est ignoré (le relais les filtre déjà ; un spectateur plus récent peut en
/// envoyer que cet agent ne connaît pas).
fn viewer_control(json: &[u8]) -> Option<Stop> {
    match FilesControl::parse_from(json, LegRole::Viewer) {
        Ok(FilesControl::Abort) => Some(Stop::Aborted),
        Ok(_) | Err(_) => {
            tracing::debug!("contrôle de transfert ignoré");
            None
        }
    }
}

fn protocol_error() -> FilesError {
    FilesError::new(FilesErrorCode::Protocol, "trame inattendue sur le relais")
}

fn cancelled_error() -> FilesError {
    FilesError::new(FilesErrorCode::Cancelled, "transfert abandonné")
}

fn ended_error() -> FilesError {
    FilesError::new(
        FilesErrorCode::CancelledByUser,
        "transfert interrompu par l'utilisateur du poste",
    )
}

/// Annonce la fin demandée par l'utilisateur du poste. Bornée : le relais peut ne plus lire (la
/// reprise éventuelle est alors refusée, [`remember_ended`]).
async fn end_by_user(leg: &mut dyn Leg) -> TransferStatus {
    let error = ended_error();
    let control = FilesControl::Failed {
        error: error.clone(),
    };
    if tokio::time::timeout(CLOSE_WAIT, report(leg, control))
        .await
        .is_err()
    {
        tracing::debug!("fin par l'utilisateur non remise au relais dans le délai");
    }
    failed(error)
}

/// Vers le poste : reçoit les octets dans le fichier temporaire, puis vérifie et met en place.
async fn receive(
    upload: Upload,
    leg: &mut dyn Leg,
    cancel: &CancellationToken,
    origin: &CloseOrigin,
) -> TransferStatus {
    let size = upload.expected().size;
    let mut received = upload.received();
    let ready = FilesControl::Ready {
        offset: received,
        size,
    };
    if !report(leg, ready).await {
        return keep(upload).await;
    }

    let (chunks, queue) = mpsc::channel::<Vec<u8>>(CHUNK_QUEUE);
    let writer = tokio::task::spawn_blocking(move || upload.write_from(queue));
    let stop = if received == size {
        Stop::Complete
    } else {
        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => break Stop::Interrupted,
                frame = leg.recv() => match frame {
                    Some(RelayFrame::Data(bytes)) => {
                        let len = bytes.len() as u64;
                        if received.saturating_add(len) > size {
                            break Stop::Protocol;
                        }
                        if chunks.send(bytes).await.is_err() {
                            break Stop::DiskStopped;
                        }
                        received += len;
                        if received == size {
                            break Stop::Complete;
                        }
                    }
                    Some(RelayFrame::Control(json)) => {
                        if let Some(stop) = viewer_control(&json) {
                            break stop;
                        }
                    }
                    Some(RelayFrame::Close(_)) | None => break Stop::Interrupted,
                },
            }
        }
    };
    drop(chunks);
    let (upload, written) = match writer.await {
        Ok(outcome) => outcome,
        Err(error) => {
            // Le fichier temporaire reste : un transfert suivant le reprendra ou le ménage le
            // supprimera.
            let error = interrupted_task(&error);
            conclude(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
                cancel,
            )
            .await;
            return failed(error);
        }
    };
    if let Err(error) = written {
        // Disque plein, droits… : rien à reprendre utilement.
        discard(upload).await;
        conclude(
            leg,
            FilesControl::Failed {
                error: error.clone(),
            },
            cancel,
        )
        .await;
        return failed(error);
    }
    match stop.attributed_to(origin) {
        Stop::Complete => commit(upload, leg, cancel, origin).await,
        Stop::Interrupted | Stop::DiskStopped => keep(upload).await,
        Stop::EndedByUser => {
            discard(upload).await;
            end_by_user(leg).await
        }
        Stop::Aborted => {
            discard(upload).await;
            conclude(
                leg,
                FilesControl::Failed {
                    error: cancelled_error(),
                },
                cancel,
            )
            .await;
            failed(cancelled_error())
        }
        Stop::Protocol => {
            discard(upload).await;
            conclude(
                leg,
                FilesControl::Failed {
                    error: protocol_error(),
                },
                cancel,
            )
            .await;
            failed(protocol_error())
        }
    }
}

async fn keep(upload: Upload) -> TransferStatus {
    match tokio::task::spawn_blocking(move || upload.keep()).await {
        Ok(received) => TransferStatus::Interrupted { received },
        Err(error) => failed(interrupted_task(&error)),
    }
}

async fn discard(upload: Upload) {
    if let Err(error) = tokio::task::spawn_blocking(move || upload.discard()).await {
        tracing::warn!(%error, "fichier temporaire non supprimé");
    }
}

async fn commit(
    upload: Upload,
    leg: &mut dyn Leg,
    cancel: &CancellationToken,
    origin: &CloseOrigin,
) -> TransferStatus {
    let origin = origin.clone();
    match tokio::task::spawn_blocking(move || upload.commit(&origin)).await {
        Ok(Ok((path, digest))) => {
            conclude(leg, FilesControl::Done { path, digest }, cancel).await;
            TransferStatus::Completed { digest }
        }
        Ok(Err(CommitError::EndedByUser)) => end_by_user(leg).await,
        Ok(Err(CommitError::Integrity)) => {
            let error = FilesError::new(
                FilesErrorCode::Integrity,
                "empreinte reçue différente de l'empreinte attendue : fichier écarté",
            );
            conclude(leg, FilesControl::Failed { error }, cancel).await;
            TransferStatus::IntegrityError
        }
        Ok(Err(CommitError::Failed(error))) => {
            conclude(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
                cancel,
            )
            .await;
            failed(error)
        }
        Err(error) => {
            let error = interrupted_task(&error);
            conclude(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
                cancel,
            )
            .await;
            failed(error)
        }
    }
}

/// Depuis le poste : lit le fichier et l'envoie, puis donne son empreinte.
async fn send(
    download: Download,
    leg: &mut dyn Leg,
    cancel: &CancellationToken,
    origin: &CloseOrigin,
) -> TransferStatus {
    let size = download.size();
    let mut sent = download.position();
    let path = download.path().to_owned();
    if !report(leg, FilesControl::Ready { offset: sent, size }).await {
        return TransferStatus::Interrupted { received: sent };
    }

    let (chunks, mut queue) = mpsc::channel::<Vec<u8>>(CHUNK_QUEUE);
    let reader = tokio::task::spawn_blocking(move || download.read_into(chunks));
    let stop = loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => break Stop::Interrupted,
            frame = leg.recv() => match frame {
                Some(RelayFrame::Control(json)) => {
                    if let Some(stop) = viewer_control(&json) {
                        break stop;
                    }
                }
                Some(RelayFrame::Data(_)) => break Stop::Protocol,
                Some(RelayFrame::Close(_)) | None => break Stop::Interrupted,
            },
            chunk = queue.recv() => match chunk {
                Some(bytes) => {
                    let len = bytes.len() as u64;
                    // Annulable même bloqué : le relais peut ne plus lire (spectateur disparu).
                    let delivered = tokio::select! {
                        biased;
                        () = cancel.cancelled() => false,
                        result = leg.send(RelayFrame::Data(bytes)) => result.is_ok(),
                    };
                    if !delivered {
                        break Stop::Interrupted;
                    }
                    sent += len;
                }
                None => break Stop::Complete,
            },
        }
    };
    drop(queue);
    let read = match reader.await {
        Ok(read) => read,
        Err(error) => Err(interrupted_task(&error)),
    };
    match (stop.attributed_to(origin), read) {
        (Stop::Complete | Stop::DiskStopped, Ok(digest)) => {
            conclude(leg, FilesControl::Done { path, digest }, cancel).await;
            TransferStatus::Completed { digest }
        }
        (Stop::Complete | Stop::DiskStopped, Err(error)) => {
            conclude(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
                cancel,
            )
            .await;
            failed(error)
        }
        (Stop::Interrupted, _) => TransferStatus::Interrupted { received: sent },
        (Stop::EndedByUser, _) => end_by_user(leg).await,
        (Stop::Aborted, _) => {
            conclude(
                leg,
                FilesControl::Failed {
                    error: cancelled_error(),
                },
                cancel,
            )
            .await;
            failed(cancelled_error())
        }
        (Stop::Protocol, _) => {
            conclude(
                leg,
                FilesControl::Failed {
                    error: protocol_error(),
                },
                cancel,
            )
            .await;
            failed(protocol_error())
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
