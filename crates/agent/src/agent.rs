//! Boucle de vie de l'agent : connexion, enrôlement, session, reconnexion.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use rmm_protocol::codec;
use rmm_protocol::handshake::{AgentCapability, AgentInfo};
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{
    AgentError as ProtocolError, AgentErrorCode, AgentMessage, Correlation, ServerMessage,
};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::AGENT_VERSION;
use crate::backoff::Backoff;
use crate::config::{self, AgentConfig, ConfigError};
use crate::dispatch::{Dispatcher, Limits, Outbox, UpdateHook};
use crate::handshake::{self, ConnectError, HandshakeParams};
use crate::installs::InstallJournal;
use crate::keystore::{self, KeyStore, KeyStoreError};
use crate::platform::Platform;
use crate::tls::{PinnedConnector, WsStream};
use crate::update::{CommitRecord, Prepared, ProbationEnd, Reconciled, Updater};

/// Délai maximal d'écriture d'une trame : au-delà, la connexion est tenue pour morte.
const SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// Délai accordé à la trame de fermeture à l'arrêt.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Erreur qui empêche l'agent de démarrer.
#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    KeyStore(#[from] KeyStoreError),
    #[error("configuration TLS : {0}")]
    Tls(#[from] rustls::Error),
}

/// Événements observables de la vie de l'agent (journal du service, tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    Connecting,
    /// Échec d'une tentative (le texte ne contient aucun secret).
    ConnectFailed(String),
    /// Premier enrôlement réussi : clé du serveur enregistrée, jeton effacé.
    Enrolled(AgentId),
    Connected {
        agent_id: AgentId,
        heartbeat: Duration,
    },
    Disconnected(SessionEnd),
    RetryIn(Duration),
    /// Mise à jour : l'agent s'arrête pour que l'hôte redémarre le binaire de démarrage (nouveau
    /// après une bascule, ancien après un retour arrière).
    RestartRequested,
    Stopped,
}

/// Fin d'une session établie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEnd {
    /// Arrêt demandé.
    Shutdown,
    /// Le serveur a fermé proprement.
    ClosedByServer,
    /// La connexion a été coupée (fin de flux, erreur de transport).
    ConnectionLost(String),
    /// Aucune trame du serveur depuis plusieurs intervalles de battement.
    HeartbeatTimeout,
    /// Mise à jour vérifiée : la session est close pour la période d'essai du nouvel agent.
    UpdateProbation,
}

/// Dit à l'hôte, après [`Agent::run`], s'il doit redémarrer le binaire de démarrage.
#[derive(Debug, Clone, Default)]
pub struct RestartFlag(Arc<AtomicBool>);

