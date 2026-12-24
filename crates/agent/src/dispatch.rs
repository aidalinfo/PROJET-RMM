//! Répartition des ordres du serveur vers la plateforme.
//!
//! Chaque ordre long part dans sa propre tâche : la boucle de session n'attend jamais une exécution.
//! Les réponses passent par l'[`Outbox`], une file qui **survit aux reconnexions** : une commande
//! qui se termine pendant une coupure rend son résultat sur la connexion suivante. La file n'est pas
//! bornée en nombre de messages, mais chaque producteur l'est (sortie de commande plafonnée, une
//! réponse par requête).

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rmm_protocol::command::RunCommand;
use rmm_protocol::files::FileTransfer;
use rmm_protocol::ids::{DeploymentId, JobId, SessionId};
use rmm_protocol::messages::{
    AgentError, AgentErrorCode, AgentMessage, ChannelRefusal, Correlation, ServerMessage,
};
use rmm_protocol::package::{
    CANCELLED_BEFORE_LAUNCH, CANCELLED_NOT_RUNNING, InstallStatus, PackageInstall, PackageResult,
};
use rmm_protocol::relay::{ChannelKind, ChannelParams};
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::activity::{ActiveSession, Activity};
use crate::config::CommandLimits;
use crate::exec::OutputSink;
use crate::installs::{InstallJournal, Installs, Refusal};
use crate::platform::{ChannelContext, CloseOrigin, CommandContext, Platform, PlatformError};
use crate::tls::PinnedConnector;
use crate::update::{PrepareError, Prepared, Updater};

/// File d'envoi vers le serveur, partagée par toutes les tâches de l'agent.
#[derive(Clone)]
pub struct Outbox(mpsc::UnboundedSender<AgentMessage>);

impl fmt::Debug for Outbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Outbox")
    }
}

/// L'agent s'est arrêté : plus rien ne sera envoyé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("l'agent est arrêté, message non transmis")]
pub struct OutboxClosed;

impl Outbox {
    /// Nouvelle file et son extrémité de lecture.
    pub fn channel() -> (Self, mpsc::UnboundedReceiver<AgentMessage>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (Self(tx), rx)
    }

    pub fn send(&self, message: AgentMessage) -> Result<(), OutboxClosed> {
        self.0.send(message).map_err(|_| OutboxClosed)
    }
}

/// Plafonds appliqués par l'agent aux ordres.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub command: CommandLimits,
    pub max_event_log_page_size: u32,
}

type Registry<K> = Arc<Mutex<HashMap<K, CancellationToken>>>;

/// Auto-mise à jour branchée sur le répartiteur.
pub(crate) struct UpdateHook {
    pub updater: Arc<Updater>,
    /// Mise à jour vérifiée, transmise à la boucle de l'agent pour la période d'essai.
    pub ready: mpsc::UnboundedSender<Prepared>,
    /// Cet agent est lui-même un candidat en période d'essai : il refuse toute mise à jour.
    pub on_probation: bool,
}

pub(crate) struct Dispatcher {
    platform: Arc<dyn Platform>,
    outbox: Outbox,
    connector: PinnedConnector,
    /// Adresse du canal de contrôle, contre laquelle se résout une URL de relais relative.
    server_url: String,
    limits: Limits,
    update: Option<UpdateHook>,
    jobs: Registry<JobId>,
    channels: Registry<SessionId>,
    installs: Arc<Mutex<Installs>>,
    /// Témoins sur disque des installations en cours.
    install_journal: Option<InstallJournal>,
    /// Candidat en période d'essai : l'ancien agent, encore vivant, tient les installations.
    on_probation: bool,
    /// Sessions des techniciens, montrées à l'utilisateur du poste (ADR 0021).
    activity: Activity,
    root: CancellationToken,
    tasks: TaskTracker,
}

/// Canaux de relais (terminaux, bureaux) ouverts en même temps, au plus. Chacun tient une connexion
/// TLS vers le relais et, pour un bureau, un processus de capture et d'encodage : quelques sessions
/// suffisent à l'assistance d'un poste, et un serveur compromis ou défaillant ne peut pas épuiser
/// le poste en ouvrant des canaux sans fin. Au-delà, l'ouverture est refusée (erreur corrélée à la
/// session, `busy`).
pub(crate) const MAX_CHANNELS: usize = 16;

/// Durée maximale d'une collecte d'inventaire : au-delà, l'échec est journalisé (et rendu au serveur
/// s'il l'attend) au lieu de rester muet derrière un appel au système bloqué.
const INVENTORY_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Délai laissé aux tâches pour finir proprement à l'arrêt de l'agent.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

impl Dispatcher {
    pub fn new(
        platform: Arc<dyn Platform>,
        outbox: Outbox,
        connector: PinnedConnector,
        server_url: String,
        limits: Limits,
    ) -> Self {
        Self {
            platform,
            outbox,
            connector,
            server_url,
            limits,
            update: None,
            jobs: Arc::default(),
            channels: Arc::default(),
            installs: Arc::default(),
            install_journal: None,
            on_probation: false,
            activity: Activity::new(),
            root: CancellationToken::new(),
            tasks: TaskTracker::new(),
        }
    }

    /// Branche l'auto-mise à jour (remplace la méthode de la plateforme).
    pub fn set_update(&mut self, hook: UpdateHook) {
        self.update = Some(hook);
    }

    /// Marque l'agent comme candidat en période d'essai (mises à jour refusées).
    pub fn set_on_probation(&mut self, on_probation: bool) {
        self.on_probation = on_probation;
        if let Some(hook) = &mut self.update {
            hook.on_probation = on_probation;
        }
    }

