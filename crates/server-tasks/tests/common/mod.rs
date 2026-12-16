//! Outils communs aux tests du planificateur.
//!
//! Les tests qui touchent PostgreSQL sont `#[ignore = "…"]` : compilés et vérifiés par clippy dans le
//! job `rust`, **exécutés** dans le job `rust-db` (`cargo test -p rmm-server-tasks -- --ignored`).
//! Sans `DATABASE_URL`, ils échouent : jamais de réussite à vide. Chaque test crée ses propres
//! organisations (identifiants aléatoires).
//!
//! Les agents sont joués par [`FakeHub`] : en ligne ou non, ordres reçus, résultats émis par le test
//! (réussite, échec, `3010`, lenteur : le test choisit quand répondre).
#![allow(dead_code)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmm_protocol::handshake::{AgentInfo, Arch, OsFamily};
use rmm_protocol::ids::{AgentId, DeploymentId};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_protocol::package::{InstallStatus, PackageResult};
use rmm_server_core::hub::ReplyFuture;
use rmm_server_core::repo::deployments::{DeploymentPayload, DeploymentTargets, NewDeployment};
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::{ConsentMode, MachineGroup};
use rmm_server_core::repo::machines::{Machine, MachineStatus};
use rmm_server_core::repo::packages::{NewPackage, NewPackageVersion, PackageKind, PackageVersion};
use rmm_server_core::store::PackageStore;
use rmm_server_core::{
    AgentEvent, AgentHub, Database, DatabaseConfig, DispatchError, OrgId, OrgScope,
    PackageVersionId,
};
use rmm_server_tasks::{ManualClock, Scheduler, SchedulerConfig};
use time::OffsetDateTime;
use tokio::sync::broadcast;
use uuid::Uuid;

pub const DB: &str = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)";
/// Base des URL de téléchargement : vide, comme le défaut du serveur (URL relative `/packages/…`,
/// résolue par l'agent contre son canal de contrôle, servie par l'écouteur agents).
pub const BASE_URL: &str = "";

pub async fn database() -> Database {
    let url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL absent : ces tests tournent dans le job rust-db (services: [postgres])",
    );
    let config = DatabaseConfig::new(url, 5).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

pub fn random_org() -> OrgId {
    OrgId::new(format!("org{}", Uuid::new_v4().simple())).expect("org")
}

pub fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    key
}

/// Dépôt de fichiers dans un répertoire temporaire propre au test.
pub fn temp_store() -> PackageStore {
    let root: PathBuf = std::env::temp_dir().join(format!("rmm-tasks-{}", Uuid::new_v4().simple()));
    PackageStore::open(root).expect("dépôt")
}

// ---------------------------------------------------------------- passerelle simulée

/// Passerelle des agents en mémoire.
pub struct FakeHub {
    online: Mutex<HashSet<AgentId>>,
    sent: Mutex<Vec<(AgentId, ServerMessage)>>,
    tx: broadcast::Sender<AgentEvent>,
}

impl FakeHub {
    pub fn new() -> Arc<Self> {
        let (tx, _) = broadcast::channel(4096);
        Arc::new(Self {
            online: Mutex::new(HashSet::new()),
            sent: Mutex::new(Vec::new()),
            tx,
        })
    }

    pub fn set_online(&self, agent: AgentId, online: bool) {
        let mut set = self.online.lock().expect("verrou");
        if online {
            set.insert(agent);
        } else {
            set.remove(&agent);
        }
    }

    pub fn sent_to(&self, agent: &AgentId) -> Vec<ServerMessage> {
        self.sent
            .lock()
            .expect("verrou")
            .iter()
            .filter(|(to, _)| to == agent)
            .map(|(_, message)| message.clone())
            .collect()
    }

    pub fn sent(&self) -> Vec<(AgentId, ServerMessage)> {
        self.sent.lock().expect("verrou").clone()
    }

    pub fn sent_count(&self) -> usize {
        self.sent.lock().expect("verrou").len()
    }

    pub fn emit(&self, event: AgentEvent) {
        // Aucun abonné : le test appelle `handle_event` lui-même.
        if self.tx.send(event).is_err() {
            eprintln!("aucun abonné au flux des agents");
        }
    }
}

impl AgentHub for FakeHub {
    fn is_online(&self, agent: &AgentId) -> bool {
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
        _agent: &AgentId,
        _message: ServerMessage,
        _timeout: Duration,
    ) -> ReplyFuture<'_> {
        Box::pin(async { Err(DispatchError::NotARequest) })
    }

    fn subscribe(&self) -> broadcast::Receiver<AgentEvent> {
        self.tx.subscribe()
    }
}

// ---------------------------------------------------------------- parc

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

/// Une organisation, un groupe et ses machines Windows enrôlées, en ligne dans la passerelle.
pub struct Fleet {
    pub org: OrgId,
    pub scope: OrgScope,
    pub group: MachineGroup,
    pub machines: Vec<Machine>,
}

impl Fleet {
    pub fn agent(&self, index: usize) -> AgentId {
        self.machines[index].agent_id
    }
}

