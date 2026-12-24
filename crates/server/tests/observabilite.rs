//! Observabilité de bout en bout (CDC §7.3 E3, E4 ; §7.6) avec le **vrai binaire**
//! (`rmm_server::run`), le **vrai agent** Linux et un « navigateur » sur l'écouteur opérateur :
//!
//! - les métriques reflètent une connexion d'agent, un ordre, une requête à l'agent, une session du
//!   relais avec un spectateur, des requêtes de l'API et un téléchargement refusé ;
//! - elles ne sont servies que par l'écouteur des métriques, ni par l'écouteur agents ni par
//!   l'écouteur opérateur, et leurs étiquettes ne portent aucun identifiant ;
//! - les journaux JSON, capturés au niveau le plus bavard de nos composants, ne contiennent aucun
//!   des jetons connus que le test fait passer par les chemins sensibles.
//!
//! Marqués `#[ignore]` : exécutés dans le job `rust-db` (`cargo test -p rmm-server -- --ignored`) ;
//! sans `DATABASE_URL`, ils échouent (jamais de réussite à vide).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::{Agent, AgentConfig, AgentEvent, FileKeyStore};
use rmm_protocol::ids::AgentId;
use rmm_protocol::relay::{LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello};
use rmm_server::config::AppConfig;
use rmm_server_core::repo::enrollment::{AgentLookup, NewEnrollmentToken};
use rmm_server_core::repo::groups::ConsentMode;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use rmm_server_core::repo::machines::Machine;
use rmm_server_core::{Database, DatabaseConfig, OrgId, OrgScope};
use rmm_server_gateway::{IdentityFiles, ServerIdentity};
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::util::SubscriberInitExt;

/// Délai maximal de toute attente : au-delà, le test échoue au lieu de pendre.
const STEP: Duration = Duration::from_secs(20);
const ISSUER: &str = "https://console.rmm.test";
const AUDIENCE: &str = "rmm-server";
/// IP du technicien, listée pour son organisation ; le proxy de confiance (127.0.0.1) la met dans
/// `X-Forwarded-For`.
const TECH_IP: &str = "203.0.113.10";
/// Niveau des journaux capturés : `trace` pour tous nos composants (le plus bavard qu'un
/// exploitant puisse demander), `debug` pour les bibliothèques.
const LOG_FILTER: &str = "debug,rmm_server=trace,rmm_server_api=trace,rmm_server_auth=trace,\
                          rmm_server_core=trace,rmm_server_gateway=trace,rmm_server_relay=trace,\
                          rmm_server_tasks=trace";

// ---------------------------------------------------------------- journaux capturés

/// Sortie des journaux, capturée par l'abonné de production ([`rmm_server::logging`]).
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("capture").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Capture {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("capture")).into_owned()
    }
}

static CAPTURE: OnceLock<Capture> = OnceLock::new();

/// Installe (une fois par processus de test) l'abonné JSON du serveur sur une sortie capturée.
fn logs() -> &'static Capture {
    CAPTURE.get_or_init(|| {
        let capture = Capture::default();
        let writer = capture.clone();
        rmm_server::logging::json_subscriber(LOG_FILTER, move || writer.clone())
            .expect("filtre des journaux")
            .try_init()
            .expect("abonné global");
        capture
    })
}

/// Les tests de ce fichier ne se chevauchent pas : les jauges se comparent avant et après.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// ---------------------------------------------------------------- serveur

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

struct Server {
    operator: SocketAddr,
    metrics: SocketAddr,
    agent_url: String,
    agents_origin: String,
    pin: [u8; 32],
    key: SigningKey,
    /// Réponse du JWKS de la console simulée : statut et corps, modifiables en cours de test.
    jwks: Arc<Mutex<(u16, String)>>,
    db: Database,
    shutdown: CancellationToken,
    handle: std::thread::JoinHandle<()>,
    _jwks: JoinHandle<()>,
    _data: tempfile::TempDir,
}

fn app_config(vars: &[(&str, String)]) -> AppConfig {
    AppConfig::from_lookup(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.clone())
    })
    .expect("configuration")
}

/// JWKS à une clé.
fn jwks_of(kid: &str, key: &SigningKey) -> String {
    json!({
        "keys": [{
            "kty": "OKP",
            "crv": "Ed25519",
            "alg": "EdDSA",
            "kid": kid,
            "x": URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes()),
        }]
    })
    .to_string()
}

impl Server {
    async fn start() -> Self {
        Self::start_with(&[]).await
    }

