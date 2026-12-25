//! Faux serveur en mémoire pour les tests d'intégration : TLS 1.3 avec un certificat auto-signé
//! (`rcgen`), WebSocket, et la poignée de main côté serveur jouée avec les fonctions du protocole.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::{Agent, AgentConfig, AgentEvent, FileKeyStore};
use rmm_protocol::PROTOCOL_VERSION;
use rmm_protocol::codec;
use rmm_protocol::handshake::{
    AgentAuth, AgentHello, ServerAuth, ServerChallenge, Transcript, certificate_fingerprint,
};
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

/// Délai maximal de toute attente d'un test : au-delà, le test échoue au lieu de pendre.
pub const STEP: Duration = Duration::from_secs(15);

/// Certificat TLS du faux serveur.
#[derive(Clone)]
pub struct TlsIdentity {
    pub certificate: CertificateDer<'static>,
    key_der: Vec<u8>,
}

impl TlsIdentity {
    pub fn generate() -> Self {
        let certified =
            rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).expect("certificat");
        Self {
            certificate: certified.cert.der().clone(),
            key_der: certified.key_pair.serialize_der(),
        }
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        certificate_fingerprint(self.certificate.as_ref())
    }

    fn acceptor(&self) -> TlsAcceptor {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("TLS 1.3")
            .with_no_client_auth()
            .with_single_cert(
                vec![self.certificate.clone()],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone())),
            )
            .expect("configuration TLS serveur");
        TlsAcceptor::from(Arc::new(config))
    }
}

/// Comportement du faux serveur à l'étape 4 de la poignée de main.
#[derive(Clone)]
pub enum ServerBehavior {
    Honest,
    /// Signature altérée.
    CorruptSignature,
    /// Signature authentique du serveur, mais faite pour une autre connexion (autre nonce de
    /// l'agent) : un rejeu.
    SignatureOfAnotherConnection,
    /// Signe correctement, mais avec une autre clé que celle enregistrée par l'agent.
    OtherKey(Box<SigningKey>),
}

pub struct FakeServer {
    pub addr: SocketAddr,
    listener: TcpListener,
    tls: TlsIdentity,
    acceptor: TlsAcceptor,
    pub server_key: SigningKey,
}

pub type ServerWs = WebSocketStream<TlsStream<TcpStream>>;

pub fn random_signing_key() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("aléa");
    SigningKey::from_bytes(&seed)
}

impl FakeServer {
    pub async fn start() -> Self {
        Self::start_with(TlsIdentity::generate(), random_signing_key(), None).await
    }

    /// Démarre (ou redémarre, sur la même adresse) un serveur.
    pub async fn start_with(
        tls: TlsIdentity,
        server_key: SigningKey,
        addr: Option<SocketAddr>,
    ) -> Self {
        let socket = TcpSocket::new_v4().expect("socket");
        socket.set_reuseaddr(true).expect("reuseaddr");
        socket
            .bind(addr.unwrap_or_else(|| "127.0.0.1:0".parse().expect("adresse")))
            .expect("bind");
        let listener = socket.listen(64).expect("listen");
        let addr = listener.local_addr().expect("adresse locale");
        let acceptor = tls.acceptor();
        Self {
            addr,
            listener,
            tls,
            acceptor,
            server_key,
        }
    }

    pub fn tls(&self) -> &TlsIdentity {
        &self.tls
    }

    pub fn url(&self) -> String {
        format!("wss://{}/agent", self.addr)
    }

    /// Accepte une connexion TCP puis la poignée de main TLS ; rend l'erreur TLS s'il y en a une.
    pub async fn accept_tls(&self) -> std::io::Result<TlsStream<TcpStream>> {
        let (tcp, _) = tokio::time::timeout(STEP, self.listener.accept())
            .await
            .expect("aucune connexion de l'agent")?;
        self.acceptor.accept(tcp).await
    }

