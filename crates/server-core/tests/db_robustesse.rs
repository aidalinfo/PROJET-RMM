//! Robustesse de l'état serveur (PostgreSQL) : résultats de déploiement rattachés à leur
//! tentative et enregistrés une seule fois, cible relâchée d'un déploiement annulé, exécutions de
//! commandes orphelines closes, verrou consultatif du contenu des paquets, traçabilité des
//! arguments d'installation corrigés (S8).
//!
//! Marqués `#[ignore = "…"]` : exécutés dans le job `rust-db` (`cargo test -- --ignored`).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration as StdDuration;

use common::*;
use rmm_protocol::command::{ExecContext, OutputStream, Shell};
use rmm_protocol::ids::{AgentId, DeploymentId};
use rmm_protocol::messages::AgentMessage;
use rmm_protocol::package::{InstallStatus, PackageResult};
use rmm_server_core::repo::commands::{
    CommandResult, MAX_RESULTS_OUTPUT_BYTES, MAX_STORED_OUTPUT_BYTES, NO_RESULT_REASON,
    NewCommandJob, ResultStatus, SESSION_LOST_REASON,
};
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentStatus, DeploymentTargets, NewDeployment, TargetClaim,
    TargetOutcome, TargetStatus,
};
use rmm_server_core::repo::enrollment::AgentSession;
use rmm_server_core::repo::packages::{
    NewPackage, NewPackageVersion, PackageKind, PackageVersionUpdate, package_file_lock_key,
};
use rmm_server_core::store::{PackageStore, StoredFile};
use rmm_server_core::{Database, MachineId, OrgScope, PackageVersionId, PageRequest};
use sqlx::Connection;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn page() -> PageRequest {
    PageRequest::first(200)
}

async fn version(db: &Database, scope: &OrgScope, kind: PackageKind) -> PackageVersionId {
    let package = db
        .create_package(
            scope,
            NewPackage {
                name: format!("Paquet {}", Uuid::new_v4().simple()),
                description: String::new(),
            },
        )
        .await
        .expect("paquet");
    let winget = kind == PackageKind::Winget;
    db.create_package_version(
        scope,
        package.id,
        NewPackageVersion {
            version: "1.0".into(),
            kind,
            install_args: Vec::new(),
            success_exit_codes: Vec::new(),
            timeout_secs: None,
            winget_id: winget.then(|| "7zip.7zip".to_owned()),
            winget_version: None,
            winget_source: None,
        },
    )
    .await
    .expect("version")
    .id
}

/// Organisation, machine Windows enrôlée et déploiement winget de `max_attempts` tentatives.
async fn deployment(
    db: &Database,
    max_attempts: u32,
) -> (OrgScope, AgentSession, DeploymentId, OffsetDateTime) {
    let org = random_org();
    let scope = owner(&org);
    let group = group(db, &scope, "Postes").await;
    let agent = enrolled_machine(db, &scope, &group, "PC-ROBUSTE").await;
    let version = version(db, &scope, PackageKind::Winget).await;
    let now = OffsetDateTime::now_utc();
    let deployment = db
        .create_deployment(
            &scope,
            NewDeployment {
                name: "Robustesse".into(),
                payload: DeploymentPayload::Package(version),
                targets: DeploymentTargets::Machines(vec![agent.machine.id]),
                start_at: None,
                expires_at: None,
                maintenance_window: None,
                max_concurrency: None,
                max_attempts: Some(max_attempts),
                timeout_secs: Some(600),
            },
            now,
        )
        .await
        .expect("déploiement");
    (scope, agent, deployment.id, now)
}

