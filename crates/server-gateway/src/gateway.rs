//! Écouteur agents : TCP, TLS 1.3, puis lecture de l'en-tête de la requête HTTP et aiguillage sur
//! son chemin, pour tout le plan agent (CDC §7.6, annexes C.1 et C.3) :
//! - `/agent` : WebSocket du canal de contrôle (poignée de main, puis session) ;
//! - `/relay` : WebSocket de la jambe agent du relais des sessions interactives, confiée à
//!   `rmm-server-relay` si un relais est rattaché ([`Gateway::attach_relay`]) ;
//! - un préfixe rattaché par [`Gateway::attach_http`] (`/packages/` : dépôt des binaires du lot 5) :
//!   HTTP/1.1 simple, servi par le routeur donné, **une requête par connexion** : la connexion se
//!   ferme après la réponse, refus compris, et rend sa place (#115).
//!
//! Tout autre chemin reçoit `404` : en particulier, aucune route de la console.
//!
//! Admission (#3) : un pair anonyme ne retient une ressource partagée que brièvement. Chaque
//! connexion prend une place parmi [`GatewayConfig::max_pending_connections`] **avant** qu'une
//! tâche lui soit créée (sinon elle est fermée tout de suite) et la garde jusqu'à son admission ;
//! TLS, en-tête et ouverture WebSocket tiennent dans [`GatewayConfig::preauth_timeout`], puis
//! chaque trame de la poignée de main dans le même délai ; avant l'admission, le serveur ne lit
//! pas plus de [`PREAUTH_READ_BUDGET`] octets. Les permis de poignée de main
//! ([`GatewayConfig::max_concurrent_handshakes`]) ne couvrent plus que la vérification de la
//! signature et l'admission en base : un pair muet n'en prend jamais, `/relay` et `/packages`
//! non plus.
//!
//! Jambes du relais (#158) : une connexion sur `/relay` est un pair anonyme jusqu'à son
//! `RelayHello`. Celui-ci est lu **sous les mêmes bornes** (place en attente d'admission, délai
//! d'étape) et sous un budget de lecture réduit à [`RELAY_HELLO_READ_BUDGET`] ; seule une jambe au
//! hello valable prend une place de jambe (`max_sessions` du relais + [`SPARE_RELAY_LEGS`]),
//! **avant** la consommation de son jeton, et le budget n'est levé qu'une fois la jambe appariée.
//! Une jambe muette ne prive donc plus de place une jambe légitime, toutes organisations confondues.
//!
//! Adresse source (#33, ADR 0030) : derrière un proxy en passage TCP (Caddy layer4, Traefik), le
//! pair TCP est le proxy. Si ce pair est un proxy déclaré de confiance ([`Gateway::trust_proxies`],
//! `RMM_TRUSTED_PROXIES`), la passerelle exige **avant le TLS** un en-tête PROXY v2 et retient
//! l'adresse source qu'il porte, pour les journaux, l'audit et le relais ; sans en-tête valable, la
//! connexion est refusée (échec fermé : on ne devine pas l'adresse de l'agent). D'un pair qui n'est
//! pas de confiance, aucun en-tête n'est lu : son adresse est celle de la connexion, et un en-tête
//! qu'il enverrait fait échouer le TLS.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::Router;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use rmm_protocol::handshake::RejectReason;
use rmm_server_core::ip::TrustedProxies;
use rmm_server_core::{Database, metrics};
use rmm_server_relay::{AGENT_LEG_PATH, AgentLegHello, AgentLegRefused, Relay};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_util::sync::CancellationToken;

use crate::config::{ConfigError, GatewayConfig};
use crate::handshake::{self, Admitted, HandshakeContext, HandshakeFailure, Refusals};
use crate::hub::Hub;
use crate::identity::{IdentityError, ServerIdentity};
use crate::limits::{Metered, PREAUTH_READ_BUDGET, ReadBudget};
use crate::proxy_protocol::{self, Source};
use crate::rewind::{self, Rewind};
use crate::session::{self, SessionContext};