impl RestartFlag {
    pub fn is_requested(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    fn request(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Nouvel agent tout juste basculé : il doit réussir une poignée de main avant `deadline`.
struct PendingConfirm {
    record: CommitRecord,
    deadline: Instant,
}

/// Connexion établie et authentifiée des deux côtés.
pub struct Connection {
    ws: WsStream,
    agent_id: AgentId,
    heartbeat: Duration,
}

impl Connection {
    pub fn agent_id(&self) -> AgentId {
        self.agent_id
    }

    pub fn heartbeat(&self) -> Duration {
        self.heartbeat
    }
}

/// L'agent.
pub struct Agent {
    config_path: PathBuf,
    config: AgentConfig,
    agent_key: SigningKey,
    agent_id: AgentId,
    key_store: Arc<dyn KeyStore>,
    server_key: Option<[u8; 32]>,
    platform: Arc<dyn Platform>,
    connector: PinnedConnector,
    dispatcher: Dispatcher,
    outbox_rx: mpsc::UnboundedReceiver<AgentMessage>,
    events: Option<mpsc::UnboundedSender<AgentEvent>>,
    /// Canal de contrôle établi ou non (icône des sessions grisée hors ligne).
    connected: tokio::sync::watch::Sender<bool>,
    updater: Option<Arc<Updater>>,
    update_tx: mpsc::UnboundedSender<Prepared>,
    update_rx: mpsc::UnboundedReceiver<Prepared>,
    pending_update: Option<Prepared>,
    /// Candidat en période d'essai : fichier témoin à écrire après la première poignée de main.
    probation_marker: Option<PathBuf>,
    restart: RestartFlag,
}

impl Agent {
    /// Prépare l'agent : charge ou crée son identité (S4), lit la clé du serveur enregistrée.
    /// `config_path` est le fichier d'où vient `config` : le jeton y sera effacé après enrôlement.
    pub fn new(
        config_path: PathBuf,
        config: AgentConfig,
        key_store: Arc<dyn KeyStore>,
        platform: Arc<dyn Platform>,
    ) -> Result<Self, AgentError> {
        let agent_key = keystore::load_or_create_agent_key(key_store.as_ref())?;
        let agent_id = AgentId::from_public_key(&agent_key.verifying_key().to_bytes());
        let server_key = key_store.load_server_key()?;
        let connector = PinnedConnector::new(
            config.server_certificate_sha256,
            config.connection.connect_timeout(),
        )?;
        let (outbox, outbox_rx) = Outbox::channel();
        let (update_tx, update_rx) = mpsc::unbounded_channel();
        let mut dispatcher = Dispatcher::new(
            Arc::clone(&platform),
            outbox,
            connector.clone(),
            config.server_url.clone(),
            Limits {
                command: config.command,
                max_event_log_page_size: config.max_event_log_page_size,
            },
        );
        dispatcher.set_install_journal(InstallJournal::new(config.state_dir().join("installs")));
        Ok(Self {
            config_path,
            config,
            agent_key,
            agent_id,
            key_store,
            server_key,
            platform,
            connector,
            dispatcher,
            outbox_rx,
            events: None,
            connected: tokio::sync::watch::channel(false).0,
            updater: None,
            update_tx,
            update_rx,
            pending_update: None,
            probation_marker: None,
            restart: RestartFlag::default(),
        })
    }

    /// Branche l'auto-mise à jour : l'agent annonce `SelfUpdate` (s'il a une clé publique de mise à
    /// jour, ADR 0044), traite `UpdateAgent` et relit le journal de mise à jour au démarrage.
    pub fn with_updater(mut self, updater: Updater) -> Self {
        let updater = Arc::new(updater);
        self.dispatcher.set_update(UpdateHook {
            updater: Arc::clone(&updater),
            ready: self.update_tx.clone(),
            on_probation: self.probation_marker.is_some(),
        });
        self.updater = Some(updater);
        self
    }

    /// Fait de cet agent un candidat en période d'essai (variable
    /// [`crate::update::PROBATION_MARKER_ENV`] posée par l'ancien agent) : il écrit sa version
    /// dans `marker` après sa première poignée de main, ne relit pas le journal et refuse toute
    /// mise à jour.
    pub fn with_probation_marker(mut self, marker: Option<PathBuf>) -> Self {
        self.dispatcher.set_on_probation(marker.is_some());
        self.probation_marker = marker;
        self
    }

    /// Drapeau lu par l'hôte après [`Agent::run`] : redémarrer le binaire de démarrage.
    pub fn restart_flag(&self) -> RestartFlag {
        self.restart.clone()
    }

    /// Canal de contrôle établi (`true`) ou non, suivi en continu.
    pub fn connection(&self) -> tokio::sync::watch::Receiver<bool> {
        self.connected.subscribe()
    }

    /// File d'envoi vers le serveur, pour un message spontané de l'hôte (demande d'aide de
    /// l'utilisateur d'un téléphone). Un message mis en file hors connexion part à la connexion
    /// suivante : à l'hôte de consulter [`Agent::connection`] avant d'envoyer.
    pub fn outbox(&self) -> Outbox {
        self.dispatcher.outbox()
    }

    /// Sessions des techniciens ouvertes sur le poste, pour les montrer à son utilisateur (icône
    /// de la barre des menus macOS, ADR 0021).
    pub fn activity(&self) -> crate::activity::Activity {
        self.dispatcher.activity()
    }

    pub fn agent_id(&self) -> AgentId {
        self.agent_id
    }

    /// Vrai si l'agent a déjà été enrôlé (clé du serveur enregistrée).
    pub fn is_enrolled(&self) -> bool {
        self.server_key.is_some()
    }

    /// Abonne un observateur aux événements de l'agent (remplace le précédent).
    pub fn subscribe(&mut self) -> mpsc::UnboundedReceiver<AgentEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.events = Some(tx);
        rx
    }

    fn emit(&self, event: AgentEvent) {
        match &event {
            AgentEvent::Connected { .. } => {
                self.connected.send_replace(true);
            }
            AgentEvent::Disconnected(_) | AgentEvent::ConnectFailed(_) | AgentEvent::Stopped => {
                self.connected.send_replace(false);
            }
            _ => {}
        }
        if let Some(events) = &self.events
            && events.send(event).is_err()
        {
            tracing::trace!("plus d'observateur des événements de l'agent");
        }
    }

    fn agent_info(&self) -> AgentInfo {
        let description = self.platform.describe();
        let mut capabilities: Vec<AgentCapability> = self.platform.capabilities();
        // Sans clé publique de mise à jour, l'agent refuserait tout ordre : il ne l'annonce pas.
        if self.updater.as_ref().is_some_and(|u| u.accepts_updates()) {
            capabilities.push(AgentCapability::SelfUpdate);
        }
        // Contrat de `Platform::install_package` : qui installe un paquet sait l'arrêter.
        if capabilities.contains(&AgentCapability::Packages) {
            capabilities.push(AgentCapability::DeploymentCancel);
        }
        capabilities.dedup();
        // Version annoncée : celle de l'auto-mise à jour quand elle est branchée (identique à
        // `AGENT_VERSION` en production ; remplacée dans les tests de bout en bout, qui jouent un
        // « nouvel agent » sans recompiler).
        let agent_version = self.updater.as_ref().map_or_else(
            || AGENT_VERSION.to_owned(),
            |u| u.current_version().to_owned(),
        );
        AgentInfo {
            agent_version,
            os: description.os,
            arch: description.arch,
            hostname: description.hostname,
            os_version: description.os_version,
            capabilities,
            // Candidat en période d'essai : le serveur ne tient pas sa version pour installée.
            on_probation: self.probation_marker.is_some(),
        }
    }

    /// Une tentative : TLS épinglé, WebSocket, poignée de main, et enregistrement de l'enrôlement
    /// (clé du serveur, effacement du jeton) **après** acceptation vérifiée seulement.
    pub async fn connect_once(&mut self) -> Result<Connection, ConnectError> {
        let (mut ws, seen) = self.connector.connect(&self.config.server_url).await?;
        let params = HandshakeParams {
            seen_certificate: seen,
            pinned_certificate: self.config.server_certificate_sha256,
            agent_key: &self.agent_key,
            known_server_key: self.server_key,
            enrollment_token: self
                .config
                .enrollment_token
                .as_ref()
                .map(config::EnrollmentToken::expose),
            info: self.agent_info(),
            timeout: self.config.connection.handshake_timeout(),
        };
        let accepted = handshake::perform(&mut ws, params).await?;

        if self.server_key.is_none() {
            self.key_store
                .store_server_key(&accepted.server_public_key)?;
            self.server_key = Some(accepted.server_public_key);
            tracing::info!(agent_id = %accepted.agent_id, "agent enrôlé, clé du serveur enregistrée");
            self.emit(AgentEvent::Enrolled(accepted.agent_id));
        }
        if self.config.enrollment_token.is_some() {
            config::remove_enrollment_token(&self.config_path)?;
            self.config.enrollment_token = None;
            tracing::info!("jeton d'enrôlement effacé de la configuration");
        }
        Ok(Connection {
            ws,
            agent_id: accepted.agent_id,
            heartbeat: accepted.heartbeat,
        })
    }

    /// Fait vivre l'agent jusqu'à l'annulation de `shutdown` : connexion, session, reconnexion avec
    /// repli exponentiel plafonné et gigue. Rend la main après un arrêt propre.
    pub async fn run(mut self, shutdown: CancellationToken) {
        tracing::info!(agent_id = %self.agent_id, server = %self.config.server_url, "démarrage de l'agent");
        let connection = self.config.connection;
        self.dispatcher.close_interrupted_installs();
        let mut backoff = Backoff::new(connection.reconnect_initial(), connection.reconnect_max());
        let mut confirm = match self.reconcile_update() {
            Ok(confirm) => confirm,
            Err(Restart) => {
                self.request_restart();
                None
            }
        };
        while !self.restart.is_requested() {
            self.emit(AgentEvent::Connecting);
            let deadline = confirm.as_ref().map(|pending| pending.deadline);
            let attempt = tokio::select! {
                () = shutdown.cancelled() => break,
                () = sleep_until_opt(deadline) => {
                    self.confirm_expired(&mut confirm);
                    continue;
                }
                attempt = self.connect_once() => attempt,
            };
            match attempt {
                Ok(connection) => {
                    backoff.reset();
                    tracing::info!(
                        agent_id = %connection.agent_id,
                        heartbeat_secs = connection.heartbeat.as_secs(),
                        "connecté au serveur"
                    );
                    self.emit(AgentEvent::Connected {
                        agent_id: connection.agent_id,
                        heartbeat: connection.heartbeat,
                    });
                    self.on_connected(&mut confirm);
                    self.dispatcher.resend_install_results();
                    let end = self.run_session(connection, &shutdown).await;
                    tracing::info!(?end, "session terminée");
                    self.emit(AgentEvent::Disconnected(end.clone()));
                    match end {
                        SessionEnd::Shutdown => break,
                        SessionEnd::UpdateProbation => {
                            if self.run_probation(&shutdown).await {
                                break;
                            }
                            // Retour arrière : l'ancien agent se reconnecte sans attendre.
                            continue;
                        }
                        _ => {}
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "connexion au serveur impossible");
                    self.emit(AgentEvent::ConnectFailed(error.to_string()));
                }
            }
            let delay = backoff.next_delay();
            tracing::debug!(
                delay_ms = delay.as_millis(),
                "nouvelle tentative programmée"
            );
            self.emit(AgentEvent::RetryIn(delay));
            let deadline = confirm.as_ref().map(|pending| pending.deadline);
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = sleep_until_opt(deadline) => self.confirm_expired(&mut confirm),
                () = tokio::time::sleep(delay) => {}
            }
        }
        self.dispatcher.shutdown().await;
        tracing::info!("agent arrêté");
        self.emit(AgentEvent::Stopped);
    }

    /// Relit le journal de mise à jour au démarrage (sauf pour un candidat en période d'essai).
    fn reconcile_update(&self) -> Result<Option<PendingConfirm>, Restart> {
        let Some(updater) = &self.updater else {
            return Ok(None);
        };
        if self.probation_marker.is_some() {
            return Ok(None);
        }
        match updater.reconcile() {
            Reconciled::Nothing => Ok(None),
            Reconciled::Report(status) => {
                // Rapporté à la première connexion (la file survit aux reconnexions).
                self.dispatcher.send(AgentMessage::UpdateStatus(status));
                Ok(None)
            }
            Reconciled::AwaitConfirm { record, within } => {
                tracing::info!(
                    within_secs = within.as_secs(),
                    "nouvel agent : première connexion attendue pour confirmer la mise à jour"
                );
                Ok(Some(PendingConfirm {
                    record,
                    deadline: Instant::now() + within,
                }))
            }
            Reconciled::RestartNow => Err(Restart),
        }
    }

    /// Première poignée de main réussie : confirme une bascule, ou signale la réussite de l'essai.
    fn on_connected(&self, confirm: &mut Option<PendingConfirm>) {
        if let Some(marker) = &self.probation_marker
            && let Err(error) =
                crate::fsutil::write_atomic_private(marker, AGENT_VERSION.as_bytes())
        {
            tracing::error!(%error, path = %marker.display(), "témoin de période d'essai non écrit");
        }
        if let (Some(pending), Some(updater)) = (confirm.take(), &self.updater) {
            updater.confirm(&pending.record);
        }
    }

    /// Délai de confirmation dépassé : retour à l'ancien binaire.
    fn confirm_expired(&self, confirm: &mut Option<PendingConfirm>) {
        let (Some(pending), Some(updater)) = (confirm.take(), &self.updater) else {
            return;
        };
        tracing::error!("aucune poignée de main dans le délai après la mise à jour");
        if updater.restore_now(&pending.record) == Reconciled::RestartNow {
            self.request_restart();
        }
    }

    fn request_restart(&self) {
        self.restart.request();
        self.emit(AgentEvent::RestartRequested);
    }

    /// Période d'essai d'une mise à jour vérifiée. Rend `true` si l'agent doit s'arrêter (bascule
    /// faite, ou arrêt demandé).
    async fn run_probation(&mut self, shutdown: &CancellationToken) -> bool {
        let (Some(prepared), Some(updater)) = (self.pending_update.take(), self.updater.clone())
        else {
            return false;
        };
        match updater.probation(prepared, shutdown).await {
            ProbationEnd::Committed => {
                self.request_restart();
                true
            }
            ProbationEnd::Interrupted => true,
            ProbationEnd::Failed(status) => {
                self.dispatcher.send(AgentMessage::UpdateStatus(status));
                false
            }
        }
    }

    /// Écrit ce qui attend dans la file (dont `Verified`) avant de fermer la session.
    async fn flush_outbox(&mut self, ws: &mut WsStream) {
        while let Ok(message) = self.outbox_rx.try_recv() {
            if send(ws, &message).await.is_err() {
                tracing::warn!("file d'envoi non vidée avant la période d'essai");
                return;
            }
        }
    }

    /// Boucle d'une session : lecture des ordres, envoi des réponses, surveillance des battements.
    pub async fn run_session(
        &mut self,
        connection: Connection,
        shutdown: &CancellationToken,
    ) -> SessionEnd {
        let Connection {
            mut ws, heartbeat, ..
        } = connection;
        let dead_after = heartbeat.saturating_mul(self.config.connection.missed_heartbeats);
        if self
            .platform
            .capabilities()
            .contains(&AgentCapability::Inventory)
        {
            self.dispatcher.spawn_inventory(None);
        }
        let mut last_seen = Instant::now();
        loop {
            tokio::select! {
                () = shutdown.cancelled() => {
                    match tokio::time::timeout(CLOSE_TIMEOUT, ws.close(None)).await {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => tracing::debug!(%error, "fermeture WebSocket incomplète"),
                        Err(_) => tracing::debug!("fermeture WebSocket sans réponse"),
                    }
                    return SessionEnd::Shutdown;
                }
                () = tokio::time::sleep_until(last_seen + dead_after) => {
                    tracing::warn!(
                        silence_secs = dead_after.as_secs(),
                        "aucune trame du serveur : connexion tenue pour morte"
                    );
                    return SessionEnd::HeartbeatTimeout;
                }
                frame = ws.next() => {
                    let message = match frame {
                        None => return SessionEnd::ConnectionLost("fin du flux".into()),
                        Some(Err(error)) => return SessionEnd::ConnectionLost(error.to_string()),
                        Some(Ok(message)) => message,
                    };
                    last_seen = Instant::now();
                    let reply = match message {
                        Message::Text(text) => self.on_text(text.as_str()),
                        Message::Close(_) => return SessionEnd::ClosedByServer,
                        Message::Binary(_) => Some(AgentMessage::Error {
                            correlation: Correlation::None,
                            error: ProtocolError {
                                code: AgentErrorCode::InvalidRequest,
                                message: "trame binaire inattendue sur le canal de contrôle".into(),
                            },
                        }),
                        Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => None,
                    };
                    if let Some(reply) = reply
                        && let Err(end) = send(&mut ws, &reply).await
                    {
                        return end;
                    }
                }
                prepared = self.update_rx.recv() => {
                    // L'agent garde un émetteur : la file ne se ferme pas.
                    let Some(prepared) = prepared else { continue };
                    self.pending_update = Some(prepared);
                    self.flush_outbox(&mut ws).await;
                    match tokio::time::timeout(CLOSE_TIMEOUT, ws.close(None)).await {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => tracing::debug!(%error, "fermeture WebSocket incomplète"),
                        Err(_) => tracing::debug!("fermeture WebSocket sans réponse"),
                    }
                    return SessionEnd::UpdateProbation;
                }
                outgoing = self.outbox_rx.recv() => {
                    // L'agent garde un émetteur (dans le répartiteur) : la file ne se ferme pas.
                    let Some(outgoing) = outgoing else {
                        return SessionEnd::Shutdown;
                    };
                    if let Err(end) = send(&mut ws, &outgoing).await {
                        return end;
                    }
                }
            }
        }
    }

    fn on_text(&self, text: &str) -> Option<AgentMessage> {
        match codec::decode::<ServerMessage>(text) {
            Ok(message) => self.dispatcher.handle(message),
            Err(error) => {
                tracing::warn!(%error, "ordre illisible ignoré");
                Some(AgentMessage::Error {
                    correlation: Correlation::None,
                    error: ProtocolError {
                        code: AgentErrorCode::InvalidRequest,
                        message: "trame illisible".into(),
                    },
                })
            }
        }
    }
}

/// Le binaire doit être redémarré tout de suite (retour arrière fait au démarrage).
struct Restart;

/// Attend `deadline`, ou indéfiniment sans échéance.
async fn sleep_until_opt(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// Encode un message pour le serveur. Une réponse à une demande qui ne peut pas être encodée (trop
/// grosse pour une trame de contrôle) est remplacée par une erreur corrélée : le serveur sait que rien
/// ne viendra, au lieu d'attendre son délai (#151). `None` : message sans demande, abandonné.
fn encode_or_explain(message: &AgentMessage) -> Option<String> {
    let failure = match codec::encode(message) {
        Ok(text) => return Some(text),
        Err(failure) => failure,
    };
    let Some(correlation) = message.answers() else {
        tracing::error!(error = %failure, "message non encodable abandonné");
        return None;
    };
    tracing::error!(
        error = %failure,
        ?correlation,
        "réponse non encodable : erreur envoyée à la place"
    );
    // `Internal` : un serveur plus ancien ne saurait pas lire un code nouveau.
    let explained = AgentMessage::Error {
        correlation,
        error: ProtocolError {
            code: AgentErrorCode::Internal,
            message: format!("réponse impossible à transmettre : {failure}"),
        },
    };
    codec::encode(&explained)
        .inspect_err(|error| tracing::error!(%error, "erreur non encodable abandonnée"))
        .ok()
}

async fn send(ws: &mut WsStream, message: &AgentMessage) -> Result<(), SessionEnd> {
    let Some(text) = encode_or_explain(message) else {
        // La connexion reste ouverte.
        return Ok(());
    };
    match tokio::time::timeout(SEND_TIMEOUT, ws.send(Message::text(text))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(SessionEnd::ConnectionLost(error.to_string())),
        Err(_) => Err(SessionEnd::ConnectionLost("écriture bloquée".into())),
    }
}