    /// Comme [`Server::start`], avec des variables de plus.
    async fn start_with(extra: &[(&str, String)]) -> Self {
        let db = database().await;
        let data = tempfile::tempdir().expect("répertoire");
        let identity = ServerIdentity::load_or_create(&IdentityFiles {
            data_dir: data.path().to_owned(),
            provided_tls: None,
            hostnames: vec!["127.0.0.1".into()],
        })
        .expect("identité");
        let pin = identity.certificate_sha256();

        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).expect("aléa");
        let key = SigningKey::from_bytes(&seed);
        let jwks = Arc::new(Mutex::new((200, jwks_of("test", &key))));
        let jwks_listener = TcpListener::bind("127.0.0.1:0").await.expect("JWKS");
        let jwks_addr = jwks_listener.local_addr().expect("adresse");
        let served = Arc::clone(&jwks);
        let jwks_router = axum::Router::new().route(
            "/jwks",
            axum::routing::get(move || {
                let (status, body) = served.lock().expect("JWKS").clone();
                let status = axum::http::StatusCode::from_u16(status).expect("statut");
                async move { (status, body) }
            }),
        );
        let jwks_task = tokio::spawn(async move {
            if let Err(error) = axum::serve(jwks_listener, jwks_router).await {
                eprintln!("JWKS de test arrêté : {error}");
            }
        });

        let (agent_listener, agent_port) = loopback_listener();
        let (operator_listener, operator_port) = loopback_listener();
        let (metrics_listener, metrics_port) = loopback_listener();
        let listeners = rmm_server::Listeners {
            agent: Some(agent_listener),
            operator: Some(operator_listener),
            metrics: Some(metrics_listener),
        };
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        let mut vars = vec![
            ("DATABASE_URL", url),
            ("RMM_DB_MAX_CONNECTIONS", "5".into()),
            ("RMM_TRUSTED_PROXIES", "127.0.0.2".into()),
            ("RMM_AGENT_LISTEN", format!("127.0.0.1:{agent_port}")),
            ("RMM_OPERATOR_LISTEN", format!("127.0.0.1:{operator_port}")),
            ("RMM_METRICS_LISTEN", format!("127.0.0.1:{metrics_port}")),
            ("RMM_DATA_DIR", data.path().display().to_string()),
            ("RMM_AGENT_TLS_HOSTNAMES", "127.0.0.1".into()),
            ("RMM_AGENT_HEARTBEAT_SECS", "1".into()),
            ("RMM_CONSOLE_JWKS_URL", format!("http://{jwks_addr}/jwks")),
            ("RMM_JWT_ISSUER", ISSUER.into()),
            ("RMM_JWT_AUDIENCE", AUDIENCE.into()),
        ];
        vars.extend(extra.iter().cloned());
        let config = app_config(&vars);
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
        let metrics: SocketAddr = format!("127.0.0.1:{metrics_port}")
            .parse()
            .expect("adresse");
        let server = Self {
            operator,
            metrics,
            agent_url: format!("wss://127.0.0.1:{agent_port}/agent"),
            agents_origin: format!("wss://127.0.0.1:{agent_port}"),
            pin,
            key,
            jwks,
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
                    && TcpStream::connect(metrics).await.is_ok()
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
        Self::token_signed(&self.key, "test", org, user, role)
    }

    /// Même jeton, signé par une clé donnée.
    fn token_signed(key: &SigningKey, kid: &str, org: &OrgId, user: &str, role: &str) -> String {
        Self::token_dated(key, kid, org, user, role, (0, 300))
    }