    /// Tient les témoins des installations en cours dans `journal`.
    pub fn set_install_journal(&mut self, journal: InstallJournal) {
        self.install_journal = Some(journal);
    }

    /// Journal des installations ; `None` pour un candidat en période d'essai, l'ancien agent les
    /// suit encore.
    fn journal(&self) -> Option<&InstallJournal> {
        self.install_journal.as_ref().filter(|_| !self.on_probation)
    }

    /// Au démarrage, avant tout ordre : clôt en échec les installations qu'un agent précédent a
    /// laissées sans issue, et fait supprimer leurs restes.
    pub fn close_interrupted_installs(&self) {
        if let Some(journal) = self.journal() {
            let closed = journal.close_interrupted();
            if !closed.is_empty() {
                self.platform.discard_interrupted_installs(&closed);
            }
        }
    }

    /// À chaque connexion : renvoie les résultats dont le serveur n'a pas accusé réception (envoi
    /// coupé, serveur arrêté avant de l'enregistrer). Un doublon est sans effet côté serveur.
    pub fn resend_install_results(&self) {
        for result in self.journal().into_iter().flat_map(InstallJournal::results) {
            tracing::info!(
                deployment_id = %result.deployment_id,
                attempt = ?result.attempt,
                status = ?result.status,
                "résultat d'installation renvoyé"
            );
            self.send(AgentMessage::PackageResult(result));
        }
    }

    /// Registre des sessions des techniciens ouvertes sur le poste.
    pub fn activity(&self) -> Activity {
        self.activity.clone()
    }

    /// File d'envoi vers le serveur, pour un envoi spontané d'une plateforme.
    pub fn outbox(&self) -> Outbox {
        self.outbox.clone()
    }

    /// Met un message dans la file d'envoi (transmis à la prochaine connexion au besoin).
    pub fn send(&self, message: AgentMessage) {
        send(&self.outbox, message);
    }

    /// Traite un ordre. Rend la réponse immédiate éventuelle (à écrire tout de suite) ; les ordres
    /// longs partent en tâche de fond et répondent par l'[`Outbox`].
    pub fn handle(&self, message: ServerMessage) -> Option<AgentMessage> {
        match message {
            ServerMessage::Ping { seq } => Some(AgentMessage::Pong { seq }),
            ServerMessage::InventoryRequest { request_id } => {
                self.spawn_inventory(Some(request_id));
                None
            }
            ServerMessage::RunCommand(order) => self.start_command(order),
            ServerMessage::CancelCommand { job_id } => {
                let token = lock(&self.jobs).get(&job_id).cloned();
                match token {
                    Some(token) => {
                        tracing::info!(%job_id, "annulation demandée");
                        token.cancel();
                        None
                    }
                    None => Some(error(
                        Correlation::Job(job_id),
                        AgentErrorCode::NotFound,
                        "aucune exécution en cours sous cet identifiant",
                    )),
                }
            }
            ServerMessage::EventLogQuery {
                request_id,
                mut query,
            } => {
                let platform = Arc::clone(&self.platform);
                let max = self.limits.max_event_log_page_size;
                query.page_size = query.effective_page_size(max);
                self.spawn_reply(Correlation::Request(request_id), async move {
                    platform
                        .event_log_page(query, max)
                        .await
                        .map(|page| AgentMessage::EventLogPage { request_id, page })
                });
                None
            }
            ServerMessage::ListWindowsUpdates { request_id } => {
                let platform = Arc::clone(&self.platform);
                self.spawn_reply(Correlation::Request(request_id), async move {
                    platform
                        .list_windows_updates()
                        .await
                        .inspect_err(|failure| {
                            warn_collection("correctifs Windows", failure);
                        })
                        .map(|updates| AgentMessage::WindowsUpdates {
                            request_id,
                            updates,
                        })
                });
                None
            }
            ServerMessage::InstallWindowsUpdates(order) => {
                let platform = Arc::clone(&self.platform);
                let outbox = self.outbox.clone();
                let correlation = Correlation::Deployment(order.deployment_id);
                self.spawn_reply(correlation, async move {
                    platform
                        .install_windows_updates(order, outbox)
                        .await
                        .inspect_err(|failure| {
                            tracing::warn!(
                                code = ?failure.code,
                                error = %failure,
                                "installation de correctifs Windows en échec"
                            );
                        })
                        .map(AgentMessage::WindowsUpdatesInstalled)
                });
                None
            }
            ServerMessage::InstallPackage(order) => self.start_install(order),
            ServerMessage::CancelDeployment { deployment_id } => {
                self.cancel_install(deployment_id);
                None
            }
            ServerMessage::PackageResultRecorded {
                deployment_id,
                attempt,
            } => {
                if let Some(journal) = self.journal() {
                    journal.end(deployment_id, attempt);
                }
                None
            }
            ServerMessage::StartFileTransfer(order) => self.start_transfer(order),
            ServerMessage::FilesRequest {
                request_id,
                context,
                request,
            } => {
                let platform = Arc::clone(&self.platform);
                self.spawn_reply(Correlation::Request(request_id), async move {
                    platform
                        .files_request(context, request)
                        .await
                        .map(|response| AgentMessage::FilesResponse {
                            request_id,
                            response,
                        })
                });
                None
            }
            ServerMessage::OpenChannel { relay, params } => self.open_channel(relay, params),
            ServerMessage::CloseChannel { session_id } => {
                match lock(&self.channels).get(&session_id) {
                    Some(token) => token.cancel(),
                    None => tracing::debug!(%session_id, "fermeture d'une session déjà finie"),
                }
                None
            }
            ServerMessage::UpdateAgent(order) if self.update.is_some() => self.start_update(order),
            ServerMessage::UpdateAgent(order) => {
                let platform = Arc::clone(&self.platform);
                let outbox = self.outbox.clone();
                let correlation = Correlation::Update(order.version.clone());
                self.spawn_cancellable(async move {
                    if let Err(failure) = platform.update_agent(order, outbox.clone()).await {
                        send(&outbox, error_from(correlation, &failure));
                    }
                });
                None
            }
            ServerMessage::Unknown => {
                tracing::warn!("ordre inconnu de cet agent ignoré");
                Some(error(
                    Correlation::None,
                    AgentErrorCode::Unsupported,
                    "ordre inconnu de cet agent",
                ))
            }
        }
    }

