//! Changement d'organisation d'une machine par la CLI du serveur (C4), contre une vraie base (job
//! `rust-db`) : le binaire `rmm-server transfer-machine` lui-même, puis la fonction qu'il appelle.
//!
//! Marqué `#[ignore]` : exécuté par `cargo test -p rmm-server -- --ignored` dans le job à services
//! PostgreSQL ; sans `DATABASE_URL`, il échoue (jamais de réussite à vide).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

use std::process::{Command, Output};

use rmm_protocol::handshake::{AgentInfo, Arch, OsFamily};
use rmm_server::admin::{self, AdminError, TransferRequest};
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::{ConsentMode, MachineGroup};
use rmm_server_core::{
    AuditEntry, Database, DatabaseConfig, MachineId, OrgId, OrgRole, OrgScope, PageRequest, UserId,
};
use uuid::Uuid;

fn database_url() -> String {
    std::env::var("DATABASE_URL")
        .expect("DATABASE_URL absent : ce test tourne dans le job rust-db (services: [postgres])")
}

async fn database() -> Database {
    let config = DatabaseConfig::new(database_url(), 2).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

fn random_org() -> OrgId {
    OrgId::new(format!("org_{}", Uuid::new_v4().simple())).expect("org")
}

fn owner(org: &OrgId) -> OrgScope {
    let user = UserId::new(format!("user_{}", Uuid::new_v4().simple())).expect("user");
    OrgScope::from_verified_claims(org.clone(), user, OrgRole::Owner)
}

async fn group(db: &Database, scope: &OrgScope, name: &str) -> MachineGroup {
    db.create_group(scope, name, ConsentMode::Prompt)
        .await
        .expect("groupe")
}

async fn enrolled_machine(db: &Database, scope: &OrgScope, group: &MachineGroup) -> MachineId {
    let (_, secret) = db
        .create_enrollment_token(
            scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: "jeton du transfert".into(),
                valid_for: time::Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton");
    let mut key = [0u8; 32];
    key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    let info = AgentInfo {
        agent_version: "0.1.0".into(),
        os: OsFamily::Windows,
        arch: Arch::X86_64,
        hostname: "PC-TRANSFERT".into(),
        os_version: "24H2".into(),
        capabilities: Vec::new(),
        on_probation: false,
    };
    db.enroll_agent(secret.expose(), &key, &info)
        .await
        .expect("enrôlement")
        .machine
        .id
}

/// Lance `rmm-server transfer-machine …` avec la base du test (seule variable d'environnement
/// nécessaire, aucun secret en argument).
fn cli(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rmm-server"))
        .arg("transfer-machine")
        .args(args)
        .env_clear()
        .env("DATABASE_URL", database_url())
        .output()
        .expect("lancement de rmm-server")
}

fn args(machine: MachineId, from: &OrgId, to: &OrgId, group: &MachineGroup) -> Vec<String> {
    [
        "--machine".to_owned(),
        machine.to_string(),
        "--from-org".to_owned(),
        from.as_str().to_owned(),
        "--to-org".to_owned(),
        to.as_str().to_owned(),
        "--group".to_owned(),
        group.id.to_string(),
    ]
    .to_vec()
}

async fn audit(db: &Database, scope: &OrgScope, action: &str) -> Vec<AuditEntry> {
    db.list_audit(scope, PageRequest::default())
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|entry| entry.action == action)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c4_la_cli_transfere_une_machine_desactivee_et_l_audite_des_deux_cotes() {
    let db = database().await;
    let (org_a, org_b) = (random_org(), random_org());
    let (a, b) = (owner(&org_a), owner(&org_b));
    let ga = group(&db, &a, "A").await;
    let gb = group(&db, &b, "B").await;
    let machine = enrolled_machine(&db, &a, &ga).await;

    // Machine active : refus, rien ne bouge (sa session resterait rattachée à A).
    let refused = cli(&args(machine, &org_a, &org_b, &gb));
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("désactivez-la"),
        "{refused:?}"
    );
    assert_eq!(
        db.get_machine(&a, machine).await.expect("dans A").group_id,
        ga.id
    );
    assert!(audit(&db, &a, "machine.transfer_out").await.is_empty());

    // Arguments incomplets : code 2, aide affichée.
    let usage = cli(&args(machine, &org_a, &org_b, &gb)[..6]);
    assert_eq!(usage.status.code(), Some(2), "{usage:?}");
    assert!(String::from_utf8_lossy(&usage.stderr).contains("--group obligatoire"));

    db.set_machine_disabled(&a, machine, true)
        .await
        .expect("désactivation");
    let done = cli(&args(machine, &org_a, &org_b, &gb));
    assert!(done.status.success(), "{done:?}");

    assert!(matches!(
        db.get_machine(&a, machine).await,
        Err(rmm_server_core::Error::NotFound)
    ));
    let moved = db.get_machine(&b, machine).await.expect("machine dans B");
    assert_eq!(moved.group_id, gb.id);
    assert!(moved.disabled_at.is_some(), "arrive désactivée");

    let out = audit(&db, &a, "machine.transfer_out").await;
    let into = audit(&db, &b, "machine.transfer_in").await;
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(into.len(), 1, "{into:?}");
    for entry in [&out[0], &into[0]] {
        assert_eq!(entry.actor_kind, "system");
        assert_eq!(entry.actor_id, "system:cli");
        assert_eq!(
            entry.target_id.as_deref(),
            Some(machine.to_string().as_str())
        );
        assert_eq!(entry.details["from_organization"], org_a.as_str());
        assert_eq!(entry.details["to_organization"], org_b.as_str());
    }
    // Rien dans l'autre sens.
    assert!(audit(&db, &a, "machine.transfer_in").await.is_empty());
    assert!(audit(&db, &b, "machine.transfer_out").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c4_le_transfert_refuse_une_machine_ou_un_groupe_d_une_autre_organisation() {
    let db = database().await;
    let (org_a, org_b, org_c) = (random_org(), random_org(), random_org());
    let (a, b, c) = (owner(&org_a), owner(&org_b), owner(&org_c));
    let ga = group(&db, &a, "A").await;
    let gb = group(&db, &b, "B").await;
    let gc = group(&db, &c, "C").await;
    let machine = enrolled_machine(&db, &a, &ga).await;
    db.set_machine_disabled(&a, machine, true)
        .await
        .expect("désactivation");
    let request = |from: &OrgId, to: &OrgId, group: &MachineGroup| TransferRequest {
        machine,
        from: from.clone(),
        to: to.clone(),
        group: group.id,
    };

    // La machine n'est pas dans l'organisation d'origine annoncée.
    assert!(matches!(
        admin::transfer_machine(&db, &request(&org_c, &org_b, &gb)).await,
        Err(AdminError::NotFound)
    ));
    // Le groupe n'est pas dans l'organisation cible (groupe de C annoncé pour B).
    assert!(matches!(
        admin::transfer_machine(&db, &request(&org_a, &org_b, &gc)).await,
        Err(AdminError::NotFound)
    ));
    // Machine inconnue.
    let unknown = TransferRequest {
        machine: MachineId(Uuid::new_v4()),
        ..request(&org_a, &org_b, &gb)
    };
    assert!(matches!(
        admin::transfer_machine(&db, &unknown).await,
        Err(AdminError::NotFound)
    ));
    // Rien n'a bougé, rien n'est audité.
    assert_eq!(
        db.get_machine(&a, machine).await.expect("dans A").group_id,
        ga.id
    );
    for (scope, action) in [
        (&a, "machine.transfer_out"),
        (&b, "machine.transfer_in"),
        (&c, "machine.transfer_in"),
        (&c, "machine.transfer_out"),
    ] {
        assert!(audit(&db, scope, action).await.is_empty(), "{action}");
    }

    admin::transfer_machine(&db, &request(&org_a, &org_b, &gb))
        .await
        .expect("transfert");
    assert_eq!(
        db.get_machine(&b, machine).await.expect("dans B").group_id,
        gb.id
    );
}
