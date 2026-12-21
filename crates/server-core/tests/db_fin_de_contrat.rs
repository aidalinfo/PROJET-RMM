//! Fin de contrat et purges de conservation (issue #234) : échéance à J+30, mode test, idempotence,
//! trace au journal de l'instance, couverture de toutes les tables d'organisation, et historique en
//! mode test.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::ids::AgentId;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::retention::{
    AUDIT_LOG, KEPT_ORGANIZATION_TABLES, ORGANIZATION_DATA_PURGED_ACTION, ORGANIZATION_TABLES,
    PurgeMode,
};
use rmm_server_core::{AuditEvent, AuditFilter, Database, InstanceAuditor, OrgId, PageRequest};
use time::{Duration, OffsetDateTime};

async fn pool() -> sqlx::PgPool {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL (job rust-db)");
    sqlx::PgPool::connect(&url).await.expect("connexion")
}

/// Résilie `org` à `ended_at`, échéance `due` (ce que fait la console).
async fn end_contract(
    pool: &sqlx::PgPool,
    org: &OrgId,
    ended_at: OffsetDateTime,
    due: OffsetDateTime,
) {
    sqlx::query(
        "INSERT INTO rmm.organization_contracts (organization_id, ended_at, ended_by, purge_due_at) \
         VALUES ($1, $2, 'system:test', $3)",
    )
    .bind(org.as_str())
    .bind(ended_at)
    .bind(due)
    .execute(pool)
    .await
    .expect("fin de contrat");
}

async fn rows_of(pool: &sqlx::PgPool, org: &OrgId) -> i64 {
    let mut total = 0;
    for (table, column, _) in &ORGANIZATION_TABLES {
        let n: i64 = sqlx::query_scalar(&format!(
            "SELECT count(*) FROM rmm.{table} WHERE {column} = $1"
        ))
        .bind(org.as_str())
        .fetch_one(pool)
        .await
        .expect("compte");
        total += n;
    }
    total
}

async fn purged_entries(db: &Database, org: &OrgId) -> usize {
    db.list_instance_audit(
        &InstanceAuditor::system(),
        &AuditFilter {
            action: Some(ORGANIZATION_DATA_PURGED_ACTION.to_owned()),
            target_id: Some(org.as_str().to_owned()),
            ..AuditFilter::default()
        },
        PageRequest::first(50),
    )
    .await
    .expect("journal de l'instance")
    .items
    .len()
}

