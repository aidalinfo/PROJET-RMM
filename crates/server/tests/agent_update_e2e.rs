//! Auto-mise à jour des agents de bout en bout (CDC §4.3 mécanisme 7, S6, annexe C.5 ; ADR 0007) :
//! le **vrai binaire** (`rmm_server::run` : passerelle, planificateur, dépôt des binaires sur
//! l'écouteur agents, API) et le **vrai agent** (`rmm_agent::Agent`, plateforme Linux, auto-mise à
//! jour réelle : téléchargement épinglé, vérification, période d'essai d'un vrai processus enfant,
//! bascule par renommage sur un système de fichiers temporaire).
//!
//! Le « nouveau binaire » publié est un script : il joue le nouvel agent en période d'essai (écrit
//! le témoin, ou plante). Après la bascule, le nouvel agent est un second `Agent` qui annonce la
//! version cible ([`Updater`] de version cible), comme le ferait le binaire redémarré.
//!
//! Cinq cas, sur une machine chacun (S6, ADR 0044). L'agent exige une signature, sauf au cas 5 :
//! 1. mise à jour réussie : `verified`, bascule, reconnexion en nouvelle version → `succeeded`,
//!    campagne close ;
//! 2. binaire altéré dans le dépôt → `rejected` par l'agent, ancien binaire intact ;
//! 3. nouvelle version qui ne se connecte pas (plante au démarrage) → `rolled_back` rapporté par
//!    l'ancien agent, campagne **arrêtée** par le seuil d'échecs ;
//! 4. ordre sans signature (serveur antérieur, ou version publiée sans elle) → `rejected`, agent
//!    intact et toujours connecté ;
//! 5. agent sans vérification (parc installé avant l'ADR 0044) → version signée installée.
//!
//! Marqué `#[ignore]` : exécuté dans le job `rust-db` (`cargo test -p rmm-server -- --ignored`) ;
//! sans `DATABASE_URL`, il échoue (jamais de réussite à vide).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use rmm_agent::download::Downloader;
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::tls::PinnedConnector;
use rmm_agent::update::probation::UnixLauncher;
use rmm_agent::update::switch::UnixSwitch;
use rmm_agent::update::{FsOps, RealFs, SignaturePolicy, UpdateKeys, Updater, UpdaterConfig};
use rmm_agent::{AGENT_VERSION, Agent, AgentConfig, AgentEvent, FileKeyStore, RestartFlag};
use rmm_protocol::ids::AgentId;
use rmm_server::config::AppConfig;
use rmm_server_core::repo::enrollment::{AgentLookup, NewEnrollmentToken};
use rmm_server_core::repo::groups::ConsentMode;
use rmm_server_core::store::PackageStore;
use rmm_server_core::{Database, DatabaseConfig, MachineId, OrgId, OrgScope};
use rmm_server_gateway::{IdentityFiles, ServerIdentity};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Délai maximal de toute attente : au-delà, le test échoue au lieu de pendre.
const STEP: Duration = Duration::from_secs(30);
const ISSUER: &str = "https://console.rmm.test";
const AUDIENCE: &str = "rmm-server";
const CLIENT_IP: &str = "203.0.113.10";
const OLD_BINARY: &[u8] = b"#!/bin/sh\necho ancien agent\n";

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
    /// Clé de mise à jour jetable : ses signatures sont publiées, sa clé publique est dans l'agent.
    update_key: SigningKey,
    db: Database,
    packages_dir: PathBuf,
    shutdown: CancellationToken,
    handle: std::thread::JoinHandle<()>,
    _jwks: JoinHandle<()>,
    _data: tempfile::TempDir,
}