    /// Accepte une connexion complète (TLS et WebSocket).
    pub async fn accept(&self) -> ServerConn {
        let tls = self.accept_tls().await.expect("TLS côté serveur");
        let ws = tokio::time::timeout(STEP, tokio_tungstenite::accept_async(tls))
            .await
            .expect("délai WebSocket")
            .expect("WebSocket côté serveur");
        ServerConn { ws }
    }

    /// Accepte une connexion et joue une poignée de main honnête.
    pub async fn accept_session(&self, heartbeat_secs: u32) -> (ServerConn, AgentAuth) {
        let mut conn = self.accept().await;
        let auth = conn
            .handshake(self, ServerBehavior::Honest, heartbeat_secs)
            .await;
        (conn, auth)
    }
}

pub struct ServerConn {
    pub ws: ServerWs,
}

impl ServerConn {
    pub async fn recv_text(&mut self) -> String {
        loop {
            let frame = tokio::time::timeout(STEP, self.ws.next())
                .await
                .expect("délai de réception")
                .expect("flux fermé")
                .expect("erreur WebSocket");
            match frame {
                Message::Text(text) => return text.as_str().to_owned(),
                Message::Ping(_) | Message::Pong(_) => {}
                other => panic!("trame inattendue : {other:?}"),
            }
        }
    }

    pub async fn send_text(&mut self, text: String) {
        self.ws.send(Message::text(text)).await.expect("envoi");
    }

    /// Joue la poignée de main côté serveur ; rend ce que l'agent a envoyé à l'étape 3.
    pub async fn handshake(
        &mut self,
        server: &FakeServer,
        behavior: ServerBehavior,
        heartbeat_secs: u32,
    ) -> AgentAuth {
        let fingerprint = server.tls.fingerprint();
        let hello: AgentHello = codec::decode(&self.recv_text().await).expect("AgentHello");
        assert_eq!(hello.protocol_version, PROTOCOL_VERSION);
        assert_eq!(
            hello.server_certificate_sha256, fingerprint,
            "l'agent annonce le certificat qu'il a vu"
        );
        let mut server_nonce = [0u8; 32];
        getrandom::fill(&mut server_nonce).expect("aléa");
        self.send_text(
            codec::encode(&ServerChallenge {
                protocol_version: PROTOCOL_VERSION,
                server_certificate_sha256: fingerprint,
                server_nonce,
            })
            .expect("encodage"),
        )
        .await;

        let auth: AgentAuth = codec::decode(&self.recv_text().await).expect("AgentAuth");
        let transcript = Transcript::new(
            PROTOCOL_VERSION,
            &fingerprint,
            &hello.agent_nonce,
            &server_nonce,
            &auth.agent_public_key,
        );
        let agent_id = transcript
            .verify_agent(&auth.agent_public_key, &auth.signature)
            .expect("signature de l'agent valide");
        let (server_public_key, signature) = match behavior {
            ServerBehavior::Honest => (
                server.server_key.verifying_key().to_bytes(),
                transcript.sign_as_server(&server.server_key),
            ),
            ServerBehavior::CorruptSignature => {
                let mut signature = transcript.sign_as_server(&server.server_key);
                signature[0] ^= 0x01;
                (server.server_key.verifying_key().to_bytes(), signature)
            }
            ServerBehavior::SignatureOfAnotherConnection => {
                let mut earlier_nonce = hello.agent_nonce;
                earlier_nonce[0] ^= 0x01;
                let earlier = Transcript::new(
                    PROTOCOL_VERSION,
                    &fingerprint,
                    &earlier_nonce,
                    &server_nonce,
                    &auth.agent_public_key,
                );
                (
                    server.server_key.verifying_key().to_bytes(),
                    earlier.sign_as_server(&server.server_key),
                )
            }
            ServerBehavior::OtherKey(key) => (
                key.verifying_key().to_bytes(),
                transcript.sign_as_server(&key),
            ),
        };
        self.send_text(
            codec::encode(&ServerAuth::Accepted {
                agent_id,
                server_public_key,
                signature,
                heartbeat_secs,
            })
            .expect("encodage"),
        )
        .await;
        auth
    }