/// Une organisation avec un peu de tout : groupe, machine enrôlée, inventaire, audit.
async fn populated(db: &Database) -> OrgId {
    let org = random_org();
    let scope = owner(&org);
    let g = group(db, &scope, "Siège").await;
    let agent = enrolled_machine(db, &scope, &g, "PC-1").await;
    db.store_inventory(
        &scope,
        agent.machine.id,
        &inventory("PC-1", &[("Logiciel", "1.0")]),
    )
    .await
    .expect("inventaire");
    db.record_audit(&scope, AuditEvent::new("test.event"))
        .await
        .expect("audit");
    org
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_fin_de_contrat_couvre_toutes_les_tables_d_organisation() {
    let db = database().await;
    let scoped = db.organization_scoped_tables().await.expect("tables");
    let mut listed: Vec<String> = ORGANIZATION_TABLES
        .iter()
        .map(|(t, _, _)| (*t).to_owned())
        .chain(KEPT_ORGANIZATION_TABLES.iter().map(|t| (*t).to_owned()))
        .collect();
    listed.sort();
    assert_eq!(
        listed, scoped,
        "une table d'organisation n'est ni supprimée à la fin de contrat ni déclarée gardée : \
         ajoutez-la à ORGANIZATION_TABLES (repo/retention.rs)"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_donnees_sont_supprimees_a_l_echeance_et_pas_avant() {
    let db = database().await;
    let pool = pool().await;
    let org = populated(&db).await;
    let now = OffsetDateTime::now_utc();
    end_contract(&pool, &org, now, now + Duration::days(30)).await;
    assert!(db.organization_closed(&org).await.expect("fermée"));

    // J+29 : rien.
    let before = now + Duration::days(29);
    assert!(
        !db.ended_organizations_due(before)
            .await
            .expect("échues")
            .contains(&org)
    );
    assert_eq!(
        db.purge_ended_organization(&org, before, PurgeMode::Apply)
            .await
            .expect("purge"),
        None
    );
    assert!(
        rows_of(&pool, &org).await > 0,
        "rien n'est supprimé avant l'échéance"
    );

    // J+30 : tout. La purge rend les agents des machines supprimées, dont le planificateur coupe
    // les sessions encore ouvertes (issue #308).
    let agents: Vec<AgentId> = sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT public_key FROM rmm.machines WHERE organization_id = $1",
    )
    .bind(org.as_str())
    .fetch_all(&pool)
    .await
    .expect("clés")
    .iter()
    .map(|key| AgentId::from_public_key(&key.as_slice().try_into().expect("32 octets")))
    .collect();
    assert_eq!(agents.len(), 1);
    let due = now + Duration::days(30);
    assert!(
        db.ended_organizations_due(due)
            .await
            .expect("échues")
            .contains(&org)
    );
    let purge = db
        .purge_ended_organization(&org, due, PurgeMode::Apply)
        .await
        .expect("purge")
        .expect("échue");
    assert!(
        purge.counts.get("machines").copied().unwrap_or(0) == 1,
        "{purge:?}"
    );
    assert_eq!(purge.agents, agents, "agents dont la session est à couper");
    assert!(
        purge.counts.get("audit_log").copied().unwrap_or(0) >= 1,
        "{purge:?}"
    );
    assert_eq!(rows_of(&pool, &org).await, 0, "toutes les données du parc");
    let contract = db
        .organization_contract(&org)
        .await
        .expect("lecture")
        .expect("la trace reste");
    assert!(contract.data_purged_at.is_some());
    assert!(contract.accounts_purged_at.is_none(), "la console suit");
    assert!(db.organization_closed(&org).await.expect("toujours fermée"));
    assert_eq!(purged_entries(&db, &org).await, 1);

    // Idempotent : relancer ne change rien, n'écrit rien.
    assert_eq!(
        db.purge_ended_organization(&org, due, PurgeMode::Apply)
            .await
            .expect("relance"),
        None
    );
    assert!(
        !db.ended_organizations_due(due)
            .await
            .expect("échues")
            .contains(&org)
    );
    assert_eq!(purged_entries(&db, &org).await, 1);
}

/// Issue #320 : une machine supprimée de l'organisation résiliée, puis réenrôlée ailleurs avec la
/// même identité, n'est pas dans la liste des sessions à couper.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_purge_ne_coupe_pas_une_machine_reenrolee_ailleurs() {
    let db = database().await;
    let pool = pool().await;
    let (ended, other) = (random_org(), random_org());
    let (a, b) = (owner(&ended), owner(&other));
    let group_a = group(&db, &a, "Postes").await;
    let group_b = group(&db, &b, "Postes").await;
    let kept = enrolled_machine(&db, &a, &group_a, "PC-RESTE").await;

    let key = random_key();
    let mut moved = Vec::new();
    for (scope, group) in [(&a, &group_a), (&b, &group_b)] {
        let (_, secret) = db
            .create_enrollment_token(
                scope,
                NewEnrollmentToken {
                    group_id: group.id,
                    label: "jeton".into(),
                    valid_for: Duration::hours(1),
                    max_uses: 1,
                },
            )
            .await
            .expect("jeton");
        let session = db
            .enroll_agent(secret.expose(), &key, &agent_info("PC-PARTI"))
            .await
            .expect("enrôlement");
        if moved.is_empty() {
            db.delete_machine(scope, session.machine.id)
                .await
                .expect("suppression");
        }
        moved.push(session.machine.agent_id);
    }
    assert_eq!(moved[0], moved[1], "même identité d'agent");

    let now = OffsetDateTime::now_utc();
    end_contract(
        &pool,
        &ended,
        now - Duration::days(31),
        now - Duration::days(1),
    )
    .await;
    let purge = db
        .purge_ended_organization(&ended, now, PurgeMode::Apply)
        .await
        .expect("purge")
        .expect("échue");
    assert_eq!(purge.agents, vec![kept.machine.agent_id]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_mode_test_compte_sans_rien_supprimer() {
    let db = database().await;
    let pool = pool().await;
    let org = populated(&db).await;
    let now = OffsetDateTime::now_utc();
    end_contract(
        &pool,
        &org,
        now - Duration::days(31),
        now - Duration::days(1),
    )
    .await;
    let rows = rows_of(&pool, &org).await;

    let purge = db
        .purge_ended_organization(&org, now, PurgeMode::DryRun)
        .await
        .expect("mode test")
        .expect("échue");
    assert_eq!(
        i64::try_from(purge.total()).expect("total"),
        rows,
        "mêmes lignes que la purge"
    );
    assert_eq!(rows_of(&pool, &org).await, rows, "rien n'est supprimé");
    let contract = db
        .organization_contract(&org)
        .await
        .expect("lecture")
        .expect("contrat");
    assert!(contract.data_purged_at.is_none(), "rien n'est marqué");
    assert_eq!(purged_entries(&db, &org).await, 0);

    // L'historique aussi : une entrée d'audit vieille de 400 jours est comptée, pas supprimée.
    sqlx::query(
        "INSERT INTO rmm.audit_log (organization_id, occurred_at, actor_kind, actor_id, action, outcome) \
         VALUES ($1, now() - interval '400 days', 'system', 'system:test', 'test.old', 'success')",
    )
    .bind(org.as_str())
    .execute(&pool)
    .await
    .expect("entrée ancienne");
    let counted = db
        .history_rule(&AUDIT_LOG, 365, PurgeMode::DryRun)
        .await
        .expect("mode test");
    assert!(counted >= 1);
    let still: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rmm.audit_log WHERE organization_id = $1 AND action = 'test.old'",
    )
    .bind(org.as_str())
    .fetch_one(&pool)
    .await
    .expect("compte");
    assert_eq!(still, 1, "le mode test ne supprime pas l'historique");

    // Puis la vraie purge supprime ce que le mode test a compté.
    assert!(
        db.purge_ended_organization(&org, now, PurgeMode::Apply)
            .await
            .expect("purge")
            .is_some()
    );
    assert_eq!(rows_of(&pool, &org).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_resiliation_annulee_rouvre_l_organisation_sans_rien_supprimer() {
    let db = database().await;
    let pool = pool().await;
    let org = populated(&db).await;
    let now = OffsetDateTime::now_utc();
    end_contract(
        &pool,
        &org,
        now - Duration::days(31),
        now - Duration::days(1),
    )
    .await;
    // Annulation par la console : la ligne est retirée.
    sqlx::query("DELETE FROM rmm.organization_contracts WHERE organization_id = $1")
        .bind(org.as_str())
        .execute(&pool)
        .await
        .expect("annulation");
    assert!(!db.organization_closed(&org).await.expect("rouverte"));
    assert_eq!(
        db.purge_ended_organization(&org, now, PurgeMode::Apply)
            .await
            .expect("purge"),
        None
    );
    assert!(rows_of(&pool, &org).await > 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_migration_refuse_une_echeance_avant_la_fin_de_contrat() {
    let pool = pool().await;
    let org = random_org();
    let now = OffsetDateTime::now_utc();
    let refused = sqlx::query(
        "INSERT INTO rmm.organization_contracts (organization_id, ended_at, ended_by, purge_due_at) \
         VALUES ($1, $2, 'system:test', $3)",
    )
    .bind(org.as_str())
    .bind(now)
    .bind(now - Duration::days(1))
    .execute(&pool)
    .await;
    assert!(refused.is_err());
}
