//! Boucle de vie de l'agent : connexion, enrôlement, session, reconnexion.

use std::path::PathBuf;
use std::sync::Arc;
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
use crate::dispatch::{Dispatcher, Limits, Outbox};
use crate::handshake::{self, ConnectError, HandshakeParams};
use crate::keystore::{self, KeyStore, KeyStoreError};
use crate::platform::Platform;
use crate::tls::{PinnedConnector, WsStream};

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
        let dispatcher = Dispatcher::new(
            Arc::clone(&platform),
            outbox,
            connector.clone(),
            config.server_url.clone(),
            Limits {
                command: config.command,
                max_event_log_page_size: config.max_event_log_page_size,
            },
        );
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
        })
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
        if let Some(events) = &self.events
            && events.send(event).is_err()
        {
            tracing::trace!("plus d'observateur des événements de l'agent");
        }
    }

    fn agent_info(&self) -> AgentInfo {
        let description = self.platform.describe();
        let mut capabilities: Vec<AgentCapability> = self.platform.capabilities();
        capabilities.dedup();
        AgentInfo {
            agent_version: AGENT_VERSION.to_owned(),
            os: description.os,
            arch: description.arch,
            hostname: description.hostname,
            os_version: description.os_version,
            capabilities,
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
        let mut backoff = Backoff::new(connection.reconnect_initial(), connection.reconnect_max());
        loop {
            self.emit(AgentEvent::Connecting);
            let attempt = tokio::select! {
                () = shutdown.cancelled() => break,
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
                    let end = self.run_session(connection, &shutdown).await;
                    tracing::info!(?end, "session terminée");
                    self.emit(AgentEvent::Disconnected(end.clone()));
                    if end == SessionEnd::Shutdown {
                        break;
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
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = tokio::time::sleep(delay) => {}
            }
        }
        self.dispatcher.shutdown().await;
        tracing::info!("agent arrêté");
        self.emit(AgentEvent::Stopped);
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

async fn send(ws: &mut WsStream, message: &AgentMessage) -> Result<(), SessionEnd> {
    let text = match codec::encode(message) {
        Ok(text) => text,
        Err(error) => {
            // Message trop gros ou non sérialisable : on le perd, la connexion reste ouverte.
            tracing::error!(%error, "message non encodable abandonné");
            return Ok(());
        }
    };
    match tokio::time::timeout(SEND_TIMEOUT, ws.send(Message::text(text))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(SessionEnd::ConnectionLost(error.to_string())),
        Err(_) => Err(SessionEnd::ConnectionLost("écriture bloquée".into())),
    }
}
