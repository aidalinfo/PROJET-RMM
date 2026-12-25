//! Outils communs aux tests HTTP de l'API.
//!
//! Les tests qui touchent PostgreSQL sont `#[ignore = "…"]` : compilés et vérifiés par clippy dans le
//! job `rust`, **exécutés** dans le job `rust-db` (`cargo test -p rmm-server-api -- --ignored`). Sans
//! `DATABASE_URL`, ils échouent : jamais de réussite à vide. Chaque test crée ses propres
//! organisations (identifiants aléatoires).
//!
//! - Jetons : signés par une clé Ed25519 de test, vérifiés par le vrai `JwksVerifier` contre un
//!   `StaticJwks` (Better Auth lui-même est éprouvé ailleurs : ADR 0002).
//! - Agents : [`FakeHub`], passerelle en mémoire (agents en ligne, ordres reçus, pages de journal,
//!   messages diffusés).
#![allow(dead_code)]

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer, SigningKey};
use http_body_util::BodyExt;
use rmm_protocol::eventlog::{EventCursor, EventLevel, EventLogPage, EventRecord, MAX_PAGE_SIZE};
use rmm_protocol::handshake::{AgentInfo, Arch, OsFamily};
use rmm_protocol::ids::AgentId;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentError, AgentMessage, ServerMessage};
use rmm_protocol::package::WindowsUpdate;
use rmm_server_api::{ApiConfig, ApiState, McpConfig, PackageRepository};
use rmm_server_auth::{JwksVerifier, StaticJwks, VerifierConfig};
use rmm_server_core::hub::ReplyFuture;
use rmm_server_core::ip::TrustedProxies;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::{ConsentMode, MachineGroup};
use rmm_server_core::repo::machines::{Machine, MachineStatus};
use rmm_server_core::store::PackageStore;
use rmm_server_core::{
    AgentEvent, AgentHub, Database, DatabaseConfig, DispatchError, HostingMode, OrgId, OrgScope,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::broadcast;
use tower::ServiceExt as _;
use uuid::Uuid;

pub const DB: &str = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)";
pub const ISS: &str = "https://console.rmm.test";
pub const AUD: &str = "rmm-server";
/// Ressource MCP (audience des jetons d'accès OAuth) et hôte admis sur `/mcp`.
pub const MCP_RESOURCE: &str = "https://console.rmm.test/mcp";
pub const MCP_HOST: &str = "console.rmm.test";
/// Document de la ressource protégée cité par `WWW-Authenticate`.
pub const MCP_METADATA: &str = "https://console.rmm.test/.well-known/oauth-protected-resource/mcp";
/// Client OAuth des jetons MCP de test.
pub const MCP_CLIENT: &str = "client-de-test";
/// Révision du protocole MCP sans état.
pub const MCP_VERSION: &str = "2026-07-28";
/// IP des requêtes de test (pair TCP direct).
pub const PEER: &str = "203.0.113.10";
/// Proxy inverse déclaré de confiance dans [`app_with_proxy`].
pub const PROXY: &str = "10.0.0.10";
/// Taille maximale d'un fichier de paquet dans les tests.
pub const MAX_PACKAGE_FILE: u64 = 64 * 1024;
/// Quota du dépôt de paquets par organisation dans les tests.
pub const PACKAGE_QUOTA: u64 = 100 * 1024;

pub async fn database() -> Database {
    let url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL absent : ces tests tournent dans le job rust-db (services: [postgres])",
    );
    let config = DatabaseConfig::new(url, 5).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

/// Inscrit l'organisation à la facturation (ce que fera la console), depuis avant-hier.
pub async fn bill_organization(org: &OrgId) {
    billing_sql(
        "INSERT INTO rmm.organization_billing (organization_id, status, created_at, updated_by) \
         VALUES ($1, 'active', now() - interval '2 days', 'system:test')",
        org,
    )
    .await;
}

/// Exécute une instruction dont `$1` est l'organisation.
pub async fn billing_sql(statement: &str, org: &OrgId) {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    sqlx::query(statement)
        .bind(org.as_str())
        .execute(&pool)
        .await
        .expect("facturation de test");
}

pub fn ip(text: &str) -> IpAddr {
    text.parse().expect("adresse de test")
}

pub fn random_org() -> OrgId {
    OrgId::new(format!("org{}", Uuid::new_v4().simple())).expect("org")
}

pub fn random_user() -> String {
    format!("usr{}", Uuid::new_v4().simple())
}

pub fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    key
}

// ---------------------------------------------------------------- passerelle simulée

/// Action intercalée par [`FakeHub::at_presence_check`].
type PresenceAction = Box<dyn FnOnce() + Send>;

