//! Écouteur agents : TCP, TLS 1.3, WebSocket sur `/agent`, poignée de main, puis session.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use rmm_server_core::Database;
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

use crate::config::{ConfigError, GatewayConfig};
use crate::handshake::{self, Admitted, HandshakeContext, HandshakeFailure};
use crate::hub::Hub;
use crate::identity::{IdentityError, ServerIdentity};
use crate::session::{self, SessionContext};

/// Seul chemin servi par l'écouteur agents.
pub const AGENT_PATH: &str = "/agent";
/// Délai accordé aux sessions pour se fermer proprement à l'arrêt.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// Délai accordé à la fermeture d'une connexion refusée.
const REJECT_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// Pause après une erreur d'acceptation (descripteurs épuisés…), pour ne pas boucler à vide.
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);

type AgentStream = WebSocketStream<TlsStream<TcpStream>>;

/// Construction de la passerelle impossible.
#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
}

/// Ouvre l'écouteur TCP (avec `SO_REUSEADDR` : un redémarrage reprend le port tout de suite).
pub fn bind_listener(addr: SocketAddr) -> io::Result<TcpListener> {
    let socket = match addr {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    socket.set_reuseaddr(true)?;
    socket.bind(addr)?;
    socket.listen(1024)
}

struct Shared {
    db: Database,
    identity: Arc<ServerIdentity>,
    config: GatewayConfig,
    hub: Arc<Hub>,
    acceptor: TlsAcceptor,
    handshakes: Arc<Semaphore>,
}

/// La passerelle des agents.
pub struct Gateway {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Gateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gateway")
            .field("config", &self.shared.config)
            .field("hub", &self.shared.hub)
            .finish_non_exhaustive()
    }
}

impl Gateway {
    pub fn new(
        db: Database,
        identity: Arc<ServerIdentity>,
        config: GatewayConfig,
    ) -> Result<Self, GatewayError> {
        config.validate()?;
        let acceptor = TlsAcceptor::from(identity.tls_server_config()?);
        Ok(Self {
            shared: Arc::new(Shared {
                db,
                identity,
                config,
                hub: Arc::new(Hub::new(config.outgoing_queue)),
                acceptor,
                handshakes: Arc::new(Semaphore::new(config.max_concurrent_handshakes)),
            }),
        })
    }

    /// Registre des agents connectés : l'[`rmm_server_core::AgentHub`] à donner aux autres services.
    pub fn hub(&self) -> Arc<Hub> {
        Arc::clone(&self.shared.hub)
    }

    pub fn identity(&self) -> &ServerIdentity {
        &self.shared.identity
    }

    /// Accepte les connexions jusqu'à l'annulation de `shutdown`, puis laisse aux sessions
    /// [`SHUTDOWN_GRACE`] pour se fermer proprement. Abandonner ce futur coupe brutalement toutes
    /// les connexions.
    pub async fn serve(&self, listener: TcpListener, shutdown: CancellationToken) {
        match listener.local_addr() {
            Ok(addr) => tracing::info!(%addr, path = AGENT_PATH, "écouteur agents ouvert"),
            Err(error) => tracing::warn!(%error, "adresse de l'écouteur agents inconnue"),
        }
        let mut tasks = JoinSet::new();
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                    if let Err(error) = joined
                        && error.is_panic()
                    {
                        tracing::error!(%error, "tâche de connexion d'agent en panique");
                    }
                }
                accepted = listener.accept() => match accepted {
                    Ok((tcp, peer)) => {
                        tasks.spawn(connection(Arc::clone(&self.shared), tcp, peer, shutdown.clone()));
                    }
                    Err(error) => {
                        tracing::warn!(%error, "connexion d'agent non acceptée");
                        tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
                    }
                },
            }
        }
        drop(listener);
        tracing::info!(
            sessions = self.shared.hub.online_count(),
            "arrêt de l'écouteur agents"
        );
        let drained = tokio::time::timeout(SHUTDOWN_GRACE, async {
            while tasks.join_next().await.is_some() {}
        })
        .await;
        if drained.is_err() {
            tracing::warn!("sessions d'agents interrompues à l'arrêt");
            tasks.abort_all();
        }
    }
}

