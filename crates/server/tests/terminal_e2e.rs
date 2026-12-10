//! Terminal interactif de bout en bout (lot 2 critère 2 ; lot 4 critères 4 et 8 côté relais ; S8,
//! S14, C3) : le **vrai binaire** (`rmm_server::run` : passerelle, relais, API ; écouteur agents
//! pour tout le plan agent, jambe agent du relais comprise, et écouteur opérateur),
//! le **vrai agent** (`rmm_agent::Agent`, plateforme Linux, PTY) et un « navigateur » qui ouvre la
//! jambe spectateur en WebSocket sur l'écouteur opérateur, comme le fera la console.
//!
//! Marqués `#[ignore]` : exécutés dans le job `rust-db` (`cargo test -p rmm-server -- --ignored`) ;
//! sans `DATABASE_URL`, ils échouent (jamais de réussite à vide).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::relay::RelayStats;
use rmm_agent::{Agent, AgentConfig, AgentEvent, FileKeyStore};
use rmm_protocol::ids::AgentId;
use rmm_protocol::relay::{
    LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello, TerminalControl,
};
use rmm_server::config::AppConfig;
use rmm_server_core::repo::enrollment::{AgentLookup, NewEnrollmentToken};
use rmm_server_core::repo::groups::ConsentMode;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use rmm_server_core::repo::machines::{Machine, MachineStatus};
use rmm_server_core::{AuditFilter, Database, DatabaseConfig, OrgId, OrgScope, PageRequest};
use rmm_server_gateway::{IdentityFiles, ServerIdentity};
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_util::sync::CancellationToken;

/// Délai maximal de toute attente : au-delà, le test échoue au lieu de pendre.
const STEP: Duration = Duration::from_secs(20);
/// Silence qui vaut « le shell attend » (aucune trame pendant ce délai).
const QUIET: Duration = Duration::from_millis(800);
const ISSUER: &str = "https://console.rmm.test";
const AUDIENCE: &str = "rmm-server";
/// IP du technicien, listée pour son organisation ; le proxy de confiance (127.0.0.1) la met dans
/// `X-Forwarded-For`.
const TECH_IP: &str = "203.0.113.10";

async fn database() -> Database {
    let url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL absent : ce test tourne dans le job rust-db (services: [postgres])");
    let config = DatabaseConfig::new(url, 5).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

fn random_id(prefix: &str) -> String {
    format!("{prefix}{}", uuid::Uuid::new_v4().simple())
}

/// Écouteur sur un port de la boucle locale attribué par le système, gardé ouvert jusqu'au serveur
/// (`rmm_server::run_with_listeners`) : un port seulement lu puis rendu pouvait être pris par un
/// autre test, ou rendu deux fois, avant que le serveur ne l'ouvre (`AddrInUse`).
fn loopback_listener() -> (std::net::TcpListener, u16) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("écouteur");
    let port = listener.local_addr().expect("adresse").port();
    (listener, port)
}

// ---------------------------------------------------------------- serveur

struct Server {
    operator: SocketAddr,
    agent_url: String,
    /// URL de la jambe agent du relais : l'écouteur agents, chemin `/relay` (le serveur donne aux
    /// agents le chemin seul, qu'ils résolvent contre l'adresse de leur canal de contrôle).
    relay_url: String,
    /// `wss://hôte:port` de l'écouteur agents.
    agents_origin: String,
    pin: [u8; 32],
    key: SigningKey,
    db: Database,
    shutdown: CancellationToken,
    /// Le serveur tourne sur son propre moteur, comme le binaire (`block_on`).
    handle: std::thread::JoinHandle<()>,
    _jwks: JoinHandle<()>,
    _data: tempfile::TempDir,
}

