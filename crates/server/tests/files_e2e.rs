//! Transfert de fichiers de bout en bout (lot 6 ; S8, C3) : le **vrai binaire** (`rmm_server::run` :
//! passerelle, relais, API), le **vrai agent** (`rmm_agent::Agent`, plateforme Linux) et un
//! « navigateur » qui ouvre la jambe spectateur du transfert, comme le fera la console.
//!
//! Éprouvé : liste d'un répertoire du poste ; envoi coupé au milieu puis repris sous le même
//! `transfer_id`, fichier jamais visible avant la fin ; récupération coupée puis reprise à un
//! décalage, empreinte du fichier entier ; empreinte fausse refusée sans fichier partiel ni
//! temporaire ; un transfert = un événement d'audit `file.upload` / `file.download` avec chemin,
//! taille, empreinte et durée ; C3 (une autre organisation ne voit pas la machine).
//!
//! Marqués `#[ignore]` : exécutés dans le job `rust-db` (`cargo test -p rmm-server -- --ignored`) ;
//! sans `DATABASE_URL`, ils échouent (jamais de réussite à vide).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::{Agent, AgentConfig, AgentEvent, FileKeyStore};
use rmm_protocol::files::{FileDigest, FilesControl, FilesErrorCode};
use rmm_protocol::ids::AgentId;
use rmm_protocol::relay::{LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello};
use rmm_server::config::AppConfig;
use rmm_server_core::repo::enrollment::{AgentLookup, NewEnrollmentToken};
use rmm_server_core::repo::groups::ConsentMode;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use rmm_server_core::repo::machines::Machine;
use rmm_server_core::{AuditFilter, Database, DatabaseConfig, OrgId, OrgScope, PageRequest};
use rmm_server_gateway::{IdentityFiles, ServerIdentity};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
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
const ISSUER: &str = "https://console.rmm.test";
const AUDIENCE: &str = "rmm-server";
/// IP du technicien, listée pour son organisation.
const TECH_IP: &str = "203.0.113.10";
/// Taille des morceaux envoyés par le « navigateur ».
const CHUNK: usize = 256 * 1024;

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
    activity: rmm_agent::activity::Activity,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