    /// Prépare une mise à jour (téléchargement vérifié) ; la période d'essai suit dans la boucle de
    /// l'agent.
    fn start_update(&self, order: rmm_protocol::update::AgentUpdate) -> Option<AgentMessage> {
        let hook = self.update.as_ref()?;
        let correlation = Correlation::Update(order.version.clone());
        if hook.on_probation {
            return Some(error(
                correlation,
                AgentErrorCode::Busy,
                "agent en période d'essai : mise à jour refusée",
            ));
        }
        let updater = Arc::clone(&hook.updater);
        let ready = hook.ready.clone();
        let outbox = self.outbox.clone();
        let version = order.version.clone();
        self.spawn_cancellable(async move {
            match updater.prepare(order, &outbox).await {
                Ok(prepared) => {
                    if ready.send(prepared).is_err() {
                        tracing::warn!("boucle de l'agent arrêtée : mise à jour abandonnée");
                    }
                }
                Err(PrepareError::Rejected(reason)) => {
                    tracing::warn!(%version, %reason, "mise à jour refusée");
                    send(
                        &outbox,
                        AgentMessage::UpdateStatus(rmm_protocol::update::UpdateStatus {
                            version,
                            state: rmm_protocol::update::UpdateState::Rejected { reason },
                        }),
                    );
                }
                Err(PrepareError::Busy) => send(
                    &outbox,
                    error(
                        correlation,
                        AgentErrorCode::Busy,
                        "une mise à jour de l'agent est déjà en cours",
                    ),
                ),
                Err(PrepareError::Failed(message)) => {
                    tracing::warn!(%version, %message, "mise à jour impossible");
                    send(
                        &outbox,
                        AgentMessage::Error {
                            correlation,
                            error: AgentError {
                                code: AgentErrorCode::Internal,
                                message,
                            },
                        },
                    );
                }
            }
        });
        None
    }

    /// Envoie l'inventaire (réponse à une demande, ou envoi spontané à la connexion).
    pub fn spawn_inventory(&self, request_id: Option<rmm_protocol::ids::RequestId>) {
        let platform = Arc::clone(&self.platform);
        let outbox = self.outbox.clone();
        self.spawn_cancellable(async move {
            let collected = tokio::time::timeout(INVENTORY_TIMEOUT, platform.inventory())
                .await
                .unwrap_or_else(|_| {
                    Err(PlatformError::internal(
                        "collecte de l'inventaire : délai dépassé",
                    ))
                });
            match collected {
                Ok(inventory) => send(
                    &outbox,
                    AgentMessage::Inventory {
                        request_id,
                        inventory: Box::new(inventory),
                    },
                ),
                Err(failure) => {
                    warn_collection("inventaire", &failure);
                    if let Some(id) = request_id {
                        send(&outbox, error_from(Correlation::Request(id), &failure));
                    }
                }
            }
        });
    }

    fn start_command(&self, mut order: RunCommand) -> Option<AgentMessage> {
        let job_id = order.job_id;
        if order.timeout_secs == 0 {
            return Some(error(
                Correlation::Job(job_id),
                AgentErrorCode::InvalidRequest,
                "délai d'exécution nul",
            ));
        }
        if let Err(refusal) = rmm_protocol::command::check_parameters(&order.parameters) {
            return Some(error(
                Correlation::Job(job_id),
                AgentErrorCode::InvalidRequest,
                &refusal.to_string(),
            ));
        }
        order.timeout_secs = order.timeout_secs.min(self.limits.command.max_timeout_secs);
        order.max_output_bytes = order
            .max_output_bytes
            .min(self.limits.command.max_output_bytes);

        let cancel = self.root.child_token();
        {
            let mut jobs = lock(&self.jobs);
            if jobs.contains_key(&job_id) {
                return Some(error(
                    Correlation::Job(job_id),
                    AgentErrorCode::Busy,
                    "une exécution porte déjà cet identifiant",
                ));
            }
            jobs.insert(job_id, cancel.clone());
        }
        tracing::info!(
            %job_id,
            shell = ?order.shell,
            context = ?order.context,
            timeout_secs = order.timeout_secs,
            // Noms seulement : une valeur peut être secrète.
            parameters = ?order.parameters.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            "exécution reçue"
        );

        let platform = Arc::clone(&self.platform);
        let outbox = self.outbox.clone();
        let jobs = Arc::clone(&self.jobs);
        // Pas de `spawn_cancellable` : l'annulation passe par le jeton de l'exécution, pour que le
        // moteur termine le processus et rende `Cancelled`.
        self.tasks.spawn(async move {
            let output = OutputSink::new(outbox.clone(), job_id, order.max_output_bytes);
            let context = CommandContext { output, cancel };
            let reply = match platform.run_command(order, context).await {
                Ok(finished) => {
                    tracing::info!(%job_id, status = ?finished.status, "exécution terminée");
                    AgentMessage::CommandFinished(finished)
                }
                Err(failure) => error_from(Correlation::Job(job_id), &failure),
            };
            lock(&jobs).remove(&job_id);
            send(&outbox, reply);
        });
        None
    }