impl Server {
    async fn start() -> Self {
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
        getrandom::fill(&mut seed).expect("aléa");
        let update_key = SigningKey::from_bytes(&seed);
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
        let packages_dir = data.path().join("depot");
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
            ("RMM_PACKAGES_DIR", packages_dir.display().to_string()),
            ("RMM_AGENT_TLS_HOSTNAMES", "127.0.0.1".into()),
            ("RMM_AGENT_HEARTBEAT_SECS", "1".into()),
            ("RMM_SCHEDULER_TICK_SECS", "1".into()),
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
            update_key,
            db,
            packages_dir,
            shutdown,
            handle,
            _jwks: jwks_task,
            _data: data,
        };
        let ready = tokio::time::timeout(STEP, async {
            loop {
                if http(operator, "GET", "/readyz", None, None)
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

    /// Jeton Better Auth d'un membre de `org` ; `global` : rôle global (`admin` pour
    /// l'administrateur de l'instance).
    fn token(&self, org: &OrgId, role: &str, global: &str) -> String {
        let now = time::OffsetDateTime::now_utc().unix_timestamp();
        let user = random_id("user");
        let payload = json!({
            "sub": user,
            "email": format!("{user}@rmm.test"),
            "role": global,
            "org_id": org.as_str(),
            "org_role": role,
            "iss": ISSUER,
            "aud": AUDIENCE,
            "iat": now,
            "exp": now + 300,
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

    async fn api(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let body = body.map(|b| ("application/json", b.to_string().into_bytes()));
        let (status, body) = http(
            self.operator,
            method,
            &format!("/api/v1{path}"),
            Some(token),
            body,
        )
        .await
        .expect("requête HTTP");
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// Publie un binaire signé (administrateur de l'instance) ; rend la version publiée.
    async fn publish(&self, org: &OrgId, version: &str, binary: &[u8]) -> Value {
        let message = format!(
            "palmi-agent-update-v1\nversion={version}\nos=linux\narch={}\nsize={}\nsha256={}\n",
            std::env::consts::ARCH,
            binary.len(),
            hex::encode(Sha256::digest(binary))
        );
        let signature = self.update_key.sign(message.as_bytes());
        let signature = format!("&signature=v1:{}", hex::encode(signature.to_bytes()));
        self.publish_with(org, version, binary, &signature).await
    }

    async fn publish_with(
        &self,
        org: &OrgId,
        version: &str,
        binary: &[u8],
        signature: &str,
    ) -> Value {
        let token = self.token(org, "owner", "admin");
        let arch = match std::env::consts::ARCH {
            "aarch64" => "aarch64",
            _ => "x86_64",
        };
        let (status, body) = http(
            self.operator,
            "PUT",
            &format!(
                "/api/v1/agent-releases?version={version}&os_family=linux&arch={arch}\
                 &file_name=rmm-agent{signature}"
            ),
            Some(&token),
            Some(("application/octet-stream", binary.to_vec())),
        )
        .await
        .expect("publication");
        let json: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        assert_eq!(status, 201, "publication : {json}");
        json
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
/// Requête HTTP/1.1 brute vers l'écouteur opérateur, par le proxy de confiance.
async fn http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<(&str, Vec<u8>)>,
) -> std::io::Result<(u16, Vec<u8>)> {
    let mut stream = connect_from_proxy(addr).await?;
    let (content_type, body) = body.unwrap_or(("application/json", Vec::new()));
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: console\r\nConnection: close\r\n\
         Content-Type: {content_type}\r\nContent-Length: {}\r\nX-Forwarded-For: {CLIENT_IP}\r\n",
        body.len()
    );
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await?;
    stream.write_all(&body).await?;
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

// ---------------------------------------------------------------- agent

/// Agent installé : configuration, identité, et binaire de démarrage sur un système de fichiers
/// temporaire.
struct Install {
    dir: tempfile::TempDir,
    config_path: PathBuf,
    boot: PathBuf,
}

impl Install {
    async fn enroll(server: &Server, org: &OrgScope) -> Self {
        let group = server
            .db
            .create_group(org, "Postes", ConsentMode::None)
            .await
            .expect("groupe");
        let (_, secret) = server
            .db
            .create_enrollment_token(
                org,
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
        let config_path = dir.path().join("agent.toml");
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
        std::fs::write(&config_path, text).expect("configuration de l'agent");
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).expect("bin");
        let boot = bin.join("rmm-agent");
        std::fs::write(&boot, OLD_BINARY).expect("binaire");
        Self {
            dir,
            config_path,
            boot,
        }
    }

    /// Lance un agent réel qui se présente en `version` et exige une signature de mise à jour.
    fn start(&self, server: &Server, version: &str) -> Running {
        let public = hex::encode(server.update_key.verifying_key().to_bytes());
        let keys = UpdateKeys::parse(&format!("essai {public}")).expect("clés");
        self.start_with(server, version, SignaturePolicy::Required(keys))
    }

    fn start_with(&self, server: &Server, version: &str, signature: SignaturePolicy) -> Running {
        let config = AgentConfig::load(&self.config_path).expect("configuration");
        let connector = PinnedConnector::new(server.pin, STEP).expect("connecteur");
        let downloader =
            Downloader::new(connector, server.agent_url.clone()).with_read_timeout(STEP);
        let ops: Arc<dyn FsOps> = Arc::new(RealFs);
        let updater = Updater::new(UpdaterConfig {
            state_dir: self.dir.path().join("etat"),
            downloader: downloader.clone(),
            switch: Arc::new(UnixSwitch::new(self.boot.clone(), Arc::clone(&ops))),
            launcher: Arc::new(UnixLauncher),
            child_args: Vec::new(),
            current_version: version.into(),
            ops,
            signature,
        });
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_downloader(downloader);
        let mut agent = Agent::new(
            self.config_path.clone(),
            config,
            Arc::new(FileKeyStore::new(self.dir.path().join("etat"))),
            Arc::new(platform),
        )
        .expect("agent")
        .with_updater(updater);
        let events = agent.subscribe();
        let agent_id = agent.agent_id();
        let restart = agent.restart_flag();
        let shutdown = CancellationToken::new();
        let handle = tokio::spawn(agent.run(shutdown.clone()));
        Running {
            agent_id,
            events,
            restart,
            shutdown,
            handle,
        }
    }

    fn bin_files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.boot.parent().expect("parent"))
            .expect("liste")
            .map(|entry| {
                entry
                    .expect("entrée")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

struct Running {
    agent_id: AgentId,
    events: mpsc::UnboundedReceiver<AgentEvent>,
    restart: RestartFlag,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
}

impl Running {
    async fn wait_for(&mut self, what: &str, predicate: impl Fn(&AgentEvent) -> bool) {
        let found = tokio::time::timeout(STEP, async {
            while let Some(event) = self.events.recv().await {
                if let AgentEvent::ConnectFailed(error) = &event {
                    eprintln!("tentative de l'agent en échec : {error}");
                }
                if predicate(&event) {
                    return true;
                }
            }
            false
        })
        .await;
        assert!(matches!(found, Ok(true)), "{what}");
    }

    async fn machine(&self, db: &Database) -> MachineId {
        match db.lookup_agent(self.agent_id).await.expect("lecture") {
            AgentLookup::Active(session) | AgentLookup::Disabled(session) => session.machine.id,
            AgentLookup::Unknown => panic!("agent inconnu en base"),
        }
    }

    async fn stop(self) {
        self.shutdown.cancel();
        tokio::time::timeout(STEP, self.handle)
            .await
            .expect("arrêt de l'agent trop long")
            .expect("tâche de l'agent");
    }
}

fn connecting_binary(version: &str) -> Vec<u8> {
    format!("#!/bin/sh\nprintf {version} > \"$RMM_AGENT_PROBATION_MARKER\"\nexec sleep 300\n")
        .into_bytes()
}

const CRASHING_BINARY: &[u8] = b"#!/bin/sh\necho plantage >&2\nexit 3\n";

async fn campaign(server: &Server, org: &OrgId, version: &str, machine: MachineId) -> String {
    let (status, body) = server
        .api(
            "POST",
            "/agent-update-campaigns",
            &server.token(org, "admin", "user"),
            Some(json!({
                "name": format!("Mise à jour {version}"),
                "version": version,
                "machine_ids": [machine],
                "rollback_after_secs": 30,
            })),
        )
        .await;
    assert_eq!(status, 201, "campagne : {body}");
    assert_eq!(body["counts"]["pending"], 1, "{body}");
    body["id"].as_str().expect("id").to_owned()
}

/// Attend que la cible de la campagne atteigne `status` ; rend le détail de la campagne.
async fn wait_target(server: &Server, org: &OrgId, campaign: &str, status: &str) -> Value {
    let token = server.token(org, "viewer", "user");
    let mut last = Value::Null;
    let reached = tokio::time::timeout(STEP, async {
        loop {
            let (code, body) = server
                .api(
                    "GET",
                    &format!("/agent-update-campaigns/{campaign}"),
                    &token,
                    None,
                )
                .await;
            assert_eq!(code, 200, "{body}");
            if body["targets"][0]["status"] == status {
                return body;
            }
            last = body;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await;
    match reached {
        Ok(body) => body,
        Err(_) => panic!("cible jamais « {status} » ; dernier état : {last}"),
    }
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).expect("lecture")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_campagne_met_a_jour_refuse_un_binaire_altere_et_rapporte_un_retour_arriere() {
    let server = Server::start().await;
    let suffix = &uuid::Uuid::new_v4().simple().to_string()[..8];

    // --- 1. Mise à jour réussie.
    let org = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(org.clone(), "test");
    let install = Install::enroll(&server, &scope).await;
    let mut old = install.start(&server, AGENT_VERSION);
    old.wait_for("agent connecté", |e| {
        matches!(e, AgentEvent::Connected { .. })
    })
    .await;
    let machine = old.machine(&server.db).await;
    let new_version = format!("99.0.0-ok.{suffix}");
    let binary = connecting_binary(&new_version);
    let release = server.publish(&org, &new_version, &binary).await;
    assert_eq!(release["size_bytes"], binary.len());
    let id = campaign(&server, &org, &new_version, machine).await;
    // L'ancien agent télécharge, vérifie, fait l'essai (le script écrit le témoin) et bascule.
    old.wait_for("redémarrage demandé après la bascule", |e| {
        matches!(e, AgentEvent::RestartRequested)
    })
    .await;
    assert!(old.restart.is_requested());
    old.stop().await;
    assert_eq!(read(&install.boot), binary, "bascule faite");
    wait_target(&server, &org, &id, "verified").await;
    // Le nouvel agent démarre et se connecte en version cible : succès, campagne close.
    let mut new = install.start(&server, &new_version);
    new.wait_for("nouvel agent connecté", |e| {
        matches!(e, AgentEvent::Connected { .. })
    })
    .await;
    let done = wait_target(&server, &org, &id, "succeeded").await;
    assert_eq!(done["targets"][0]["current_version"], new_version);
    let mut completed = false;
    for _ in 0..50 {
        let (_, body) = server
            .api(
                "GET",
                &format!("/agent-update-campaigns/{id}"),
                &server.token(&org, "viewer", "user"),
                None,
            )
            .await;
        if body["campaign"]["status"] == "completed" {
            completed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(completed, "campagne close après le succès");
    new.stop().await;
    assert_eq!(
        install.bin_files(),
        ["rmm-agent"],
        "ancien binaire supprimé"
    );

    // --- 2. Binaire altéré dans le dépôt : refusé par l'agent, ancien binaire intact.
    let org = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(org.clone(), "test");
    let install = Install::enroll(&server, &scope).await;
    let mut agent = install.start(&server, AGENT_VERSION);
    agent
        .wait_for("agent connecté", |e| {
            matches!(e, AgentEvent::Connected { .. })
        })
        .await;
    let machine = agent.machine(&server.db).await;
    let version = format!("99.0.0-altere.{suffix}");
    let binary = connecting_binary(&version);
    let release = server.publish(&org, &version, &binary).await;
    let sha256: [u8; 32] = hex::decode(release["sha256"].as_str().expect("sha256"))
        .expect("hex")
        .try_into()
        .expect("32 octets");
    // Même taille, contenu altéré : seul l'agent peut s'en apercevoir (empreinte).
    let stored = PackageStore::open(&server.packages_dir)
        .expect("dépôt")
        .path_of(&sha256);
    let mut altered = binary.clone();
    altered[12] ^= 0x01;
    std::fs::write(&stored, &altered).expect("altération");
    let id = campaign(&server, &org, &version, machine).await;
    let refused = wait_target(&server, &org, &id, "rejected").await;
    let reason = refused["targets"][0]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains("SHA-256"), "{refused}");
    assert_eq!(read(&install.boot), OLD_BINARY, "ancien binaire intact");
    assert_eq!(install.bin_files(), ["rmm-agent"], "candidat supprimé");
    assert!(!agent.restart.is_requested());
    agent.stop().await;

    // --- 3. Nouvelle version qui ne se connecte pas : retour arrière rapporté, campagne arrêtée.
    let org = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(org.clone(), "test");
    let install = Install::enroll(&server, &scope).await;
    let mut agent = install.start(&server, AGENT_VERSION);
    agent
        .wait_for("agent connecté", |e| {
            matches!(e, AgentEvent::Connected { .. })
        })
        .await;
    let machine = agent.machine(&server.db).await;
    let version = format!("99.0.0-plante.{suffix}");
    server.publish(&org, &version, CRASHING_BINARY).await;
    let id = campaign(&server, &org, &version, machine).await;
    let back = wait_target(&server, &org, &id, "rolled_back").await;
    let reason = back["targets"][0]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains("arrêté"), "{back}");
    assert_eq!(read(&install.boot), OLD_BINARY, "ancien binaire en place");
    assert!(!agent.restart.is_requested(), "l'ancien agent continue");
    let mut stopped = false;
    for _ in 0..50 {
        let (_, body) = server
            .api(
                "GET",
                &format!("/agent-update-campaigns/{id}"),
                &server.token(&org, "viewer", "user"),
                None,
            )
            .await;
        if body["campaign"]["status"] == "stopped" {
            assert!(
                body["campaign"]["stop_reason"]
                    .as_str()
                    .is_some_and(|r| r.contains("seuil")),
                "{body}"
            );
            stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert!(stopped, "campagne arrêtée par le seuil d'échecs");
    agent.stop().await;

    // --- 4. Ordre sans signature : refusé avant téléchargement, l'agent reste connecté.
    let org = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(org.clone(), "test");
    let install = Install::enroll(&server, &scope).await;
    let mut agent = install.start(&server, AGENT_VERSION);
    agent
        .wait_for("agent connecté", |e| {
            matches!(e, AgentEvent::Connected { .. })
        })
        .await;
    let machine = agent.machine(&server.db).await;
    let version = format!("99.0.0-nue.{suffix}");
    let binary = connecting_binary(&version);
    server.publish_with(&org, &version, &binary, "").await;
    let id = campaign(&server, &org, &version, machine).await;
    let refused = wait_target(&server, &org, &id, "rejected").await;
    let reason = refused["targets"][0]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains("signature"), "{refused}");
    assert_eq!(read(&install.boot), OLD_BINARY, "ancien binaire intact");
    assert_eq!(install.bin_files(), ["rmm-agent"], "aucun candidat");
    assert!(!agent.restart.is_requested(), "l'agent continue");
    // Le même agent accepte ensuite une version signée : rien n'est resté bloqué.
    let version = format!("99.0.0-signee.{suffix}");
    let binary = connecting_binary(&version);
    server.publish(&org, &version, &binary).await;
    campaign(&server, &org, &version, machine).await;
    agent
        .wait_for("redémarrage demandé après la bascule", |e| {
            matches!(e, AgentEvent::RestartRequested)
        })
        .await;
    agent.stop().await;
    assert_eq!(read(&install.boot), binary, "bascule faite");

    // --- 5. Agent sans vérification : le champ ajouté à l'ordre ne change rien pour lui.
    let org = OrgId::new(random_id("org")).expect("org");
    let scope = OrgScope::system_for(org.clone(), "test");
    let install = Install::enroll(&server, &scope).await;
    let mut agent = install.start_with(&server, AGENT_VERSION, SignaturePolicy::Disabled);
    agent
        .wait_for("agent connecté", |e| {
            matches!(e, AgentEvent::Connected { .. })
        })
        .await;
    let machine = agent.machine(&server.db).await;
    let version = format!("99.0.0-ancien.{suffix}");
    let binary = connecting_binary(&version);
    server.publish(&org, &version, &binary).await;
    campaign(&server, &org, &version, machine).await;
    agent
        .wait_for("redémarrage demandé après la bascule", |e| {
            matches!(e, AgentEvent::RestartRequested)
        })
        .await;
    agent.stop().await;
    assert_eq!(read(&install.boot), binary, "bascule faite");

    server.stop().await;
}