/// Une connexion, de l'acceptation TCP à la fin de la session.
async fn connection(
    shared: Arc<Shared>,
    tcp: TcpStream,
    peer: SocketAddr,
    shutdown: CancellationToken,
) {
    let peer = peer.ip().to_canonical();
    if let Err(error) = tcp.set_nodelay(true) {
        tracing::debug!(%peer, %error, "TCP_NODELAY non appliqué");
    }
    let timeout = shared.config.handshake_timeout;
    // Les poignées de main sont bornées en parallèle (P6) : au-delà, la connexion attend son tour,
    // dans la limite du même délai.
    let permit = tokio::select! {
        () = shutdown.cancelled() => return,
        permit = tokio::time::timeout(timeout, Arc::clone(&shared.handshakes).acquire_owned()) => permit,
    };
    let Ok(Ok(permit)) = permit else {
        tracing::warn!(%peer, "trop de poignées de main en cours : connexion abandonnée");
        return;
    };
    let established = tokio::select! {
        () = shutdown.cancelled() => return,
        established = tokio::time::timeout(timeout, establish(&shared, tcp, peer)) => established,
    };
    drop(permit);
    let (ws, admitted) = match established {
        Ok(Ok(established)) => established,
        Ok(Err(failure)) => {
            log_failure(peer, &failure);
            return;
        }
        Err(_) => {
            tracing::warn!(%peer, "délai de poignée de main dépassé");
            return;
        }
    };
    let ctx = SessionContext {
        db: shared.db.clone(),
        hub: Arc::clone(&shared.hub),
        config: shared.config,
        peer,
        shutdown,
    };
    session::run(ws, admitted, &ctx).await;
}

/// TLS, WebSocket sur `/agent`, poignée de main applicative.
async fn establish(
    shared: &Shared,
    tcp: TcpStream,
    peer: IpAddr,
) -> Result<(AgentStream, Admitted), HandshakeFailure> {
    let tls = shared.acceptor.accept(tcp).await.map_err(|error| {
        tracing::debug!(%peer, %error, "poignée de main TLS refusée");
        HandshakeFailure::Closed
    })?;
    // Signature imposée par tungstenite (`Callback`) : la réponse d'erreur HTTP est rendue telle quelle.
    #[allow(clippy::result_large_err)]
    let check_path = |request: &Request, response: Response| {
        if request.uri().path() == AGENT_PATH {
            Ok(response)
        } else {
            let mut refusal = ErrorResponse::new(None);
            *refusal.status_mut() = StatusCode::NOT_FOUND;
            Err(refusal)
        }
    };
    let config = Some(websocket_config());
    let mut ws = tokio_tungstenite::accept_hdr_async_with_config(tls, check_path, config)
        .await
        .map_err(|error| HandshakeFailure::WebSocket(Box::new(error)))?;
    let ctx = HandshakeContext {
        identity: &shared.identity,
        db: &shared.db,
        peer,
        heartbeat_secs: shared.config.heartbeat_secs(),
    };
    match handshake::perform(&mut ws, &ctx).await {
        Ok(admitted) => Ok((ws, admitted)),
        Err(failure) => {
            match tokio::time::timeout(REJECT_CLOSE_TIMEOUT, ws.close(None)).await {
                Ok(Ok(())) | Err(_) => {}
                Ok(Err(error)) => tracing::debug!(%peer, %error, "fermeture incomplète"),
            }
            Err(failure)
        }
    }
}

fn log_failure(peer: IpAddr, failure: &HandshakeFailure) {
    match failure {
        // Déjà journalisé avec son détail par la poignée de main.
        HandshakeFailure::Rejected(_) => {}
        HandshakeFailure::Database(error) => {
            tracing::error!(%peer, %error, "poignée de main interrompue : base de données");
        }
        other => tracing::info!(%peer, error = %other, "poignée de main interrompue"),
    }
}

/// Limites WebSocket alignées sur le protocole : un message démesuré est refusé à la réception.
fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
        .max_frame_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
}