impl RunningAgent {
    /// Enrôle un vrai agent Linux.
    async fn enroll(server: &Server, org: &Org) -> Self {
        let platform: Arc<dyn rmm_agent::Platform> =
            Arc::new(LinuxPlatform::new().expect("plateforme"));
        let consent = ConsentMode::None;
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
        let activity = agent.activity();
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
            activity,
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

// ---------------------------------------------------------------- transferts

fn digest_of(bytes: &[u8]) -> FileDigest {
    FileDigest {
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

fn content(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i.wrapping_mul(131) % 253) as u8)
        .collect()
}

fn text(path: &Path) -> String {
    path.to_str().expect("chemin UTF-8").to_owned()
}

/// Fichiers temporaires de transfert restant dans `dir`.
fn parts(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .expect("liste")
        .filter(|entry| {
            entry
                .as_ref()
                .ok()
                .and_then(|entry| entry.file_name().into_string().ok())
                .is_some_and(|name| name.starts_with(".rmm-") && name.ends_with(".part"))
        })
        .count()
}

/// Jambe spectateur d'un transfert, du côté du « navigateur ».
struct TransferLeg {
    ws: Ws,
}

impl TransferLeg {
    /// Ouvre le transfert par l'API et rejoint sa jambe spectateur.
    async fn open(server: &Server, org: &Org, token: &str, machine: &Machine, body: Value) -> Self {
        let (status, opened) = server
            .api(
                "POST",
                &format!("/machines/{}/file-transfers", machine.id),
                token,
                TECH_IP,
                Some(body),
            )
            .await;
        assert_eq!(status, 201, "ouverture du transfert : {opened}");
        let viewer = &opened["viewer"];
        let path = viewer["path"].as_str().expect("chemin");
        let mut ws = match open_viewer(server, path, token, TECH_IP).await {
            Ok(ws) => ws,
            Err(error) => {
                // Diagnostic : la fin de la session et son motif sont dans l'audit.
                let journal = server
                    .db
                    .list_audit(&org.scope, PageRequest::first(50))
                    .await
                    .expect("audit")
                    .items
                    .into_iter()
                    .map(|entry| format!("{} {}", entry.action, entry.details))
                    .collect::<Vec<_>>();
                panic!("jambe spectateur : {error} ; audit : {journal:#?}");
            }
        };
        let hello = RelayHello {
            relay_protocol_version: RELAY_PROTOCOL_VERSION,
            session_id: opened["session_id"]
                .as_str()
                .expect("session")
                .parse()
                .expect("identifiant"),
            role: LegRole::Viewer,
            token: viewer["token"].as_str().expect("jeton").to_owned(),
        };
        ws.send(Message::text(serde_json::to_string(&hello).expect("json")))
            .await
            .expect("hello");
        Self { ws }
    }

    async fn frame(&mut self) -> RelayFrame {
        loop {
            let message = tokio::time::timeout(STEP, self.ws.next())
                .await
                .expect("trame dans le délai")
                .expect("jambe ouverte")
                .expect("trame");
            match message {
                Message::Binary(bytes) => return RelayFrame::decode(&bytes).expect("trame"),
                Message::Close(frame) => panic!("fermeture inattendue : {frame:?}"),
                _ => {}
            }
        }
    }

    async fn control(&mut self) -> FilesControl {
        match self.frame().await {
            RelayFrame::Control(json) => {
                FilesControl::parse_from(&json, LegRole::Agent).expect("contrôle de l'agent")
            }
            other => panic!("contrôle attendu, reçu {other:?}"),
        }
    }

    async fn ready(&mut self) -> (u64, u64) {
        match self.control().await {
            FilesControl::Ready { offset, size } => (offset, size),
            other => panic!("ready attendu, reçu {other:?}"),
        }
    }

    async fn send(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(CHUNK) {
            let frame = RelayFrame::Data(chunk.to_vec()).encode();
            self.ws.send(Message::binary(frame)).await.expect("envoi");
        }
    }

    /// Lit `count` octets de données au moins (ou jusqu'au contrôle de fin) ; rend les octets et le
    /// contrôle de fin s'il est arrivé.
    async fn receive(&mut self, count: usize) -> (Vec<u8>, Option<FilesControl>) {
        let mut data = Vec::new();
        while data.len() < count {
            match self.frame().await {
                RelayFrame::Data(bytes) => data.extend_from_slice(&bytes),
                RelayFrame::Control(json) => {
                    let control =
                        FilesControl::parse_from(&json, LegRole::Agent).expect("contrôle");
                    return (data, Some(control));
                }
                RelayFrame::Close(reason) => panic!("fin inattendue : {reason}"),
            }
        }
        (data, None)
    }

    /// Coupure brutale côté navigateur.
    async fn hang_up(mut self) {
        if let Err(error) = self.ws.close(None).await {
            eprintln!("fermeture de la jambe : {error}");
        }
    }
}

/// Attend que le poste ait écrit au moins un morceau dans le temporaire.
async fn part_written(dir: &Path) {
    let written = tokio::time::timeout(STEP, async {
        loop {
            let size = std::fs::read_dir(dir)
                .expect("liste")
                .filter_map(Result::ok)
                .filter(|entry| entry.file_name().to_string_lossy().ends_with(".part"))
                .filter_map(|entry| entry.metadata().ok())
                .map(|metadata| metadata.len())
                .max()
                .unwrap_or(0);
            if size >= CHUNK as u64 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(written.is_ok(), "le poste reçoit les premiers octets");
}

/// Attend un événement d'audit `action` dont les détails vérifient `predicate`.
async fn audited(
    db: &Database,
    org: &Org,
    action: &str,
    predicate: impl Fn(&Value) -> bool,
) -> rmm_server_core::AuditEntry {
    let found = tokio::time::timeout(STEP, async {
        loop {
            let entries = db
                .list_audit_filtered(
                    &org.scope,
                    &AuditFilter {
                        action: Some(action.to_owned()),
                        ..AuditFilter::default()
                    },
                    PageRequest::first(100),
                )
                .await
                .expect("audit")
                .items;
            if let Some(entry) = entries.into_iter().find(|entry| predicate(&entry.details)) {
                return entry;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    found.expect("événement d'audit attendu")
}

/// Envoi et récupération avec reprise après coupure, empreinte fausse, audit, C3.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn envoi_et_recuperation_reprennent_apres_coupure_sans_fichier_partiel() {
    let server = Server::start().await;
    let org = organisation(&server.db, Some("203.0.113.0/24")).await;
    let agent = RunningAgent::enroll(&server, &org).await;
    let machine = agent.machine(&server.db).await;
    let technician = server.token(&org.id, &random_id("usr"), "technician");
    let work = tempfile::tempdir().expect("répertoire du poste");
    let dir = std::fs::canonicalize(work.path()).expect("canonique");

    // Liste d'un répertoire du poste, par le canal de contrôle de l'agent.
    std::fs::write(dir.join("present.txt"), b"bonjour").expect("fichier");
    let (status, listing) = server
        .api(
            "GET",
            &format!(
                "/machines/{}/files?path={}",
                machine.id,
                text(&dir).replace('/', "%2F")
            ),
            &technician,
            TECH_IP,
            None,
        )
        .await;
    assert_eq!(status, 200, "{listing}");
    assert_eq!(listing["result"], "listing");
    assert_eq!(listing["path"], text(&dir));
    assert_eq!(listing["entries"][0]["name"], "present.txt");
    assert_eq!(listing["entries"][0]["size"], 7);

    // --- Envoi vers le poste, coupé au milieu.
    let data = content(3 * 1024 * 1024 + 123);
    let digest = digest_of(&data);
    let target = dir.join("pilote.zip");
    let transfer_id = uuid::Uuid::new_v4();
    let upload = |resume_from: u64| {
        json!({
            "direction": "to_agent",
            "path": text(&target),
            "size": data.len(),
            "sha256": hex::encode(digest.sha256),
            "transfer_id": transfer_id,
            "resume_from": resume_from,
        })
    };
    let mut leg = TransferLeg::open(&server, &org, &technician, &machine, upload(0)).await;
    assert_eq!(leg.ready().await, (0, data.len() as u64));
    leg.send(&data[..1024 * 1024]).await;
    // Le poste a commencé à écrire (le temporaire grossit) : la coupure arrive en plein transfert.
    part_written(&dir).await;
    assert!(!target.exists(), "rien de visible pendant le transfert");
    leg.hang_up().await;

    // Reprise **aussitôt**, comme la console, sous le même identifiant : l'exécution coupée est
    // supplantée (elle garde son temporaire, rend `interrupted`), puis l'agent annonce ce qu'il a
    // gardé et la suite arrive. Jamais `busy`, jamais un 404.
    let resume = upload(data.len() as u64);
    let mut leg = TransferLeg::open(&server, &org, &technician, &machine, resume).await;
    let (offset, size) = leg.ready().await;
    let interrupted = audited(&server.db, &org, "file.upload", |details| {
        details["status"] == "interrupted"
    })
    .await;
    assert_eq!(interrupted.details["path"], text(&target));
    assert!(!target.exists(), "jamais de fichier partiel à la cible");
    assert_eq!(parts(&dir), 1, "le temporaire est gardé pour la reprise");
    assert_eq!(size, data.len() as u64);
    assert!(offset > 0 && offset <= 1024 * 1024, "reprise à {offset}");
    leg.send(&data[usize::try_from(offset).expect("décalage")..])
        .await;
    match leg.control().await {
        FilesControl::Done { path, digest: got } => {
            assert_eq!(path, text(&target));
            assert_eq!(got, digest);
        }
        other => panic!("fin attendue, reçu {other:?}"),
    }
    assert_eq!(std::fs::read(&target).expect("cible"), data);
    assert_eq!(parts(&dir), 0, "aucun temporaire ne reste");
    let completed = audited(&server.db, &org, "file.upload", |details| {
        details["status"] == "completed"
    })
    .await;
    assert_eq!(completed.details["sha256"], hex::encode(digest.sha256));
    assert_eq!(completed.details["size"], data.len());
    assert_eq!(completed.details["transfer_id"], transfer_id.to_string());
    assert!(completed.details["duration_ms"].is_u64());

    // --- Empreinte fausse : refusée, ni fichier ni temporaire.
    let wrong = dir.join("faux.bin");
    let mut bad = digest.sha256;
    bad[0] ^= 0xff;
    let mut leg = TransferLeg::open(
        &server,
        &org,
        &technician,
        &machine,
        json!({
            "direction": "to_agent",
            "path": text(&wrong),
            "size": data.len(),
            "sha256": hex::encode(bad),
        }),
    )
    .await;
    leg.ready().await;
    leg.send(&data).await;
    match leg.control().await {
        FilesControl::Failed { error } => assert_eq!(error.code, FilesErrorCode::Integrity),
        other => panic!("échec attendu, reçu {other:?}"),
    }
    assert!(!wrong.exists());
    assert_eq!(parts(&dir), 0);
    audited(&server.db, &org, "file.upload", |details| {
        details["status"] == "integrity_error"
    })
    .await;

    // --- Récupération depuis le poste, coupée puis reprise à un décalage.
    let source = dir.join("journal.log");
    let log = content(2 * 1024 * 1024 + 7);
    std::fs::write(&source, &log).expect("source");
    let mut leg = TransferLeg::open(
        &server,
        &org,
        &technician,
        &machine,
        json!({ "direction": "from_agent", "path": text(&source) }),
    )
    .await;
    assert_eq!(leg.ready().await, (0, log.len() as u64));
    let (first, end) = leg.receive(300_000).await;
    assert!(end.is_none());
    assert_eq!(first, log[..first.len()]);
    leg.hang_up().await;
    // Le fichier (2 Mio) tient dans la file sans perte du relais (64 trames de 256 Kio) : l'agent a
    // pu tout y mettre avant la coupure et se dire `completed`. La reprise au décalage reçu par le
    // navigateur vaut dans les deux cas (une coupure côté agent est éprouvée par l'envoi).
    audited(&server.db, &org, "file.download", |details| {
        details["status"] == "interrupted" || details["status"] == "completed"
    })
    .await;

    let mut leg = TransferLeg::open(
        &server,
        &org,
        &technician,
        &machine,
        json!({
            "direction": "from_agent",
            "path": text(&source),
            "resume_from": first.len(),
        }),
    )
    .await;
    assert_eq!(leg.ready().await, (first.len() as u64, log.len() as u64));
    let (rest, end) = leg.receive(usize::MAX).await;
    let resumed_at = first.len();
    let mut assembled = first;
    assembled.extend_from_slice(&rest);
    assert_eq!(assembled, log);
    match end {
        Some(FilesControl::Done { digest: got, .. }) => {
            assert_eq!(got, digest_of(&assembled), "empreinte du fichier entier");
        }
        other => panic!("fin attendue, reçu {other:?}"),
    }
    audited(&server.db, &org, "file.download", |details| {
        details["status"] == "completed"
            && details["resume_from"] == resumed_at
            && details["sha256"] == hex::encode(digest_of(&log).sha256)
    })
    .await;

    // --- C3 : une autre organisation ne voit pas la machine.
    let other = organisation(&server.db, Some("203.0.113.0/24")).await;
    let intruder = server.token(&other.id, &random_id("usr"), "owner");
    let (status, _) = server
        .api(
            "POST",
            &format!("/machines/{}/file-transfers", machine.id),
            &intruder,
            TECH_IP,
            Some(json!({ "direction": "from_agent", "path": text(&source) })),
        )
        .await;
    assert_eq!(status, 404);
    let (status, _) = server
        .api(
            "GET",
            &format!("/machines/{}/files", machine.id),
            &intruder,
            TECH_IP,
            None,
        )
        .await;
    assert_eq!(status, 404);

    agent.stop().await;
    server.stop().await;
}

/// #288 : l'utilisateur du poste met fin à un envoi. La console reçoit un échec au motif distinct
/// (elle ne reprend pas), rien ne reste sur le poste, et la reprise du même transfert est refusée.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_fin_par_l_utilisateur_du_poste_est_definitive() {
    let server = Server::start().await;
    let org = organisation(&server.db, Some("203.0.113.0/24")).await;
    let agent = RunningAgent::enroll(&server, &org).await;
    let machine = agent.machine(&server.db).await;
    let technician = server.token(&org.id, &random_id("usr"), "technician");
    let work = tempfile::tempdir().expect("répertoire du poste");
    let dir = std::fs::canonicalize(work.path()).expect("canonique");
    let data = content(2 * 1024 * 1024);
    let target = dir.join("refuse.bin");
    let transfer_id = uuid::Uuid::new_v4();
    let upload = |resume_from: usize| {
        json!({
            "direction": "to_agent",
            "path": text(&target),
            "size": data.len(),
            "sha256": hex::encode(digest_of(&data).sha256),
            "transfer_id": transfer_id,
            "resume_from": resume_from,
        })
    };

    let mut leg = TransferLeg::open(&server, &org, &technician, &machine, upload(0)).await;
    leg.ready().await;
    leg.send(&data[..1024 * 1024]).await;
    // Des octets sont sur le disque : une simple coupure les garderait.
    part_written(&dir).await;
    let session = agent.activity.sessions()[0].session_id;
    assert!(agent.activity.close_by_user(session));
    match leg.control().await {
        FilesControl::Failed { error } => assert_eq!(error.code, FilesErrorCode::CancelledByUser),
        other => panic!("échec attendu, reçu {other:?}"),
    }
    assert_eq!(parts(&dir), 0, "aucun fichier partiel");
    let ended = audited(&server.db, &org, "file.upload", |details| {
        details["status"] == "failed"
    })
    .await;
    assert_eq!(ended.details["error_code"], "cancelled_by_user");

    // Une console qui reprendrait quand même.
    let mut leg = TransferLeg::open(&server, &org, &technician, &machine, upload(data.len())).await;
    match leg.control().await {
        FilesControl::Failed { error } => assert_eq!(error.code, FilesErrorCode::CancelledByUser),
        other => panic!("refus attendu, reçu {other:?}"),
    }
    assert!(!target.exists());
    assert_eq!(parts(&dir), 0);

    agent.stop().await;
    server.stop().await;
}