/// Chemin du canal de contrôle sur l'écouteur agents.
pub const AGENT_PATH: &str = "/agent";
/// Chemin de la jambe agent du relais sur l'écouteur agents.
pub const RELAY_PATH: &str = AGENT_LEG_PATH;
/// Jambes agent du relais en cours d'appariement ou ouvertes, en plus d'une par session.
const SPARE_RELAY_LEGS: usize = 64;
/// Octets qu'une jambe `/relay` peut encore faire lire, une fois le WebSocket ouvert, avant d'être
/// appariée (#158). L'agent envoie sa première trame dans la foulée du hello : la lecture qui
/// ramène le hello peut ramener avec lui un enregistrement TLS complet (16 Kio), la lecture
/// anticipée de rustls (4 Kio) et ce que le WebSocket demande en une fois
/// ([`RELAY_READ_CHUNK`]). Un premier message démesuré est coupé à la lecture, avant d'être reçu
/// en entier.
const RELAY_HELLO_READ_BUDGET: usize = 32 * 1024;
/// Octets que le WebSocket d'une jambe `/relay` demande au flux TLS en une lecture. Le flux TLS du
/// serveur remplit tout ce qu'on lui demande, enregistrement après enregistrement, et ne rend
/// l'erreur du budget qu'à la lecture suivante : sans cette borne, une trame envoyée juste après le
/// hello (128 Kio demandés par défaut) épuiserait le budget d'une jambe légitime, qui tomberait
/// aussitôt appariée. Les grandes trames se lisent alors par morceaux de cette taille, comme
/// rustls lit déjà le TCP par 4 Kio.
const RELAY_READ_CHUNK: usize = 4 * 1024;
/// Connexions HTTP simples (téléchargements) ouvertes en même temps.
const MAX_HTTP_CONNECTIONS: usize = 512;
/// Délai de lecture de l'en-tête d'une requête HTTP simple. Garde-fou seulement : l'en-tête de
/// l'unique requête d'une connexion est déjà lu avant l'aiguillage, dans le délai d'une étape, et
/// la connexion se ferme après sa réponse (#115).
const HTTP_HEADER_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Réponse à un chemin que l'écouteur agents ne sert pas.
const NOT_FOUND_RESPONSE: &[u8] =
    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
/// Délai accordé aux sessions pour se fermer proprement à l'arrêt.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);
/// Délai accordé à la fermeture d'une connexion refusée.
const REJECT_CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// Pause après une erreur d'acceptation (descripteurs épuisés…), pour ne pas boucler à vide.
const ACCEPT_ERROR_PAUSE: Duration = Duration::from_millis(100);

/// Flux TLS d'une connexion, l'en-tête de la requête déjà lu remis en tête.
type PlanStream = Rewind<TlsStream<Metered<TcpStream>>>;
type AgentStream = WebSocketStream<PlanStream>;

/// Construction de la passerelle impossible.
#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("un relais est déjà rattaché à la passerelle")]
    RelayAlreadyAttached,
    #[error("des chemins HTTP sont déjà rattachés à la passerelle")]
    HttpAlreadyAttached,
    #[error("les proxys de confiance de la passerelle sont déjà déclarés")]
    ProxiesAlreadyTrusted,
    #[error("préfixe HTTP invalide : {0} (de la forme /nom/, distinct de /agent et /relay)")]
    InvalidHttpPrefix(&'static str),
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
    /// Connexions pas encore admises.
    pending: Arc<Semaphore>,
    /// Vérifications de signature et admissions en base en cours.
    handshakes: Semaphore,
    /// Refus récents (machine désactivée, jeton mort) : ni réaudités ni recalculés.
    refusals: Refusals,
    relay: OnceLock<RelayRoute>,
    http: OnceLock<HttpRoute>,
    /// Proxys de confiance : leurs connexions commencent par un en-tête PROXY v2 (#33).
    trusted_proxies: OnceLock<TrustedProxies>,
}

/// Chemins servis en HTTP simple sur l'écouteur agents (téléchargements du plan agent).
struct HttpRoute {
    /// Préfixe des chemins servis (`/packages/`).
    prefix: &'static str,
    router: Router,
    connections: Arc<Semaphore>,
}