    /// Même jeton, avec `iat` et `exp` en secondes relatives à maintenant.
    fn token_dated(
        key: &SigningKey,
        kid: &str,
        org: &OrgId,
        user: &str,
        role: &str,
        (iat, exp): (i64, i64),
    ) -> String {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let payload = json!({
            "sub": user,
            "email": format!("{user}@rmm.test"),
            "role": "user",
            "org_id": org.as_str(),
            "org_role": role,
            "iss": ISSUER,
            "aud": AUDIENCE,
            "iat": now + iat,
            "exp": now + exp,
        });
        let header = json!({ "alg": "EdDSA", "kid": kid });
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(payload.to_string())
        );
        let signature = key.sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    /// Requête de l'API, passée par le proxy de confiance pour le compte du technicien.
    async fn api(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let (status, body) = http_raw(
            self.operator,
            method,
            &format!("/api/v1{path}"),
            Some(token),
            &[TECH_IP],
            body,
        )
        .await
        .expect("requête HTTP");
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// Texte rendu par l'écouteur des métriques.
    async fn scrape(&self) -> String {
        let (status, body) = http_raw(self.metrics, "GET", "/metrics", None, &[], None)
            .await
            .expect("lecture des métriques");
        assert_eq!(status, 200);
        String::from_utf8(body).expect("UTF-8")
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

/// Requête HTTPS simple sur l'écouteur agents, certificat épinglé. Rend le code de statut.
async fn agents_https_get(server: &Server, path: &str) -> u16 {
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
    text.split(' ')
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("réponse HTTP illisible : {text}"))
}

// ---------------------------------------------------------------- organisation et agent

struct Org {
    id: OrgId,
    scope: OrgScope,
}

async fn organisation(db: &Database) -> Org {
    let id = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(id.clone(), "test");
    db.add_ip_entry(
        &scope,
        NewIpEntry {
            cidr: "203.0.113.0/24".into(),
            label: "Bureau".into(),
            expires_at: None,
        },
    )
    .await
    .expect("liste d'IP");
    Org { id, scope }
}

struct RunningAgent {
    agent_id: AgentId,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
    events: tokio::sync::mpsc::UnboundedReceiver<AgentEvent>,
    _dir: tempfile::TempDir,
}

impl RunningAgent {
    /// Agent configuré avec `token` ; rend dès que la tâche tourne.
    fn spawn(server: &Server, token: &str) -> Self {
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
            token
        );
        std::fs::write(&path, text).expect("configuration de l'agent");
        let config = AgentConfig::load(&path).expect("configuration");
        let platform = LinuxPlatform::new().expect("plateforme");
        let mut agent = Agent::new(
            path.clone(),
            config,
            Arc::new(FileKeyStore::new(dir.path().join("etat"))),
            Arc::new(platform),
        )
        .expect("agent");
        let events = agent.subscribe();
        let agent_id = agent.agent_id();
        let shutdown = CancellationToken::new();
        let handle = tokio::spawn(agent.run(shutdown.clone()));
        Self {
            agent_id,
            shutdown,
            handle,
            events,
            _dir: dir,
        }
    }

    /// Attend le premier événement qui satisfait `wanted`.
    async fn wait_for(&mut self, what: &str, wanted: impl Fn(&AgentEvent) -> bool) {
        let seen = tokio::time::timeout(STEP, async {
            while let Some(event) = self.events.recv().await {
                if wanted(&event) {
                    return true;
                }
            }
            false
        })
        .await;
        assert!(matches!(seen, Ok(true)), "{what}");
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

/// Jeton d'enrôlement à usage unique pour un groupe neuf de `org`.
async fn enrollment_secret(db: &Database, org: &Org) -> String {
    let group = db
        .create_group(&org.scope, "Postes", ConsentMode::None)
        .await
        .expect("groupe");
    let (_, secret) = db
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
    secret.expose().to_owned()
}

async fn enrolled_agent(server: &Server, secret: &str) -> RunningAgent {
    let mut agent = RunningAgent::spawn(server, secret);
    agent
        .wait_for("agent connecté", |event| {
            if let AgentEvent::ConnectFailed(error) = event {
                eprintln!("tentative de l'agent en échec : {error}");
            }
            matches!(event, AgentEvent::Connected { .. })
        })
        .await;
    agent
}

// ---------------------------------------------------------------- navigateur

type Ws = WebSocketStream<TcpStream>;

/// Ouvre une jambe spectateur comme un navigateur (sous-protocoles `rmm.relay.v1` et
/// `rmm.bearer.<jeton>`) et s'annonce avec `leg_token`.
async fn viewer(
    server: &Server,
    path: &str,
    bearer: &str,
    session_id: &str,
    leg_token: &str,
) -> Ws {
    let mut request = format!("ws://{}{path}", server.operator)
        .into_client_request()
        .expect("requête");
    let headers = request.headers_mut();
    headers.insert(
        "sec-websocket-protocol",
        HeaderValue::from_str(&format!("rmm.relay.v1, rmm.bearer.{bearer}")).expect("en-tête"),
    );
    headers.insert("x-forwarded-for", HeaderValue::from_static(TECH_IP));
    let tcp = connect_from_proxy(server.operator)
        .await
        .expect("connexion");
    let (mut ws, _) = tokio_tungstenite::client_async(request, tcp)
        .await
        .expect("jambe spectateur");
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: session_id.parse().expect("identifiant de session"),
        role: LegRole::Viewer,
        token: leg_token.to_owned(),
    };
    ws.send(Message::text(serde_json::to_string(&hello).expect("json")))
        .await
        .expect("hello");
    ws
}

/// Lit les trames du spectateur jusqu'à voir `needle` dans les données.
async fn read_until(ws: &mut Ws, needle: &str) {
    let mut text = String::new();
    let found = tokio::time::timeout(STEP, async {
        while let Some(Ok(message)) = ws.next().await {
            if let Message::Binary(bytes) = message
                && let Ok(RelayFrame::Data(data)) = RelayFrame::decode(&bytes)
            {
                text.push_str(&String::from_utf8_lossy(&data));
                if text.contains(needle) {
                    return true;
                }
            }
        }
        false
    })
    .await;
    assert!(matches!(found, Ok(true)), "{needle:?} attendu, lu {text:?}");
}

/// Attend la fermeture d'un WebSocket (refus du relais).
async fn until_closed<S>(ws: &mut WebSocketStream<S>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let closed = tokio::time::timeout(STEP, async {
        while let Some(Ok(message)) = ws.next().await {
            if matches!(message, Message::Close(_)) {
                return;
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "fermeture attendue");
}

/// Ouvre un terminal `sh` et rend `(session_id, jeton spectateur, chemin)`.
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
            Some(json!({ "shell": "sh", "context": "system", "cols": 80, "rows": 24 })),
        )
        .await;
    assert_eq!(status, 201, "ouverture du terminal : {body}");
    let viewer = &body["viewer"];
    (
        body["session_id"].as_str().expect("session").to_owned(),
        viewer["token"].as_str().expect("jeton").to_owned(),
        viewer["path"].as_str().expect("chemin").to_owned(),
    )
}

// ---------------------------------------------------------------- lecture des métriques

#[derive(Debug)]
struct Sample {
    name: String,
    labels: Vec<(String, String)>,
    value: f64,
}

/// Lit le format texte de Prometheus (lignes `nom{a="x",b="y"} valeur`).
fn parse(text: &str) -> Vec<Sample> {
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (series, value) = line.rsplit_once(' ').expect("valeur");
            let value = value.parse().unwrap_or_else(|_| panic!("valeur : {line}"));
            let (name, labels) = match series.split_once('{') {
                Some((name, rest)) => {
                    let inner = rest.strip_suffix('}').expect("accolade fermante");
                    let labels = inner
                        .split(',')
                        .map(|pair| {
                            let (key, value) = pair.split_once('=').expect("étiquette");
                            let value = value
                                .strip_prefix('"')
                                .and_then(|v| v.strip_suffix('"'))
                                .expect("guillemets");
                            (key.to_owned(), value.to_owned())
                        })
                        .collect();
                    (name.to_owned(), labels)
                }
                None => (series.to_owned(), Vec::new()),
            };
            Sample {
                name,
                labels,
                value,
            }
        })
        .collect()
}

/// Somme des séries `name` dont les étiquettes contiennent `filter`.
fn total(text: &str, name: &str, filter: &[(&str, &str)]) -> f64 {
    parse(text)
        .iter()
        .filter(|s| s.name == name)
        .filter(|s| {
            filter
                .iter()
                .all(|(k, v)| s.labels.iter().any(|(key, value)| key == k && value == v))
        })
        .map(|s| s.value)
        .sum()
}

/// Étiquettes permises : motifs, familles, versions, routes regroupées, codes. Jamais un
/// identifiant.
const LABEL_NAMES: &[&str] = &[
    "os",
    "version",
    "result",
    "reason",
    "mode",
    "kind",
    "direction",
    "role",
    "method",
    "route",
    "status",
    "state",
    "verifier",
    "le",
];

/// Une suite d'au moins 12 chiffres hexadécimaux : morceau d'UUID ou d'identifiant.
fn has_hex_run(value: &str) -> bool {
    let mut run = 0;
    for c in value.chars() {
        run = if c.is_ascii_hexdigit() { run + 1 } else { 0 };
        if run >= 12 {
            return true;
        }
    }
    false
}

/// Attend que `check` soit vrai sur le texte des métriques (jauges mises à jour en tâche de fond).
async fn scrape_until(server: &Server, what: &str, check: impl Fn(&str) -> bool) -> String {
    let deadline = tokio::time::Instant::now() + STEP;
    loop {
        let text = server.scrape().await;
        if check(&text) {
            return text;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{what} : non observé dans les métriques\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// ---------------------------------------------------------------- tests

/// E3 : les métriques attendues après des événements réels, sur l'écouteur des métriques seul,
/// sans identifiant dans les étiquettes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_metriques_suivent_l_activite_sans_identifiant_ni_exposition_publique() {
    logs();
    let _serial = SERIAL.lock().await;
    let server = Server::start().await;
    let before = server.scrape().await;
    let agents = |text: &str| total(text, "rmm_agents_connected", &[("os", "linux")]);
    let accepted = |text: &str| {
        total(
            text,
            "rmm_agent_handshakes_total",
            &[("result", "accepted")],
        )
    };

    // Connexion d'un agent.
    let org = organisation(&server.db).await;
    let secret = enrollment_secret(&server.db, &org).await;
    let agent = enrolled_agent(&server, &secret).await;
    let machine = agent.machine(&server.db).await;
    let user = random_id("usr");
    let technician = server.token(&org.id, &user, "technician");
    let connected = scrape_until(&server, "agent connecté", |text| {
        agents(text) >= agents(&before) + 1.0
    })
    .await;
    assert!(accepted(&connected) >= accepted(&before) + 1.0);

    // Requêtes de l'API : liste, fiche (route avec identifiant), requête à l'agent (journaux
    // d'événements : l'agent Linux répond par une erreur corrélée), jeton refusé.
    let (status, _) = server.api("GET", "/machines", &technician, None).await;
    assert_eq!(status, 200);
    let (status, _) = server
        .api(
            "GET",
            &format!("/machines/{}", machine.id),
            &technician,
            None,
        )
        .await;
    assert_eq!(status, 200);
    let (status, body) = server
        .api(
            "GET",
            &format!("/machines/{}/event-logs?log=system", machine.id),
            &technician,
            None,
        )
        .await;
    assert_ne!(status, 200, "journaux d'événements sous Linux : {body}");
    let (status, _) = server.api("GET", "/machines", "jeton-invalide", None).await;
    assert_eq!(status, 401);

    // Session du relais : ordre `OpenChannel`, un spectateur, des octets dans les deux sens.
    let (session_id, leg_token, path) = open_terminal(&server, &technician, &machine).await;
    let mut ws = viewer(&server, &path, &technician, &session_id, &leg_token).await;
    let frame = RelayFrame::Data(b"echo metriques-$((40+2))\n".to_vec()).encode();
    ws.send(Message::binary(frame)).await.expect("saisie");
    read_until(&mut ws, "metriques-42").await;

    // Téléchargement refusé par le dépôt des binaires.
    let deployment = uuid::Uuid::new_v4();
    let status = agents_https_get(
        &server,
        &format!("/packages/{deployment}/{}/jetoninconnu", machine.id),
    )
    .await;
    assert_eq!(status, 403);

    let during = scrape_until(&server, "session du relais", |text| {
        total(text, "rmm_relay_viewers_active", &[("kind", "terminal")])
            >= total(&before, "rmm_relay_viewers_active", &[("kind", "terminal")]) + 1.0
    })
    .await;
    let delta = |name: &str, filter: &[(&str, &str)]| {
        total(&during, name, filter) - total(&before, name, filter)
    };
    assert_eq!(
        delta("rmm_relay_sessions_active", &[("kind", "terminal")]),
        1.0
    );
    assert_eq!(
        delta("rmm_relay_sessions_opened_total", &[("kind", "terminal")]),
        1.0
    );
    for direction in ["agent_to_viewers", "viewers_to_agent"] {
        assert!(
            delta(
                "rmm_relay_bytes_total",
                &[("kind", "terminal"), ("direction", direction)]
            ) > 0.0,
            "octets relayés {direction}"
        );
    }
    assert!(
        delta(
            "rmm_agent_orders_total",
            &[("mode", "send"), ("result", "sent")]
        ) >= 1.0
    );
    assert!(
        delta(
            "rmm_agent_orders_total",
            &[("mode", "request"), ("result", "sent")]
        ) >= 1.0
    );
    assert!(
        delta("rmm_agent_request_duration_seconds_count", &[]) >= 1.0,
        "aller-retour vers l'agent mesuré"
    );
    let route = |template: &str, status: &str| {
        delta(
            "rmm_api_request_duration_seconds_count",
            &[("method", "GET"), ("route", template), ("status", status)],
        )
    };
    assert_eq!(route("/api/v1/machines", "200"), 1.0);
    assert_eq!(
        route("/api/v1/machines/{id}", "200"),
        1.0,
        "route regroupée"
    );
    assert_eq!(route("/api/v1/machines", "401"), 1.0);
    assert!(
        delta(
            "rmm_api_request_duration_seconds_count",
            &[
                ("method", "POST"),
                ("route", "/api/v1/machines/{id}/terminal-sessions")
            ]
        ) >= 1.0
    );
    assert_eq!(
        delta("rmm_package_downloads_total", &[("result", "refused")]),
        1.0
    );
    assert_eq!(total(&during, "rmm_db_pool_max_connections", &[]), 5.0);
    assert!(total(&during, "rmm_db_pool_connections", &[]) >= 1.0);
    assert_eq!(total(&during, "rmm_build_info", &[]), 1.0);
    for name in [
        "process_resident_memory_bytes",
        "process_cpu_seconds_total",
        "process_start_time_seconds",
    ] {
        assert!(total(&during, name, &[]) > 0.0, "{name}");
    }

    // Aucune donnée d'organisation ni personnelle, aucun identifiant, aucun jeton.
    let forbidden = [
        org.id.as_str().to_owned(),
        machine.id.to_string(),
        agent.agent_id.to_string(),
        user.clone(),
        session_id.clone(),
        leg_token.clone(),
        technician.clone(),
        secret.clone(),
        deployment.to_string(),
    ];
    for value in &forbidden {
        assert!(
            !during.contains(value.as_str()),
            "{value} dans les métriques"
        );
    }
    for sample in parse(&during) {
        for (key, value) in &sample.labels {
            assert!(
                LABEL_NAMES.contains(&key.as_str()),
                "étiquette {key} inattendue ({})",
                sample.name
            );
            assert!(
                !has_hex_run(value),
                "identifiant probable dans {}{{{key}=\"{value}\"}}",
                sample.name
            );
        }
    }

    // Ni l'écouteur opérateur ni l'écouteur agents ne servent les métriques ; l'écouteur des
    // métriques ne sert rien d'autre.
    let (status, _) = http_raw(server.operator, "GET", "/metrics", None, &[], None)
        .await
        .expect("écouteur opérateur");
    assert_eq!(status, 404, "/metrics sur l'écouteur opérateur");
    assert_eq!(
        agents_https_get(&server, "/metrics").await,
        404,
        "/metrics sur l'écouteur agents"
    );
    for path in [
        "/",
        "/healthz",
        "/readyz",
        "/api/v1/machines",
        "/agent",
        "/metrics/x",
    ] {
        let (status, _) = http_raw(server.metrics, "GET", path, Some(&technician), &[], None)
            .await
            .expect("écouteur des métriques");
        assert_eq!(status, 404, "{path} sur l'écouteur des métriques");
    }

    // Fin du spectateur et de l'agent : les jauges redescendent, la fin de session est comptée.
    ws.close(None).await.expect("fermeture");
    agent.stop().await;
    let after = scrape_until(&server, "agent déconnecté", |text| {
        agents(text) <= agents(&before)
            && total(text, "rmm_relay_viewers_active", &[("kind", "terminal")])
                <= total(&before, "rmm_relay_viewers_active", &[("kind", "terminal")])
    })
    .await;
    assert!(
        total(&after, "rmm_agent_sessions_closed_total", &[])
            > total(&before, "rmm_agent_sessions_closed_total", &[])
    );
    server.stop().await;
}

/// E4 : des jetons connus passent par chaque chemin sensible ; aucun n'apparaît dans les journaux
/// JSON capturés, qui sont pourtant écrits (chaque chemin a bien journalisé).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn aucun_secret_dans_les_journaux() {
    let capture = logs();
    let _serial = SERIAL.lock().await;
    let start = capture.text().len();
    let server = Server::start().await;
    let org = organisation(&server.db).await;
    let mut forbidden: Vec<String> = Vec::new();

    // Enrôlement réussi (jeton réel), puis refusé (jeton inconnu connu du test).
    let secret = enrollment_secret(&server.db, &org).await;
    forbidden.push(secret.clone());
    let agent = enrolled_agent(&server, &secret).await;
    let machine = agent.machine(&server.db).await;
    let bogus_enrollment = format!("rmmsentinelenroll{}", uuid::Uuid::new_v4().simple());
    forbidden.push(bogus_enrollment.clone());
    let mut refused = RunningAgent::spawn(&server, &bogus_enrollment);
    refused
        .wait_for("enrôlement refusé", |event| {
            matches!(event, AgentEvent::ConnectFailed(_))
        })
        .await;
    refused.stop().await;

    // Jeton Better Auth valable et jeton forgé, sur l'API.
    let technician = server.token(&org.id, &random_id("usr"), "technician");
    forbidden.push(technician.clone());
    if let Some((_, signature)) = technician.rsplit_once('.') {
        forbidden.push(signature.to_owned());
    }
    let bogus_bearer = format!("rmmsentinelbearer{}", uuid::Uuid::new_v4().simple());
    forbidden.push(bogus_bearer.clone());
    let (status, _) = server.api("GET", "/machines", &technician, None).await;
    assert_eq!(status, 200);
    let (status, _) = server.api("GET", "/machines", &bogus_bearer, None).await;
    assert_eq!(status, 401);

    // Jambe spectateur : jeton valable (sous-protocole et `RelayHello`), puis jeton de jambe forgé.
    let (session_id, leg_token, path) = open_terminal(&server, &technician, &machine).await;
    forbidden.push(leg_token.clone());
    let mut ws = viewer(&server, &path, &technician, &session_id, &leg_token).await;
    let frame = RelayFrame::Data(b"echo secrets-$((40+2))\n".to_vec()).encode();
    ws.send(Message::binary(frame)).await.expect("saisie");
    read_until(&mut ws, "secrets-42").await;
    let bogus_leg = format!("rmmsentinelleg{}", uuid::Uuid::new_v4().simple());
    forbidden.push(bogus_leg.clone());
    let mut intruder = viewer(&server, &path, &technician, &session_id, &bogus_leg).await;
    until_closed(&mut intruder).await;

    // Jambe agent du relais avec un jeton forgé.
    let bogus_agent_leg = format!("rmmsentinelagentleg{}", uuid::Uuid::new_v4().simple());
    forbidden.push(bogus_agent_leg.clone());
    let connector = rmm_agent::tls::PinnedConnector::new(server.pin, Duration::from_secs(5))
        .expect("connecteur");
    let (mut leg, _) = connector
        .connect(&format!("{}/relay", server.agents_origin))
        .await
        .expect("jambe agent");
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: session_id.parse().expect("session"),
        role: LegRole::Agent,
        token: bogus_agent_leg.clone(),
    };
    leg.send(Message::text(serde_json::to_string(&hello).expect("json")))
        .await
        .expect("hello");
    until_closed(&mut leg).await;

    // Téléchargement : URL à jeton, refusée.
    let bogus_download = format!("rmmsentineldownload{}", uuid::Uuid::new_v4().simple());
    forbidden.push(bogus_download.clone());
    let status = agents_https_get(
        &server,
        &format!(
            "/packages/{}/{}/{bogus_download}",
            uuid::Uuid::new_v4(),
            machine.id
        ),
    )
    .await;
    assert_eq!(status, 403);

    ws.close(None).await.expect("fermeture");
    agent.stop().await;
    server.stop().await;

    // Mot de passe de la base : URL injoignable portant un mot de passe connu ; l'erreur est
    // journalisée comme le fait `main`. Le mot de passe de la vraie base non plus.
    let password = format!("rmmsentineldb{}", uuid::Uuid::new_v4().simple());
    forbidden.push(password.clone());
    let data = tempfile::tempdir().expect("répertoire");
    let unreachable = app_config(&[
        (
            "DATABASE_URL",
            format!("postgres://rmm:{password}@127.0.0.1:1/rmm"),
        ),
        ("RMM_DATA_DIR", data.path().display().to_string()),
        ("RMM_CONSOLE_API_DISABLED", "true".to_owned()),
    ]);
    let error = rmm_server::run(unreachable, CancellationToken::new())
        .await
        .expect_err("base injoignable");
    tracing::error!(%error, "arrêt du serveur sur erreur");
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    if let Some((credentials, _)) = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('@'))
        && let Some((_, real_password)) = credentials.split_once(':')
        && real_password.len() >= 12
    {
        forbidden.push(real_password.to_owned());
    }