pub async fn fleet(db: &Database, hub: &FakeHub, count: usize) -> Fleet {
    let org = random_org();
    let scope = OrgScope::system_for(org.clone(), "test");
    let group = db
        .create_group(&scope, "Postes", ConsentMode::Prompt)
        .await
        .expect("groupe");
    let (_, secret) = db
        .create_enrollment_token(
            &scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: "jeton".into(),
                valid_for: time::Duration::hours(1),
                max_uses: u32::try_from(count).expect("nombre"),
            },
        )
        .await
        .expect("jeton");
    let mut machines = Vec::new();
    for i in 0..count {
        let session = db
            .enroll_agent(
                secret.expose(),
                &random_key(),
                &agent_info(&format!("PC-{i:03}")),
            )
            .await
            .expect("enrôlement");
        db.set_machine_status(&scope, session.machine.id, MachineStatus::Online, None)
            .await
            .expect("en ligne");
        hub.set_online(session.machine.agent_id, true);
        machines.push(session.machine);
    }
    machines.sort_by_key(|m| m.id);
    Fleet {
        org,
        scope,
        group,
        machines,
    }
}

/// Paquet MSI dont le fichier `content` est déposé dans `store`.
pub async fn msi_package(
    db: &Database,
    scope: &OrgScope,
    store: &PackageStore,
    name: &str,
    content: &[u8],
) -> PackageVersion {
    file_package(
        db,
        scope,
        store,
        name,
        PackageKind::Msi,
        "setup.msi",
        content,
    )
    .await
}

/// Paquet à fichier de type `kind` (MSI, EXE, `.deb`, `.rpm`) dont le fichier `content` est déposé
/// dans `store` sous le nom `file_name`.
pub async fn file_package(
    db: &Database,
    scope: &OrgScope,
    store: &PackageStore,
    name: &str,
    kind: PackageKind,
    file_name: &str,
    content: &[u8],
) -> PackageVersion {
    let package = db
        .create_package(
            scope,
            NewPackage {
                name: name.into(),
                description: String::new(),
            },
        )
        .await
        .expect("paquet");
    let version = db
        .create_package_version(
            scope,
            package.id,
            NewPackageVersion {
                version: "1.0.0".into(),
                kind,
                install_args: vec!["ALLUSERS=1".into()],
                success_exit_codes: Vec::new(),
                timeout_secs: Some(600),
                winget_id: None,
                winget_version: None,
                winget_source: None,
            },
        )
        .await
        .expect("version");
    let mut upload = store
        .begin_upload(u64::try_from(content.len()).expect("taille"))
        .await
        .expect("dépôt");
    upload.write(content).await.expect("écriture");
    let stored = upload.finish().await.expect("fin");
    db.attach_package_file(scope, version.id, file_name, stored, 1 << 30)
        .await
        .expect("fichier")
}

/// Fait de la machine `index` une machine Linux de la distribution `os_name` (`NAME` de
/// `os-release`), comme le ferait l'inventaire remonté par l'agent Linux.
pub async fn make_linux(db: &Database, fleet: &Fleet, index: usize, os_name: &str) {
    let machine = &fleet.machines[index];
    let inventory: Inventory = serde_json::from_value(serde_json::json!({
        "collected_at": "2026-11-26T10:00:00Z",
        "hostname": machine.hostname,
        "os": {
            "family": "linux",
            "name": os_name,
            "version": "12 (bookworm)",
            "build": "6.1.0-27-amd64",
            "arch": "x86_64"
        }
    }))
    .expect("inventaire Linux");
    db.store_inventory(&fleet.scope, machine.id, &inventory)
        .await
        .expect("inventaire");
}

pub fn new_deployment(version: PackageVersionId, targets: DeploymentTargets) -> NewDeployment {
    NewDeployment {
        name: "Déploiement de test".into(),
        payload: DeploymentPayload::Package(version),
        targets,
        start_at: None,
        expires_at: None,
        maintenance_window: None,
        max_concurrency: None,
        max_attempts: None,
        timeout_secs: None,
    }
}

pub fn config() -> SchedulerConfig {
    SchedulerConfig {
        tick: Duration::from_secs(1),
        max_running: 1_000,
        max_running_per_org: 1_000,
        result_grace: Duration::from_secs(600),
        artifact_base_url: Some(BASE_URL.into()),
    }
}

pub fn scheduler(
    db: &Database,
    hub: &Arc<FakeHub>,
    clock: &Arc<ManualClock>,
    config: SchedulerConfig,
) -> Scheduler {
    Scheduler::new(
        db.clone(),
        Arc::clone(hub) as Arc<dyn AgentHub>,
        Arc::clone(clock) as Arc<dyn rmm_server_tasks::Clock>,
        config,
    )
}

/// Résultat d'installation de paquet rapporté par l'agent de la machine `index`.
pub fn package_result(
    fleet: &Fleet,
    index: usize,
    deployment: DeploymentId,
    status: InstallStatus,
    exit_code: Option<i32>,
) -> AgentEvent {
    AgentEvent {
        org: fleet.org.clone(),
        machine: fleet.machines[index].id,
        agent: fleet.agent(index),
        message: AgentMessage::PackageResult(PackageResult {
            deployment_id: deployment,
            status,
            exit_code,
            started_at: OffsetDateTime::now_utc(),
            duration_ms: 1_000,
            log_tail: format!("journal de l'installeur, code {exit_code:?}"),
            attempt: None,
        }),
    }
}

pub fn success() -> InstallStatus {
    InstallStatus::Succeeded {
        reboot_required: false,
    }
}

pub fn failure() -> InstallStatus {
    InstallStatus::Failed {
        reason: "code de sortie 1603".into(),
    }
}