/// Relais rattaché : il reçoit les jambes agent arrivées sur [`RELAY_PATH`].
struct RelayRoute {
    relay: Relay,
    /// Jambes agent appariées ou en cours d'appariement. Une place n'est prise qu'après un
    /// `RelayHello` valable en forme, lu sous les bornes d'un pair anonyme (#158).
    legs: Arc<Semaphore>,
}

/// Ce qu'une connexion devient une fois son en-tête lu.
enum Established {
    /// WebSocket ouvert (et, pour le canal de contrôle, agent admis).
    WebSocket(Box<AgentStream>, Leg),
    /// Requête HTTP simple sur un chemin rattaché ; l'en-tête sera relu par le serveur HTTP.
    Http(Box<PlanStream>),
    /// Chemin non servi : `404` déjà répondu.
    NotFound,
    /// Jambe du relais refusée avant son appariement (hello absent ou non valable), déjà fermée
    /// et comptée par le relais.
    RelayRefused,
}

/// Ce qu'un WebSocket établi va devenir.
enum Leg {
    /// Canal de contrôle d'un agent admis.
    Control(Box<Admitted>),
    /// Jambe agent du relais, `RelayHello` lu, pas encore appariée.
    Relay(Box<AgentLegHello>),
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
                pending: Arc::new(Semaphore::new(config.max_pending_connections)),
                handshakes: Semaphore::new(config.max_concurrent_handshakes),
                refusals: Refusals::new(),
                relay: OnceLock::new(),
                http: OnceLock::new(),
                trusted_proxies: OnceLock::new(),
            }),
        })
    }

    /// Rattache le relais des sessions interactives : l'écouteur agents sert alors aussi sa jambe
    /// agent, sur [`RELAY_PATH`]. Sans relais, ce chemin est refusé (`404`) comme tout autre.
    pub fn attach_relay(&self, relay: Relay) -> Result<(), GatewayError> {
        let legs = Arc::new(Semaphore::new(
            relay.config().max_sessions + SPARE_RELAY_LEGS,
        ));
        self.shared
            .relay
            .set(RelayRoute { relay, legs })
            .map_err(|_| GatewayError::RelayAlreadyAttached)
    }

    /// Fait servir par l'écouteur agents, en HTTP/1.1 simple, les chemins qui commencent par
    /// `prefix` (de la forme `/nom/`), par `router` : les téléchargements du plan agent (dépôt des
    /// binaires) passent ainsi par le même nom, le même port et le même certificat épinglé que le
    /// canal de contrôle. Le routeur fait ses propres contrôles (jeton de téléchargement).
    pub fn attach_http(&self, prefix: &'static str, router: Router) -> Result<(), GatewayError> {
        let valid = prefix.len() > 2
            && prefix.starts_with('/')
            && prefix.ends_with('/')
            && !AGENT_PATH.starts_with(prefix.trim_end_matches('/'))
            && !RELAY_PATH.starts_with(prefix.trim_end_matches('/'));
        if !valid {
            return Err(GatewayError::InvalidHttpPrefix(prefix));
        }
        self.shared
            .http
            .set(HttpRoute {
                prefix,
                router,
                connections: Arc::new(Semaphore::new(MAX_HTTP_CONNECTIONS)),
            })
            .map_err(|_| GatewayError::HttpAlreadyAttached)
    }

    /// Déclare les proxys de confiance placés devant l'écouteur agents en passage TCP
    /// (`RMM_TRUSTED_PROXIES`). Une connexion dont le pair TCP en fait partie doit commencer par un
    /// en-tête PROXY v2, dont l'adresse source devient celle de l'agent ; sans en-tête valable, elle
    /// est refusée. À appeler avant [`Gateway::serve`] ; sans appel, aucun pair n'est de confiance.
    pub fn trust_proxies(&self, proxies: TrustedProxies) -> Result<(), GatewayError> {
        self.shared
            .trusted_proxies
            .set(proxies)
            .map_err(|_| GatewayError::ProxiesAlreadyTrusted)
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
            Ok(addr) => tracing::info!(
                %addr,
                path = AGENT_PATH,
                relay = self.shared.relay.get().is_some(),
                "écouteur agents ouvert"
            ),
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
                        // La place est prise avant de créer la tâche : au-delà du plafond, la
                        // connexion est fermée sans tâche, sans TLS et sans lecture.
                        if let Ok(slot) = Arc::clone(&self.shared.pending).try_acquire_owned() {
                            let shared = Arc::clone(&self.shared);
                            tasks.spawn(connection(shared, tcp, peer, slot, shutdown.clone()));
                        } else {
                            tracing::debug!(%peer, "trop de connexions en cours d'admission : fermée");
                            metrics::AGENT_HANDSHAKES.inc(&["failed", "busy"]);
                            drop(tcp);
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%error, "connexion d'agent non acceptée");
                        tokio::time::sleep(ACCEPT_ERROR_PAUSE).await;
                    }
                },
            }
        }
        drop(listener);
        if let Some(route) = self.shared.relay.get() {
            route.relay.close_all("arrêt du serveur");
        }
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
    pending: OwnedSemaphorePermit,
    shutdown: CancellationToken,
) {
    let tcp_peer = peer.ip().to_canonical();
    if let Err(error) = tcp.set_nodelay(true) {
        tracing::debug!(peer = %tcp_peer, %error, "TCP_NODELAY non appliqué");
    }
    let budget = ReadBudget::new(PREAUTH_READ_BUDGET);
    let mut tcp = Metered::new(tcp, budget.clone());
    let timeout = shared.config.handshake_timeout;
    // Adresse de l'agent : celle du pair TCP, ou celle de l'en-tête PROXY v2 d'un proxy de confiance.
    // Elle sert ensuite partout : journaux, audit, relais.
    let mut peer = tcp_peer;
    let established = tokio::select! {
        () = shutdown.cancelled() => return,
        established = tokio::time::timeout(timeout, async {
            peer = source_address(&shared, &mut tcp, tcp_peer).await?;
            establish(&shared, tcp, peer, &budget).await
        }) => established,
    };
    // Admis, confié au relais ou au serveur HTTP, ou refusé : la place est rendue.
    drop(pending);
    let (ws, admitted) = match established {
        Ok(Ok(Established::WebSocket(ws, Leg::Control(admitted)))) => {
            metrics::AGENT_HANDSHAKES.inc(&["accepted", "none"]);
            (*ws, *admitted)
        }
        Ok(Ok(Established::WebSocket(ws, Leg::Relay(hello)))) => {
            relay_leg(&shared, *ws, &hello, peer, &budget, shutdown).await;
            return;
        }
        Ok(Ok(Established::Http(stream))) => {
            http_connection(&shared, *stream, peer, shutdown).await;
            return;
        }
        Ok(Ok(Established::NotFound)) => {
            tracing::debug!(%peer, "chemin non servi par l'écouteur agents");
            return;
        }
        Ok(Ok(Established::RelayRefused)) => return,
        Ok(Err(failure)) => {
            log_failure(peer, &failure);
            metrics::AGENT_HANDSHAKES.inc(&failure_labels(&failure));
            return;
        }
        Err(_) => {
            tracing::warn!(%peer, "délai de poignée de main dépassé");
            metrics::AGENT_HANDSHAKES.inc(&["failed", "timeout"]);
            return;
        }
    };
    let ctx = SessionContext {
        db: shared.db.clone(),
        hub: Arc::clone(&shared.hub),
        config: shared.config,
        peer,
        shutdown,
        relay: shared.relay.get().map(|route| route.relay.clone()),
    };
    session::run(ws, admitted, &ctx).await;
}

