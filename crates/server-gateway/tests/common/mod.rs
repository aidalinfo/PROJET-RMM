//! Outils communs aux tests de la passerelle : base PostgreSQL, passerelle sur un port éphémère,
//! agents simulés (clients légers qui jouent la vraie poignée de main de l'agent).
//!
//! Ces tests sont marqués `#[ignore = "…"]` : compilés et vérifiés par clippy dans le job `rust`,
//! **exécutés** dans le job `rust-db` (`services: [postgres]`) par `cargo test -- --ignored`. Sans
//! `DATABASE_URL`, ils échouent : jamais de réussite à vide. Chaque test crée ses organisations.

#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use rmm_agent::ConnectError;
use rmm_agent::handshake::{self, Accepted, HandshakeParams};
use rmm_agent::tls::{PinnedConnector, WsStream};
use rmm_protocol::codec;
use rmm_protocol::handshake::{AgentCapability, AgentInfo, Arch, OsFamily};
use rmm_protocol::ids::AgentId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_server_core::ip::TrustedProxies;
use rmm_server_core::repo::enrollment::{AgentLookup, NewEnrollmentToken};
use rmm_server_core::repo::groups::{ConsentMode, MachineGroup};
use rmm_server_core::{Database, DatabaseConfig, EnrollmentTokenId, OrgId, OrgScope};
use rmm_server_gateway::{
    Gateway, GatewayConfig, Hub, IdentityFiles, RELAY_PATH, ServerIdentity, bind_listener,
};
use rmm_server_relay::{Relay, RelayConfig};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

pub const DB: &str = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)";

/// Connexions à la base de chaque passerelle de test (son propre pool).
const GATEWAY_DB_CONNECTIONS: u32 = 8;

/// Délai maximal de toute attente d'un test : au-delà, le test échoue au lieu de pendre.
pub const STEP: Duration = Duration::from_secs(20);

pub async fn database(max_connections: u32) -> Database {
    let url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL absent : ces tests tournent dans le job rust-db (services: [postgres])",
    );
    let config = DatabaseConfig::new(url, max_connections).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

pub fn random_org() -> OrgId {
    OrgId::new(format!("org_{}", uuid::Uuid::new_v4().simple())).expect("org")
}

/// Portée système d'une organisation de test (création de groupes, jetons, lectures).
pub fn system(org: &OrgId) -> OrgScope {
    OrgScope::system_for(org.clone(), "test")
}

pub async fn group(db: &Database, scope: &OrgScope) -> MachineGroup {
    db.create_group(scope, "Postes", ConsentMode::Prompt)
        .await
        .expect("groupe")
}

/// Crée un jeton d'enrôlement et rend son secret.
pub async fn token(
    db: &Database,
    scope: &OrgScope,
    group: &MachineGroup,
    max_uses: u32,
    valid_for: time::Duration,
) -> String {
    token_and_id(db, scope, group, max_uses, valid_for).await.1
}

/// Crée un jeton d'enrôlement et rend son identifiant et son secret.
pub async fn token_and_id(
    db: &Database,
    scope: &OrgScope,
    group: &MachineGroup,
    max_uses: u32,
    valid_for: time::Duration,
) -> (EnrollmentTokenId, String) {
    let (token, secret) = db
        .create_enrollment_token(
            scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: "jeton de test".into(),
                valid_for,
                max_uses,
            },
        )
        .await
        .expect("jeton");
    (token.id, secret.expose().to_owned())
}

/// Réglages courts pour les tests : battement d'une seconde.
pub fn test_config() -> GatewayConfig {
    GatewayConfig {
        heartbeat: Duration::from_secs(1),
        missed_heartbeats: 3,
        ..GatewayConfig::default()
    }
}