/// Passerelle des agents en mémoire.
pub struct FakeHub {
    online: Mutex<HashSet<AgentId>>,
    sent: Mutex<Vec<(AgentId, ServerMessage)>>,
    records: Mutex<Vec<EventRecord>>,
    updates: Mutex<Vec<WindowsUpdate>>,
    disconnected: Mutex<Vec<AgentId>>,
    /// Erreur rendue par les agents à une lecture de journal, à la place d'une page.
    event_log_error: Mutex<Option<AgentError>>,
    updates_error: Mutex<Option<DispatchError>>,
    /// Agent qui ne joue pas le jeu à la lecture d'un journal (#114), à la place du journal servi.
    rogue_event_log: Mutex<Option<RogueEventLog>>,
    /// Action jouée une fois, à la `n`-ième vérification de présence d'un agent.
    on_presence: Mutex<Option<(usize, PresenceAction)>>,
    tx: broadcast::Sender<AgentEvent>,
}

impl FakeHub {
    pub fn new() -> Arc<Self> {
        let (tx, _) = broadcast::channel(256);
        Arc::new(Self {
            online: Mutex::new(HashSet::new()),
            sent: Mutex::new(Vec::new()),
            records: Mutex::new(Vec::new()),
            updates: Mutex::new(Vec::new()),
            disconnected: Mutex::new(Vec::new()),
            event_log_error: Mutex::new(None),
            updates_error: Mutex::new(None),
            rogue_event_log: Mutex::new(None),
            on_presence: Mutex::new(None),
            tx,
        })
    }

    /// Correctifs en attente rapportés par tous les agents (`ListWindowsUpdates`).
    pub fn set_windows_updates(&self, updates: Vec<WindowsUpdate>) {
        *self.updates.lock().expect("verrou") = updates;
    }

    pub fn set_online(&self, agent: AgentId, online: bool) {
        let mut set = self.online.lock().expect("verrou");
        if online {
            set.insert(agent);
        } else {
            set.remove(&agent);
        }
    }

    /// Joue `action` à la `nth` vérification de présence (à partir de 1) qui suit, avant sa réponse :
    /// intercale de façon déterministe un événement au milieu d'une requête.
    pub fn at_presence_check(&self, nth: usize, action: impl FnOnce() + Send + 'static) {
        *self.on_presence.lock().expect("verrou") = Some((nth, Box::new(action)));
    }

    /// Ordres reçus par l'agent, dans l'ordre.
    pub fn sent_to(&self, agent: &AgentId) -> Vec<ServerMessage> {
        self.sent
            .lock()
            .expect("verrou")
            .iter()
            .filter(|(to, _)| to == agent)
            .map(|(_, message)| message.clone())
            .collect()
    }

    pub fn sent_count(&self) -> usize {
        self.sent.lock().expect("verrou").len()
    }

    /// Agents dont la session a été coupée ([`AgentHub::disconnect`]), dans l'ordre.
    pub fn disconnected(&self) -> Vec<AgentId> {
        self.disconnected.lock().expect("verrou").clone()
    }

    /// Les agents répondent `error` à toute lecture de journal (journal désactivé…).
    pub fn set_windows_updates_error(&self, error: Option<DispatchError>) {
        *self.updates_error.lock().expect("verrou") = error;
    }

    pub fn set_event_log_error(&self, error: Option<AgentError>) {
        *self.event_log_error.lock().expect("verrou") = error;
    }

    /// Les agents servent des pages fabriquées (#114) au lieu du journal de `set_event_records`.
    pub fn set_rogue_event_log(&self, rogue: Option<RogueEventLog>) {
        *self.rogue_event_log.lock().expect("verrou") = rogue;
    }

    /// Journal servi par tous les agents, trié du plus récent au plus ancien.
    pub fn set_event_records(&self, mut records: Vec<EventRecord>) {
        records.sort_by_key(|r| std::cmp::Reverse(r.record_id));
        *self.records.lock().expect("verrou") = records;
    }

    /// Diffuse un message d'agent à tous les abonnés.
    pub fn emit(&self, event: AgentEvent) {
        self.tx.send(event).expect("au moins un abonné au flux");
    }

    fn page(&self, page_size: u32, cursor: Option<EventCursor>) -> EventLogPage {
        let size = page_size.clamp(1, MAX_PAGE_SIZE) as usize;
        let records = self.records.lock().expect("verrou");
        let after: Vec<&EventRecord> = records
            .iter()
            .filter(|r| cursor.is_none_or(|c| r.record_id < c.before_record_id))
            .collect();
        let page: Vec<EventRecord> = after.iter().take(size).map(|r| (*r).clone()).collect();
        let next_cursor = (after.len() > size).then(|| EventCursor {
            before_record_id: page.last().map_or(0, |r| r.record_id),
        });
        EventLogPage {
            records: page,
            next_cursor,
            page_size: u32::try_from(size).unwrap_or(MAX_PAGE_SIZE),
        }
    }
}