/// Adresse source de la connexion. Un pair qui n'est pas un proxy de confiance est l'agent lui-même :
/// rien n'est lu. D'un proxy de confiance, l'en-tête PROXY v2 est exigé, dans le délai d'une étape et
/// sous le budget de lecture d'un pair anonyme ; seul l'en-tête est consommé, le TLS suit intact.
async fn source_address(
    shared: &Shared,
    tcp: &mut Metered<TcpStream>,
    peer: IpAddr,
) -> Result<IpAddr, HandshakeFailure> {
    let trusted = shared
        .trusted_proxies
        .get()
        .is_some_and(|proxies| proxies.contains(peer));
    if !trusted {
        return Ok(peer);
    }
    let step = shared.config.step_timeout();
    match tokio::time::timeout(step, proxy_protocol::read_header(tcp)).await {
        Err(_) => Err(HandshakeFailure::TimedOut),
        Ok(Err(error)) => {
            tracing::warn!(
                proxy = %peer,
                %error,
                "proxy de confiance sans en-tête PROXY v2 valable : connexion refusée"
            );
            Err(HandshakeFailure::ProxyHeader)
        }
        Ok(Ok(Source::Connection)) => Ok(peer),
        Ok(Ok(Source::Address(source))) => {
            tracing::trace!(proxy = %peer, peer = %source, "adresse source lue de l'en-tête PROXY v2");
            Ok(source.to_canonical())
        }
    }
}

