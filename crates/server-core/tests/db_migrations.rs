//! Migrations réversibles (E2). Seul test de ce binaire : les binaires de test s'exécutent l'un
//! après l'autre, aucun autre test n'utilise la base pendant l'aller-retour.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

mod common;

use common::database;
use rmm_server_core::Database;

const TABLES: [&str; 21] = [
    "agent_releases",
    "agent_update_campaigns",
    "agent_update_targets",
    "audit_log",
    "command_jobs",
    "command_results",
    "deployment_events",
    "deployment_targets",
    "deployments",
    "enrollment_tokens",
    "instance_audit_log",
    "ip_allowlist_entries",
    "machine_groups",
    "machine_inventories",
    "machine_pending_updates",
    "machine_software",
    "machines",
    "maintenance_windows",
    "package_versions",
    "packages",
    "scripts",
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_migrations_s_annulent_et_se_rejouent() {
    let db = database().await;
    assert_eq!(
        Database::embedded_migration_versions(),
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
    assert_eq!(db.schema_tables().await.expect("tables"), TABLES);

    // Idempotent : rejouer au démarrage ne change rien.
    db.migrate().await.expect("migrations rejouées");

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