impl AgentHub for FakeHub {
    fn is_online(&self, agent: &AgentId) -> bool {
        let action = {
            let mut slot = self.on_presence.lock().expect("verrou");
            match slot.take() {
                Some((nth, action)) if nth <= 1 => Some(action),
                Some((nth, action)) => {
                    *slot = Some((nth - 1, action));
                    None
                }
                None => None,
            }
        };
        // Verrou rendu : l'action peut elle-même interroger la passerelle.
        if let Some(action) = action {
            action();
        }
        self.online.lock().expect("verrou").contains(agent)
    }

    fn send(&self, agent: &AgentId, message: ServerMessage) -> Result<(), DispatchError> {
        if !self.is_online(agent) {
            return Err(DispatchError::Offline);
        }
        self.sent.lock().expect("verrou").push((*agent, message));
        Ok(())
    }

    fn request(
        &self,
        agent: &AgentId,
        message: ServerMessage,
        timeout: Duration,
    ) -> ReplyFuture<'_> {
        let agent = *agent;
        Box::pin(async move {
            if !self.is_online(&agent) {
                return Err(DispatchError::Offline);
            }
            self.sent
                .lock()
                .expect("verrou")
                .push((agent, message.clone()));
            match message {
                ServerMessage::EventLogQuery { request_id, query } => {
                    if let Some(error) = self.event_log_error.lock().expect("verrou").clone() {
                        return Err(DispatchError::Agent(error));
                    }
                    let rogue = self.rogue_event_log.lock().expect("verrou").clone();
                    if let Some(rogue) = rogue {
                        if let Some(gate) = &rogue.gate {
                            // Sans égard pour `timeout` : seul le test décide de la réponse.
                            gate.pass().await;
                            return Ok(AgentMessage::EventLogPage {
                                request_id,
                                page: rogue.page(query.cursor),
                            });
                        }
                        // Comme le hub réel : au-delà du délai donné, la requête expire.
                        if rogue.delay > timeout {
                            tokio::time::sleep(timeout).await;
                            return Err(DispatchError::Timeout);
                        }
                        tokio::time::sleep(rogue.delay).await;
                        return Ok(AgentMessage::EventLogPage {
                            request_id,
                            page: rogue.page(query.cursor),
                        });
                    }
                    Ok(AgentMessage::EventLogPage {
                        request_id,
                        page: self.page(query.page_size, query.cursor),
                    })
                }
                ServerMessage::ListWindowsUpdates { request_id } => {
                    if let Some(error) = self.updates_error.lock().expect("verrou").clone() {
                        return Err(error);
                    }
                    Ok(AgentMessage::WindowsUpdates {
                        request_id,
                        updates: self.updates.lock().expect("verrou").clone(),
                    })
                }
                // L'agent agit, mais sa réponse tarde (le client peut abandonner entre-temps).
                ServerMessage::FilesRequest {
                    request_id,
                    request,
                    ..
                } if slow_files_request(&request) => {
                    tokio::time::sleep(SLOW_FILES_REPLY).await;
                    Ok(AgentMessage::FilesResponse {
                        request_id,
                        response: fake_files_response(request),
                    })
                }
                // L'agent agit peut-être, mais sa réponse n'arrive pas dans le délai.
                ServerMessage::FilesRequest { request, .. } if mute_files_request(&request) => {
                    Err(DispatchError::Timeout)
                }
                ServerMessage::FilesRequest {
                    request_id,
                    request,
                    ..
                } => Ok(AgentMessage::FilesResponse {
                    request_id,
                    response: fake_files_response(request),
                }),
                _ => Err(DispatchError::NotARequest),
            }
        })
    }

    fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.tx.subscribe()
    }

    fn disconnect(&self, agent: &AgentId) -> bool {
        self.disconnected.lock().expect("verrou").push(*agent);
        self.is_online(agent)
    }
}

/// Volume maximal d'un export dans les tests (#114) : bien au-delà des journaux semés, petit devant
/// celui d'un agent qui gonfle ses pages.
pub const EXPORT_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Durée maximale d'un export dans les tests (#114).
pub const EXPORT_TIMEOUT: Duration = Duration::from_secs(2);
/// Exports de journal simultanés au plus par organisation, et pour l'instance, de l'API de test (#303).
pub const EXPORT_MAX_PER_ORG: usize = 2;
pub const EXPORT_MAX_CONCURRENT: usize = 3;

/// Bornes des dépôts de fichiers de paquets en cours de l'API de test (#281).
pub const UPLOAD_LIMITS: rmm_server_api::UploadLimits = rmm_server_api::UploadLimits {
    per_org: 2,
    total: 3,
    idle_timeout: Duration::from_millis(500),
    max_duration: Duration::from_secs(5),
};