    let text = capture.text();
    let text = &text[start..];
    // La capture n'est pas vide : chaque chemin sensible a journalisé.
    for event in [
        "session d'agent établie",
        "jambe spectateur refusée",
        "jambe agent refusée",
        "jeton de téléchargement refusé",
        "arrêt du serveur sur erreur",
    ] {
        assert!(
            text.contains(event),
            "événement « {event} » absent des journaux"
        );
    }
    // Format stable : une ligne JSON par événement, avec niveau, composant et message.
    for line in text.lines().filter(|line| !line.is_empty()) {
        let value: Value = serde_json::from_str(line)
            .unwrap_or_else(|error| panic!("ligne de journal non JSON ({error}) : {line}"));
        assert!(value["timestamp"].is_string(), "timestamp : {line}");
        assert!(value["level"].is_string(), "level : {line}");
        assert!(value["target"].is_string(), "target : {line}");
        assert!(value["fields"].is_object(), "fields : {line}");
    }
    // Le message d'échec ne cite que le rang du secret, jamais sa valeur.
    for (rank, secret) in forbidden.iter().enumerate() {
        assert!(
            !text.contains(secret.as_str()),
            "secret n° {rank} présent dans les journaux"
        );
    }
}

/// Révocation d'urgence (ADR 0040) : `SIGHUP` fait refuser une clé retirée du JWKS sans redémarrer ni
/// couper un agent, dans les deux caches du processus ; JWKS illisible, l'accès se ferme (503) puis
/// se rétablit seul. Le délai de prise d'effet est mesuré et affiché.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sighup_revoque_a_chaud_les_cles_de_jetons() {
    logs();
    let _serial = SERIAL.lock().await;
    // Serveur MCP monté : second vérificateur, second cache JWKS.
    let server = Server::start_with(&[("RMM_MCP_RESOURCE", format!("{ISSUER}/mcp"))]).await;
    let org = organisation(&server.db).await;
    let secret = enrollment_secret(&server.db, &org).await;
    let agent = enrolled_agent(&server, &secret).await;
    let connected = |text: &str| total(text, "rmm_agents_connected", &[("os", "linux")]);
    let reads = |text: &str, verifier: &str| {
        total(
            text,
            "rmm_jwks_refreshes_total",
            &[("verifier", verifier), ("result", "ok")],
        )
    };
    let before = scrape_until(&server, "agent connecté", |text| connected(text) >= 1.0).await;
    let accepted_before = total(
        &before,
        "rmm_agent_handshakes_total",
        &[("result", "accepted")],
    );

    let leaked = server.token(&org.id, "admin-1", "admin");
    assert_eq!(server.api("GET", "/machines", &leaked, None).await.0, 200);

    // La clé est retirée du JWKS : le cache l'accepte encore.
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("aléa");
    let new_key = SigningKey::from_bytes(&seed);
    let fresh = Server::token_signed(&new_key, "neuve", &org.id, "admin-1", "admin");
    *server.jwks.lock().expect("JWKS") = (200, jwks_of("neuve", &new_key));
    assert_eq!(server.api("GET", "/machines", &leaked, None).await.0, 200);

    let sent = std::time::Instant::now();
    hang_up();
    let (status, body) = loop {
        let answer = server.api("GET", "/machines", &leaked, None).await;
        if answer.0 != 200 {
            break answer;
        }
        assert!(sent.elapsed() < STEP, "clé révoquée toujours acceptée");
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    println!(
        "révocation par SIGHUP effective en {} ms",
        sent.elapsed().as_millis()
    );
    assert_eq!(status, 401, "{body}");
    assert_eq!(server.api("GET", "/machines", &fresh, None).await.0, 200);
    // Le cache du serveur MCP, jamais sollicité jusque-là, a été relu aussi.
    let after = scrape_until(&server, "deux caches relus", |text| {
        reads(text, "mcp") >= 1.0 && reads(text, "api") >= 2.0
    })
    .await;
    assert_eq!(
        total(&after, "rmm_jwks_usable", &[]),
        2.0,
        "deux caches utilisables"
    );

    // JWKS illisible au moment de la révocation : accès fermé, sans repli sur les clés d'avant.
    *server.jwks.lock().expect("JWKS") = (500, String::new());
    hang_up();
    scrape_until(&server, "caches vidés", |text| {
        total(text, "rmm_jwks_usable", &[]) == 0.0 && total(text, "rmm_jwks_degraded", &[]) == 2.0
    })
    .await;
    let (status, body) = server.api("GET", "/machines", &fresh, None).await;
    assert_eq!(status, 503, "{body}");
    assert_eq!(body["code"], "auth_unavailable");

    // Console rétablie : reprise sans intervention (nouvelle tentative après 10 s).
    *server.jwks.lock().expect("JWKS") = (200, jwks_of("neuve", &new_key));
    let restored = std::time::Instant::now();
    while server.api("GET", "/machines", &fresh, None).await.0 != 200 {
        assert!(restored.elapsed() < STEP, "accès non rétabli");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(server.api("GET", "/machines", &leaked, None).await.0, 401);

    // L'agent n'a pas été coupé, et ni jeton ni clé ne sont dans les journaux ou les métriques.
    let end = server.scrape().await;
    assert_eq!(connected(&end), connected(&before));
    assert_eq!(
        total(
            &end,
            "rmm_agent_handshakes_total",
            &[("result", "accepted")]
        ),
        accepted_before
    );
    let public = URL_SAFE_NO_PAD.encode(new_key.verifying_key().as_bytes());
    for text in [logs().text(), end] {
        for known in [&leaked, &fresh, &public] {
            assert!(!text.contains(known.as_str()), "jeton ou clé divulgué");
        }
    }
    agent.stop().await;
    server.stop().await;
}

/// Une session de terminal ouverte avec une clé volée ne survit pas à la révocation de cette clé : un
/// jeton de longue durée est refusé d'emblée, un renouvellement signé par la clé révoquée ferme la
/// jambe, et sans renouvellement elle se ferme à l'échéance de son jeton. Le bureau et les fichiers
/// passent par la même autorisation (`viewer_lease.rs`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_session_ouverte_avec_une_cle_volee_ne_survit_pas_a_sa_revocation() {
    logs();
    let _serial = SERIAL.lock().await;
    let server = Server::start().await;
    let org = organisation(&server.db).await;
    let secret = enrollment_secret(&server.db, &org).await;
    let agent = enrolled_agent(&server, &secret).await;
    let machine = agent.machine(&server.db).await;
    let forge = |dates| Server::token_dated(&server.key, "test", &org.id, "voleur", "owner", dates);

    // La clé volée signe ce qu'elle veut : 8 h de validité, ou une émission dans le futur.
    for dates in [(0, 8 * 3600), (8 * 3600, 8 * 3600 + 300)] {
        let (status, body) = server.api("GET", "/machines", &forge(dates), None).await;
        assert_eq!(status, 401, "{dates:?} : {body}");
    }

    // Deux sessions vivantes. La seconde s'ouvre avec un jeton de durée légitime en fin de vie :
    // échéance 5 s + 10 s de tolérance, au lieu de 5 min d'attente.
    let opener = forge((0, 300));
    let (renewed_id, renewed_leg, renewed_path) = open_terminal(&server, &opener, &machine).await;
    let (silent_id, silent_leg, silent_path) = open_terminal(&server, &opener, &machine).await;
    let mut renewed = viewer(&server, &renewed_path, &opener, &renewed_id, &renewed_leg).await;
    let ending = forge((-295, 5));
    let opened = std::time::Instant::now();
    let mut silent = viewer(&server, &silent_path, &ending, &silent_id, &silent_leg).await;
    for ws in [&mut renewed, &mut silent] {
        let typed = RelayFrame::Data(b"echo \"vi\"vant\n".to_vec()).encode();
        ws.send(Message::binary(typed)).await.expect("saisie");
        read_until(ws, "vivant").await;
    }

    // Révocation.
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("aléa");
    let new_key = SigningKey::from_bytes(&seed);
    *server.jwks.lock().expect("JWKS") = (200, jwks_of("neuve", &new_key));
    hang_up();
    let sent = std::time::Instant::now();
    while server.api("GET", "/machines", &opener, None).await.0 == 200 {
        assert!(sent.elapsed() < STEP, "clé révoquée toujours acceptée");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // Prolonger avec la clé révoquée : refusé, jambe fermée aussitôt.
    let renewal = json!({ "type": "renew", "token": forge((0, 300)) }).to_string();
    renewed
        .send(Message::text(renewal))
        .await
        .expect("renouvellement");
    assert_eq!(
        close_reason(&mut renewed).await,
        rmm_server_relay::authority::AUTHORIZATION_REVOKED_REASON
    );
    // Ne rien envoyer : fermée à l'échéance.
    assert_eq!(
        close_reason(&mut silent).await,
        rmm_server_relay::authority::AUTHORIZATION_EXPIRED_REASON
    );
    assert!(
        opened.elapsed() < Duration::from_secs(18),
        "fermée après l'échéance : {:?}",
        opened.elapsed()
    );
    println!(
        "session ouverte avec une clé révoquée : fermée {} ms après son ouverture (échéance 15 s)",
        opened.elapsed().as_millis()
    );

    agent.stop().await;
    server.stop().await;
}

/// Motif de fin (trame `Close` du relais) reçu avant la fermeture du WebSocket.
async fn close_reason(ws: &mut Ws) -> String {
    let reason = tokio::time::timeout(STEP, async {
        while let Some(Ok(message)) = ws.next().await {
            if let Message::Binary(bytes) = message
                && let Ok(RelayFrame::Close(reason)) = RelayFrame::decode(&bytes)
            {
                return Some(reason);
            }
        }
        None
    })
    .await;
    reason
        .expect("fin de la jambe dans les temps")
        .expect("motif de fin")
}

/// `SIGHUP` au processus de test, qui héberge le serveur.
fn hang_up() {
    let status = std::process::Command::new("sh")
        .args(["-c", &format!("kill -HUP {}", std::process::id())])
        .status()
        .expect("kill");
    assert!(status.success());
}
