//! Tests base de données qui ont besoin du pool (interne au crate). Exécutés dans le job `rust-db`
//! (`cargo test -p rmm-server-core -- --ignored`) ; voir `tests/common/mod.rs`.

use time::Duration;
use uuid::Uuid;

use crate::repo::enrollment::NewEnrollmentToken;
use crate::repo::groups::ConsentMode;
use crate::{AuditEvent, Database, DatabaseConfig, OrgId, OrgRole, OrgScope, PageRequest, UserId};

async fn database() -> Database {
    let url = std::env::var("DATABASE_URL").expect(
        "DATABASE_URL absent : ces tests tournent dans le job rust-db (services: [postgres])",
    );
    let config = DatabaseConfig::new(url, 3).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

fn owner() -> OrgScope {
    OrgScope::from_verified_claims(
        OrgId::new(format!("org_{}", Uuid::new_v4().simple())).expect("org"),
        UserId::new("user_test").expect("user"),
        OrgRole::Owner,
    )
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_journal_d_audit_ne_se_modifie_pas() {
    let db = database().await;
    let scope = owner();
    db.record_audit(&scope, AuditEvent::new("test.append_only"))
        .await
        .expect("audit");
    let refused =
        sqlx::query("UPDATE rmm.audit_log SET action = 'falsifié' WHERE organization_id = $1")
            .bind(scope.org_id().as_str())
            .execute(db.pool())
            .await;
    assert!(
        refused.is_err(),
        "la modification d'une entrée doit échouer"
    );
    let entries = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    assert_eq!(entries.items[0].action, "test.append_only");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_purge_respecte_la_retention() {
    let db = database().await;
    let scope = owner();
    db.record_audit(&scope, AuditEvent::new("test.recent"))
        .await
        .expect("audit");
    sqlx::query(
        "INSERT INTO rmm.audit_log (organization_id, occurred_at, actor_kind, actor_id, action, outcome) \
         VALUES ($1, now() - interval '400 days', 'system', 'system:test', 'test.ancien', 'success')",
    )
    .bind(scope.org_id().as_str())
    .execute(db.pool())
    .await
    .expect("entrée ancienne");
    let deleted = db.purge_audit_older_than(365).await.expect("purge");
    assert!(deleted >= 1);
    let entries = db
        .list_audit(&scope, PageRequest::default())
        .await
        .expect("audit");
    let actions: Vec<&str> = entries.items.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(actions, vec!["test.recent"]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s11_le_jeton_est_stocke_hache() {
    let db = database().await;
    let scope = owner();
    let group = db
        .create_group(&scope, "Postes", ConsentMode::Notify)
        .await
        .expect("groupe");
    let (token, secret) = db
        .create_enrollment_token(
            &scope,
            NewEnrollmentToken {
                group_id: group.id,
                label: "test".into(),
                valid_for: Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton");
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM rmm.enrollment_tokens WHERE id = $1")
            .bind(token.id.0)
            .fetch_one(db.pool())
            .await
            .expect("ligne");
    assert_eq!(stored.len(), 32);
    assert_ne!(stored.as_slice(), secret.expose().as_bytes());
    // Le secret n'apparaît nulle part dans la ligne ni dans l'audit.
    let row_text: String =
        sqlx::query_scalar("SELECT t::text FROM rmm.enrollment_tokens t WHERE id = $1")
            .bind(token.id.0)
            .fetch_one(db.pool())
            .await
            .expect("ligne");
    assert!(!row_text.contains(secret.expose()));
    let audit_text: Vec<String> =
        sqlx::query_scalar("SELECT details::text FROM rmm.audit_log WHERE organization_id = $1")
            .bind(scope.org_id().as_str())
            .fetch_all(db.pool())
            .await
            .expect("audit");
    assert!(audit_text.iter().all(|d| !d.contains(secret.expose())));
}
