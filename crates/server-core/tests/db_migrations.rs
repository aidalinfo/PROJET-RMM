//! Migrations réversibles (E2) et rattrapage de données de 0013. Seul test de ce binaire : les binaires de test s'exécutent l'un
//! après l'autre, aucun autre test n'utilise la base pendant l'aller-retour.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::{database, owner, random_org};
use rmm_server_core::repo::packages::{NewPackage, NewPackageVersion, PackageKind};
use rmm_server_core::{Database, OrgScope, PackageVersionId};

const TABLES: [&str; 34] = [
    "agent_download_links",
    "agent_download_pages",
    "agent_releases",
    "agent_update_campaigns",
    "agent_update_targets",
    "ai_action_request",
    "audit_log",
    "command_jobs",
    "command_results",
    "deployment_events",
    "deployment_targets",
    "deployments",
    "device_usage_daily",
    "enrollment_tokens",
    "instance_audit_log",
    "ip_allowlist_entries",
    "machine_groups",
    "machine_help_requests",
    "machine_inventories",
    "machine_pending_updates",
    "machine_software",
    "machines",
    "maintenance_windows",
    "org_ai_access",
    "org_features",
    "org_terminal_recording",
    "organization_billing",
    "organization_contracts",
    "package_versions",
    "packages",
    "scheduled_tasks",
    "scripts",
    "terminal_recording_chunks",
    "terminal_recordings",
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_migrations_s_annulent_et_se_rejouent() {
    let db = database().await;
    assert_eq!(
        Database::embedded_migration_versions(),
        vec![
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 25, 26,
            27, 28, 29, 30, 31, 32, 33, 34
        ]
    );
    assert_eq!(db.schema_tables().await.expect("tables"), TABLES);

    // Idempotent : rejouer au démarrage ne change rien.
    db.migrate().await.expect("migrations rejouées");

    store_versions_are_backfilled(&db).await;
    existing_releases_have_no_signature(&db).await;

    // Retour arrière partiel, puis total.
    db.revert_migrations_to(2)
        .await
        .expect("annulation jusqu'à 2");
    let after_partial = db.schema_tables().await.expect("tables");
    assert_eq!(
        after_partial,
        [
            "enrollment_tokens",
            "machine_groups",
            "machine_inventories",
            "machine_software",
            "machines"
        ]
    );
    db.revert_migrations_to(0).await.expect("annulation totale");
    assert!(db.schema_tables().await.expect("tables").is_empty());

    // Et retour à l'état courant.
    db.migrate().await.expect("migrations réappliquées");
    assert_eq!(db.schema_tables().await.expect("tables"), TABLES);
}

/// Version winget créée sans source, comme avant le correctif X1.
async fn winget_version(
    db: &Database,
    scope: &OrgScope,
    winget_id: &str,
    install_args: &[&str],
) -> PackageVersionId {
    let package = db
        .create_package(
            scope,
            NewPackage {
                name: format!("Paquet {winget_id} {}", install_args.len()),
                description: String::new(),
            },
        )
        .await
        .expect("paquet");
    db.create_package_version(
        scope,
        package.id,
        NewPackageVersion {
            version: "1.0".into(),
            kind: PackageKind::Winget,
            install_args: install_args.iter().map(|a| (*a).to_owned()).collect(),
            success_exit_codes: Vec::new(),
            timeout_secs: None,
            winget_id: Some(winget_id.to_owned()),
            winget_version: None,
            winget_source: None,
        },
    )
    .await
    .expect("version")
    .id
}

/// 0013 : une version du Store créée sans source (avant 0013) passe en `msstore` ; un identifiant
/// `Éditeur.Produit` et une version qui précise déjà sa source dans ses arguments restent NULL.
async fn store_versions_are_backfilled(db: &Database) {
    db.revert_migrations_to(12)
        .await
        .expect("annulation de 0013");
    let scope = owner(&random_org());
    let store = winget_version(db, &scope, "9NBLGGH4NNS1", &[]).await;
    let community = winget_version(db, &scope, "7zip.7zip", &[]).await;
    let explicit = winget_version(db, &scope, "9WZDNCRFJ3TJ", &["--source", "winget"]).await;
    let short = winget_version(db, &scope, "9WZDNCRFJ3PZ", &["-s", "msstore"]).await;
    db.migrate().await.expect("0013 appliquée");

    for (id, expected) in [
        (store, Some("msstore")),
        (community, None),
        (explicit, None),
        (short, None),
    ] {
        let version = db
            .get_package_version(&scope, id)
            .await
            .expect("version relue");
        assert_eq!(
            version.winget_source.as_deref(),
            expected,
            "{:?}",
            version.winget_id
        );
    }
}

/// 0034 : une version publiée avant la colonne reste lisible, sans signature.
async fn existing_releases_have_no_signature(db: &Database) {
    db.revert_migrations_to(33)
        .await
        .expect("annulation de 0034");
    let pool = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").expect("DATABASE_URL"))
        .await
        .expect("connexion");
    let id = uuid::Uuid::new_v4();
    sqlx::query(
        "INSERT INTO rmm.agent_releases (id, version, os_family, arch, file_name, sha256, \
         size_bytes, published_by) VALUES ($1, $2, 'linux', 'x86_64', 'rmm-agent', $3, 10, 'test')",
    )
    .bind(id)
    .bind(format!("0.17.0-{}", &id.simple().to_string()[..8]))
    .bind([0x34_u8; 32].as_slice())
    .execute(&pool)
    .await
    .expect("version d'avant 0034");
    db.migrate().await.expect("0034 appliquée");

    let release = db
        .get_active_agent_release(rmm_server_core::AgentReleaseId(id))
        .await
        .expect("version relue");
    assert_eq!(release.update_signature, None);
    sqlx::query("DELETE FROM rmm.agent_releases WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .expect("ménage");
}