    fn start_install(&self, order: PackageInstall) -> Option<AgentMessage> {
        let (deployment_id, attempt) = (order.deployment_id, order.attempt);
        let cancel = self.root.child_token();
        match lock_installs(&self.installs).admit(deployment_id, &cancel) {
            Ok(()) => {}
            Err(Refusal::AlreadyRunning) => {
                return Some(error(
                    Correlation::Deployment(deployment_id),
                    AgentErrorCode::Busy,
                    "ce déploiement est déjà en cours d'installation sur ce poste",
                ));
            }
            Err(Refusal::AlreadyCancelled) => {
                tracing::info!(%deployment_id, "installation annulée avant son lancement");
                return Some(cancelled(deployment_id, attempt, CANCELLED_BEFORE_LAUNCH));
            }
        }
        let platform = Arc::clone(&self.platform);
        let outbox = self.outbox.clone();
        let installs = Arc::clone(&self.installs);
        let journal = self.install_journal.clone();
        let root = self.root.clone();
        // Pas de `spawn_cancellable` : l'annulation passe par le jeton de l'installation, pour que
        // le moteur termine l'installeur et rende son issue.
        self.tasks.spawn(async move {
            if let Some(journal) = &journal {
                journal.begin(deployment_id, attempt);
            }
            let reply = match platform
                .install_package(order, outbox.clone(), cancel)
                .await
            {
                Ok(result) => {
                    // Arrêtée par l'arrêt de l'agent, pas à la demande : le témoin sans issue la
                    // rapportera « interrompue » au redémarrage.
                    let interrupted = root.is_cancelled()
                        && matches!(result.status, InstallStatus::Cancelled { .. });
                    if let Some(journal) = journal.as_ref().filter(|_| !interrupted) {
                        journal.finish(&result);
                    }
                    AgentMessage::PackageResult(result)
                }
                Err(failure) => {
                    // Ordre refusé : rien n'a été lancé.
                    if let Some(journal) = &journal {
                        journal.end(deployment_id, attempt);
                    }
                    error_from(Correlation::Deployment(deployment_id), &failure)
                }
            };
            // Le résultat entre dans la file AVANT le retrait du registre : une annulation qui ne
            // trouve plus l'installation répond donc toujours après lui.
            send(&outbox, reply);
            lock_installs(&installs).finish(deployment_id);
        });
        None
    }

    fn cancel_install(&self, deployment_id: DeploymentId) {
        if self.on_probation {
            // Le serveur redemande tant que l'installation est en cours.
            tracing::info!(%deployment_id, "annulation laissée à l'agent en place");
            return;
        }
        if lock_installs(&self.installs).cancel(deployment_id) {
            tracing::info!(%deployment_id, "arrêt de l'installation demandé");
            return;
        }
        // Finie, mais le serveur l'ignore encore : sa vraie issue, jamais « pas en cours ».
        let mut finished = false;
        for result in self.journal().into_iter().flat_map(InstallJournal::results) {
            if result.deployment_id == deployment_id {
                finished = true;
                self.send(AgentMessage::PackageResult(result));
            }
        }
        if finished {
            return;
        }
        tracing::info!(%deployment_id, "annulation d'une installation qui n'est pas en cours");
        // Par la file, jamais en réponse immédiate : un résultat déjà en file passe avant.
        self.send(cancelled(deployment_id, None, CANCELLED_NOT_RUNNING));
    }

    fn open_channel(
        &self,
        mut relay: rmm_protocol::relay::RelayOpen,
        params: rmm_protocol::relay::ChannelParams,
    ) -> Option<AgentMessage> {
        let session_id = relay.session_id;
        match crate::relay::resolve_url(&relay.url, &self.server_url) {
            Ok(url) => relay.url = url,
            Err(reason) => return Some(refused(session_id, reason)),
        }
        let cancel = self.root.child_token();
        if let Err(reason) = admit_channel(&mut lock(&self.channels), session_id, &cancel) {
            return Some(error(
                Correlation::Session(session_id),
                AgentErrorCode::Busy,
                reason,
            ));
        }
        let platform = Arc::clone(&self.platform);
        let outbox = self.outbox.clone();
        let channels = Arc::clone(&self.channels);
        let origin = CloseOrigin::default();
        let operator = match &params {
            ChannelParams::Terminal(terminal) => terminal.operator_name.clone(),
            ChannelParams::Desktop(desktop) => desktop.operator_name.clone(),
            ChannelParams::Files => String::new(),
        };
        let shown = self.activity.begin(
            ActiveSession {
                session_id,
                kind: params.kind(),
                operator,
                started_at: OffsetDateTime::now_utc(),
            },
            cancel.clone(),
            origin.clone(),
        );
        let context = ChannelContext {
            connector: self.connector.clone(),
            cancel,
            outbox: outbox.clone(),
            origin,
        };
        self.tasks.spawn(async move {
            let result = platform.open_channel(relay, params, context).await;
            drop(shown);
            lock(&channels).remove(&session_id);
            if let Err(reason) = result {
                send(&outbox, refused(session_id, reason));
            }
        });
        None
    }

