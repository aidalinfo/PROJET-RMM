//! Ordre des verrous « le parent avant ses cibles » (module `repo` de rmm-server-core) : le retrait
//! d'une machine croise sans interblocage le planificateur et les rapports d'agents qui écrivent
//! les mêmes campagnes, déploiements et cibles.
//!
//! Chaque test orchestre deux transactions qui se croisent, de façon déterministe : une connexion
//! directe tient un verrou, l'opération testée part et **attend** derrière lui (constaté dans
//! `pg_stat_activity` par `pg_blocking_pids`, jamais par une durée), puis l'autre transaction
//! poursuit et valide. Avec l'ordre inverse, PostgreSQL détecte l'interblocage (`40P01`, après
//! `deadlock_timeout`) et annule l'une des deux : le test échoue.
//!
//! Marqués `#[ignore = "…"]` : exécutés dans le job `rust-db` (`cargo test -- --ignored`).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration as StdDuration;

use common::*;
use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_server_core::repo::agent_updates::{
    CampaignStatus, CampaignTargets, NewAgentRelease, NewCampaign, UpdateTargetStatus,
};
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentStatus, DeploymentTargets, NewDeployment, TargetClaim,
    TargetOutcome, TargetStatus,
};
use rmm_server_core::store::StoredFile;
use rmm_server_core::{Database, Error, MachineId, OrgScope, PageRequest};
use sqlx::Connection;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Délai au-delà duquel une étape est tenue pour bloquée : bien plus que `deadlock_timeout`
/// (1 s par défaut), pour que PostgreSQL ait tranché tout interblocage avant.
const STEP: StdDuration = StdDuration::from_secs(30);

async fn raw_connection() -> sqlx::PgConnection {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL (job rust-db)");
    sqlx::PgConnection::connect(&url)
        .await
        .expect("connexion directe")
}