/// Apparie une jambe agent du relais dont le `RelayHello` est lu, puis la fait vivre jusqu'à sa fin
/// ou à l'arrêt du serveur. La place de jambe est prise **avant** la consommation du jeton : sans
/// place, la jambe est refusée sans brûler le jeton. Entre la prise de la place, l'appariement et
/// la levée du budget, aucune attente : rien ne peut interrompre une jambe au jeton consommé avant
/// qu'elle vive.
async fn relay_leg(
    shared: &Shared,
    mut ws: AgentStream,
    hello: &AgentLegHello,
    peer: IpAddr,
    budget: &ReadBudget,
    shutdown: CancellationToken,
) {
    // Le chemin n'est accepté que si un relais est rattaché.
    let Some(route) = shared.relay.get() else {
        return;
    };
    let Ok(slot) = Arc::clone(&route.legs).try_acquire_owned() else {
        tracing::warn!(%peer, "trop de jambes agent du relais : connexion refusée");
        match tokio::time::timeout(REJECT_CLOSE_TIMEOUT, ws.close(None)).await {
            Ok(Ok(())) | Err(_) => {}
            Ok(Err(error)) => tracing::debug!(%peer, %error, "fermeture incomplète"),
        }
        return;
    };
    let paired = match route.relay.pair_agent_leg(hello) {
        Ok(paired) => paired,
        Err(refused) => {
            drop(slot);
            refuse_relay_leg(refused, &mut ws, peer).await;
            return;
        }
    };
    // Appariée : la jambe est bornée par le relais (débit, taille des trames, durée).
    budget.lift();
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = route.relay.serve_paired_agent_leg(ws, paired, peer) => {}
    }
    drop(slot);
}

/// Ferme une jambe du relais refusée (journal et compteur tenus par le relais), dans un délai
/// borné : un pair qui ne lit pas ne retient pas la tâche.
async fn refuse_relay_leg(refused: AgentLegRefused, ws: &mut AgentStream, peer: IpAddr) {
    if tokio::time::timeout(REJECT_CLOSE_TIMEOUT, refused.close(ws, peer))
        .await
        .is_err()
    {
        tracing::debug!(%peer, "fermeture d'une jambe refusée incomplète");
    }
}

/// Sert une connexion HTTP simple d'un chemin rattaché jusqu'à sa fin ou à l'arrêt du serveur.
async fn http_connection(
    shared: &Shared,
    stream: PlanStream,
    peer: IpAddr,
    shutdown: CancellationToken,
) {
    // Le chemin n'est aiguillé ici que si des chemins HTTP sont rattachés.
    let Some(route) = shared.http.get() else {
        return;
    };
    let Ok(slot) = Arc::clone(&route.connections).try_acquire_owned() else {
        tracing::warn!(%peer, "trop de connexions HTTP sur l'écouteur agents : refusée");
        return;
    };
    // Une requête par connexion, puis fermeture (`Connection: close`), quelle que soit la réponse
    // (#115) : un pair anonyme refusé (`403`, `404`, `400`…) ne garde pas une des places communes
    // à toutes les organisations en rejouant des requêtes sur une connexion tenue ouverte. L'agent
    // ouvre déjà une connexion par téléchargement.
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .keep_alive(false)
        .header_read_timeout(HTTP_HEADER_READ_TIMEOUT);
    let connection = builder.serve_connection(
        TokioIo::new(stream),
        TowerToHyperService::new(route.router.clone()),
    );
    tokio::select! {
        result = connection => {
            if let Err(error) = result {
                tracing::debug!(%peer, %error, "connexion HTTP de l'écouteur agents interrompue");
            }
        }
        () = shutdown.cancelled() => {}
    }
    drop(slot);
}

