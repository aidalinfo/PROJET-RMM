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
use rmm_protocol::ids::{JobId, SessionId};
use rmm_protocol::messages::{
    AgentError, AgentErrorCode, AgentMessage, ChannelRefusal, Correlation, ServerMessage,
};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::config::CommandLimits;
use crate::exec::OutputSink;
use crate::platform::{ChannelContext, CommandContext, Platform, PlatformError};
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
    root: CancellationToken,
    tasks: TaskTracker,
}

/// Canaux de relais (terminaux, bureaux) ouverts en même temps, au plus. Chacun tient une connexion
/// TLS vers le relais et, pour un bureau, un processus de capture et d'encodage : quelques sessions
/// suffisent à l'assistance d'un poste, et un serveur compromis ou défaillant ne peut pas épuiser
/// le poste en ouvrant des canaux sans fin. Au-delà, l'ouverture est refusée (erreur corrélée à la
/// session, `busy`).
pub(crate) const MAX_CHANNELS: usize = 16;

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
        if let Some(hook) = &mut self.update {
            hook.on_probation = on_probation;
        }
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
                    platform.list_windows_updates().await.map(|updates| {
                        AgentMessage::WindowsUpdates {
                            request_id,
                            updates,
                        }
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
                        .map(AgentMessage::WindowsUpdatesInstalled)
                });
                None
            }
            ServerMessage::InstallPackage(order) => {
                let platform = Arc::clone(&self.platform);
                let outbox = self.outbox.clone();
                let correlation = Correlation::Deployment(order.deployment_id);
                self.spawn_reply(correlation, async move {
                    platform
                        .install_package(order, outbox)
                        .await
                        .map(AgentMessage::PackageResult)
                });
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
            match platform.inventory().await {
                Ok(inventory) => send(
                    &outbox,
                    AgentMessage::Inventory {
                        request_id,
                        inventory: Box::new(inventory),
                    },
                ),
                Err(failure) => match request_id {
                    Some(id) => send(&outbox, error_from(Correlation::Request(id), &failure)),
                    None => tracing::warn!(error = %failure, "inventaire spontané impossible"),
                },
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
        let context = ChannelContext {
            connector: self.connector.clone(),
            cancel,
            outbox: outbox.clone(),
        };
        self.tasks.spawn(async move {
            let result = platform.open_channel(relay, params, context).await;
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
        let context = ChannelContext {
            connector: self.connector.clone(),
            cancel,
            outbox: outbox.clone(),
        };
        self.tasks.spawn(async move {
            let reply = match platform.file_transfer(order, context).await {
                Ok(result) => AgentMessage::FileTransferResult(result),
                Err(failure) => error_from(correlation, &failure),
            };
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
}
