//! Outils communs aux tests qui touchent PostgreSQL.
//!
//! Ces tests sont marqués `#[ignore = "…"]` : ils sont compilés et vérifiés par clippy dans le job
//! `rust` (sans base), et **exécutés** dans le job `rust-db` (`services: [postgres]`) par
//! `cargo test -p rmm-server-core -- --ignored`. Sans `DATABASE_URL`, ils échouent : jamais de
//! réussite à vide. Chaque test crée ses propres organisations (identifiants aléatoires) : ils
//! tournent en parallèle sur la même base.
#![allow(dead_code)]

use std::fmt::Debug;

use rmm_protocol::handshake::{AgentInfo, Arch, OsFamily};
use rmm_protocol::inventory::Inventory;
use rmm_server_core::repo::enrollment::{AgentSession, NewEnrollmentToken};
use rmm_server_core::repo::groups::{ConsentMode, MachineGroup};
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::{Database, DatabaseConfig, Error, OrgId, OrgRole, OrgScope, UserId};
use time::Duration;
use uuid::Uuid;

pub const DB: &str = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)";

pub async fn database() -> Database {
    let url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL absent : ces tests tournent dans le job rust-db (services: [postgres])",
    );
    let config = DatabaseConfig::new(url, 3).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

pub fn random_org() -> OrgId {
    OrgId::new(format!("org_{}", Uuid::new_v4().simple())).expect("org")
}

pub fn user_scope(org: &OrgId, role: OrgRole) -> OrgScope {
    let user = UserId::new(format!("user_{}", Uuid::new_v4().simple())).expect("user");
    OrgScope::from_verified_claims(org.clone(), user, role)
}

pub fn owner(org: &OrgId) -> OrgScope {
    user_scope(org, OrgRole::Owner)
}

pub fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    key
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
    let software: Vec<serde_json::Value> = software
        .iter()
        .map(|(name, version)| serde_json::json!({ "name": name, "version": version }))
        .collect();
    serde_json::from_value(serde_json::json!({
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
        "network": [{ "name": "Ethernet", "addresses": ["192.168.1.20"] }],
        "software": software
    }))
    .expect("inventaire de test")
}

pub async fn group(db: &Database, scope: &OrgScope, name: &str) -> MachineGroup {
    db.create_group(scope, name, ConsentMode::Prompt)
        .await
        .expect("groupe")
}

/// Enrôle une machine dans `group` par un jeton à usage unique, et la marque en ligne.
pub async fn enrolled_machine(
    db: &Database,
    scope: &OrgScope,
    group: &MachineGroup,
    hostname: &str,
) -> AgentSession {
    let (_, secret) = db
        .create_enrollment_token(
            scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: format!("jeton {hostname}"),
                valid_for: Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton");
    let session = db
        .enroll_agent(secret.expose(), &random_key(), &agent_info(hostname))
        .await
        .expect("enrôlement");
    db.set_machine_status(scope, session.machine.id, MachineStatus::Online, None)
        .await
        .expect("en ligne");
    session
}

#[track_caller]
pub fn assert_not_found<T: Debug>(result: Result<T, Error>, what: &str) {
    match result {
        Err(Error::NotFound) => {}
        other => panic!("{what} : NotFound attendu, obtenu {other:?}"),
    }
}