/// Ouvre une transaction sur `conn` et y verrouille `FOR UPDATE` la ligne `id` de `table` (liste
/// fixe des tests). Rend le numéro de processus serveur de la connexion.
async fn hold_row_lock(conn: &mut sqlx::PgConnection, table: &str, id: Uuid) -> i32 {
    sqlx::query("BEGIN")
        .execute(&mut *conn)
        .await
        .expect("BEGIN");
    let locked: Option<i32> = sqlx::query_scalar(&format!(
        "SELECT 1 FROM rmm.{table} WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .expect("verrou");
    assert_eq!(locked, Some(1), "ligne {id} de {table} introuvable");
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *conn)
        .await
        .expect("pg_backend_pid")
}

/// Attend qu'une session attende un verrou tenu par la session `blocker` ; rend son numéro de
/// processus. Échoue si `task` se termine avant (elle n'a rien attendu).
async fn wait_blocked_by<T>(
    observer: &mut sqlx::PgConnection,
    blocker: i32,
    task: &tokio::task::JoinHandle<T>,
) -> i32 {
    let waited = tokio::time::timeout(STEP, async {
        loop {
            assert!(
                !task.is_finished(),
                "l'opération s'est terminée sans attendre le verrou de la session {blocker}"
            );
            let waiting: Option<i32> = sqlx::query_scalar(
                "SELECT pid FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)) LIMIT 1",
            )
            .bind(blocker)
            .fetch_optional(&mut *observer)
            .await
            .expect("pg_stat_activity");
            if let Some(pid) = waiting {
                return pid;
            }
            tokio::time::sleep(StdDuration::from_millis(20)).await;
        }
    })
    .await;
    waited.expect("aucune session n'attend le verrou")
}

/// Exécute `sql` dans la transaction ouverte sur `conn`, puis la valide. Un interblocage
/// (`40P01`) fait échouer le test.
async fn finish(conn: &mut sqlx::PgConnection, sql: &str, binds: (Uuid, MachineId)) {
    let step = async {
        let done = sqlx::query(sql)
            .bind(binds.0)
            .bind(binds.1.0)
            .execute(&mut *conn)
            .await
            .expect("écriture de la cible : pas d'interblocage");
        assert_eq!(done.rows_affected(), 1, "{sql}");
        sqlx::query("COMMIT")
            .execute(&mut *conn)
            .await
            .expect("COMMIT");
    };
    tokio::time::timeout(STEP, step)
        .await
        .expect("écriture de la cible bloquée");
}

async fn join<T>(task: tokio::task::JoinHandle<T>, what: &str) -> T {
    tokio::time::timeout(STEP, task)
        .await
        .unwrap_or_else(|_| panic!("{what} : bloqué"))
        .unwrap_or_else(|e| panic!("{what} : {e}"))
}

fn updates_deployment(machines: Vec<MachineId>) -> NewDeployment {
    NewDeployment {
        name: "Correctifs".into(),
        payload: DeploymentPayload::WindowsUpdates(Vec::new()),
        targets: DeploymentTargets::Machines(machines),
        start_at: None,
        expires_at: None,
        maintenance_window: None,
        max_concurrency: None,
        max_attempts: None,
        timeout_secs: None,
    }
}

/// Campagne vers une version d'agent Windows x86_64 publiée pour l'occasion (numéro unique).
async fn campaign(db: &Database, scope: &OrgScope, machines: Vec<MachineId>) -> Uuid {
    let version = format!(
        "9.3.0-verrous.{}",
        &Uuid::new_v4().simple().to_string()[..8]
    );
    db.publish_agent_release(
        scope,
        NewAgentRelease {
            version: version.clone(),
            os_family: OsFamily::Windows,
            arch: Arch::X86_64,
            kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
            file_name: "rmm-agent.exe".into(),
            notes: String::new(),
            update_signature: None,
        },
        StoredFile {
            sha256: [0x7e; 32],
            size: 10,
        },
    )
    .await
    .expect("version publiée");
    db.create_agent_update_campaign(
        scope,
        NewCampaign {
            name: "Mise à jour".into(),
            version,
            targets: CampaignTargets::Machines(machines),
            batch_size: Some(10),
            failure_threshold_percent: None,
            rollback_after_secs: None,
            deadline_hours: None,
        },
    )
    .await
    .expect("campagne")
    .id
    .0
}

/// Le planificateur tient la campagne (`evaluate_campaign`, `claim_update_targets`) quand la
/// machine est retirée ; il envoie ensuite l'ordre à cette machine. Le retrait attend la campagne
/// avant de toucher la cible : les deux aboutissent, la cible finit close par le retrait.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn retrait_pendant_que_le_planificateur_tient_la_campagne() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let machine = enrolled_machine(&db, &scope, &g, "PC-VERROU-C")
        .await
        .machine
        .id;
    let campaign_id = campaign(&db, &scope, vec![machine]).await;

    let mut scheduler = raw_connection().await;
    let scheduler_pid = hold_row_lock(&mut scheduler, "agent_update_campaigns", campaign_id).await;
    let removal = {
        let (db, scope) = (db.clone(), scope.clone());
        tokio::spawn(async move { db.delete_machine(&scope, machine).await })
    };
    let mut observer = raw_connection().await;
    wait_blocked_by(&mut observer, scheduler_pid, &removal).await;
    // Réservation de la machine, comme `claim_update_targets`, verrou de la campagne tenu.
    finish(
        &mut scheduler,
        "UPDATE rmm.agent_update_targets SET status = 'sent', dispatched_at = now(), \
         updated_at = now() WHERE campaign_id = $1 AND machine_id = $2 AND status = 'pending'",
        (campaign_id, machine),
    )
    .await;
    join(removal, "retrait")
        .await
        .expect("retrait : pas d'interblocage");

    let id = rmm_server_core::UpdateCampaignId(campaign_id);
    let targets = db
        .list_agent_update_targets(&scope, id)
        .await
        .expect("cibles");
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].status, UpdateTargetStatus::Cancelled);
    assert!(targets[0].machine_deleted);
    assert_eq!(
        db.get_agent_update_campaign(&scope, id)
            .await
            .expect("campagne")
            .status,
        CampaignStatus::Completed
    );
}