/// Ce qu'une connexion devient une fois ouverte (TLS, en-tête, WebSocket), avant la poignée de
/// main applicative.
enum Opened {
    Agent(Box<AgentStream>),
    Relay(Box<AgentStream>),
    Http(Box<PlanStream>),
    NotFound,
}

/// Ouverture, dans le délai d'une étape, puis poignée de main applicative pour `/agent`, ou lecture
/// du `RelayHello` pour `/relay`, dans le délai d'une étape et sous un budget réduit (#158). Le
/// budget de lecture est levé dès que la connexion est admise ou confiée à un service qui a ses
/// propres bornes (téléchargements) ; pour `/relay`, seulement une fois la jambe appariée.
async fn establish(
    shared: &Shared,
    tcp: Metered<TcpStream>,
    peer: IpAddr,
    budget: &ReadBudget,
) -> Result<Established, HandshakeFailure> {
    let step = shared.config.step_timeout();
    let opened = tokio::time::timeout(step, open(shared, tcp, peer))
        .await
        .map_err(|_| HandshakeFailure::TimedOut)??;
    let mut ws = match opened {
        Opened::Agent(ws) => *ws,
        Opened::Relay(mut ws) => {
            // Le hello est lu ici, sous la place en attente d'admission : une jambe muette ne
            // prend jamais une place de jambe (#158). Le relais vérifie ensuite le jeton.
            budget.cap(RELAY_HELLO_READ_BUDGET);
            let Some(route) = shared.relay.get() else {
                // `open` ne rend `Relay` que si un relais est rattaché.
                return Ok(Established::NotFound);
            };
            return match route.relay.read_agent_hello(&mut *ws, step).await {
                Ok(hello) => Ok(Established::WebSocket(ws, Leg::Relay(Box::new(hello)))),
                Err(refused) => {
                    refuse_relay_leg(refused, &mut ws, peer).await;
                    Ok(Established::RelayRefused)
                }
            };
        }
        Opened::Http(stream) => {
            budget.lift();
            return Ok(Established::Http(stream));
        }
        Opened::NotFound => return Ok(Established::NotFound),
    };
    let ctx = HandshakeContext {
        identity: &shared.identity,
        db: &shared.db,
        peer,
        heartbeat_secs: shared.config.heartbeat_secs(),
        step_timeout: step,
        permits: &shared.handshakes,
        refusals: &shared.refusals,
    };
    match handshake::perform(&mut ws, &ctx).await {
        Ok(admitted) => {
            budget.lift();
            Ok(Established::WebSocket(
                Box::new(ws),
                Leg::Control(Box::new(admitted)),
            ))
        }
        Err(failure) => {
            match tokio::time::timeout(REJECT_CLOSE_TIMEOUT, ws.close(None)).await {
                Ok(Ok(())) | Err(_) => {}
                Ok(Err(error)) => tracing::debug!(%peer, %error, "fermeture incomplète"),
            }
            Err(failure)
        }
    }
}