impl Server {
    async fn start() -> Self {
        let db = database().await;
        let data = tempfile::tempdir().expect("répertoire");
        // Matériel cryptographique créé d'avance : le test connaît l'empreinte à épingler.
        let identity = ServerIdentity::load_or_create(&IdentityFiles {
            data_dir: data.path().to_owned(),
            provided_tls: None,
            hostnames: vec!["127.0.0.1".into()],
        })
        .expect("identité");
        let pin = identity.certificate_sha256();

        // JWKS de la « console », servi en HTTP local.
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).expect("aléa");
        let key = SigningKey::from_bytes(&seed);
        let jwks = json!({
            "keys": [{
                "kty": "OKP",
                "crv": "Ed25519",
                "alg": "EdDSA",
                "kid": "test",
                "x": URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes()),
            }]
        })
        .to_string();
        let jwks_listener = TcpListener::bind("127.0.0.1:0").await.expect("JWKS");
        let jwks_addr = jwks_listener.local_addr().expect("adresse");
        let jwks_router = axum::Router::new().route(
            "/jwks",
            axum::routing::get(move || {
                let jwks = jwks.clone();
                async move { jwks }
            }),
        );
        let jwks_task = tokio::spawn(async move {
            if let Err(error) = axum::serve(jwks_listener, jwks_router).await {
                eprintln!("JWKS de test arrêté : {error}");
            }
        });

        let (agent_listener, agent_port) = loopback_listener();
        let (operator_listener, operator_port) = loopback_listener();
        let listeners = rmm_server::Listeners {
            agent: Some(agent_listener),
            operator: Some(operator_listener),
            metrics: None,
        };
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        let vars: Vec<(&str, String)> = vec![
            ("DATABASE_URL", url),
            ("RMM_DB_MAX_CONNECTIONS", "5".into()),
            ("RMM_TRUSTED_PROXIES", "127.0.0.2".into()),
            ("RMM_AGENT_LISTEN", format!("127.0.0.1:{agent_port}")),
            ("RMM_OPERATOR_LISTEN", format!("127.0.0.1:{operator_port}")),
            ("RMM_DATA_DIR", data.path().display().to_string()),
            ("RMM_AGENT_TLS_HOSTNAMES", "127.0.0.1".into()),
            ("RMM_AGENT_HEARTBEAT_SECS", "1".into()),
            ("RMM_CONSOLE_JWKS_URL", format!("http://{jwks_addr}/jwks")),
            ("RMM_JWT_ISSUER", ISSUER.into()),
            ("RMM_JWT_AUDIENCE", AUDIENCE.into()),
        ];
        let config = AppConfig::from_lookup(|name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone())
        })
        .expect("configuration");
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        let handle = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("moteur du serveur");
            runtime
                .block_on(rmm_server::run_with_listeners(config, listeners, token))
                .expect("serveur");
        });
        let operator: SocketAddr = format!("127.0.0.1:{operator_port}")
            .parse()
            .expect("adresse");
        let server = Self {
            operator,
            agent_url: format!("wss://127.0.0.1:{agent_port}/agent"),
            relay_url: format!("wss://127.0.0.1:{agent_port}/relay"),
            agents_origin: format!("wss://127.0.0.1:{agent_port}"),
            pin,
            key,
            db,
            shutdown,
            handle,
            _jwks: jwks_task,
            _data: data,
        };
        let ready = tokio::time::timeout(STEP, async {
            loop {
                if http_raw(operator, "GET", "/readyz", None, &[], None)
                    .await
                    .is_ok_and(|(status, _)| status == 200)
                    && TcpStream::connect(("127.0.0.1", agent_port)).await.is_ok()
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await;
        assert!(ready.is_ok(), "serveur prêt");
        server
    }

    /// Jeton Better Auth d'un membre de `org`.
    fn token(&self, org: &OrgId, user: &str, role: &str) -> String {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let payload = json!({
            "sub": user,
            "email": format!("{user}@rmm.test"),
            "role": "user",
            "org_id": org.as_str(),
            "org_role": role,
            "iss": ISSUER,
            "aud": AUDIENCE,
            "iat": now,
            "exp": now + 900,
        });
        let header = json!({ "alg": "EdDSA", "kid": "test" });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(payload.to_string())
        );
        let signature = self.key.sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    /// Requête de l'API, passée par le proxy de confiance pour le compte de `client_ip`.
    async fn api(
        &self,
        method: &str,
        path: &str,
        token: &str,
        client_ip: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let (status, body) = http_raw(
            self.operator,
            method,
            &format!("/api/v1{path}"),
            Some(token),
            &[client_ip],
            body,
        )
        .await
        .expect("requête HTTP");
        let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
        (status, json)
    }

    async fn stop(self) {
        self.shutdown.cancel();
        let handle = self.handle;
        tokio::time::timeout(STEP, tokio::task::spawn_blocking(move || handle.join()))
            .await
            .expect("arrêt du serveur trop long")
            .expect("attente du serveur")
            .expect("le serveur s'arrête sans erreur");
    }
}

/// Adresse du proxy de confiance simulé (`RMM_TRUSTED_PROXIES`). Ce n'est pas 127.0.0.1, d'où se
/// connectent les agents : un pair de confiance doit ouvrir chaque connexion de l'écouteur agents
/// par un en-tête PROXY v2 (#33), ce que l'agent ne fait pas.
const TRUSTED_PROXY_IP: [u8; 4] = [127, 0, 0, 2];

/// Connexion à l'écouteur opérateur depuis l'adresse du proxy de confiance simulé.
async fn connect_from_proxy(addr: SocketAddr) -> std::io::Result<TcpStream> {
    let socket = tokio::net::TcpSocket::new_v4()?;
    socket.bind(SocketAddr::from((TRUSTED_PROXY_IP, 0)))?;
    socket.connect(addr).await
}
/// Requête HTTP/1.1 brute (pas de client HTTP en dépendance pour si peu).
async fn http_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    forwarded_for: &[&str],
    body: Option<Value>,
) -> std::io::Result<(u16, Vec<u8>)> {
    let mut stream = connect_from_proxy(addr).await?;
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: console\r\nConnection: close\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    for ip in forwarded_for {
        request.push_str(&format!("X-Forwarded-For: {ip}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(&body);
    stream.write_all(request.as_bytes()).await?;
    let mut response = Vec::new();
    tokio::time::timeout(STEP, stream.read_to_end(&mut response))
        .await
        .map_err(|_| std::io::Error::other("délai de réponse"))??;
    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| std::io::Error::other("réponse sans en-têtes"))?;
    let head = String::from_utf8_lossy(&response[..split]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| std::io::Error::other("statut illisible"))?;
    Ok((status, response[split + 4..].to_vec()))
}

// ---------------------------------------------------------------- organisation et agent

struct Org {
    id: OrgId,
    scope: OrgScope,
}

async fn organisation(db: &Database, allow: Option<&str>) -> Org {
    let id = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(id.clone(), "test");
    if let Some(cidr) = allow {
        db.add_ip_entry(
            &scope,
            NewIpEntry {
                cidr: cidr.into(),
                label: "Bureau".into(),
                expires_at: None,
            },
        )
        .await
        .expect("liste d'IP");
    }
    Org { id, scope }
}

struct RunningAgent {
    agent_id: AgentId,
    stats: Arc<RelayStats>,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl RunningAgent {
    async fn enroll(server: &Server, org: &Org) -> Self {
        let stats = Arc::new(RelayStats::default());
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_relay_stats(Arc::clone(&stats));
        Self::enroll_with(server, org, ConsentMode::None, Arc::new(platform), stats).await
    }

    /// Enrôle un agent réel avec la plateforme `platform`, dans un groupe de consentement `consent`.
    async fn enroll_with(
        server: &Server,
        org: &Org,
        consent: ConsentMode,
        platform: Arc<dyn rmm_agent::Platform>,
        stats: Arc<RelayStats>,
    ) -> Self {
        let group = server
            .db
            .create_group(&org.scope, "Postes", consent)
            .await
            .expect("groupe");
        let (_, secret) = server
            .db
            .create_enrollment_token(
                &org.scope,
                NewEnrollmentToken {
                    group_id: group.id,
                    label: "jeton".into(),
                    valid_for: time::Duration::hours(1),
                    max_uses: 1,
                },
            )
            .await
            .expect("jeton");
        let dir = tempfile::tempdir().expect("répertoire");
        let path = dir.path().join("agent.toml");
        let text = format!(
            "server_url = \"{}\"\nserver_certificate_sha256 = \"{}\"\nstate_dir = \"{}\"\n\
             enrollment_token = \"{}\"\n\n[connection]\nreconnect_initial_ms = 50\n\
             reconnect_max_ms = 200\nconnect_timeout_secs = 5\nhandshake_timeout_secs = 5\n\
             missed_heartbeats = 3\n",
            server.agent_url,
            hex::encode(server.pin),
            dir.path().join("etat").display(),
            secret.expose()
        );
        std::fs::write(&path, text).expect("configuration de l'agent");
        let config = AgentConfig::load(&path).expect("configuration");
        let mut agent = Agent::new(
            path.clone(),
            config,
            Arc::new(FileKeyStore::new(dir.path().join("etat"))),
            platform,
        )
        .expect("agent");
        let mut events = agent.subscribe();
        let agent_id = agent.agent_id();
        let shutdown = CancellationToken::new();
        let handle = tokio::spawn(agent.run(shutdown.clone()));
        let connected = tokio::time::timeout(STEP, async {
            while let Some(event) = events.recv().await {
                if let AgentEvent::ConnectFailed(error) = &event {
                    eprintln!("tentative de l'agent en échec : {error}");
                }
                if matches!(event, AgentEvent::Connected { .. }) {
                    return true;
                }
            }
            false
        })
        .await;
        assert!(matches!(connected, Ok(true)), "agent connecté");
        Self {
            agent_id,
            stats,
            shutdown,
            handle,
            _dir: dir,
        }
    }

    async fn machine(&self, db: &Database) -> Machine {
        match db.lookup_agent(self.agent_id).await.expect("lecture") {
            AgentLookup::Active(session) | AgentLookup::Disabled(session) => session.machine,
            AgentLookup::Unknown => panic!("agent inconnu en base"),
        }
    }

    async fn stop(self) {
        self.shutdown.cancel();
        tokio::time::timeout(STEP, self.handle)
            .await
            .expect("arrêt de l'agent")
            .expect("tâche de l'agent");
    }
}

// ---------------------------------------------------------------- navigateur

type Ws = WebSocketStream<TcpStream>;

/// Ouvre la jambe spectateur comme un navigateur : sous-protocoles `rmm.relay.v1` et
/// `rmm.bearer.<jeton>`, derrière le proxy de confiance (`X-Forwarded-For`).
async fn open_viewer(
    server: &Server,
    path: &str,
    token: &str,
    forwarded_for: &str,
) -> Result<Ws, WsError> {
    let mut request = format!("ws://{}{path}", server.operator)
        .into_client_request()
        .expect("requête");
    let headers = request.headers_mut();
    headers.insert(
        "sec-websocket-protocol",
        HeaderValue::from_str(&format!("rmm.relay.v1, rmm.bearer.{token}")).expect("en-tête"),
    );
    headers.insert(
        "x-forwarded-for",
        HeaderValue::from_str(forwarded_for).expect("en-tête"),
    );
    let tcp = connect_from_proxy(server.operator)
        .await
        .map_err(WsError::Io)?;
    let (ws, response) = tokio_tungstenite::client_async(request, tcp).await?;
    assert_eq!(
        response
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok()),
        Some("rmm.relay.v1"),
        "le serveur choisit le sous-protocole du relais, jamais celui du jeton"
    );
    Ok(ws)
}

/// Statut HTTP d'une ouverture de WebSocket refusée.
fn refused_with(result: Result<Ws, WsError>, what: &str) -> u16 {
    match result {
        Ok(_) => panic!("{what} : ouverture refusée attendue"),
        Err(WsError::Http(response)) => response.status().as_u16(),
        Err(other) => panic!("{what} : refus HTTP attendu, obtenu {other}"),
    }
}

/// Ce que voit un spectateur.
#[derive(Debug)]
enum Seen {
    /// Données (cumulées dans `Viewer::text`).
    Data,
    Control(TerminalControl),
    Close(String),
    /// Fermeture WebSocket, avec son code.
    Closed(u16),
}

struct Viewer {
    ws: Ws,
    text: String,
    data_frames: u64,
}

impl Viewer {
    async fn join(ws: Ws, session_id: &str, token: &str) -> Self {
        let mut viewer = Self {
            ws,
            text: String::new(),
            data_frames: 0,
        };
        viewer.hello(session_id, token).await;
        viewer
    }

    async fn hello(&mut self, session_id: &str, token: &str) {
        let hello = RelayHello {
            relay_protocol_version: RELAY_PROTOCOL_VERSION,
            session_id: session_id.parse().expect("identifiant de session"),
            role: LegRole::Viewer,
            token: token.to_owned(),
        };
        self.ws
            .send(Message::text(serde_json::to_string(&hello).expect("json")))
            .await
            .expect("hello");
    }

    async fn type_text(&mut self, text: &str) {
        let frame = RelayFrame::Data(text.as_bytes().to_vec()).encode();
        self.ws.send(Message::binary(frame)).await.expect("saisie");
    }

    async fn resize(&mut self, cols: u16, rows: u16) {
        let control = serde_json::to_vec(&TerminalControl::Resize { cols, rows }).expect("json");
        let frame = RelayFrame::Control(control).encode();
        self.ws.send(Message::binary(frame)).await.expect("taille");
    }

    /// Prochain événement, ou `None` après `wait` sans rien.
    async fn next(&mut self, wait: Duration) -> Option<Seen> {
        loop {
            let message = tokio::time::timeout(wait, self.ws.next()).await.ok()?;
            let seen = match message {
                Some(Ok(Message::Binary(bytes))) => {
                    match RelayFrame::decode(&bytes).expect("trame") {
                        RelayFrame::Data(data) => {
                            self.data_frames += 1;
                            self.text.push_str(&String::from_utf8_lossy(&data));
                            Seen::Data
                        }
                        RelayFrame::Control(json) => {
                            Seen::Control(serde_json::from_slice(&json).expect("contrôle"))
                        }
                        RelayFrame::Close(reason) => Seen::Close(reason),
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    Seen::Closed(frame.map_or(1005, |f| u16::from(f.code)))
                }
                Some(Ok(_)) => continue,
                None | Some(Err(_)) => Seen::Closed(1006),
            };
            return Some(seen);
        }
    }

    /// Lit jusqu'à voir `needle` dans la sortie cumulée.
    async fn read_until(&mut self, needle: &str) {
        let deadline = tokio::time::Instant::now() + STEP;
        while !self.text.contains(needle) {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.next(left).await {
                Some(Seen::Data | Seen::Control(_)) => {}
                other => panic!(
                    "{needle:?} attendu, reçu {other:?} ; sortie : {:?}",
                    self.text
                ),
            }
        }
    }

    /// Lit tout ce qui arrive jusqu'à un silence de [`QUIET`].
    async fn drain(&mut self) {
        while let Some(seen) = self.next(QUIET).await {
            assert!(matches!(seen, Seen::Data), "sortie attendue, reçu {seen:?}");
        }
    }

    /// Attend la fin : contrôles et fin du relais, jusqu'à la fermeture WebSocket.
    async fn until_closed(&mut self) -> Vec<Seen> {
        let mut seen = Vec::new();
        loop {
            match self.next(STEP).await {
                Some(Seen::Closed(code)) => {
                    seen.push(Seen::Closed(code));
                    return seen;
                }
                Some(other) => seen.push(other),
                None => panic!("fermeture attendue ; vu : {seen:?}"),
            }
        }
    }
}

/// Ouvre un terminal `sh` en `SYSTEM` et rend `(session_id, jeton, chemin)`.
async fn open_terminal(
    server: &Server,
    token: &str,
    machine: &Machine,
) -> (String, String, String) {
    let (status, body) = server
        .api(
            "POST",
            &format!("/machines/{}/terminal-sessions", machine.id),
            token,
            TECH_IP,
            Some(json!({ "shell": "sh", "context": "system", "cols": 80, "rows": 24 })),
        )
        .await;
    assert_eq!(status, 201, "ouverture du terminal : {body}");
    assert_eq!(body["context"], "system");
    let viewer = &body["viewer"];
    assert_eq!(viewer["subprotocol"], "rmm.relay.v1");
    (
        body["session_id"].as_str().expect("session").to_owned(),
        viewer["token"].as_str().expect("jeton").to_owned(),
        viewer["path"].as_str().expect("chemin").to_owned(),
    )
}

async fn audit(db: &Database, org: &Org, prefix: &str) -> Vec<rmm_server_core::AuditEntry> {
    db.list_audit_filtered(
        &org.scope,
        &AuditFilter {
            action: Some(prefix.to_owned()),
            ..AuditFilter::default()
        },
        PageRequest::first(100),
    )
    .await
    .expect("audit")
    .items
}

// ---------------------------------------------------------------- tests

/// Lot 2 critère 2 : une commande qui demande une saisie, et la réponse. Redimensionnement, deux
/// spectateurs sur un seul flux de l'agent, fin propre, audit avec la durée, machine hors ligne.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn terminal_saisie_redimensionnement_deux_spectateurs_et_fin_auditee() {
    let server = Server::start().await;
    let org = organisation(&server.db, Some("203.0.113.0/24")).await;
    let agent = RunningAgent::enroll(&server, &org).await;
    let machine = agent.machine(&server.db).await;
    let technician = server.token(&org.id, &random_id("usr"), "technician");

    let (session_id, viewer_token, path) = open_terminal(&server, &technician, &machine).await;
    let ws = open_viewer(&server, &path, &technician, TECH_IP)
        .await
        .expect("jambe spectateur");
    let mut first = Viewer::join(ws, &session_id, &viewer_token).await;

    // Une commande qui demande une saisie, et la réponse (l'écho de la ligne tapée ne contient ni
    // l'invite assemblée ni la réponse : seule la sortie du shell les montre).
    first
        .type_text("printf 'N%s ? ' om; read -r nom; echo \"Bonjour <$nom>\"\n")
        .await;
    first.read_until("Nom ? ").await;
    first.type_text("Alice\n").await;
    first.read_until("Bonjour <Alice>").await;

    // Redimensionnement.
    first.resize(100, 40).await;
    first.type_text("stty size\n").await;
    first.read_until("40 100").await;

    // Second spectateur : un jeton de plus, un autre technicien.
    let colleague = server.token(&org.id, &random_id("usr"), "technician");
    let (status, access) = server
        .api(
            "POST",
            &format!("/terminal-sessions/{session_id}/viewers"),
            &colleague,
            TECH_IP,
            None,
        )
        .await;
    assert_eq!(status, 201, "{access}");
    let ws = open_viewer(&server, &path, &colleague, TECH_IP)
        .await
        .expect("seconde jambe spectateur");
    let mut second = Viewer::join(ws, &session_id, access["token"].as_str().expect("jeton")).await;
    second.type_text("echo \"v2-\"pret\n").await;
    second.read_until("v2-pret").await;

    // Multiplexage : au calme, on compte ; une commande ; au calme, on recompte. Chaque spectateur
    // a reçu exactement les trames que l'agent a envoyées, une seule fois.
    first.drain().await;
    second.drain().await;
    let before = agent.stats.data_frames();
    let (first_before, second_before) = (first.data_frames, second.data_frames);
    first
        .type_text("for i in 1 2 3; do echo \"ligne-$i\"; done\n")
        .await;
    first.read_until("ligne-3").await;
    second.read_until("ligne-3").await;
    first.drain().await;
    second.drain().await;
    let sent = agent.stats.data_frames() - before;
    assert!(sent > 0);
    assert_eq!(first.data_frames - first_before, sent, "premier spectateur");
    assert_eq!(
        second.data_frames - second_before,
        sent,
        "second spectateur"
    );

    // Fin du processus : `Exited` puis la fin, des deux côtés.
    second.type_text("exit 3\n").await;
    for viewer in [&mut first, &mut second] {
        let seen = viewer.until_closed().await;
        assert!(
            seen.iter().any(|s| matches!(
                s,
                Seen::Control(TerminalControl::Exited { exit_code: Some(3) })
            )),
            "fin du processus attendue : {seen:?}"
        );
        assert!(
            seen.iter()
                .any(|s| matches!(s, Seen::Close(reason) if reason.contains("processus"))),
            "{seen:?}"
        );
    }

    // Audit (S8) : qui, quand, quelle machine, combien de temps.
    let deadline = tokio::time::Instant::now() + STEP;
    let entries = loop {
        let entries = audit(&server.db, &org, "terminal.").await;
        if entries.iter().any(|e| e.action == "terminal.close") {
            break entries;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "fin de session journalisée"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let machine_id = machine.id.to_string();
    let open = entries
        .iter()
        .find(|e| e.action == "terminal.open")
        .expect("ouverture journalisée");
    assert_eq!(open.actor_kind, "user");
    assert_eq!(open.target_id.as_deref(), Some(machine_id.as_str()));
    assert_eq!(
        open.source_ip.map(|ip| ip.to_string()).as_deref(),
        Some(TECH_IP)
    );
    assert_eq!(open.details["params"]["context"], "system");
    assert_eq!(
        entries
            .iter()
            .filter(|e| e.action == "terminal.join")
            .count(),
        2
    );
    let close = entries
        .iter()
        .find(|e| e.action == "terminal.close")
        .expect("fin journalisée");
    assert_eq!(close.details["session_id"], session_id.as_str());
    assert_eq!(close.target_id.as_deref(), Some(machine_id.as_str()));
    assert!(
        close.details["duration_ms"]
            .as_u64()
            .is_some_and(|ms| ms > 0)
    );
    assert_eq!(close.details["viewers_total"], 2);

    // Machine hors ligne : signalée, rien en file d'attente (lot 2 critère 5).
    agent.stop().await;
    let deadline = tokio::time::Instant::now() + STEP;
    while server
        .db
        .get_machine(&org.scope, machine.id)
        .await
        .expect("machine")
        .status
        != MachineStatus::Offline
    {
        assert!(tokio::time::Instant::now() < deadline, "machine hors ligne");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (status, body) = server
        .api(
            "POST",
            &format!("/machines/{}/terminal-sessions", machine.id),
            &technician,
            TECH_IP,
            Some(json!({ "shell": "sh", "context": "system", "cols": 80, "rows": 24 })),
        )
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (409, Some("machine_offline"))
    );
    server.stop().await;
}

/// Machine désactivée, puis machine retirée du parc : leurs sessions du relais (la jambe agent est
/// une connexion distincte du canal de contrôle) sont fermées, pas seulement la session de
/// contrôle ; le spectateur reçoit la fin avec le motif, et la fin est journalisée avec ce motif.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn desactiver_ou_retirer_une_machine_ferme_ses_sessions_du_relais() {
    let server = Server::start().await;

    for (step, method, suffix, reason) in [
        ("désactivation", "POST", "/disable", "machine désactivée"),
        ("retrait", "DELETE", "", "machine retirée du parc"),
    ] {
        // Une organisation par cas : l'enrôlement crée son groupe.
        let org = organisation(&server.db, Some("203.0.113.0/24")).await;
        let owner = server.token(&org.id, &random_id("usr"), "owner");
        let agent = RunningAgent::enroll(&server, &org).await;
        let machine = agent.machine(&server.db).await;
        let (session_id, viewer_token, path) = open_terminal(&server, &owner, &machine).await;
        let ws = open_viewer(&server, &path, &owner, TECH_IP)
            .await
            .expect("jambe spectateur");
        let mut viewer = Viewer::join(ws, &session_id, &viewer_token).await;
        viewer.type_text("echo \"vivant-\"ok\n").await;
        viewer.read_until("vivant-ok").await;

        let (status, body) = server
            .api(
                method,
                &format!("/machines/{}{suffix}", machine.id),
                &owner,
                TECH_IP,
                (method == "POST").then(|| json!({})),
            )
            .await;
        assert!(status == 200 || status == 204, "{step} : {status} {body}");

        let seen = viewer.until_closed().await;
        assert!(
            seen.iter()
                .any(|s| matches!(s, Seen::Close(text) if text == reason)),
            "{step} : fin du relais avec le motif attendue : {seen:?}"
        );

        let deadline = tokio::time::Instant::now() + STEP;
        let close = loop {
            let entries = audit(&server.db, &org, "terminal.close").await;
            if let Some(close) = entries
                .into_iter()
                .find(|e| e.details["session_id"] == session_id.as_str())
            {
                break close;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{step} : fin de session journalisée"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        };
        assert_eq!(close.details["reason"], reason, "{step}");
        agent.stop().await;
    }
    server.stop().await;
}

/// La jambe spectateur appartient au plan opérateur (S14, lot 4 critère 8) ; les jetons de jambe
/// sont à usage unique et liés à leur session ; une autre organisation ne voit rien (C3) ; la jambe
/// agent exige un jeton d'agent valable.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_jambe_spectateur_passe_la_chaine_du_plan_operateur_et_les_jetons_sont_uniques() {
    let server = Server::start().await;
    let org = organisation(&server.db, Some("203.0.113.0/24")).await;
    let agent = RunningAgent::enroll(&server, &org).await;
    let machine = agent.machine(&server.db).await;
    let technician = server.token(&org.id, &random_id("usr"), "technician");
    let (session_id, viewer_token, path) = open_terminal(&server, &technician, &machine).await;

    // S14 : IP non listée, avec un X-Forwarded-For forgé qui pointe une IP listée. Le proxy de
    // confiance ajoute la vraie adresse à droite : c'est elle qui compte.
    let forged = open_viewer(
        &server,
        &path,
        &technician,
        &format!("{TECH_IP}, 198.51.100.9"),
    )
    .await;
    assert_eq!(refused_with(forged, "IP non listée"), 403);
    let denied = audit(&server.db, &org, "operator_ip.denied").await;
    assert!(
        denied
            .iter()
            .any(|e| e.source_ip.map(|ip| ip.to_string()).as_deref() == Some("198.51.100.9")),
        "refus d'IP journalisé avec la vraie adresse"
    );

    // Sans jeton Better Auth : 401. Rôle lecteur : 403 (capacité « ouvrir un terminal »).
    let mut request = format!("ws://{}{path}", server.operator)
        .into_client_request()
        .expect("requête");
    request.headers_mut().insert(
        "sec-websocket-protocol",
        HeaderValue::from_static("rmm.relay.v1"),
    );
    request
        .headers_mut()
        .insert("x-forwarded-for", HeaderValue::from_static(TECH_IP));
    let tcp = connect_from_proxy(server.operator).await.expect("tcp");
    let anonymous = tokio_tungstenite::client_async(request, tcp)
        .await
        .map(|(ws, _)| ws);
    assert_eq!(refused_with(anonymous, "sans jeton"), 401);
    let reader = server.token(&org.id, &random_id("usr"), "viewer");
    let refused = open_viewer(&server, &path, &reader, TECH_IP).await;
    assert_eq!(refused_with(refused, "lecteur"), 403);

    // C3 : une autre organisation ne trouve pas la session (404), même avec son vrai jeton de
    // jambe, et ne peut pas obtenir de jeton spectateur.
    let other = organisation(&server.db, None).await;
    let outsider = server.token(&other.id, &random_id("usr"), "owner");
    let hidden = open_viewer(&server, &path, &outsider, TECH_IP).await;
    assert_eq!(refused_with(hidden, "autre organisation"), 404);
    let (status, _) = server
        .api(
            "POST",
            &format!("/terminal-sessions/{session_id}/viewers"),
            &outsider,
            TECH_IP,
            None,
        )
        .await;
    assert_eq!(status, 404);
    let (status, _) = server
        .api(
            "POST",
            &format!("/machines/{}/terminal-sessions", machine.id),
            &outsider,
            TECH_IP,
            Some(json!({ "shell": "sh", "context": "system", "cols": 80, "rows": 24 })),
        )
        .await;
    assert_eq!(status, 404);

    // Jeton d'une autre session : refusé (fermeture « policy »), sans consommer le bon jeton.
    let (other_session, other_token, _) = open_terminal(&server, &technician, &machine).await;
    assert_ne!(other_session, session_id);
    let ws = open_viewer(&server, &path, &technician, TECH_IP)
        .await
        .expect("jambe spectateur");
    let mut crossed = Viewer::join(ws, &session_id, &other_token).await;
    let seen = crossed.until_closed().await;
    assert!(matches!(seen.last(), Some(Seen::Closed(1008))), "{seen:?}");

    // Le bon jeton fonctionne…
    let ws = open_viewer(&server, &path, &technician, TECH_IP)
        .await
        .expect("jambe spectateur");
    let mut legit = Viewer::join(ws, &session_id, &viewer_token).await;
    legit.type_text("echo \"ok-\"un\n").await;
    legit.read_until("ok-un").await;
    // … une seule fois.
    let ws = open_viewer(&server, &path, &technician, TECH_IP)
        .await
        .expect("jambe spectateur");
    let mut replayed = Viewer::join(ws, &session_id, &viewer_token).await;
    let seen = replayed.until_closed().await;
    assert!(matches!(seen.last(), Some(Seen::Closed(1008))), "{seen:?}");
    assert!(
        !audit(&server.db, &org, "relay.denied").await.is_empty(),
        "refus de jeton journalisé"
    );

    // Jambe agent : sans jeton d'agent valable, refusée. Le connecteur épinglé de l'agent joint
    // bien la jambe agent sur l'écouteur agents (chemin `/relay`).
    let connector = rmm_agent::tls::PinnedConnector::new(server.pin, Duration::from_secs(5))
        .expect("connecteur");
    let (mut forged_agent, _) = connector
        .connect(&server.relay_url)
        .await
        .expect("jambe agent sur l'écouteur agents");
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: session_id.parse().expect("session"),
        role: LegRole::Agent,
        token: viewer_token.clone(),
    };
    forged_agent
        .send(Message::text(serde_json::to_string(&hello).expect("json")))
        .await
        .expect("hello");
    let closed = tokio::time::timeout(STEP, async {
        loop {
            match forged_agent.next().await {
                Some(Ok(Message::Close(frame))) => return frame.map(|f| u16::from(f.code)),
                Some(Ok(_)) => continue,
                _ => return None,
            }
        }
    })
    .await
    .expect("fermeture de la fausse jambe agent");
    assert_eq!(closed, Some(1008));

    // La vraie session vit toujours.
    legit.type_text("echo \"ok-\"deux\n").await;
    legit.read_until("ok-deux").await;

    agent.stop().await;
    server.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_ecouteur_agents_ne_sert_que_le_plan_agent() {
    let server = Server::start().await;
    let connector = rmm_agent::tls::PinnedConnector::new(server.pin, Duration::from_secs(5))
        .expect("connecteur");
    // Le plan agent : canal de contrôle et jambe agent du relais.
    for path in ["/agent", "/relay"] {
        let url = format!("{}{path}", server.agents_origin);
        let (mut ws, _) = connector
            .connect(&url)
            .await
            .unwrap_or_else(|error| panic!("{path} doit être servi : {error}"));
        ws.close(None).await.expect("fermeture");
    }
    // Aucun chemin de la console ni des sondes, même avec le bon certificat.
    let console_paths = [
        "/",
        "/api/v1/machines",
        "/api/v1/terminal-sessions/00000000-0000-0000-0000-000000000000/viewer",
        "/api/auth/token",
        "/healthz",
        "/readyz",
        "/agent/",
        "/relay/x",
    ];
    for path in console_paths {
        let url = format!("{}{path}", server.agents_origin);
        match connector.connect(&url).await {
            Err(rmm_agent::handshake::ConnectError::WebSocket(error)) => match *error {
                WsError::Http(response) => {
                    assert_eq!(response.status().as_u16(), 404, "{path}");
                }
                other => panic!("{path} : refus inattendu {other}"),
            },
            Err(other) => panic!("{path} : refus inattendu {other}"),
            Ok(_) => panic!("{path} ne doit pas être servi sur l'écouteur agents"),
        }
    }
    server.stop().await;
}

/// Requête HTTPS simple sur l'écouteur agents, avec le certificat épinglé (comme le téléchargement
/// d'un paquet par l'agent). Rend le code de statut et le corps.
async fn agents_https_get(server: &Server, path: &str) -> (u16, String) {
    let config = rmm_agent::tls::client_config(server.pin).expect("configuration TLS");
    let connector = tokio_rustls::TlsConnector::from(config);
    let addr = server
        .agents_origin
        .strip_prefix("wss://")
        .expect("origine")
        .to_owned();
    let tcp = TcpStream::connect(&addr).await.expect("connexion");
    let name = ServerName::try_from("127.0.0.1").expect("nom");
    let mut tls = connector.connect(name, tcp).await.expect("TLS épinglé");
    let request = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    tls.write_all(request.as_bytes()).await.expect("requête");
    let mut response = Vec::new();
    tokio::time::timeout(STEP, tls.read_to_end(&mut response))
        .await
        .expect("réponse dans les temps")
        .expect("réponse");
    let text = String::from_utf8_lossy(&response).into_owned();
    let status = text
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("réponse HTTP illisible : {text}"));
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    (status, body)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_depot_des_binaires_est_servi_par_l_ecouteur_agents() {
    let server = Server::start().await;
    // Le dépôt répond lui-même (jeton inconnu : refus du dépôt, pas 404 de l'écouteur).
    let deployment = uuid::Uuid::new_v4();
    let machine = uuid::Uuid::new_v4();
    let (status, body) = agents_https_get(
        &server,
        &format!("/packages/{deployment}/{machine}/jeton-inconnu"),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert!(body.contains("téléchargement refusé"), "{body}");
    // En HTTP simple non plus, rien de la console ni des sondes.
    for path in ["/api/v1/machines", "/readyz", "/", "/packagesx"] {
        let (status, _) = agents_https_get(&server, path).await;
        assert_eq!(status, 404, "{path}");
    }
    server.stop().await;
}

// ---------------------------------------------------------------- bureau distant (lot 4)

/// Bureau synthétique au-dessus de l'agent réel : un « encodeur » qui produit **une** image par
/// entrée reçue (sa trame porte le numéro de l'entrée, comme le fera la mesure de latence) et une
/// image clé à chaque `request_keyframe`, renvoie le presse-papiers reçu, et retient les paramètres
/// d'ouverture (consentement). Les trames passent par la vraie jambe agent
/// (`rmm_agent::desktop::run_desktop`), donc par le vrai relais et la vraie API.
struct SyntheticDesktop {
    stats: Arc<RelayStats>,
    encoded: Arc<std::sync::atomic::AtomicU64>,
    params: Arc<std::sync::Mutex<Vec<rmm_protocol::relay::DesktopParams>>>,
}

/// Un écran, rien ne change jamais : la chaîne de capture n'est là que pour ses réponses.
struct StillSource;

impl rmm_desktop::pipeline::ScreenSource for StillSource {
    fn screens(&mut self) -> Result<Vec<rmm_desktop::geometry::Screen>, rmm_desktop::DesktopError> {
        Ok(vec![rmm_desktop::geometry::Screen {
            index: 0,
            name: "DISPLAY1".into(),
            rect: rmm_desktop::geometry::Rect::new(0, 0, 1920, 1080),
            primary: true,
        }])
    }

    fn capture(
        &mut self,
        _: &rmm_desktop::geometry::CaptureArea,
        _: &mut rmm_desktop::pixels::Frame,
    ) -> Result<rmm_desktop::pipeline::Captured, rmm_desktop::DesktopError> {
        Ok(rmm_desktop::pipeline::Captured::Unchanged)
    }

    fn desktop(&mut self) -> rmm_protocol::desktop::DesktopKind {
        rmm_protocol::desktop::DesktopKind::Default
    }
}

/// N'encode rien (les images du test sont synthétiques).
struct NoEncoder;

impl rmm_desktop::pipeline::FrameEncoder for NoEncoder {
    fn info(&self) -> rmm_desktop::pipeline::EncoderInfo {
        rmm_desktop::pipeline::EncoderInfo {
            codec: rmm_protocol::desktop::VideoCodec::JpegTiles,
            hardware: false,
            name: "aucun".into(),
        }
    }

    fn encode(
        &mut self,
        _: &rmm_desktop::pixels::Frame,
        _: bool,
        _: u32,
        _: u8,
    ) -> Result<Option<rmm_desktop::pipeline::Encoded>, rmm_desktop::DesktopError> {
        Ok(None)
    }
}

/// La vraie chaîne de capture de l'assistant (Windows et Linux), sur un écran immobile.
fn still_pipeline() -> rmm_desktop::pipeline::Pipeline {
    let encoders: Vec<Box<dyn rmm_desktop::pipeline::FrameEncoder>> = vec![Box::new(NoEncoder)];
    rmm_desktop::pipeline::Pipeline::new(
        Box::new(StillSource),
        encoders,
        Box::new(|| 0),
        Arc::default(),
        std::time::Instant::now(),
    )
    .expect("chaîne de capture")
}

fn synthetic_frame(keyframe: bool, stamp: u64, input_seq: u32) -> RelayFrame {
    use rmm_protocol::desktop::{VideoCodec, VideoFrame, VideoFrameHeader};
    let header = VideoFrameHeader {
        codec: VideoCodec::H264,
        keyframe,
        screen: 0,
        width: 1920,
        height: 1080,
        timestamp_us: stamp,
        input_seq,
    };
    let nal = if keyframe { 0x65 } else { 0x41 };
    RelayFrame::Data(
        VideoFrame {
            header,
            body: vec![0, 0, 0, 1, nal],
        }
        .encode(),
    )
}

#[async_trait::async_trait]
impl rmm_agent::Platform for SyntheticDesktop {
    fn describe(&self) -> rmm_agent::SystemDescription {
        rmm_agent::SystemDescription {
            os: rmm_protocol::handshake::OsFamily::Windows,
            arch: rmm_protocol::handshake::Arch::X86_64,
            hostname: "PC-BUREAU".into(),
            os_version: "bureau synthétique".into(),
        }
    }

    fn capabilities(&self) -> Vec<rmm_protocol::handshake::AgentCapability> {
        vec![rmm_protocol::handshake::AgentCapability::Desktop]
    }

    async fn open_channel(
        &self,
        relay: rmm_protocol::relay::RelayOpen,
        params: rmm_protocol::relay::ChannelParams,
        context: rmm_agent::ChannelContext,
    ) -> Result<(), rmm_protocol::messages::ChannelRefusal> {
        use rmm_agent::desktop::{CONTROL_QUEUE, DesktopStream, FRAME_QUEUE, run_desktop};
        use rmm_protocol::desktop::DesktopControl;

        let rmm_protocol::relay::ChannelParams::Desktop(desktop) = params else {
            return Err(rmm_protocol::messages::ChannelRefusal::Unsupported);
        };
        self.params.lock().expect("paramètres").push(desktop);
        let (frames_tx, frames) = tokio::sync::mpsc::channel(FRAME_QUEUE);
        let (controls, mut controls_rx) = tokio::sync::mpsc::channel(CONTROL_QUEUE);
        let stop = CancellationToken::new();
        let encoded = Arc::clone(&self.encoded);
        let token = stop.clone();
        let mut capture = still_pipeline();
        tokio::spawn(async move {
            let mut stamp = 0u64;
            let mut encode = |keyframe: bool, input_seq: u32| {
                stamp += 1;
                encoded.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                synthetic_frame(keyframe, stamp, input_seq)
            };
            loop {
                let control = tokio::select! {
                    () = token.cancelled() => break,
                    control = controls_rx.recv() => control,
                };
                let frame = match control {
                    None => break,
                    Some(DesktopControl::RequestKeyframe) => encode(true, 0),
                    Some(DesktopControl::PointerMove { input_seq, .. }) => encode(false, input_seq),
                    Some(DesktopControl::Clipboard { text }) => RelayFrame::Control(
                        DesktopControl::Clipboard { text }
                            .to_json()
                            .expect("encodage"),
                    ),
                    // Réponse de la vraie chaîne de capture de l'assistant : immédiate, sans image.
                    // Avant correction (défaut D1 de la recette du lot 4), elle ne répondait pas.
                    Some(control @ DesktopControl::Ping { .. }) => {
                        let Some(reply) = capture.handle(&control) else {
                            continue;
                        };
                        reply
                    }
                    Some(_) => continue,
                };
                if frames_tx.send(frame).await.is_err() {
                    break;
                }
            }
        });
        let stream = DesktopStream {
            frames,
            controls,
            stop,
        };
        run_desktop(relay, context, stream, Some(&self.stats)).await
    }
}

/// Ce que voit un spectateur de bureau.
#[derive(Debug)]
enum DesktopSeen {
    Video(rmm_protocol::desktop::VideoFrameHeader),
    Control(rmm_protocol::desktop::DesktopControl),
    Close(String),
    Closed(u16),
}

struct DesktopViewer {
    ws: Ws,
    videos: u64,
}

impl DesktopViewer {
    async fn join(ws: Ws, session_id: &str, token: &str) -> Self {
        let mut viewer = Viewer {
            ws,
            text: String::new(),
            data_frames: 0,
        };
        viewer.hello(session_id, token).await;
        Self {
            ws: viewer.ws,
            videos: 0,
        }
    }

    async fn send(&mut self, control: &rmm_protocol::desktop::DesktopControl) {
        let frame = RelayFrame::Control(control.to_json().expect("encodage")).encode();
        self.ws
            .send(Message::binary(frame))
            .await
            .expect("contrôle");
    }

    async fn next(&mut self, wait: Duration) -> Option<DesktopSeen> {
        loop {
            let message = tokio::time::timeout(wait, self.ws.next()).await.ok()?;
            let seen = match message {
                Some(Ok(Message::Binary(bytes))) => {
                    match RelayFrame::decode(&bytes).expect("trame") {
                        RelayFrame::Data(data) => {
                            self.videos += 1;
                            let header = rmm_protocol::desktop::VideoFrameHeader::decode(&data)
                                .expect("en-tête vidéo");
                            DesktopSeen::Video(header)
                        }
                        RelayFrame::Control(json) => {
                            DesktopSeen::Control(serde_json::from_slice(&json).expect("contrôle"))
                        }
                        RelayFrame::Close(reason) => DesktopSeen::Close(reason),
                    }
                }
                Some(Ok(Message::Close(frame))) => {
                    DesktopSeen::Closed(frame.map_or(1005, |f| u16::from(f.code)))
                }
                Some(Ok(_)) => continue,
                None | Some(Err(_)) => DesktopSeen::Closed(1006),
            };
            return Some(seen);
        }
    }

    /// Prochaine image vidéo (les contrôles sont rendus à part).
    async fn video(&mut self) -> rmm_protocol::desktop::VideoFrameHeader {
        loop {
            match self.next(STEP).await {
                Some(DesktopSeen::Video(header)) => return header,
                Some(DesktopSeen::Control(_)) => {}
                other => panic!("image attendue, reçu {other:?}"),
            }
        }
    }

    /// Prochain contrôle (les images sont comptées et sautées).
    async fn control(&mut self) -> rmm_protocol::desktop::DesktopControl {
        loop {
            match self.next(STEP).await {
                Some(DesktopSeen::Control(control)) => return control,
                Some(DesktopSeen::Video(_)) => {}
                other => panic!("contrôle attendu, reçu {other:?}"),
            }
        }
    }

    /// Lit tout ce qui arrive jusqu'à un silence de [`QUIET`].
    async fn drain(&mut self) {
        while let Some(seen) = self.next(QUIET).await {
            assert!(
                matches!(seen, DesktopSeen::Video(_) | DesktopSeen::Control(_)),
                "{seen:?}"
            );
        }
    }
}

/// Lot 4 de bout en bout avec le vrai binaire, le vrai agent (plateforme de bureau synthétique) et
/// deux « navigateurs » : consentement du groupe transmis (critère 7), second technicien qui
/// rejoint la même session, image clé à chaque arrivée, **un seul encodage** pour deux spectateurs
/// (critère 4), entrées et presse-papiers relayés, jambe spectateur filtrée par IP même avec un
/// `X-Forwarded-For` forgé (critère 8, S14), fin journalisée avec la durée (critère 6).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn bureau_deux_spectateurs_un_seul_encodage_image_cle_filtrage_et_audit() {
    use rmm_protocol::desktop::DesktopControl;

    let server = Server::start().await;
    let org = organisation(&server.db, Some("203.0.113.0/24")).await;
    let stats = Arc::new(RelayStats::default());
    let platform = SyntheticDesktop {
        stats: Arc::clone(&stats),
        encoded: Arc::default(),
        params: Arc::default(),
    };
    let encoded = Arc::clone(&platform.encoded);
    let params = Arc::clone(&platform.params);
    let agent = RunningAgent::enroll_with(
        &server,
        &org,
        ConsentMode::Prompt,
        Arc::new(platform),
        Arc::clone(&stats),
    )
    .await;
    let machine = agent.machine(&server.db).await;
    let first_user = random_id("usr");
    let first_token = server.token(&org.id, &first_user, "technician");
    let open = format!("/machines/{}/desktop-sessions", machine.id);

    let (status, body) = server.api("POST", &open, &first_token, TECH_IP, None).await;
    assert_eq!(status, 201, "ouverture du bureau : {body}");
    assert_eq!(body["consent_mode"], "prompt");
    assert_eq!(body["joined"], false);
    let session_id = body["session_id"].as_str().expect("session").to_owned();
    let path = body["viewer"]["path"].as_str().expect("chemin").to_owned();
    assert_eq!(
        path,
        format!("/api/v1/desktop-sessions/{session_id}/viewer")
    );
    let ws = open_viewer(&server, &path, &first_token, TECH_IP)
        .await
        .expect("jambe spectateur");
    let token = body["viewer"]["token"].as_str().expect("jeton");
    let mut first = DesktopViewer::join(ws, &session_id, token).await;
    // L'arrivée du spectateur demande une image clé : c'est sa première image.
    assert!(first.video().await.keyframe, "première image : image clé");

    // Le consentement du groupe (« demander ») et le nom du technicien sont arrivés à l'agent.
    {
        let params = params.lock().expect("paramètres");
        assert_eq!(params.len(), 1);
        assert_eq!(params[0].consent, rmm_protocol::relay::ConsentMode::Ask);
        assert_eq!(params[0].operator_name, format!("{first_user}@rmm.test"));
    }

    // Un second technicien rejoint la même session (pas de nouvel ordre à l'agent).
    let second_token = server.token(&org.id, &random_id("usr"), "technician");
    let (status, joined) = server
        .api("POST", &open, &second_token, TECH_IP, None)
        .await;
    assert_eq!(status, 201, "{joined}");
    assert_eq!(joined["joined"], true);
    assert_eq!(joined["session_id"], session_id.as_str());
    let ws = open_viewer(&server, &path, &second_token, TECH_IP)
        .await
        .expect("seconde jambe spectateur");
    let token = joined["viewer"]["token"].as_str().expect("jeton");
    let mut second = DesktopViewer::join(ws, &session_id, token).await;
    assert!(second.video().await.keyframe, "première image : image clé");
    assert_eq!(
        params.lock().expect("paramètres").len(),
        1,
        "une seule ouverture"
    );

    // Un seul encodage pour deux spectateurs : au calme, on compte ; des entrées ; au calme, on
    // recompte. Chaque spectateur a reçu exactement les images que l'agent a encodées et envoyées.
    first.drain().await;
    second.drain().await;
    let (encoded_before, sent_before) = (
        encoded.load(std::sync::atomic::Ordering::SeqCst),
        stats.data_frames(),
    );
    let (first_before, second_before) = (first.videos, second.videos);
    for input_seq in 1..=5 {
        first
            .send(&DesktopControl::PointerMove {
                x: 100,
                y: 100,
                input_seq,
            })
            .await;
    }
    // La dernière image porte le numéro de la dernière entrée appliquée (mesure de latence).
    loop {
        if first.video().await.input_seq == 5 {
            break;
        }
    }
    first.drain().await;
    second.drain().await;
    let encodings = encoded.load(std::sync::atomic::Ordering::SeqCst) - encoded_before;
    assert_eq!(encodings, 5, "une image par entrée, encodée une fois");
    assert_eq!(
        stats.data_frames() - sent_before,
        5,
        "envoyée une fois par l'agent"
    );
    assert_eq!(first.videos - first_before, 5, "premier spectateur");
    assert_eq!(second.videos - second_before, 5, "second spectateur");

    // Défaut D2 de la recette du lot 4 : chaque spectateur numérote ses entrées de son côté. Une
    // entrée du second (son n° 1) : l'image qui suit porte, pour chacun, le numéro de **sa**
    // dernière entrée appliquée (5 pour le premier, 1 pour le second). Avant correction, le premier
    // recevait le n° 1 du second.
    second
        .send(&DesktopControl::PointerMove {
            x: 200,
            y: 200,
            input_seq: 1,
        })
        .await;
    assert_eq!(first.video().await.input_seq, 5, "premier");
    assert_eq!(second.video().await.input_seq, 1, "second");

    // Mesure du temps d'aller-retour (défaut D1) : le `ping` d'un spectateur traverse la vraie
    // jambe agent, la vraie chaîne de capture répond, et le `pong` du même numéro revient sans
    // image, **à ce seul spectateur** (D2) ; les deux spectateurs utilisent ici le même numéro.
    let encoded_before_ping = encoded.load(std::sync::atomic::Ordering::SeqCst);
    let ping = DesktopControl::Ping { seq: 0x8000_0001 };
    let pong = DesktopControl::Pong { seq: 0x8000_0001 };
    first.send(&ping).await;
    assert_eq!(first.control().await, pong);
    assert!(second.next(QUIET).await.is_none(), "pong remis au second");
    second.send(&ping).await;
    assert_eq!(second.control().await, pong);
    assert!(first.next(QUIET).await.is_none(), "pong remis au premier");
    assert_eq!(
        encoded.load(std::sync::atomic::Ordering::SeqCst),
        encoded_before_ping,
        "aucune image pour répondre"
    );

    // Presse-papiers : envoyé par un spectateur, rendu par le poste, vu par les deux.
    let clipboard = DesktopControl::Clipboard {
        text: "copié depuis la console ✓".into(),
    };
    second.send(&clipboard).await;
    assert_eq!(first.control().await, clipboard);
    assert_eq!(second.control().await, clipboard);

    // Un spectateur ne peut pas se faire passer pour l'agent : il est coupé, l'autre continue.
    let forged = DesktopControl::Stats {
        fps: 1,
        kbps: 1,
        frames_encoded: 1,
        cpu_permille: 1,
    };
    second.send(&forged).await;
    loop {
        match second.next(STEP).await {
            Some(DesktopSeen::Closed(code)) => {
                assert_eq!(code, 1008);
                break;
            }
            Some(DesktopSeen::Close(reason)) => {
                assert!(reason.contains("non autorisé"), "{reason}");
            }
            Some(_) => {}
            None => panic!("coupure du spectateur attendue"),
        }
    }

    // S14 (critère 8) : la jambe spectateur depuis une IP non listée, même déclarée listée par un
    // `X-Forwarded-For` forgé à gauche de la vraie IP, est rejetée avant l'ouverture.
    let (status, access) = server
        .api(
            "POST",
            &format!("/desktop-sessions/{session_id}/viewers"),
            &second_token,
            TECH_IP,
            None,
        )
        .await;
    assert_eq!(status, 201, "{access}");
    let forged_ip = format!("{TECH_IP}, 198.51.100.9");
    let refused = open_viewer(&server, &path, &second_token, &forged_ip).await;
    assert_eq!(refused_with(refused, "IP non listée"), 403);

    // Fin : le premier spectateur termine la session pour tous.
    first
        .ws
        .send(Message::binary(RelayFrame::Close("fin".into()).encode()))
        .await
        .expect("fin");
    let deadline = tokio::time::Instant::now() + STEP;
    let entries = loop {
        let entries = audit(&server.db, &org, "desktop.").await;
        if entries.iter().any(|e| e.action == "desktop.close") {
            break entries;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "fin de session journalisée"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let machine_id = machine.id.to_string();
    let opened = entries
        .iter()
        .find(|e| e.action == "desktop.open")
        .expect("ouverture journalisée");
    assert_eq!(opened.actor_id, first_user);
    assert_eq!(opened.target_id.as_deref(), Some(machine_id.as_str()));
    assert_eq!(
        opened.source_ip.map(|ip| ip.to_string()).as_deref(),
        Some(TECH_IP)
    );
    assert_eq!(opened.details["params"]["consent"], "ask");
    let joins = entries
        .iter()
        .filter(|e| e.action == "desktop.join")
        .count();
    assert_eq!(joins, 2);
    let close = entries
        .iter()
        .find(|e| e.action == "desktop.close")
        .expect("fin journalisée");
    assert_eq!(close.details["session_id"], session_id.as_str());
    assert!(
        close.details["duration_ms"]
            .as_u64()
            .is_some_and(|ms| ms > 0)
    );
    assert_eq!(close.details["viewers_total"], 2);
    assert!(close.details["opened_at"].is_i64() && close.details["closed_at"].is_i64());

    agent.stop().await;
    server.stop().await;
}