/// Agent simulé qui ne joue pas le jeu à la lecture d'un journal (#114). Chaque page porte
/// `records` événements dont le XML pèse `raw_xml_bytes` octets, arrive après `delay`, et annonce un
/// curseur suivant : toujours le même si `same_cursor`, sinon un de moins que le curseur reçu
/// (la lecture n'a donc pas de fin). Avec une `gate`, la page attend l'ouverture de la barrière par le
/// test, et `delay` est ignoré.
#[derive(Debug, Clone)]
pub struct RogueEventLog {
    pub records: usize,
    pub raw_xml_bytes: usize,
    pub same_cursor: bool,
    pub delay: Duration,
    pub gate: Option<Arc<ReplyGate>>,
}

impl Default for RogueEventLog {
    fn default() -> Self {
        Self {
            records: 1,
            raw_xml_bytes: 16,
            same_cursor: false,
            delay: Duration::ZERO,
            gate: None,
        }
    }
}

/// Barrière des réponses de l'agent simulé : compte les requêtes arrivées chez l'agent et retient
/// leurs réponses jusqu'à [`open`](Self::open). Un test ordonne ainsi des requêtes simultanées sur des
/// faits (« deux requêtes sont chez l'agent ») et non sur des délais.
#[derive(Debug)]
pub struct ReplyGate {
    arrived: tokio::sync::watch::Sender<usize>,
    opened: tokio::sync::watch::Sender<bool>,
}

impl ReplyGate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            arrived: tokio::sync::watch::Sender::new(0),
            opened: tokio::sync::watch::Sender::new(false),
        })
    }

    /// Attend que `count` requêtes au total soient arrivées chez l'agent.
    pub async fn arrivals(&self, count: usize) {
        self.arrived
            .subscribe()
            .wait_for(|arrived| *arrived >= count)
            .await
            .expect("barrière vivante");
    }

    /// Laisse partir les réponses retenues et les suivantes.
    pub fn open(&self) {
        self.opened.send_replace(true);
    }

    async fn pass(&self) {
        self.arrived.send_modify(|arrived| *arrived += 1);
        self.opened
            .subscribe()
            .wait_for(|opened| *opened)
            .await
            .expect("barrière vivante");
    }
}

impl RogueEventLog {
    const FIRST_CURSOR: u64 = 1_000_000_000;

    fn page(&self, cursor: Option<EventCursor>) -> EventLogPage {
        let next = match cursor {
            Some(_) if self.same_cursor => Self::FIRST_CURSOR,
            Some(c) => c.before_record_id.saturating_sub(1),
            None => Self::FIRST_CURSOR,
        };
        let records = (0..self.records)
            .map(|_| EventRecord {
                raw_xml: "x".repeat(self.raw_xml_bytes),
                ..event_record(next, EventLevel::Information, "fabriqué")
            })
            .collect();
        EventLogPage {
            records,
            next_cursor: Some(EventCursor {
                before_record_id: next,
            }),
            page_size: u32::try_from(self.records).unwrap_or(u32::MAX),
        }
    }
}

/// Délai de réponse de l'agent simulé pour une opération sous `C:\\Lent`.
pub const SLOW_FILES_REPLY: Duration = Duration::from_millis(1_500);

/// Création ou suppression sous `C:\\Lent` : l'agent simulé répond après [`SLOW_FILES_REPLY`].
fn slow_files_request(request: &rmm_protocol::files::FilesRequest) -> bool {
    use rmm_protocol::files::FilesRequest;
    matches!(
        request,
        FilesRequest::CreateDirectory { path } | FilesRequest::Delete { path }
            if path.starts_with(r"C:\Lent")
    )
}

/// Création ou suppression sous `C:\\Muet` : l'agent simulé ne répond pas dans le délai.
fn mute_files_request(request: &rmm_protocol::files::FilesRequest) -> bool {
    use rmm_protocol::files::FilesRequest;
    matches!(
        request,
        FilesRequest::CreateDirectory { path } | FilesRequest::Delete { path }
            if path.starts_with(r"C:\Muet")
    )
}