/// TLS, lecture de l'en-tête de la requête, puis : WebSocket sur `/agent` ou sur `/relay` ; HTTP
/// simple sur un chemin rattaché ; `404` sinon.
async fn open(
    shared: &Shared,
    tcp: Metered<TcpStream>,
    peer: IpAddr,
) -> Result<Opened, HandshakeFailure> {
    let mut tls = shared.acceptor.accept(tcp).await.map_err(|error| {
        tracing::debug!(%peer, %error, "poignée de main TLS refusée");
        HandshakeFailure::Closed
    })?;
    let head = rewind::read_request_head(&mut tls).await.map_err(|error| {
        tracing::debug!(%peer, %error, "en-tête de requête illisible");
        HandshakeFailure::Closed
    })?;
    let relay_attached = shared.relay.get().is_some();
    let path = rewind::request_path(&head).unwrap_or_default();
    let websocket = path == AGENT_PATH || (path == RELAY_PATH && relay_attached);
    let relay_path = path == RELAY_PATH;
    let http = shared
        .http
        .get()
        .is_some_and(|route| path.starts_with(route.prefix));
    if http {
        return Ok(Opened::Http(Box::new(Rewind::new(head, tls))));
    }
    if !websocket {
        match tokio::time::timeout(REJECT_CLOSE_TIMEOUT, async {
            tls.write_all(NOT_FOUND_RESPONSE).await?;
            tls.shutdown().await
        })
        .await
        {
            Ok(Ok(())) | Err(_) => {}
            Ok(Err(error)) => tracing::debug!(%peer, %error, "réponse 404 incomplète"),
        }
        return Ok(Opened::NotFound);
    }
    let tls = Rewind::new(head, tls);
    let mut to_relay = false;
    // Signature imposée par tungstenite (`Callback`) : la réponse d'erreur HTTP est rendue telle quelle.
    #[allow(clippy::result_large_err)]
    let check_path = |request: &Request, response: Response| {
        let path = request.uri().path();
        if path == AGENT_PATH {
            Ok(response)
        } else if path == RELAY_PATH && relay_attached {
            to_relay = true;
            Ok(response)
        } else {
            let mut refusal = ErrorResponse::new(None);
            *refusal.status_mut() = StatusCode::NOT_FOUND;
            Err(refusal)
        }
    };
    let config = if relay_path {
        relay_websocket_config()
    } else {
        websocket_config()
    };
    let ws = tokio_tungstenite::accept_hdr_async_with_config(tls, check_path, Some(config))
        .await
        .map_err(|error| HandshakeFailure::WebSocket(Box::new(error)))?;
    Ok(if to_relay {
        Opened::Relay(Box::new(ws))
    } else {
        Opened::Agent(Box::new(ws))
    })
}

fn log_failure(peer: IpAddr, failure: &HandshakeFailure) {
    match failure {
        // Déjà journalisé avec son détail (poignée de main, lecture de l'en-tête PROXY).
        HandshakeFailure::Rejected(_) | HandshakeFailure::ProxyHeader => {}
        HandshakeFailure::Database(error) => {
            tracing::error!(%peer, %error, "poignée de main interrompue : base de données");
        }
        other => tracing::info!(%peer, error = %other, "poignée de main interrompue"),
    }
}

/// Étiquettes `result` et `reason` de `rmm_agent_handshakes_total` pour un échec.
fn failure_labels(failure: &HandshakeFailure) -> [&'static str; 2] {
    match failure {
        HandshakeFailure::Rejected(reason) => [
            "rejected",
            match reason {
                RejectReason::UnsupportedVersion => "unsupported_version",
                RejectReason::CertificateMismatch => "certificate_mismatch",
                RejectReason::InvalidSignature => "invalid_signature",
                RejectReason::EnrollmentRefused => "enrollment_refused",
                RejectReason::AgentDisabled => "agent_disabled",
            },
        ],
        HandshakeFailure::Database(_) => ["failed", "database"],
        // TLS refusé ou connexion fermée avant l'aiguillage (tous chemins confondus).
        HandshakeFailure::Closed => ["failed", "closed"],
        HandshakeFailure::Random => ["failed", "internal"],
        HandshakeFailure::TimedOut => ["failed", "timeout"],
        HandshakeFailure::Busy => ["failed", "busy"],
        HandshakeFailure::ProxyHeader => ["failed", "proxy_protocol"],
        HandshakeFailure::WebSocket(_)
        | HandshakeFailure::Codec(_)
        | HandshakeFailure::UnexpectedFrame => ["failed", "protocol"],
    }
}

/// Limites WebSocket alignées sur le protocole : un message démesuré est refusé à la réception.
fn websocket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
        .max_frame_size(Some(rmm_protocol::MAX_WEBSOCKET_MESSAGE_BYTES))
}

/// Limites WebSocket d'une jambe `/relay` : celles du protocole, lues par morceaux de
/// [`RELAY_READ_CHUNK`] (#158).
fn relay_websocket_config() -> WebSocketConfig {
    websocket_config().read_buffer_size(RELAY_READ_CHUNK)
}