/// Attend que `condition` soit vraie, en la réévaluant toutes les 50 ms.
pub async fn eventually<F, Fut>(what: &str, mut condition: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let waited = tokio::time::timeout(STEP, async {
        while !condition().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "attente dépassée : {what}");
}

/// Passerelle en tâche de fond sur un port éphémère (ou sur une adresse donnée, pour un
/// redémarrage).
pub struct TestGateway {
    pub addr: SocketAddr,
    pub hub: Arc<Hub>,
    pub fingerprint: [u8; 32],
    /// Relais rattaché ([`TestGateway::start_with_relay`]).
    pub relay: Option<Relay>,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
}

impl TestGateway {
    pub async fn start(data_dir: &Path, addr: Option<SocketAddr>) -> Self {
        Self::start_with(data_dir, addr, test_config()).await
    }

    /// La passerelle a son propre pool de connexions à la base, comme un processus serveur : une
    /// coupure brutale ([`TestGateway::kill`]) l'emporte avec elle, et la base annule les
    /// transactions de ses connexions fermées. Un pool partagé avec le test et la passerelle
    /// redémarrée garderait au contraire ce qu'une tâche interrompue laisse derrière elle : avec
    /// sqlx 0.8, un `begin` annulé après l'envoi de `BEGIN` rend au pool une connexion restée en
    /// transaction, dont la prochaine écriture garde ses verrous sans jamais les lever.
    pub async fn start_with(
        data_dir: &Path,
        addr: Option<SocketAddr>,
        config: GatewayConfig,
    ) -> Self {
        Self::start_trusting(data_dir, addr, config, None).await
    }

    /// Comme [`TestGateway::start_with`], avec des proxys de confiance (en-tête PROXY v2 exigé).
    pub async fn start_trusting(
        data_dir: &Path,
        addr: Option<SocketAddr>,
        config: GatewayConfig,
        trusted_proxies: Option<TrustedProxies>,
    ) -> Self {
        Self::start_full(data_dir, addr, config, trusted_proxies, None, None).await
    }

    /// Comme [`TestGateway::start_with`], avec un relais rattaché (jambes agent sur `/relay`) ; il
    /// écrit son audit et ses enregistrements dans la base de la passerelle.
    pub async fn start_with_relay(
        data_dir: &Path,
        config: GatewayConfig,
        relay: RelayConfig,
    ) -> Self {
        Self::start_full(data_dir, None, config, None, None, Some(relay)).await
    }

    /// Comme [`TestGateway::start`], avec `router` servi en HTTP simple sous `/packages/`.
    pub async fn start_serving_packages(data_dir: &Path, router: axum::Router) -> Self {
        Self::start_full(data_dir, None, test_config(), None, Some(router), None).await
    }

    async fn start_full(
        data_dir: &Path,
        addr: Option<SocketAddr>,
        config: GatewayConfig,
        trusted_proxies: Option<TrustedProxies>,
        packages: Option<axum::Router>,
        relay_config: Option<RelayConfig>,
    ) -> Self {
        let db = database(GATEWAY_DB_CONNECTIONS).await;
        let identity = ServerIdentity::load_or_create(&IdentityFiles {
            data_dir: data_dir.to_owned(),
            provided_tls: None,
            hostnames: vec!["127.0.0.1".into()],
        })
        .expect("matériel cryptographique");
        let fingerprint = identity.certificate_sha256();
        let gateway = Gateway::new(db.clone(), Arc::new(identity), config).expect("passerelle");
        if let Some(proxies) = trusted_proxies {
            gateway.trust_proxies(proxies).expect("proxys de confiance");
        }
        let relay = relay_config.map(|relay_config| {
            let relay = Relay::new(
                Arc::new(db.clone()),
                Arc::new(db.clone()),
                gateway.hub(),
                relay_config,
            )
            .expect("relais");
            gateway
                .attach_relay(relay.clone())
                .expect("relais rattaché");
            relay
        });
        if let Some(router) = packages {
            gateway
                .attach_http("/packages/", router)
                .expect("chemins HTTP");
        }
        let listener =
            bind_listener(addr.unwrap_or_else(|| "127.0.0.1:0".parse().expect("adresse")))
                .expect("écouteur");
        let addr = listener.local_addr().expect("adresse locale");
        let hub = gateway.hub();
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        let handle = tokio::spawn(async move { gateway.serve(listener, token).await });
        Self {
            addr,
            hub,
            fingerprint,
            relay,
            shutdown,
            handle,
        }
    }

    pub fn url(&self) -> String {
        format!("wss://{}/agent", self.addr)
    }

    /// URL de la jambe agent du relais.
    pub fn relay_url(&self) -> String {
        format!("wss://{}{RELAY_PATH}", self.addr)
    }

    /// Arrêt propre : les sessions sont fermées par une trame de fermeture.
    pub async fn stop(self) {
        self.shutdown.cancel();
        tokio::time::timeout(STEP, self.handle)
            .await
            .expect("arrêt trop long")
            .expect("tâche de la passerelle");
    }

    /// Coupure brutale : toutes les connexions tombent sans fermeture (comme un processus tué), y
    /// compris celles de la passerelle à la base, fermées avec son pool.
    pub async fn kill(self) {
        self.handle.abort();
        // L'erreur attendue est l'annulation de la tâche.
        assert!(self.handle.await.is_err_and(|error| error.is_cancelled()));
    }
}

pub fn random_signing_key() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("aléa");
    SigningKey::from_bytes(&seed)
}