/// Le planificateur tient le déploiement (`claim_targets`) quand la machine est retirée ; il
/// réserve ensuite cette machine. Le retrait attend le déploiement avant de toucher la cible.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn retrait_pendant_que_le_planificateur_tient_le_deploiement() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let machine = enrolled_machine(&db, &scope, &g, "PC-VERROU-D")
        .await
        .machine
        .id;
    let deployment = db
        .create_deployment(
            &scope,
            updates_deployment(vec![machine]),
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("déploiement")
        .id;

    let mut scheduler = raw_connection().await;
    let scheduler_pid = hold_row_lock(&mut scheduler, "deployments", deployment.0).await;
    let removal = {
        let (db, scope) = (db.clone(), scope.clone());
        tokio::spawn(async move { db.delete_machine(&scope, machine).await })
    };
    let mut observer = raw_connection().await;
    wait_blocked_by(&mut observer, scheduler_pid, &removal).await;
    // Réservation de la machine, comme `claim_targets`, verrou du déploiement tenu.
    finish(
        &mut scheduler,
        "UPDATE rmm.deployment_targets SET status = 'running', attempts = attempts + 1, \
         dispatched_at = now() WHERE deployment_id = $1 AND machine_id = $2 \
         AND status = 'pending'",
        (deployment.0, machine),
    )
    .await;
    join(removal, "retrait")
        .await
        .expect("retrait : pas d'interblocage");

    let target = db
        .get_deployment_target(&scope, deployment, machine)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Cancelled);
    assert!(target.machine_deleted);
    assert_eq!(
        db.get_deployment(&scope, deployment)
            .await
            .expect("déploiement")
            .status,
        DeploymentStatus::Completed
    );
}

/// L'agent rapporte l'issue de son installation (`record_target_outcome`) pendant le retrait de sa
/// machine, qui vise aussi une campagne. Le retrait a verrouillé le déploiement et attend la
/// campagne (tenue par le planificateur) ; le rapport doit alors attendre le déploiement **avant**
/// de prendre la cible, sinon chacun tiendrait ce que l'autre attend. Les deux méthodes réelles
/// tournent : le retrait clôt la cible, le rapport ne trouve plus d'installation en cours.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn rapport_d_agent_pendant_le_retrait_de_sa_machine() {
    let db = database().await;
    let scope = owner(&random_org());
    let g = group(&db, &scope, "Postes").await;
    let session = enrolled_machine(&db, &scope, &g, "PC-VERROU-R").await;
    let (machine, agent) = (session.machine.id, session.machine.agent_id);
    let now = OffsetDateTime::now_utc();
    let deployment = db
        .create_deployment(&scope, updates_deployment(vec![machine]), now)
        .await
        .expect("déploiement")
        .id;
    let claimed = db
        .claim_targets(
            &scope,
            deployment,
            &[TargetClaim {
                machine_id: machine,
                download_token_hash: None,
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("installation en cours");
    assert_eq!(claimed.len(), 1);
    let campaign_id = campaign(&db, &scope, vec![machine]).await;

    let mut scheduler = raw_connection().await;
    let scheduler_pid = hold_row_lock(&mut scheduler, "agent_update_campaigns", campaign_id).await;
    let removal = {
        let (db, scope) = (db.clone(), scope.clone());
        tokio::spawn(async move { db.delete_machine(&scope, machine).await })
    };
    let mut observer = raw_connection().await;
    let removal_pid = wait_blocked_by(&mut observer, scheduler_pid, &removal).await;
    let report = {
        let (db, scope) = (db.clone(), scope.clone());
        tokio::spawn(async move {
            db.record_target_outcome(
                &scope,
                deployment,
                machine,
                Some(agent),
                TargetOutcome::failure("échec rapporté par l'agent"),
                OffsetDateTime::now_utc(),
            )
            .await
        })
    };
    wait_blocked_by(&mut observer, removal_pid, &report).await;
    tokio::time::timeout(STEP, sqlx::query("COMMIT").execute(&mut scheduler))
        .await
        .expect("COMMIT bloqué")
        .expect("COMMIT");

    join(removal, "retrait")
        .await
        .expect("retrait : pas d'interblocage");
    match join(report, "rapport").await {
        Err(Error::NotFound) => {}
        other => panic!("rapport : NotFound attendu (installation close), obtenu {other:?}"),
    }
    let target = db
        .get_deployment_target(&scope, deployment, machine)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Cancelled);
    let targets = db
        .list_agent_update_targets(&scope, rmm_server_core::UpdateCampaignId(campaign_id))
        .await
        .expect("cibles de campagne");
    assert_eq!(targets[0].status, UpdateTargetStatus::Cancelled);
    let events = db
        .list_deployment_events(&scope, deployment, PageRequest::first(50))
        .await
        .expect("journal");
    assert!(
        events
            .items
            .iter()
            .any(|e| e.kind == "cancelled" && e.machine_id == Some(machine)),
        "{:?}",
        events.items
    );
}