    /// Transfert de fichier : il occupe une place de canal (sa jambe du relais) et s'interrompt par
    /// `CloseChannel` sur sa session, comme un terminal ou un bureau.
    fn start_transfer(&self, mut order: FileTransfer) -> Option<AgentMessage> {
        let transfer_id = order.transfer_id;
        let correlation = Correlation::Transfer(transfer_id);
        match crate::relay::resolve_url(&order.relay.url, &self.server_url) {
            Ok(url) => order.relay.url = url,
            Err(_) => {
                return Some(error(
                    correlation,
                    AgentErrorCode::InvalidRequest,
                    "URL de la jambe agent invalide",
                ));
            }
        }
        let session_id = order.relay.session_id;
        let cancel = self.root.child_token();
        if let Err(reason) = admit_channel(&mut lock(&self.channels), session_id, &cancel) {
            return Some(error(correlation, AgentErrorCode::Busy, reason));
        }
        tracing::info!(%transfer_id, direction = ?order.direction, "transfert reçu");
        let platform = Arc::clone(&self.platform);
        let outbox = self.outbox.clone();
        let channels = Arc::clone(&self.channels);
        let origin = CloseOrigin::default();
        let shown = self.activity.begin(
            ActiveSession {
                session_id,
                kind: ChannelKind::Files,
                operator: order.operator_name.clone(),
                started_at: OffsetDateTime::now_utc(),
            },
            cancel.clone(),
            origin.clone(),
        );
        let context = ChannelContext {
            connector: self.connector.clone(),
            cancel,
            outbox: outbox.clone(),
            origin,
        };
        self.tasks.spawn(async move {
            let reply = match platform.file_transfer(order, context).await {
                Ok(result) => AgentMessage::FileTransferResult(result),
                Err(failure) => error_from(correlation, &failure),
            };
            drop(shown);
            lock(&channels).remove(&session_id);
            send(&outbox, reply);
        });
        None
    }

    /// Lance une tâche qui rend un message, ou une erreur corrélée.
    fn spawn_reply<F>(&self, correlation: Correlation, future: F)
    where
        F: Future<Output = Result<AgentMessage, PlatformError>> + Send + 'static,
    {
        let outbox = self.outbox.clone();
        self.spawn_cancellable(async move {
            let reply = match future.await {
                Ok(message) => message,
                Err(failure) => error_from(correlation, &failure),
            };
            send(&outbox, reply);
        });
    }

    /// Lance une tâche abandonnée à l'arrêt de l'agent.
    fn spawn_cancellable<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let root = self.root.clone();
        self.tasks.spawn(async move {
            tokio::select! {
                () = root.cancelled() => {}
                () = future => {}
            }
        });
    }

    /// Arrête toutes les tâches : les exécutions en cours sont annulées (processus terminés).
    pub async fn shutdown(&self) {
        self.root.cancel();
        self.tasks.close();
        if tokio::time::timeout(SHUTDOWN_GRACE, self.tasks.wait())
            .await
            .is_err()
        {
            tracing::warn!("des tâches ne se sont pas terminées dans le délai d'arrêt");
        }
    }
}

fn lock<K>(registry: &Registry<K>) -> std::sync::MutexGuard<'_, HashMap<K, CancellationToken>> {
    registry.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lock_installs(installs: &Mutex<Installs>) -> std::sync::MutexGuard<'_, Installs> {
    installs.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Installation annulée sans avoir été lancée ici.
fn cancelled(deployment_id: DeploymentId, attempt: Option<u32>, detail: &str) -> AgentMessage {
    AgentMessage::PackageResult(PackageResult {
        deployment_id,
        status: InstallStatus::Cancelled {
            detail: detail.to_owned(),
        },
        exit_code: None,
        started_at: OffsetDateTime::now_utc(),
        duration_ms: 0,
        log_tail: String::new(),
        attempt,
    })
}

/// Inscrit un canal, sauf s'il est déjà ouvert ou si le plafond [`MAX_CHANNELS`] est atteint.
fn admit_channel(
    channels: &mut HashMap<SessionId, CancellationToken>,
    session_id: SessionId,
    cancel: &CancellationToken,
) -> Result<(), &'static str> {
    if channels.contains_key(&session_id) {
        return Err("session déjà ouverte");
    }
    if channels.len() >= MAX_CHANNELS {
        return Err("trop de canaux ouverts sur cet agent");
    }
    channels.insert(session_id, cancel.clone());
    Ok(())
}

fn send(outbox: &Outbox, message: AgentMessage) {
    if let Err(error) = outbox.send(message) {
        tracing::debug!(%error, "réponse abandonnée");
    }
}

fn error(correlation: Correlation, code: AgentErrorCode, message: &str) -> AgentMessage {
    AgentMessage::Error {
        correlation,
        error: AgentError {
            code,
            message: message.to_owned(),
        },
    }
}

/// Échec d'une collecte, au journal du poste : le message porte la fonction système et son code, jamais
/// de nom de poste ni d'utilisateur.
fn warn_collection(collection: &'static str, failure: &PlatformError) {
    tracing::warn!(collection, code = ?failure.code, error = %failure, "collecte en échec");
}

fn error_from(correlation: Correlation, failure: &PlatformError) -> AgentMessage {
    AgentMessage::Error {
        correlation,
        error: failure.to_agent_error(),
    }
}