async fn claim(db: &Database, scope: &OrgScope, id: DeploymentId, machine: MachineId) {
    let now = OffsetDateTime::now_utc();
    let claimed = db
        .claim_targets(
            scope,
            id,
            &[TargetClaim {
                machine_id: machine,
                download_token_hash: None,
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation");
    assert_eq!(
        claimed.iter().map(|c| c.machine_id).collect::<Vec<_>>(),
        vec![machine]
    );
}

fn package_result(id: DeploymentId, status: InstallStatus) -> AgentMessage {
    AgentMessage::PackageResult(PackageResult {
        deployment_id: id,
        status,
        exit_code: Some(0),
        started_at: OffsetDateTime::now_utc(),
        duration_ms: 10,
        log_tail: "journal".into(),
        attempt: None,
    })
}

fn success() -> InstallStatus {
    InstallStatus::Succeeded {
        reboot_required: false,
    }
}

async fn event_count(db: &Database, scope: &OrgScope, id: DeploymentId) -> usize {
    db.list_deployment_events(scope, id, page())
        .await
        .expect("journal")
        .items
        .len()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m2_un_resultat_d_une_autre_tentative_ne_clot_pas_la_tentative_en_cours() {
    let db = database().await;
    let (scope, agent, id, now) = deployment(&db, 3).await;
    let machine = agent.machine.id;
    claim(&db, &scope, id, machine).await;
    // Tentative 1 sans résultat, close à son échéance : relancée.
    assert_eq!(
        db.expire_overdue_targets(&scope, id, now + Duration::hours(2))
            .await
            .expect("échéance"),
        1
    );
    claim(&db, &scope, id, machine).await;
    let target = db
        .get_deployment_target(&scope, id, machine)
        .await
        .expect("cible");
    assert_eq!((target.status, target.attempts), (TargetStatus::Running, 2));
    let events = event_count(&db, &scope, id).await;

    // Le résultat tardif de la tentative 1 est ignoré : la tentative 2 reste en cours.
    let late = TargetOutcome {
        attempt: Some(1),
        ..TargetOutcome::failure("résultat tardif de la tentative 1")
    };
    assert_not_found(
        db.record_target_outcome(&scope, id, machine, Some(agent.machine.agent_id), late, now)
            .await,
        "résultat d'une autre tentative",
    );
    let target = db
        .get_deployment_target(&scope, id, machine)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Running);
    assert!(target.failure_reason.is_none());
    assert_eq!(event_count(&db, &scope, id).await, events, "rien consigné");

    // Le résultat de la tentative 2 est enregistré.
    let current = TargetOutcome {
        success: true,
        cancelled: false,
        failure_reason: None,
        attempt: Some(2),
        ..TargetOutcome::failure("")
    };
    let status = db
        .record_target_outcome(
            &scope,
            id,
            machine,
            Some(agent.machine.agent_id),
            current,
            now,
        )
        .await
        .expect("issue de la tentative 2");
    assert_eq!(status, TargetStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m2_un_resultat_sans_tentative_reste_accepte() {
    let db = database().await;
    let (scope, agent, id, now) = deployment(&db, 1).await;
    claim(&db, &scope, id, agent.machine.id).await;
    let outcome = TargetOutcome {
        success: true,
        cancelled: false,
        failure_reason: None,
        ..TargetOutcome::failure("")
    };
    assert_eq!(outcome.attempt, None);
    let status = db
        .record_target_outcome(
            &scope,
            id,
            agent.machine.id,
            Some(agent.machine.agent_id),
            outcome,
            now,
        )
        .await
        .expect("issue sans tentative");
    assert_eq!(status, TargetStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m1_un_resultat_d_agent_s_enregistre_une_fois_meme_rejoue() {
    let db = database().await;
    let (scope, agent, id, now) = deployment(&db, 1).await;
    let machine = agent.machine.id;
    claim(&db, &scope, id, machine).await;
    let message = package_result(id, success());
    // Enregistré par la passerelle, avec la portée de l'agent.
    let first = db
        .record_agent_deployment_message(
            &agent.scope,
            machine,
            agent.machine.agent_id,
            &message,
            now,
        )
        .await
        .expect("passerelle");
    assert_eq!(first, Some(TargetStatus::Succeeded));
    let events = event_count(&db, &scope, id).await;
    // Puis reçu diffusé par le planificateur, avec sa portée système : rien ne change.
    let system = OrgScope::system_for(scope.org_id().clone(), "scheduler");
    let again = db
        .record_agent_deployment_message(&system, machine, agent.machine.agent_id, &message, now)
        .await
        .expect("planificateur");
    assert_eq!(again, None);
    assert_eq!(event_count(&db, &scope, id).await, events);
    let deployment = db.get_deployment(&scope, id).await.expect("déploiement");
    assert_eq!(deployment.status, DeploymentStatus::Completed);
    assert_eq!(deployment.counts.succeeded, 1);

    // Un autre agent qui parlerait pour cette machine est ignoré.
    let impostor = AgentId::from_public_key(&random_key());
    assert_eq!(
        db.record_agent_deployment_message(&system, machine, impostor, &message, now)
            .await
            .expect("imposteur"),
        None
    );
    // Un message sans rapport avec un déploiement n'enregistre rien.
    assert_eq!(
        db.record_agent_deployment_message(
            &system,
            machine,
            agent.machine.agent_id,
            &AgentMessage::Pong { seq: 1 },
            now,
        )
        .await
        .expect("sans rapport"),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_cible_relachee_d_un_deploiement_annule_est_close() {
    let db = database().await;
    let (scope, agent, id, now) = deployment(&db, 1).await;
    let machine = agent.machine.id;
    claim(&db, &scope, id, machine).await;
    // Relâchée pendant que le déploiement est actif : de nouveau en attente.
    assert_eq!(
        db.release_target(&scope, id, machine, "agent déconnecté", now)
            .await
            .expect("relâche"),
        TargetStatus::Pending
    );
    claim(&db, &scope, id, machine).await;
    // Annulé entre la réservation et l'envoi : la cible relâchée est close, pas remise en attente.
    db.cancel_deployment(&scope, id, now)
        .await
        .expect("annulation");
    let active = db
        .scheduler_active_deployments()
        .await
        .expect("déploiements parcourus");
    let listed = active.iter().find(|d| d.id == id).expect("annulé parcouru");
    assert!(!listed.active, "un annulé parcouru n'est pas actif");
    assert_eq!(
        db.release_target(&scope, id, machine, "agent déconnecté", now)
            .await
            .expect("relâche"),
        TargetStatus::Cancelled
    );
    let target = db
        .get_deployment_target(&scope, id, machine)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Cancelled);
    assert_eq!(
        target.attempts, 0,
        "ordre jamais remis : tentative non comptée"
    );
    assert!(target.finished_at.is_some());
    let deployment = db.get_deployment(&scope, id).await.expect("déploiement");
    assert_eq!(deployment.counts.pending, 0);
    assert_eq!(deployment.counts.running, 0);
    assert!(
        !db.scheduler_active_deployments()
            .await
            .expect("déploiements parcourus")
            .iter()
            .any(|d| d.id == id),
        "plus rien à parcourir"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m3_les_executions_orphelines_sont_closes_en_echec() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Postes").await;
    let lost = enrolled_machine(&db, &scope, &group, "PC-PERDU").await;
    let other = enrolled_machine(&db, &scope, &group, "PC-AUTRE").await;
    let job = |timeout_secs: u32| NewCommandJob {
        shell: Shell::PowerShell,
        context: ExecContext::System,
        script: "Get-Date".into(),
        parameters: Vec::new(),
        script_id: None,
        timeout_secs,
        max_output_bytes: 1024,
        machines: vec![lost.machine.id, other.machine.id],
    };
    let created = db.create_command_job(&scope, job(60)).await.expect("ordre");
    assert_eq!(created.dispatch.len(), 2);
    let now = OffsetDateTime::now_utc();
    db.mark_command_running(&lost.scope, created.job.id, lost.machine.id, now)
        .await
        .expect("démarrée");

    // Fin de session de l'agent de PC-PERDU : ses exécutions en vol sont closes, pas celles des
    // autres machines.
    assert_eq!(
        db.fail_inflight_commands(&lost.scope, lost.machine.id)
            .await
            .expect("fin de session"),
        1
    );
    let result = db
        .get_command_result(&scope, created.job.id, lost.machine.id)
        .await
        .expect("résultat");
    assert_eq!(result.status, ResultStatus::Failed);
    assert_eq!(result.failure_reason.as_deref(), Some(SESSION_LOST_REASON));
    assert!(result.finished_at.is_some());
    let untouched = db
        .get_command_result(&scope, created.job.id, other.machine.id)
        .await
        .expect("résultat");
    assert_eq!(untouched.status, ResultStatus::Pending);
    // Un agent ne clôt pas les exécutions d'une autre machine.
    assert_eq!(
        db.fail_inflight_commands(&lost.scope, other.machine.id)
            .await
            .expect("autre machine"),
        0
    );

    // Échéance : rien avant le délai et la marge, tout ce qui reste en vol après.
    let grace = 300;
    assert_eq!(
        db.expire_overdue_commands(&scope, now, grace)
            .await
            .expect("avant l'échéance"),
        0
    );
    let late = now + Duration::seconds(60 + i64::from(grace) + 60);
    let orgs = db
        .scheduler_overdue_command_orgs(late, grace)
        .await
        .expect("organisations");
    assert!(orgs.contains(&org));
    assert!(
        !db.scheduler_overdue_command_orgs(now, grace)
            .await
            .expect("organisations")
            .contains(&org)
    );
    assert_eq!(
        db.expire_overdue_commands(&scope, late, grace)
            .await
            .expect("après l'échéance"),
        1
    );
    let expired = db
        .get_command_result(&scope, created.job.id, other.machine.id)
        .await
        .expect("résultat");
    assert_eq!(expired.status, ResultStatus::Failed);
    assert_eq!(expired.failure_reason.as_deref(), Some(NO_RESULT_REASON));
    // Déjà close (fin de session) : inchangée.
    let result = db
        .get_command_result(&scope, created.job.id, lost.machine.id)
        .await
        .expect("résultat");
    assert_eq!(result.failure_reason.as_deref(), Some(SESSION_LOST_REASON));
    // Un ordre au délai plus long n'est pas encore échu.
    let long = db
        .create_command_job(&scope, job(3600))
        .await
        .expect("ordre");
    assert_eq!(
        db.expire_overdue_commands(&scope, late, grace)
            .await
            .expect("ordre long"),
        0
    );
    let pending = db
        .list_command_results(&scope, long.job.id, page())
        .await
        .expect("résultats");
    assert!(
        pending
            .items
            .iter()
            .all(|r| r.status == ResultStatus::Pending)
    );
}

/// #93 : aucune lecture de résultats ne tient en mémoire plus que [`MAX_RESULTS_OUTPUT_BYTES`] de
/// sortie. Une page s'arrête au volume (la suite reste lisible par `next_offset`), l'instantané du
/// suivi vide les sorties au-delà, l'état servant à l'annulation n'en porte aucune.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn issue93_les_lectures_de_resultats_sont_bornees_en_volume() {
    let db = database().await;
    let org = random_org();
    let scope = owner(&org);
    let group = group(&db, &scope, "Postes").await;
    let mut machines = Vec::new();
    for i in 0..12 {
        machines.push(enrolled_machine(&db, &scope, &group, &format!("PC-{i:02}")).await);
    }
    let created = db
        .create_command_job(
            &scope,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "Get-Content gros.log".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: MAX_STORED_OUTPUT_BYTES,
                machines: machines.iter().map(|m| m.machine.id).collect(),
            },
        )
        .await
        .expect("ordre");
    let chunk = "x".repeat(1_000_000);
    for m in &machines {
        db.append_command_output(
            &m.scope,
            created.job.id,
            m.machine.id,
            OutputStream::Stdout,
            &chunk,
        )
        .await
        .expect("sortie");
    }
    let budget = usize::try_from(MAX_RESULTS_OUTPUT_BYTES).expect("budget");
    let volume = |items: &[CommandResult]| -> usize {
        items.iter().map(|r| r.stdout.len() + r.stderr.len()).sum()
    };

    // Pages bornées : 8 sorties de 1 Mo tiennent, la 9e attend la page suivante.
    let first = db
        .list_command_results(&scope, created.job.id, page())
        .await
        .expect("page");
    assert_eq!(first.items.len(), 8, "page coupée au volume");
    assert!(volume(&first.items) <= budget);
    assert_eq!(first.next_offset, Some(8));
    let mut all = first.items;
    let mut next = first.next_offset;
    while let Some(offset) = next {
        let p = db
            .list_command_results(&scope, created.job.id, PageRequest::new(200, offset))
            .await
            .expect("page suivante");
        assert!(volume(&p.items) <= budget);
        all.extend(p.items);
        next = p.next_offset;
    }
    assert_eq!(all.len(), 12, "rien de perdu d'une page à l'autre");
    assert!(all.iter().all(|r| r.stdout.len() == 1_000_000));

    // Instantané du suivi : tous les états, les sorties dans la limite du volume.
    let snapshot = db
        .command_results_snapshot(&scope, created.job.id)
        .await
        .expect("instantané");
    assert_eq!(snapshot.len(), 12);
    assert!(volume(&snapshot) <= budget);
    assert_eq!(snapshot.iter().filter(|r| !r.stdout.is_empty()).count(), 8);

    // État pour l'annulation : aucune sortie chargée.
    let states = db
        .list_command_result_states(&scope, created.job.id)
        .await
        .expect("états");
    assert_eq!(states.len(), 12);
    assert_eq!(volume(&states), 0);
    assert!(states.iter().all(|r| r.status == ResultStatus::Pending));
}

// ---------------------------------------------------------------- M12 : verrou du contenu

async fn raw_connection() -> sqlx::PgConnection {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL (job rust-db)");
    sqlx::PgConnection::connect(&url)
        .await
        .expect("connexion directe")
}

/// Prend le verrou du contenu `sha256` dans une transaction ouverte sur `conn`.
async fn hold_file_lock(conn: &mut sqlx::PgConnection, sha256: &[u8; 32]) {
    let (space, key) = package_file_lock_key(sha256);
    sqlx::query("BEGIN")
        .execute(&mut *conn)
        .await
        .expect("BEGIN");
    sqlx::query("SELECT pg_advisory_xact_lock($1, $2)")
        .bind(space)
        .bind(key)
        .execute(&mut *conn)
        .await
        .expect("verrou");
}

/// Attend qu'une autre session attende le verrou du contenu `sha256` ; échoue si `task` se termine
/// avant (elle ne l'a pas attendu).
async fn wait_for_lock_waiter<T>(
    observer: &mut sqlx::PgConnection,
    sha256: &[u8; 32],
    task: &tokio::task::JoinHandle<T>,
) {
    let (space, key) = package_file_lock_key(sha256);
    let as_oid = |v: i32| i64::from(u32::from_be_bytes(v.to_be_bytes()));
    let waited = tokio::time::timeout(StdDuration::from_secs(20), async {
        loop {
            assert!(
                !task.is_finished(),
                "l'opération s'est terminée sans attendre le verrou du contenu"
            );
            let waiting: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted \
                 AND classid::bigint = $1 AND objid::bigint = $2 AND objsubid = 2",
            )
            .bind(as_oid(space))
            .bind(as_oid(key))
            .fetch_one(&mut *observer)
            .await
            .expect("pg_locks");
            if waiting > 0 {
                return;
            }
            tokio::time::sleep(StdDuration::from_millis(20)).await;
        }
    })
    .await;
    assert!(waited.is_ok(), "aucune attente du verrou du contenu");
}

fn temp_store() -> PackageStore {
    PackageStore::open(
        std::env::temp_dir().join(format!("rmm-robustesse-{}", Uuid::new_v4().simple())),
    )
    .expect("dépôt")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m12_la_suppression_d_un_orphelin_attend_un_depot_concurrent_du_meme_contenu() {
    let db = database().await;
    let store = temp_store();
    let sha256: [u8; 32] = random_key();
    let scope = owner(&random_org());
    let id = version(&db, &scope, PackageKind::Msi).await;
    db.attach_package_file(
        &scope,
        id,
        "orphelin.msi",
        StoredFile { sha256, size: 4 },
        1 << 30,
    )
    .await
    .expect("fichier");
    std::fs::write(store.path_of(&sha256), b"msi!").expect("fichier sur disque");
    // Retirée : plus rien ne cite le contenu, il est orphelin.
    assert_eq!(
        db.retire_package_version(&scope, id)
            .await
            .expect("retrait"),
        Some(sha256)
    );

    // Un dépôt du même contenu (autre organisation) tient le verrou et, avant de le rendre, fait
    // citer le contenu par une version au dépôt.
    let mut holder = raw_connection().await;
    hold_file_lock(&mut holder, &sha256).await;
    let removal = {
        let (db, store) = (db.clone(), store.clone());
        tokio::spawn(async move { db.remove_package_file_if_unused(&store, &sha256).await })
    };
    let mut observer = raw_connection().await;
    wait_for_lock_waiter(&mut observer, &sha256, &removal).await;
    sqlx::query("UPDATE rmm.package_versions SET retired_at = NULL WHERE id = $1")
        .bind(id.0)
        .execute(&mut holder)
        .await
        .expect("contenu de nouveau cité");
    sqlx::query("COMMIT")
        .execute(&mut holder)
        .await
        .expect("COMMIT");
    let removed = removal.await.expect("tâche").expect("suppression");
    assert!(!removed, "contenu cité : conservé");
    assert!(store.path_of(&sha256).exists(), "le fichier cité est resté");

    // Sans dépôt concurrent, l'orphelin est bien supprimé.
    db.retire_package_version(&scope, id)
        .await
        .expect("retrait");
    assert!(
        db.remove_package_file_if_unused(&store, &sha256)
            .await
            .expect("suppression")
    );
    assert!(!store.path_of(&sha256).exists());
    std::fs::remove_dir_all(store.root()).expect("nettoyage");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m12_le_depot_d_un_fichier_prend_le_verrou_de_son_contenu() {
    let db = database().await;
    let sha256: [u8; 32] = random_key();
    let scope = owner(&random_org());
    let id = version(&db, &scope, PackageKind::Msi).await;
    // Une suppression d'orphelin du même contenu tient le verrou.
    let mut holder = raw_connection().await;
    hold_file_lock(&mut holder, &sha256).await;
    let attach = {
        let (db, scope) = (db.clone(), scope.clone());
        tokio::spawn(async move {
            db.attach_package_file(
                &scope,
                id,
                "attendu.msi",
                StoredFile { sha256, size: 4 },
                1 << 30,
            )
            .await
        })
    };
    let mut observer = raw_connection().await;
    wait_for_lock_waiter(&mut observer, &sha256, &attach).await;
    sqlx::query("ROLLBACK")
        .execute(&mut holder)
        .await
        .expect("ROLLBACK");
    let version = attach.await.expect("tâche").expect("dépôt");
    assert_eq!(version.file.expect("fichier").sha256, sha256);
}

/// Issue #58 (S8) : corriger les arguments d'une version déjà déployée écrit dans l'audit les
/// paramètres d'exécution avant et après, et la relance d'un déploiement terminé dit lesquels
/// partiront : le journal permet toujours de savoir ce qui a été exécuté.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s8_les_arguments_d_une_version_corrigee_puis_relancee_sont_audites() {
    let db = database().await;
    let (scope, agent, id, now) = deployment(&db, 1).await;
    let machine = agent.machine.id;
    let version = db
        .get_deployment(&scope, id)
        .await
        .expect("déploiement")
        .package_version_id
        .expect("version du déploiement");
    claim(&db, &scope, id, machine).await;
    assert_eq!(
        db.record_target_outcome(
            &scope,
            id,
            machine,
            None,
            TargetOutcome::failure("échec"),
            now
        )
        .await
        .expect("issue"),
        TargetStatus::Failed
    );

    db.update_package_version(
        &scope,
        version,
        PackageVersionUpdate {
            version: "1.0".into(),
            install_args: vec!["--override".into(), "/quiet /autre".into()],
            success_exit_codes: vec![0, 42],
            timeout_secs: Some(900),
            winget_id: Some("7zip.7zip".into()),
            winget_version: Some("24.08".into()),
            winget_source: None,
        },
    )
    .await
    .expect("correction de la version");
    db.retry_deployment(&scope, id, None, OffsetDateTime::now_utc())
        .await
        .expect("relance");

    let audit = db.list_audit(&scope, page()).await.expect("audit");
    let entry = |action: &str| {
        audit
            .items
            .iter()
            .find(|e| e.action == action)
            .map(|e| e.details.clone())
            .expect("entrée d'audit attendue")
    };
    let created = entry("package_version.create");
    assert_eq!(created["install_args"], serde_json::json!([]));
    assert_eq!(created["timeout_secs"], serde_json::json!(3600));
    let updated = entry("package_version.update");
    assert_eq!(
        updated["install_args"],
        serde_json::json!(["--override", "/quiet /autre"])
    );
    assert_eq!(updated["success_exit_codes"], serde_json::json!([0, 42]));
    assert_eq!(updated["timeout_secs"], serde_json::json!(900));
    assert_eq!(updated["winget_version"], serde_json::json!("24.08"));
    assert_eq!(updated["previous"]["install_args"], serde_json::json!([]));
    assert_eq!(
        updated["previous"]["winget_version"],
        serde_json::Value::Null
    );
    let retried = entry("deployment.retry");
    assert_eq!(
        retried["package_version"]["install_args"],
        serde_json::json!(["--override", "/quiet /autre"])
    );
    assert_eq!(
        retried["package_version"]["timeout_secs"],
        serde_json::json!(900)
    );
}

/// Issue #92 : l'historique d'exécution a une rétention. Passé le délai, une exécution terminée
/// (script, résultats et sorties) et un déploiement achevé (cibles, journal) sont supprimés ; une
/// exécution encore en attente et l'historique récent restent. L'audit garde l'empreinte du script.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn e3_l_historique_d_execution_est_purge_a_la_retention() {
    let db = database().await;
    let (scope, agent, old_deployment, now) = deployment(&db, 1).await;
    let machine = agent.machine.id;
    claim(&db, &scope, old_deployment, machine).await;
    assert_eq!(
        db.record_target_outcome(
            &scope,
            old_deployment,
            machine,
            None,
            TargetOutcome::failure("échec"),
            now
        )
        .await
        .expect("issue"),
        TargetStatus::Failed
    );
    let order = || NewCommandJob {
        shell: Shell::PowerShell,
        context: ExecContext::System,
        script: "Get-Date".into(),
        parameters: Vec::new(),
        script_id: None,
        timeout_secs: 60,
        max_output_bytes: 1024,
        machines: vec![machine],
    };
    let old_done = db
        .create_command_job(&scope, order())
        .await
        .expect("ordre")
        .job
        .id;
    db.mark_command_offline(&scope, old_done, machine)
        .await
        .expect("hors ligne");
    let old_pending = db
        .create_command_job(&scope, order())
        .await
        .expect("ordre")
        .job
        .id;
    let recent = db
        .create_command_job(&scope, order())
        .await
        .expect("ordre")
        .job
        .id;
    db.mark_command_offline(&scope, recent, machine)
        .await
        .expect("hors ligne");
    let mut conn = raw_connection().await;
    // Vieillit l'exécution terminée, l'exécution en attente et le déploiement achevé.
    for job in [old_done, old_pending] {
        sqlx::query(
            "UPDATE rmm.command_jobs SET created_at = now() - interval '400 days' WHERE id = $1",
        )
        .bind(job.0)
        .execute(&mut conn)
        .await
        .expect("exécution vieillie");
    }
    sqlx::query(
        "UPDATE rmm.deployments SET created_at = now() - interval '401 days', \
         finished_at = now() - interval '400 days' WHERE id = $1",
    )
    .bind(old_deployment.0)
    .execute(&mut conn)
    .await
    .expect("déploiement vieilli");

    let purged = db.purge_history_older_than(365).await.expect("purge");
    assert!(
        purged.command_jobs >= 1 && purged.deployments >= 1,
        "{purged:?}"
    );

    assert_not_found(
        db.get_command_job(&scope, old_done).await,
        "exécution purgée",
    );
    assert!(
        db.list_command_results(&scope, old_done, page())
            .await
            .expect("résultats")
            .items
            .is_empty()
    );
    db.get_command_job(&scope, old_pending)
        .await
        .expect("exécution encore en attente");
    db.get_command_job(&scope, recent)
        .await
        .expect("exécution récente");
    assert_not_found(
        db.get_deployment(&scope, old_deployment).await,
        "déploiement purgé",
    );
    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM rmm.deployment_targets WHERE deployment_id = $1) \
         + (SELECT COUNT(*) FROM rmm.deployment_events WHERE deployment_id = $1)",
    )
    .bind(old_deployment.0)
    .fetch_one(&mut conn)
    .await
    .expect("cibles et journal");
    assert_eq!(left, 0);
    // L'audit (purgé à sa propre échéance) garde l'empreinte du script exécuté.
    let audit = db.list_audit(&scope, page()).await.expect("audit");
    let run = audit
        .items
        .iter()
        .find(|e| e.target_id.as_deref() == Some(old_done.to_string().as_str()))
        .expect("audit command.run");
    assert_eq!(run.action, "command.run");
    assert!(run.details["script_sha256"].is_string());
}