/// Réponse de l'agent simulé aux opérations de fichiers : un répertoire `C:\\Temp` avec un fichier,
/// création et suppression acceptées, `C:\\Refus` refusé.
fn fake_files_response(
    request: rmm_protocol::files::FilesRequest,
) -> rmm_protocol::files::FilesResponse {
    use rmm_protocol::files::{
        DirectoryListing, EntryKind, FileEntry, FilesError, FilesErrorCode, FilesRequest,
        FilesResponse,
    };
    match request {
        FilesRequest::List { path } => FilesResponse::Listing(DirectoryListing {
            parent: path.as_ref().map(|_| r"C:\".to_owned()),
            entries: vec![FileEntry {
                name: "setup.msi".into(),
                path: r"C:\Temp\setup.msi".into(),
                kind: EntryKind::File,
                size: Some(42),
                modified: Some(OffsetDateTime::UNIX_EPOCH),
            }],
            path,
            truncated: false,
            skipped: 0,
        }),
        FilesRequest::CreateDirectory { path } | FilesRequest::Delete { path }
            if path.starts_with(r"C:\Refus") =>
        {
            FilesResponse::Failed(FilesError::new(
                FilesErrorCode::AccessDenied,
                "accès refusé",
            ))
        }
        FilesRequest::CreateDirectory { path } => FilesResponse::Created { path },
        FilesRequest::Delete { path } => FilesResponse::Deleted { path },
    }
}

pub fn event_record(record_id: u64, level: EventLevel, message: &str) -> EventRecord {
    EventRecord {
        record_id,
        log: "System".into(),
        provider: "Service Control Manager".into(),
        event_id: 7036,
        level,
        time_created: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(record_id as i64),
        computer: "PC-01".into(),
        user_sid: None,
        task: None,
        keywords: None,
        message: Some(message.into()),
        raw_xml: format!(
            "<Event><System><EventRecordID>{record_id}</EventRecordID></System></Event>"
        ),
        reduced: false,
        time_unknown: false,
    }
}

// ---------------------------------------------------------------- application

pub struct TestApp {
    pub router: Router,
    /// Serveur MCP (`POST /mcp`), sur la même base et la même passerelle simulée.
    pub mcp: Router,
    pub db: Database,
    pub hub: Arc<FakeHub>,
    /// Relais de l'API (sessions de terminal ouvertes directement par les tests).
    pub relay: rmm_server_api::relay::Relay,
    /// Dépôt des fichiers de paquets (répertoire temporaire propre à l'application de test).
    pub store: PackageStore,
    key: SigningKey,
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Resp {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| {
            panic!(
                "corps JSON attendu ({}) : {}",
                self.status,
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }

    #[track_caller]
    pub fn expect(&self, status: StatusCode) -> &Self {
        assert_eq!(self.status, status, "corps : {}", self.text());
        self
    }
}

/// Mode hébergé : la seule route qui en dépend (usage facturable) existe, et C3 l'éprouve.
pub async fn app() -> TestApp {
    app_with(TrustedProxies::default(), HostingMode::Hosted).await
}

/// Mode auto-hébergé, celui d'une instance sans `RMM_HOSTING_MODE`.
pub async fn self_hosted_app() -> TestApp {
    app_with(TrustedProxies::default(), HostingMode::default()).await
}

pub async fn app_with_proxy() -> TestApp {
    app_with(
        TrustedProxies::parse(PROXY).expect("proxy"),
        HostingMode::Hosted,
    )
    .await
}

async fn app_with(trusted: TrustedProxies, hosting: HostingMode) -> TestApp {
    let db = database().await;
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
    let verifier = JwksVerifier::new(StaticJwks::new(jwks.clone()), VerifierConfig::new(ISS, AUD));
    let mcp_verifier = JwksVerifier::new(
        StaticJwks::new(jwks),
        VerifierConfig::new(ISS, MCP_RESOURCE),
    );
    let hub = FakeHub::new();
    let config = ApiConfig {
        agent_url: Some("wss://agents.rmm.test".into()),
        server_cert_fingerprint: Some("sha256:00ff".into()),
        agent_request_timeout: Duration::from_secs(5),
        export_max_records: 2_500,
        export_max_bytes: EXPORT_MAX_BYTES,
        export_timeout: EXPORT_TIMEOUT,
        export_max_per_org: EXPORT_MAX_PER_ORG,
        export_max_concurrent: EXPORT_MAX_CONCURRENT,
        max_file_transfer_bytes: 1024 * 1024,
        started_at: Some(std::time::SystemTime::now()),
        hosting,
        ..ApiConfig::default()
    };
    let store = PackageStore::open(
        std::env::temp_dir().join(format!("rmm-api-paquets-{}", Uuid::new_v4().simple())),
    )
    .expect("dépôt de paquets");
    let state = ApiState::new(db.clone(), Arc::new(verifier), hub.clone(), trusted, config)
        .with_packages(PackageRepository {
            store: store.clone(),
            max_file_bytes: MAX_PACKAGE_FILE,
            quota_bytes: PACKAGE_QUOTA,
            uploads: UPLOAD_LIMITS,
        });
    let relay = state.relay().clone();
    let mcp = rmm_server_api::mcp_router(
        state.clone(),
        McpConfig {
            resource: MCP_RESOURCE.into(),
            metadata_url: MCP_METADATA.into(),
            verifier: Arc::new(mcp_verifier),
            allowed_cidrs: Vec::new(),
            allowed_hosts: vec![MCP_HOST.into()],
        },
    )
    .expect("serveur MCP");
    TestApp {
        router: rmm_server_api::router(state),
        mcp,
        db,
        hub,
        relay,
        store,
        key,
    }
}

impl TestApp {
    /// Jeton signé avec la charge utile donnée.
    pub fn sign(&self, payload: &Value) -> String {
        self.sign_with_header(&json!({ "alg": "EdDSA", "kid": "test" }), payload)
    }

    /// Jeton signé avec l'en-tête et la charge utile donnés.
    pub fn sign_with_header(&self, header: &Value, payload: &Value) -> String {
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header.to_string()),
            URL_SAFE_NO_PAD.encode(payload.to_string())
        );
        let signature = self.key.sign(input.as_bytes());
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
    }

    pub fn payload(org: Option<&OrgId>, user: &str, role: Option<&str>) -> Value {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        json!({
            "sub": user,
            "email": format!("{user}@rmm.test"),
            "role": "user",
            "org_id": org.map(OrgId::as_str),
            "org_role": role,
            "iss": ISS,
            "aud": AUD,
            "iat": now,
            "exp": now + 300,
            // Connexion de la session (`session.createdAt`) : récente, la validation d'une action
            // d'agent IA l'exige (ADR 0022).
            "auth_time": now,
        })
    }

    /// Jeton d'un utilisateur `user`, de rôle `role` dans `org`.
    pub fn token(&self, org: &OrgId, user: &str, role: &str) -> String {
        self.sign(&Self::payload(Some(org), user, Some(role)))
    }

    /// Charge utile d'un jeton d'accès MCP, forme exacte de `@better-auth/oauth-provider` 1.7.28
    /// mesurée par la console : `aud` en tableau (ressource MCP puis `userinfo`), `client_id` et
    /// `azp` identiques, `sid`, `jti` ; organisations lisibles `orgs` (`(organisation, rôle)`).
    pub fn mcp_payload(user: &str, orgs: &[(&OrgId, &str)]) -> Value {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let orgs: Vec<Value> = orgs
            .iter()
            .map(|(org, role)| json!({ "id": org.as_str(), "role": role }))
            .collect();
        json!({
            "sub": user,
            "email": format!("{user}@rmm.test"),
            "role": "user",
            "orgs": orgs,
            "client_id": MCP_CLIENT,
            "azp": MCP_CLIENT,
            "scope": "openid profile email offline_access",
            "sid": "session-de-test",
            "iss": ISS,
            "aud": [MCP_RESOURCE, format!("{ISS}/api/auth/oauth2/userinfo")],
            "iat": now,
            "exp": now + 300,
            "jti": Uuid::new_v4().to_string(),
        })
    }

    /// Jeton d'accès MCP de `user`, lisant les organisations `orgs`.
    pub fn mcp_token(&self, user: &str, orgs: &[(&OrgId, &str)]) -> String {
        self.mcp_sign(&Self::mcp_payload(user, orgs))
    }

    /// Jeton d'accès MCP de `user` dont le client a aussi reçu la portée `rmm:actions` (ADR 0022).
    pub fn mcp_actions_token(&self, user: &str, orgs: &[(&OrgId, &str)]) -> String {
        let mut payload = Self::mcp_payload(user, orgs);
        payload["scope"] = json!("openid profile email offline_access rmm:actions");
        self.mcp_sign(&payload)
    }

    /// Jeton d'accès MCP signé avec l'en-tête du fournisseur OAuth (`typ: at+jwt`).
    pub fn mcp_sign(&self, payload: &Value) -> String {
        let header = json!({ "typ": "at+jwt", "alg": "EdDSA", "kid": "test" });
        self.sign_with_header(&header, payload)
    }

    /// Requête JSON-RPC brute vers `POST /mcp`, depuis `peer`, avec les en-têtes donnés.
    pub async fn mcp_raw(
        &self,
        peer: IpAddr,
        token: Option<&str>,
        headers: &[(&str, &str)],
        body: &Value,
    ) -> Resp {
        let mut builder = Request::builder()
            .method(Method::POST)
            .uri("/mcp")
            .header("host", MCP_HOST)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream");
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(Body::from(body.to_string())).expect("requête");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 40_000)));
        let response = self
            .mcp
            .clone()
            .oneshot(request)
            .await
            .expect("le routeur répond toujours");
        let status = response.status();
        let headers = response.headers().clone();
        let body = tokio::time::timeout(Duration::from_secs(20), response.into_body().collect())
            .await
            .expect("corps de réponse dans le délai")
            .expect("corps de réponse")
            .to_bytes();
        Resp {
            status,
            headers,
            body,
        }
    }

    /// Requête MCP de la révision sans état (2026-07-28) : en-têtes standard (`Mcp-Method`,
    /// `Mcp-Name`) et métadonnées par requête (`_meta`).
    pub async fn mcp_request(&self, token: Option<&str>, method: &str, params: Value) -> Resp {
        self.mcp_request_from(ip(PEER), &[], token, method, params)
            .await
    }

    /// [`Self::mcp_request`] depuis le pair `peer`, avec les en-têtes `extra`.
    pub async fn mcp_request_from(
        &self,
        peer: IpAddr,
        extra: &[(&str, &str)],
        token: Option<&str>,
        method: &str,
        params: Value,
    ) -> Resp {
        let mut params = params;
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": MCP_VERSION,
            "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1.0.0" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let name = params
            .get("name")
            .or_else(|| params.get("uri"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let mut headers = vec![
            ("mcp-protocol-version", MCP_VERSION),
            ("mcp-method", method),
        ];
        if let Some(name) = name.as_deref() {
            headers.push(("mcp-name", name));
        }
        headers.extend_from_slice(extra);
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        self.mcp_raw(peer, token, &headers, &body).await
    }

    /// Appel d'outil MCP : rend `result` (dont `isError` et `structuredContent`).
    pub async fn mcp_tool(&self, token: &str, name: &str, arguments: Value) -> Value {
        self.mcp_tool_from(ip(PEER), &[], token, name, arguments)
            .await
    }

    /// [`Self::mcp_tool`] depuis le pair `peer`, avec les en-têtes `extra`.
    pub async fn mcp_tool_from(
        &self,
        peer: IpAddr,
        extra: &[(&str, &str)],
        token: &str,
        name: &str,
        arguments: Value,
    ) -> Value {
        let resp = self
            .mcp_request_from(
                peer,
                extra,
                Some(token),
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
            )
            .await;
        resp.expect(StatusCode::OK);
        let json = resp.json();
        assert!(
            json.get("error").is_none(),
            "{name} : erreur de protocole {json}"
        );
        json["result"].clone()
    }

    /// Jeton d'un administrateur de l'instance (rôle global `admin`), de rôle `role` dans `org`.
    pub fn instance_admin_token(&self, org: &OrgId, user: &str, role: &str) -> String {
        let mut payload = Self::payload(Some(org), user, Some(role));
        payload["role"] = json!("admin");
        self.sign(&payload)
    }

    pub async fn call(&self, method: Method, uri: &str, token: &str, body: Option<Value>) -> Resp {
        self.call_from(ip(PEER), &[], method, uri, Some(token), body)
            .await
    }

    pub async fn get(&self, uri: &str, token: &str) -> Resp {
        self.call(Method::GET, uri, token, None).await
    }

    pub async fn post(&self, uri: &str, token: &str, body: Value) -> Resp {
        self.call(Method::POST, uri, token, Some(body)).await
    }

    /// Requête depuis le pair `peer`, avec des en-têtes `X-Forwarded-For` éventuels.
    pub async fn call_from(
        &self,
        peer: IpAddr,
        forwarded_for: &[&str],
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Resp {
        let response = self
            .send(peer, forwarded_for, method, uri, token, body)
            .await;
        let status = response.status();
        let headers = response.headers().clone();
        let body = tokio::time::timeout(Duration::from_secs(20), response.into_body().collect())
            .await
            .expect("corps de réponse dans le délai")
            .expect("corps de réponse")
            .to_bytes();
        Resp {
            status,
            headers,
            body,
        }
    }

    /// Requête au corps brut (dépôt d'un fichier, `application/octet-stream`).
    pub async fn call_raw(&self, method: Method, uri: &str, token: &str, body: Vec<u8>) -> Resp {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/octet-stream")
            .body(Body::from(body))
            .expect("requête");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(ip(PEER), 40_000)));
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("le routeur répond toujours");
        let status = response.status();
        let headers = response.headers().clone();
        let body = tokio::time::timeout(Duration::from_secs(20), response.into_body().collect())
            .await
            .expect("corps de réponse dans le délai")
            .expect("corps de réponse")
            .to_bytes();
        Resp {
            status,
            headers,
            body,
        }
    }

    /// Requête dont on garde la réponse en flux (SSE).
    pub async fn send(
        &self,
        peer: IpAddr,
        forwarded_for: &[&str],
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> axum::response::Response {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        for value in forwarded_for {
            builder = builder.header("x-forwarded-for", *value);
        }
        let body = match body {
            Some(json) => {
                builder = builder.header("content-type", "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        let mut request = builder.body(body).expect("requête");
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(peer, 40_000)));
        self.router
            .clone()
            .oneshot(request)
            .await
            .expect("le routeur répond toujours")
    }
}

// ---------------------------------------------------------------- parc

/// Organisation avec un groupe et une machine en ligne (en base et dans la passerelle).
pub struct Fleet {
    pub org: OrgId,
    pub scope: OrgScope,
    pub group: MachineGroup,
    pub machine: Machine,
}

impl Fleet {
    pub fn agent(&self) -> AgentId {
        self.machine.agent_id
    }
}

pub fn agent_info(hostname: &str) -> AgentInfo {
    AgentInfo {
        agent_version: "0.1.0".into(),
        os: OsFamily::Windows,
        arch: Arch::X86_64,
        hostname: hostname.into(),
        os_version: "24H2".into(),
        capabilities: Vec::new(),
        on_probation: false,
    }
}

pub fn inventory(hostname: &str, software: &[(&str, &str)]) -> Inventory {
    let software: Vec<Value> = software
        .iter()
        .map(|(name, version)| json!({ "name": name, "version": version }))
        .collect();
    serde_json::from_value(json!({
        "collected_at": "2026-11-26T10:00:00Z",
        "hostname": hostname,
        "domain": "CLIENT",
        "os": {
            "family": "windows",
            "name": "Windows 11 Pro",
            "version": "24H2",
            "build": "26100.2314",
            "arch": "x86_64"
        },
        "hardware": {
            "cpu_model": "Processeur de test",
            "cpu_cores": 4,
            "cpu_threads": 8,
            "memory_bytes": 17179869184u64
        },
        "network": [{ "name": "Ethernet", "addresses": ["192.168.1.20"] }],
        "software": software
    }))
    .expect("inventaire de test")
}

/// Enrôle `count` machines dans `group` (jeton à usages multiples), en ligne.
pub async fn enroll(
    app: &TestApp,
    scope: &OrgScope,
    group: &MachineGroup,
    hostnames: &[String],
) -> Vec<Machine> {
    let (_, secret) = app
        .db
        .create_enrollment_token(
            scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: format!("jeton {}", group.name),
                valid_for: time::Duration::hours(1),
                max_uses: u32::try_from(hostnames.len()).expect("nombre"),
            },
        )
        .await
        .expect("jeton");
    let mut machines = Vec::new();
    for hostname in hostnames {
        let session = app
            .db
            .enroll_agent(secret.expose(), &random_key(), &agent_info(hostname))
            .await
            .expect("enrôlement");
        app.db
            .set_machine_status(scope, session.machine.id, MachineStatus::Online, None)
            .await
            .expect("en ligne");
        app.hub.set_online(session.machine.agent_id, true);
        let machine = app
            .db
            .get_machine(scope, session.machine.id)
            .await
            .expect("machine");
        machines.push(machine);
    }
    machines
}

pub async fn fleet(app: &TestApp, hostname: &str) -> Fleet {
    let org = random_org();
    let scope = OrgScope::system_for(org.clone(), "test");
    let group = app
        .db
        .create_group(&scope, &format!("Groupe {hostname}"), ConsentMode::Prompt)
        .await
        .expect("groupe");
    let machine = enroll(app, &scope, &group, &[hostname.to_owned()])
        .await
        .pop()
        .expect("machine");
    Fleet {
        org,
        scope,
        group,
        machine,
    }
}

/// Actions du journal d'audit de l'organisation (portée système, sans passer par l'API).
pub async fn audit_actions(
    app: &TestApp,
    scope: &OrgScope,
) -> Vec<(String, String, Option<String>)> {
    app.db
        .list_audit(scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .map(|e| (e.action, e.actor_id, e.source_ip.map(|ip| ip.to_string())))
        .collect()
}

/// Paramètres d'un terminal PowerShell en `SYSTEM`.
pub fn terminal_params() -> rmm_protocol::relay::ChannelParams {
    rmm_protocol::relay::ChannelParams::Terminal(rmm_protocol::relay::TerminalParams {
        shell: rmm_protocol::command::Shell::PowerShell,
        context: rmm_protocol::command::ExecContext::System,
        cols: 80,
        rows: 24,
        operator_name: "tech@exemple.fr".into(),
    })
}

/// Opérations `(MÉTHODE, chemin)` du contrat OpenAPI.
pub fn openapi_operations() -> HashSet<(String, String)> {
    let spec: Value = serde_json::from_str(&rmm_server_api::openapi_json()).expect("contrat JSON");
    let mut ops = HashSet::new();
    for (path, item) in spec["paths"].as_object().expect("paths") {
        for method in ["get", "post", "put", "patch", "delete"] {
            if item.get(method).is_some() {
                ops.insert((method.to_uppercase(), path.clone()));
            }
        }
    }
    ops
}