fn refused(session_id: SessionId, reason: ChannelRefusal) -> AgentMessage {
    AgentMessage::ChannelRefused { session_id, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_canaux_simultanes_sont_plafonnes() {
        let mut channels = HashMap::new();
        let cancel = CancellationToken::new();
        let first = SessionId::new_random();
        assert_eq!(admit_channel(&mut channels, first, &cancel), Ok(()));
        assert_eq!(
            admit_channel(&mut channels, first, &cancel),
            Err("session déjà ouverte")
        );
        for _ in 1..MAX_CHANNELS {
            let session = SessionId::new_random();
            assert_eq!(admit_channel(&mut channels, session, &cancel), Ok(()));
        }
        assert_eq!(channels.len(), MAX_CHANNELS);
        let refused = admit_channel(&mut channels, SessionId::new_random(), &cancel);
        assert_eq!(refused, Err("trop de canaux ouverts sur cet agent"));
        assert_eq!(channels.len(), MAX_CHANNELS);

        // Un canal fermé libère sa place.
        channels.remove(&first);
        let session = SessionId::new_random();
        assert_eq!(admit_channel(&mut channels, session, &cancel), Ok(()));
    }

    /// Plateforme dont les canaux et transferts durent jusqu'à leur annulation, puis rendent le
    /// motif de fin qu'ils remettraient au relais.
    struct UntilCancelled {
        reasons: mpsc::UnboundedSender<&'static str>,
        /// Déploiements dont les restes ont été demandés en suppression.
        discarded: Arc<Mutex<Vec<DeploymentId>>>,
    }

    #[async_trait::async_trait]
    impl Platform for UntilCancelled {
        fn describe(&self) -> crate::platform::SystemDescription {
            crate::platform::SystemDescription {
                os: rmm_protocol::handshake::OsFamily::Linux,
                arch: rmm_protocol::handshake::Arch::X86_64,
                hostname: "poste".into(),
                os_version: "test".into(),
            }
        }

        fn discard_interrupted_installs(&self, deployments: &[DeploymentId]) {
            self.discarded
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(deployments);
        }

        async fn open_channel(
            &self,
            _relay: rmm_protocol::relay::RelayOpen,
            _params: ChannelParams,
            context: ChannelContext,
        ) -> Result<(), ChannelRefusal> {
            context.cancel.cancelled().await;
            self.reasons
                .send(context.origin.reason())
                .expect("test vivant");
            Ok(())
        }

        async fn install_package(
            &self,
            order: PackageInstall,
            _outbox: Outbox,
            cancel: CancellationToken,
        ) -> Result<PackageResult, PlatformError> {
            let status = if order.args == [SUCCEEDS] {
                InstallStatus::Succeeded {
                    reboot_required: false,
                }
            } else {
                cancel.cancelled().await;
                cancelled_as("arrêtée")
            };
            Ok(PackageResult {
                deployment_id: order.deployment_id,
                status,
                exit_code: None,
                started_at: OffsetDateTime::now_utc(),
                duration_ms: 1,
                log_tail: String::new(),
                attempt: order.attempt,
            })
        }

        async fn file_transfer(
            &self,
            order: FileTransfer,
            context: ChannelContext,
        ) -> Result<rmm_protocol::files::FileTransferResult, PlatformError> {
            context.cancel.cancelled().await;
            self.reasons
                .send(context.origin.reason())
                .expect("test vivant");
            Ok(rmm_protocol::files::FileTransferResult {
                transfer_id: order.transfer_id,
                session_id: Some(order.relay.session_id),
                status: rmm_protocol::files::TransferStatus::Interrupted { received: 0 },
            })
        }
    }

    fn dispatcher() -> (Dispatcher, mpsc::UnboundedReceiver<&'static str>) {
        let (dispatcher, received, _messages) = dispatcher_with_outbox();
        (dispatcher, received)
    }

    fn dispatcher_with_outbox() -> (
        Dispatcher,
        mpsc::UnboundedReceiver<&'static str>,
        mpsc::UnboundedReceiver<AgentMessage>,
    ) {
        dispatcher_discarding(Arc::default())
    }

    fn dispatcher_discarding(
        discarded: Arc<Mutex<Vec<DeploymentId>>>,
    ) -> (
        Dispatcher,
        mpsc::UnboundedReceiver<&'static str>,
        mpsc::UnboundedReceiver<AgentMessage>,
    ) {
        let (reasons, received) = mpsc::unbounded_channel();
        let (outbox, messages) = Outbox::channel();
        let dispatcher = Dispatcher::new(
            Arc::new(UntilCancelled { reasons, discarded }),
            outbox,
            PinnedConnector::new([0; 32], Duration::from_secs(1)).expect("connecteur"),
            "wss://serveur.invalid/agent".into(),
            Limits {
                command: CommandLimits::default(),
                max_event_log_page_size: 100,
            },
        );
        (dispatcher, received, messages)
    }

    /// Argument d'un ordre que la fausse plateforme réussit aussitôt.
    const SUCCEEDS: &str = "--reussit";

    fn install_order(attempt: u32) -> PackageInstall {
        PackageInstall {
            deployment_id: DeploymentId::new_random(),
            source: rmm_protocol::package::PackageSource::Winget {
                id: "Demo.Demo".into(),
                version: None,
                source: None,
            },
            args: Vec::new(),
            success_exit_codes: vec![0],
            timeout_secs: 60,
            attempt: Some(attempt),
        }
    }

    async fn next_result(messages: &mut mpsc::UnboundedReceiver<AgentMessage>) -> PackageResult {
        match tokio::time::timeout(Duration::from_secs(5), messages.recv()).await {
            Ok(Some(AgentMessage::PackageResult(result))) => result,
            other => panic!("résultat attendu : {other:?}"),
        }
    }

    fn cancelled_as(detail: &str) -> InstallStatus {
        InstallStatus::Cancelled {
            detail: detail.into(),
        }
    }

    /// #339 : l'annulation arrête l'installation nommée, pas les autres.
    #[tokio::test]
    async fn l_annulation_d_un_deploiement_n_arrete_que_son_installation() {
        let (dispatcher, _reasons, mut messages) = dispatcher_with_outbox();
        let (first, second) = (install_order(1), install_order(3));
        let (first_id, second_id) = (first.deployment_id, second.deployment_id);
        assert_eq!(
            dispatcher.handle(ServerMessage::InstallPackage(first.clone())),
            None
        );
        assert_eq!(
            dispatcher.handle(ServerMessage::InstallPackage(second)),
            None
        );
        // Même déploiement une seconde fois : jamais deux installeurs à la fois.
        assert!(matches!(
            dispatcher.handle(ServerMessage::InstallPackage(first)),
            Some(AgentMessage::Error { correlation: Correlation::Deployment(id), error })
                if id == first_id && error.code == AgentErrorCode::Busy
        ));

        dispatcher.handle(ServerMessage::CancelDeployment {
            deployment_id: first_id,
        });
        let result = next_result(&mut messages).await;
        assert_eq!(result.deployment_id, first_id);
        assert_eq!(result.attempt, Some(1));
        assert_eq!(result.status, cancelled_as("arrêtée"));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            messages.try_recv().is_err(),
            "l'autre installation continue"
        );

        dispatcher.handle(ServerMessage::CancelDeployment {
            deployment_id: second_id,
        });
        assert_eq!(next_result(&mut messages).await.deployment_id, second_id);
    }

    #[tokio::test]
    async fn une_annulation_qui_double_l_ordre_empeche_l_installation() {
        let (dispatcher, _reasons, mut messages) = dispatcher_with_outbox();
        let order = install_order(1);
        dispatcher.handle(ServerMessage::CancelDeployment {
            deployment_id: order.deployment_id,
        });
        let answer = next_result(&mut messages).await;
        assert_eq!(answer.status, cancelled_as(CANCELLED_NOT_RUNNING));
        match dispatcher.handle(ServerMessage::InstallPackage(order)) {
            Some(AgentMessage::PackageResult(result)) => {
                assert_eq!(result.status, cancelled_as(CANCELLED_BEFORE_LAUNCH));
                assert_eq!(result.attempt, Some(1));
            }
            other => panic!("refus attendu : {other:?}"),
        }
    }

    fn recorded(result: &PackageResult) -> ServerMessage {
        ServerMessage::PackageResultRecorded {
            deployment_id: result.deployment_id,
            attempt: result.attempt,
        }
    }

    /// #339 : un agent relancé rapporte l'installation dont il n'a plus trace, jusqu'à l'accusé de
    /// réception du serveur ; un candidat en période d'essai n'en dit rien.
    #[tokio::test]
    async fn un_agent_relance_rapporte_l_installation_interrompue() {
        let dir = tempfile::tempdir().expect("répertoire");
        let journal = InstallJournal::new(dir.path().to_path_buf());
        let order = install_order(2);
        let deployment_id = order.deployment_id;

        let (mut before, _reasons, messages) = dispatcher_with_outbox();
        before.set_install_journal(journal.clone());
        before.handle(ServerMessage::InstallPackage(order));
        tokio::time::timeout(Duration::from_secs(5), async {
            while std::fs::read_dir(dir.path()).expect("témoins").count() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("témoin posé");
        // Arrêt de l'agent : le résultat reste dans une file que plus personne ne lit.
        before.shutdown().await;
        drop(messages);

        let discarded = Arc::<Mutex<Vec<DeploymentId>>>::default();
        let (mut candidate, _reasons, mut messages) = dispatcher_discarding(Arc::clone(&discarded));
        candidate.set_install_journal(journal.clone());
        candidate.set_on_probation(true);
        candidate.close_interrupted_installs();
        candidate.resend_install_results();
        candidate.handle(ServerMessage::CancelDeployment { deployment_id });
        assert!(messages.try_recv().is_err());
        assert!(
            discarded
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty(),
            "l'ancien agent installe encore"
        );

        let (mut after, _reasons, mut messages) = dispatcher_discarding(Arc::clone(&discarded));
        after.set_install_journal(journal.clone());
        after.close_interrupted_installs();
        assert_eq!(
            *discarded.lock().unwrap_or_else(PoisonError::into_inner),
            [deployment_id]
        );
        after.resend_install_results();
        let result = next_result(&mut messages).await;
        assert_eq!(result.deployment_id, deployment_id);
        assert_eq!(result.attempt, Some(2));
        assert!(matches!(result.status, InstallStatus::Failed { .. }));
        after.handle(recorded(&result));
        after.resend_install_results();
        assert!(messages.try_recv().is_err());
    }

    /// #339 : un résultat perdu à l'envoi est renvoyé à la reconnexion, et rendu à une annulation, qui
    /// ne dit jamais « pas en cours » d'une installation finie. Après l'accusé, plus rien à renvoyer.
    #[tokio::test]
    async fn un_resultat_perdu_a_l_envoi_est_renvoye_et_resiste_a_l_annulation() {
        let dir = tempfile::tempdir().expect("répertoire");
        let (mut dispatcher, _reasons, mut messages) = dispatcher_with_outbox();
        dispatcher.set_install_journal(InstallJournal::new(dir.path().to_path_buf()));
        let mut order = install_order(1);
        order.args = vec![SUCCEEDS.into()];
        let deployment_id = order.deployment_id;
        dispatcher.handle(ServerMessage::InstallPackage(order));
        // Sorti de la file, jamais enregistré par le serveur.
        let lost = next_result(&mut messages).await;
        assert!(matches!(lost.status, InstallStatus::Succeeded { .. }));

        dispatcher.resend_install_results();
        assert_eq!(next_result(&mut messages).await, lost);
        tokio::time::timeout(Duration::from_secs(5), async {
            while lock_installs(&dispatcher.installs).is_active(deployment_id) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("installation sortie du registre");
        dispatcher.handle(ServerMessage::CancelDeployment { deployment_id });
        assert_eq!(next_result(&mut messages).await, lost);
        assert!(messages.try_recv().is_err());

        dispatcher.handle(recorded(&lost));
        dispatcher.resend_install_results();
        assert!(messages.try_recv().is_err());
        dispatcher.handle(ServerMessage::CancelDeployment { deployment_id });
        assert_eq!(
            next_result(&mut messages).await.status,
            cancelled_as(CANCELLED_NOT_RUNNING)
        );
    }

    /// #339 : finie hors ligne, une installation garde son issue au redémarrage de l'agent ; elle
    /// n'est ni dite interrompue, ni donc relancée.
    #[tokio::test]
    async fn une_installation_reussie_hors_ligne_garde_son_issue_au_redemarrage() {
        let dir = tempfile::tempdir().expect("répertoire");
        let journal = InstallJournal::new(dir.path().to_path_buf());
        let (mut before, _reasons, mut messages) = dispatcher_with_outbox();
        before.set_install_journal(journal.clone());
        let mut order = install_order(1);
        order.args = vec![SUCCEEDS.into()];
        before.handle(ServerMessage::InstallPackage(order));
        let lost = next_result(&mut messages).await;
        before.shutdown().await;

        let (mut after, _reasons, mut messages) = dispatcher_with_outbox();
        after.set_install_journal(journal);
        // Une installation finie n'est pas un reste à supprimer.
        after.close_interrupted_installs();
        after.resend_install_results();
        assert_eq!(next_result(&mut messages).await, lost);
        assert!(matches!(lost.status, InstallStatus::Succeeded { .. }));
    }

    fn relay(kind: ChannelKind) -> rmm_protocol::relay::RelayOpen {
        rmm_protocol::relay::RelayOpen {
            session_id: SessionId::new_random(),
            kind,
            url: "wss://relais.invalid/agent".into(),
            token: "jeton".into(),
        }
    }

    /// Attend que le registre soit vide (fin de la tâche du canal).
    async fn until_empty(activity: &Activity) {
        let mut updates = activity.subscribe();
        tokio::time::timeout(
            Duration::from_secs(5),
            updates.wait_for(|sessions| sessions.is_empty()),
        )
        .await
        .expect("session retirée à temps")
        .expect("registre vivant");
    }

    #[tokio::test]
    async fn un_terminal_est_montre_puis_ferme_par_l_utilisateur_du_poste() {
        let (dispatcher, mut reasons) = dispatcher();
        let activity = dispatcher.activity();
        let relay = relay(ChannelKind::Terminal);
        let session_id = relay.session_id;
        let params = ChannelParams::Terminal(rmm_protocol::relay::TerminalParams {
            shell: rmm_protocol::command::Shell::Bash,
            context: rmm_protocol::command::ExecContext::System,
            cols: 80,
            rows: 24,
            operator_name: "alice@exemple.fr".into(),
        });
        assert_eq!(
            dispatcher.handle(ServerMessage::OpenChannel { relay, params }),
            None
        );

        let sessions = activity.sessions();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id, session_id);
        assert_eq!(sessions[0].kind, ChannelKind::Terminal);
        assert_eq!(sessions[0].operator, "alice@exemple.fr");

        assert!(activity.close_by_user(session_id));
        assert_eq!(
            reasons.recv().await,
            Some("fermée par l'utilisateur du poste")
        );
        until_empty(&activity).await;
        // La place du canal est libérée.
        assert!(lock(&dispatcher.channels).is_empty());
    }

    #[tokio::test]
    async fn une_fermeture_par_le_serveur_garde_son_motif() {
        let (dispatcher, mut reasons) = dispatcher();
        let activity = dispatcher.activity();
        let relay = relay(ChannelKind::Desktop);
        let session_id = relay.session_id;
        let params = ChannelParams::Desktop(rmm_protocol::relay::DesktopParams {
            consent: rmm_protocol::relay::ConsentMode::None,
            operator_name: "bob@exemple.fr".into(),
            view_only: false,
        });
        assert_eq!(
            dispatcher.handle(ServerMessage::OpenChannel { relay, params }),
            None
        );
        assert_eq!(activity.sessions()[0].operator, "bob@exemple.fr");
        assert_eq!(
            dispatcher.handle(ServerMessage::CloseChannel { session_id }),
            None
        );
        assert_eq!(reasons.recv().await, Some("fermée par le serveur"));
        until_empty(&activity).await;
    }

    #[tokio::test]
    async fn un_transfert_est_montre_et_peut_etre_interrompu_par_l_utilisateur() {
        let (dispatcher, mut reasons) = dispatcher();
        let activity = dispatcher.activity();
        let relay = relay(ChannelKind::Files);
        let session_id = relay.session_id;
        let order = FileTransfer {
            transfer_id: rmm_protocol::ids::TransferId::new_random(),
            direction: rmm_protocol::files::TransferDirection::FromAgent,
            remote_path: "/tmp/rapport.pdf".into(),
            expected: None,
            resume_from: 0,
            overwrite: false,
            context: rmm_protocol::command::ExecContext::System,
            relay,
            operator_name: "carole@exemple.fr".into(),
        };
        assert_eq!(
            dispatcher.handle(ServerMessage::StartFileTransfer(order)),
            None
        );
        let sessions = activity.sessions();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].kind, ChannelKind::Files);
        assert_eq!(sessions[0].operator, "carole@exemple.fr");

        assert!(activity.close_by_user(session_id));
        assert_eq!(
            reasons.recv().await,
            Some("fermée par l'utilisateur du poste")
        );
        until_empty(&activity).await;
    }
}