pub fn agent_info(hostname: &str) -> AgentInfo {
    AgentInfo {
        agent_version: "0.1.0-sim".into(),
        os: OsFamily::Linux,
        arch: Arch::X86_64,
        hostname: hostname.into(),
        os_version: "simulé".into(),
        capabilities: vec![AgentCapability::Inventory],
        on_probation: false,
    }
}

/// Agent simulé : une clé, la vraie connexion épinglée et la vraie poignée de main de l'agent.
pub struct SimAgent {
    pub key: SigningKey,
    pub hostname: String,
}

impl SimAgent {
    pub fn new(hostname: &str) -> Self {
        Self {
            key: random_signing_key(),
            hostname: hostname.to_owned(),
        }
    }

    pub fn agent_id(&self) -> AgentId {
        AgentId::from_public_key(&self.key.verifying_key().to_bytes())
    }

    pub async fn connect(
        &self,
        gateway_url: &str,
        pin: [u8; 32],
        token: Option<&str>,
    ) -> Result<(WsStream, Accepted), ConnectError> {
        self.connect_with(gateway_url, pin, token, agent_info(&self.hostname))
            .await
    }

    /// Comme [`SimAgent::connect`], avec une annonce choisie (version, période d'essai…).
    pub async fn connect_with(
        &self,
        gateway_url: &str,
        pin: [u8; 32],
        token: Option<&str>,
        info: AgentInfo,
    ) -> Result<(WsStream, Accepted), ConnectError> {
        let connector = PinnedConnector::new(pin, Duration::from_secs(10)).expect("connecteur");
        let (mut ws, seen) = connector.connect(gateway_url).await?;
        let params = HandshakeParams {
            seen_certificate: seen,
            pinned_certificate: pin,
            agent_key: &self.key,
            known_server_key: None,
            enrollment_token: token,
            info,
            timeout: Duration::from_secs(10),
        };
        let accepted = handshake::perform(&mut ws, params).await?;
        Ok((ws, accepted))
    }
}

/// Répond aux `Ping` du serveur jusqu'à la fin de la connexion ; rend la raison de la fin.
pub async fn keep_alive(mut ws: WsStream) -> &'static str {
    loop {
        match ws.next().await {
            None => return "fin du flux",
            Some(Err(_)) => return "erreur de transport",
            Some(Ok(Message::Close(_))) => return "fermée par le serveur",
            Some(Ok(Message::Text(text))) => {
                if let Ok(ServerMessage::Ping { seq }) = codec::decode(text.as_str()) {
                    let pong = codec::encode(&AgentMessage::Pong { seq }).expect("encodage");
                    if ws.send(Message::text(pong)).await.is_err() {
                        return "erreur d'envoi";
                    }
                }
            }
            Some(Ok(_)) => {}
        }
    }
}

/// Prochain ordre du serveur autre qu'un `Ping`.
pub async fn next_order(ws: &mut WsStream) -> ServerMessage {
    tokio::time::timeout(STEP, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => {
                    let message: ServerMessage = codec::decode(text.as_str()).expect("ordre");
                    if !matches!(message, ServerMessage::Ping { .. }) {
                        return message;
                    }
                }
                Some(Ok(_)) => {}
                other => panic!("connexion terminée : {other:?}"),
            }
        }
    })
    .await
    .expect("aucun ordre reçu")
}

/// Machine d'un agent en base, par son identité.
pub async fn machine_of(db: &Database, agent: AgentId) -> rmm_server_core::repo::machines::Machine {
    match db.lookup_agent(agent).await.expect("lecture") {
        AgentLookup::Active(session) | AgentLookup::Disabled(session) => session.machine,
        AgentLookup::Unknown => panic!("agent {agent} inconnu en base"),
    }
}
