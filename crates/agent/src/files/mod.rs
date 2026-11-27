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

mod disk;

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use rmm_protocol::command::ExecContext;
use rmm_protocol::files::path::PathFlavor;
use rmm_protocol::files::{
    FileTransfer, FileTransferResult, FilesControl, FilesError, FilesErrorCode, FilesRequest,
    FilesResponse, TransferDirection, TransferStatus,
};
use rmm_protocol::relay::{LegRole, RelayFrame};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::platform::ChannelContext;
use crate::relay::{close_leg, connect_leg};
use crate::tls::WsStream;

use disk::{CommitError, Download, Upload};

/// Morceaux en attente entre la jambe du relais et la tâche disque.
const CHUNK_QUEUE: usize = 8;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LegLost;

struct WsLeg<'a>(&'a mut WsStream);

#[async_trait]
impl Leg for WsLeg<'_> {
    async fn send(&mut self, frame: RelayFrame) -> Result<(), LegLost> {
        self.0
            .send(Message::binary(frame.encode()))
            .await
            .map_err(|_| LegLost)
    }

    async fn recv(&mut self) -> Option<RelayFrame> {
        loop {
            match self.0.next().await {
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
}

/// Préparation d'un transfert, faite avant d'ouvrir la jambe du relais.
enum Prepared {
    Upload(Upload),
    Download(Download),
    Refused(FilesError),
}

async fn prepare(flavor: PathFlavor, order: &FileTransfer) -> Prepared {
    if order.context != ExecContext::System {
        return Prepared::Refused(unsupported_context());
    }
    let order = order.clone();
    let work = tokio::task::spawn_blocking(move || match order.direction {
        TransferDirection::ToAgent => Upload::prepare(flavor, &order).map(Prepared::Upload),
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
/// `context.cancel` (`CloseChannel`, arrêt de l'agent) : vers le poste, le fichier temporaire est
/// gardé pour la reprise.
pub async fn run_transfer(order: FileTransfer, context: ChannelContext) -> FileTransferResult {
    let transfer_id = order.transfer_id;
    let session_id = order.relay.session_id;
    let prepared = prepare(PathFlavor::native(), &order).await;
    let mut ws = match connect_leg(order.relay, &context).await {
        Ok(Some(ws)) => ws,
        Ok(None) | Err(_) => {
            let status = match prepared {
                Prepared::Upload(upload) => keep(upload).await,
                Prepared::Download(download) => TransferStatus::Interrupted {
                    received: download.position(),
                },
                Prepared::Refused(error) => failed(error),
            };
            tracing::warn!(%transfer_id, "jambe du transfert non ouverte");
            return FileTransferResult {
                transfer_id,
                status,
            };
        }
    };
    tracing::info!(%transfer_id, %session_id, direction = ?order.direction, "transfert ouvert");
    let status = drive(prepared, &mut WsLeg(&mut ws), &context.cancel).await;
    tracing::info!(%transfer_id, status = ?status, "transfert terminé");
    close_leg(&mut ws, session_id, "transfert terminé").await;
    FileTransferResult {
        transfer_id,
        status,
    }
}

/// Échange les trames d'un transfert préparé et rend son issue.
async fn drive(
    prepared: Prepared,
    leg: &mut dyn Leg,
    cancel: &CancellationToken,
) -> TransferStatus {
    match prepared {
        Prepared::Refused(error) => {
            report(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
            )
            .await;
            failed(error)
        }
        Prepared::Upload(upload) => receive(upload, leg, cancel).await,
        Prepared::Download(download) => send(download, leg, cancel).await,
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

/// Ce qui arrête l'échange avant son terme normal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    /// Toutes les données sont passées.
    Complete,
    /// Coupure : relais perdu, fermé, ou session annulée.
    Interrupted,
    /// Abandon demandé par le spectateur.
    Aborted,
    /// Trame inattendue.
    Protocol,
    /// La tâche disque s'est arrêtée (son erreur suit).
    DiskStopped,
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

/// Vers le poste : reçoit les octets dans le fichier temporaire, puis vérifie et met en place.
async fn receive(upload: Upload, leg: &mut dyn Leg, cancel: &CancellationToken) -> TransferStatus {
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
            report(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
            )
            .await;
            return failed(error);
        }
    };
    if let Err(error) = written {
        // Disque plein, droits… : rien à reprendre utilement.
        discard(upload).await;
        report(
            leg,
            FilesControl::Failed {
                error: error.clone(),
            },
        )
        .await;
        return failed(error);
    }
    match stop {
        Stop::Complete => commit(upload, leg).await,
        Stop::Interrupted | Stop::DiskStopped => keep(upload).await,
        Stop::Aborted => {
            discard(upload).await;
            report(
                leg,
                FilesControl::Failed {
                    error: cancelled_error(),
                },
            )
            .await;
            failed(cancelled_error())
        }
        Stop::Protocol => {
            discard(upload).await;
            report(
                leg,
                FilesControl::Failed {
                    error: protocol_error(),
                },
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

async fn commit(upload: Upload, leg: &mut dyn Leg) -> TransferStatus {
    match tokio::task::spawn_blocking(move || upload.commit()).await {
        Ok(Ok((path, digest))) => {
            report(leg, FilesControl::Done { path, digest }).await;
            TransferStatus::Completed { digest }
        }
        Ok(Err(CommitError::Integrity)) => {
            let error = FilesError::new(
                FilesErrorCode::Integrity,
                "empreinte reçue différente de l'empreinte attendue : fichier écarté",
            );
            report(leg, FilesControl::Failed { error }).await;
            TransferStatus::IntegrityError
        }
        Ok(Err(CommitError::Failed(error))) => {
            report(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
            )
            .await;
            failed(error)
        }
        Err(error) => {
            let error = interrupted_task(&error);
            report(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
            )
            .await;
            failed(error)
        }
    }
}

/// Depuis le poste : lit le fichier et l'envoie, puis donne son empreinte.
async fn send(download: Download, leg: &mut dyn Leg, cancel: &CancellationToken) -> TransferStatus {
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
                    if leg.send(RelayFrame::Data(bytes)).await.is_err() {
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
    match (stop, read) {
        (Stop::Complete | Stop::DiskStopped, Ok(digest)) => {
            report(leg, FilesControl::Done { path, digest }).await;
            TransferStatus::Completed { digest }
        }
        (Stop::Complete | Stop::DiskStopped, Err(error)) => {
            report(
                leg,
                FilesControl::Failed {
                    error: error.clone(),
                },
            )
            .await;
            failed(error)
        }
        (Stop::Interrupted, _) => TransferStatus::Interrupted { received: sent },
        (Stop::Aborted, _) => {
            report(
                leg,
                FilesControl::Failed {
                    error: cancelled_error(),
                },
            )
            .await;
            failed(cancelled_error())
        }
        (Stop::Protocol, _) => {
            report(
                leg,
                FilesControl::Failed {
                    error: protocol_error(),
                },
            )
            .await;
            failed(protocol_error())
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