    pub async fn send(&mut self, message: &ServerMessage) {
        self.send_text(codec::encode(message).expect("encodage"))
            .await;
    }

    /// Prochain message de l'agent, en sautant l'inventaire spontané de début de session.
    pub async fn recv(&mut self) -> AgentMessage {
        loop {
            let message: AgentMessage =
                codec::decode(&self.recv_text().await).expect("message de l'agent");
            if !matches!(
                message,
                AgentMessage::Inventory {
                    request_id: None,
                    ..
                }
            ) {
                return message;
            }
        }
    }
}

/// Répertoire de test : configuration et état de l'agent.
pub struct AgentFiles {
    pub dir: tempfile::TempDir,
    pub config_path: PathBuf,
}

impl AgentFiles {
    pub fn new(url: &str, pin: [u8; 32], token: Option<&str>, extra: &str) -> Self {
        let dir = tempfile::tempdir().expect("répertoire");
        let config_path = dir.path().join("agent.toml");
        let state_dir = dir.path().join("etat");
        let mut text = format!(
            "server_url = \"{url}\"\nserver_certificate_sha256 = \"{}\"\nstate_dir = \"{}\"\n",
            hex::encode(pin),
            state_dir.display()
        );
        if let Some(token) = token {
            text.push_str(&format!("enrollment_token = \"{token}\"\n"));
        }
        text.push_str(extra);
        text.push_str(
            "\n[connection]\nreconnect_initial_ms = 50\nreconnect_max_ms = 200\n\
             connect_timeout_secs = 5\nhandshake_timeout_secs = 5\nmissed_heartbeats = 2\n",
        );
        std::fs::write(&config_path, text).expect("écriture de la configuration");
        Self { dir, config_path }
    }

    pub fn state_dir(&self) -> PathBuf {
        self.dir.path().join("etat")
    }

    pub fn config_text(&self) -> String {
        std::fs::read_to_string(&self.config_path).expect("lecture de la configuration")
    }

    pub fn key_store(&self) -> FileKeyStore {
        FileKeyStore::new(self.state_dir())
    }

    pub fn agent(&self) -> Agent {
        let config = AgentConfig::load(&self.config_path).expect("configuration");
        Agent::new(
            self.config_path.clone(),
            config,
            Arc::new(self.key_store()),
            Arc::new(LinuxPlatform::new().expect("plateforme")),
        )
        .expect("agent")
    }
}

/// Agent lancé en tâche de fond.
pub struct RunningAgent {
    pub agent_id: AgentId,
    pub events: mpsc::UnboundedReceiver<AgentEvent>,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
}

impl RunningAgent {
    pub fn start(mut agent: Agent) -> Self {
        let events = agent.subscribe();
        let agent_id = agent.agent_id();
        let shutdown = CancellationToken::new();
        let handle = tokio::spawn(agent.run(shutdown.clone()));
        Self {
            agent_id,
            events,
            shutdown,
            handle,
        }
    }

    /// Attend un événement qui satisfait `predicate`, en ignorant les autres.
    pub async fn wait_for(&mut self, predicate: impl Fn(&AgentEvent) -> bool) -> AgentEvent {
        tokio::time::timeout(STEP, async {
            loop {
                let event = self.events.recv().await.expect("agent arrêté");
                if predicate(&event) {
                    return event;
                }
            }
        })
        .await
        .expect("événement attendu non reçu")
    }

    pub async fn stop(self) {
        self.shutdown.cancel();
        tokio::time::timeout(STEP, self.handle)
            .await
            .expect("arrêt trop long")
            .expect("tâche de l'agent");
    }
}

pub fn is_connected(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Connected { .. })
}

pub fn file_exists(path: &Path) -> bool {
    path.exists()
}
