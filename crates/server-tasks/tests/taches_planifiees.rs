//! Tâches planifiées (issue #98) passées par le planificateur, contre une vraie base, agents joués
//! par [`common::FakeHub`] :
//! - un passage échu crée **une** exécution, même si deux tours se croisent ;
//! - une machine hors ligne au passage est servie à son retour, dans le délai de rattrapage, et son
//!   délai d'exécution court depuis l'envoi ; au-delà du rattrapage, elle est close hors ligne ;
//! - la fenêtre de maintenance de la tâche retient les envois ;
//! - le groupe est résolu à chaque passage ; un passage remplace les attentes du précédent ;
//! - fonctionnalité « scripts » coupée ou serveur arrêté au-delà du rattrapage : passage sauté ;
//! - paramètres (#97) : défauts non secrets envoyés, secret ou obligatoire refusé, agent trop ancien
//!   en échec.
//!
//! Exécutés l'un après l'autre (`--test-threads=1` dans le job `rust-db`) : un passage parcourt les
//! tâches de toutes les organisations.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::commands::{ResultCounts, ResultStatus};
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::maintenance::{NewMaintenanceWindow, WindowRule};
use rmm_server_core::repo::scheduled_tasks::{
    CATCHUP_EXPIRED_REASON, FireOutcome, NewScheduledTask, SUPERSEDED_REASON, ScheduledTargets,
    ScheduledTask, ScheduledTaskUpdate,
};
use rmm_server_core::repo::scripts::{NewScript, ParameterSpec, Script, ScriptUpdate};
use rmm_server_core::{Database, Error, MachineId, OrgFeatures, PageRequest};
use rmm_server_tasks::scheduled::tick;
use rmm_server_tasks::scheduler::COMMAND_RESULT_GRACE_SECS;
use time::OffsetDateTime;
use time::macros::datetime;

/// Création des tâches : le premier passage « chaque jour à 3 h UTC » est le 2026-12-08 à 3 h.
const CREATED: OffsetDateTime = datetime!(2026-12-07 12:00 UTC);
const OCCURRENCE: OffsetDateTime = datetime!(2026-12-08 03:00 UTC);

async fn script(db: &Database, fleet: &Fleet) -> Script {
    db.create_script(
        &fleet.scope,
        NewScript {
            name: format!("Contrôle {}", uuid::Uuid::new_v4().simple()),
            description: String::new(),
            shell: Shell::PowerShell,
            body: "Get-Date".into(),
            parameters: Vec::new(),
        },
    )
    .await
    .expect("script")
}

fn daily(script: &Script, targets: ScheduledTargets) -> NewScheduledTask {
    NewScheduledTask {
        name: "Contrôle quotidien".into(),
        script_id: script.id,
        targets,
        context: ExecContext::System,
        cron: "0 3 * * *".into(),
        timezone: "UTC".into(),
        catchup_minutes: 6 * 60,
        timeout_secs: 600,
        maintenance_window_id: None,
        enabled: true,
    }
}

fn machines(fleet: &Fleet, indexes: &[usize]) -> ScheduledTargets {
    ScheduledTargets::Machines(indexes.iter().map(|i| fleet.machines[*i].id).collect())
}

async fn create(db: &Database, fleet: &Fleet, task: NewScheduledTask) -> ScheduledTask {
    db.create_scheduled_task(&fleet.scope, task, CREATED)
        .await
        .expect("tâche planifiée")
}

/// Exécutions issues de la tâche, de la plus récente à la plus ancienne.
async fn runs(db: &Database, fleet: &Fleet, task: &ScheduledTask) -> Vec<JobId> {
    db.list_command_jobs_filtered(&fleet.scope, None, Some(task.id), PageRequest::first(50))
        .await
        .expect("exécutions")
        .items
        .into_iter()
        .map(|job| job.id)
        .collect()
}

async fn status(db: &Database, fleet: &Fleet, job: JobId, machine: MachineId) -> ResultStatus {
    db.get_command_result(&fleet.scope, job, machine)
        .await
        .expect("résultat")
        .status
}

/// Ordres `RunCommand` reçus par l'agent de la machine `index`.
fn run_orders(hub: &FakeHub, fleet: &Fleet, index: usize) -> Vec<JobId> {
    hub.sent_to(&fleet.agent(index))
        .into_iter()
        .filter_map(|message| match message {
            ServerMessage::RunCommand(order) => Some(order.job_id),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_passage_echu_cree_une_seule_execution() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 2).await;
    let script = script(&db, &fleet).await;
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0, 1]))).await;
    assert_eq!(task.next_run_at, Some(OCCURRENCE));

    // Avant l'heure : rien.
    tick(&db, hub.as_ref(), OCCURRENCE - time::Duration::seconds(1))
        .await
        .expect("passage");
    assert!(runs(&db, &fleet, &task).await.is_empty());

    // À l'heure, deux tours qui se croisent : une seule exécution.
    let now = OCCURRENCE + time::Duration::seconds(5);
    let (a, b) = tokio::join!(tick(&db, hub.as_ref(), now), tick(&db, hub.as_ref(), now));
    let fired = a.expect("passage").fired + b.expect("passage").fired;
    assert!(fired >= 1);
    let jobs = runs(&db, &fleet, &task).await;
    assert_eq!(jobs.len(), 1, "un passage, une exécution");
    let job = db
        .get_command_job(&fleet.scope, jobs[0])
        .await
        .expect("exécution");
    assert_eq!(job.scheduled_task_id, Some(task.id));
    assert_eq!(job.script_id, Some(script.id));
    assert_eq!(job.script, "Get-Date");
    assert_eq!(job.author, "system:scheduled_task");
    // Chaque machine en ligne a reçu l'ordre une fois.
    for index in 0..2 {
        assert_eq!(run_orders(&hub, &fleet, index), vec![job.id]);
        assert_eq!(
            status(&db, &fleet, job.id, fleet.machines[index].id).await,
            ResultStatus::Pending
        );
    }
    let task = db
        .get_scheduled_task(&fleet.scope, task.id)
        .await
        .expect("tâche");
    assert_eq!(task.last_run_at, Some(OCCURRENCE));
    assert_eq!(task.next_run_at, Some(OCCURRENCE + time::Duration::days(1)));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_hors_ligne_est_rattrapee_a_son_retour() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 2).await;
    hub.set_online(fleet.agent(1), false);
    let script = script(&db, &fleet).await;
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0, 1]))).await;

    tick(&db, hub.as_ref(), OCCURRENCE).await.expect("passage");
    let job = runs(&db, &fleet, &task).await[0];
    let late = fleet.machines[1].id;
    assert_eq!(status(&db, &fleet, job, late).await, ResultStatus::Queued);
    assert!(run_orders(&hub, &fleet, 1).is_empty());
    // Bilan de la liste des exécutions (#125) : la machine en file compte « en cours », pas en échec.
    let counts = db
        .command_result_counts(&fleet.scope, &[job])
        .await
        .expect("bilan");
    assert_eq!(
        counts.get(&job).copied(),
        Some(ResultCounts {
            total: 2,
            succeeded: 0,
            failed: 0,
            active: 2,
            offline: 0,
            queued: 1,
            cancelled: 0,
        })
    );

    // Une heure plus tard, toujours hors ligne : en attente, rien n'est clos.
    let report = tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::hours(1))
        .await
        .expect("passage");
    assert_eq!(report.expired, 0);
    assert_eq!(status(&db, &fleet, job, late).await, ResultStatus::Queued);

    // Retour à 3 h + 3 h : envoyé, le délai court depuis l'envoi.
    let back = OCCURRENCE + time::Duration::hours(3);
    hub.set_online(fleet.agent(1), true);
    let report = tick(&db, hub.as_ref(), back).await.expect("passage");
    assert_eq!(report.dispatched, 1);
    assert_eq!(run_orders(&hub, &fleet, 1), vec![job]);
    assert_eq!(status(&db, &fleet, job, late).await, ResultStatus::Pending);

    // L'échéance d'une exécution ordinaire (création + délai + marge) est passée depuis longtemps,
    // celle de l'envoi pas encore.
    let deadline = back + time::Duration::seconds(600 + i64::from(COMMAND_RESULT_GRACE_SECS));
    let scope = &fleet.scope;
    db.expire_overdue_commands(
        scope,
        deadline - time::Duration::seconds(1),
        COMMAND_RESULT_GRACE_SECS,
    )
    .await
    .expect("échéance");
    assert_eq!(status(&db, &fleet, job, late).await, ResultStatus::Pending);
    db.expire_overdue_commands(scope, deadline, COMMAND_RESULT_GRACE_SECS)
        .await
        .expect("échéance");
    assert_eq!(status(&db, &fleet, job, late).await, ResultStatus::Failed);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_rattrapage_seules_les_machines_en_ligne_sont_servies() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 2).await;
    hub.set_online(fleet.agent(1), false);
    let script = script(&db, &fleet).await;
    let mut request = daily(&script, machines(&fleet, &[0, 1]));
    request.catchup_minutes = 0;
    let task = create(&db, &fleet, request).await;

    // Un seul tour, quelques secondes après l'heure : la machine en ligne reçoit l'ordre, l'autre
    // est close aussitôt.
    let report = tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::seconds(5))
        .await
        .expect("passage");
    let job = runs(&db, &fleet, &task).await[0];
    assert_eq!(run_orders(&hub, &fleet, 0), vec![job]);
    assert_eq!(
        status(&db, &fleet, job, fleet.machines[0].id).await,
        ResultStatus::Pending
    );
    let closed = db
        .get_command_result(&fleet.scope, job, fleet.machines[1].id)
        .await
        .expect("résultat");
    assert_eq!(closed.status, ResultStatus::Offline);
    assert_eq!(
        closed.failure_reason.as_deref(),
        Some(CATCHUP_EXPIRED_REASON)
    );
    assert!(report.dispatched >= 1);
    assert!(report.expired >= 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn au_bout_du_rattrapage_la_machine_est_close_hors_ligne() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    hub.set_online(fleet.agent(0), false);
    let script = script(&db, &fleet).await;
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0]))).await;

    tick(&db, hub.as_ref(), OCCURRENCE).await.expect("passage");
    let job = runs(&db, &fleet, &task).await[0];
    let report = tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::hours(6))
        .await
        .expect("passage");
    assert_eq!(report.expired, 1);
    let result = db
        .get_command_result(&fleet.scope, job, fleet.machines[0].id)
        .await
        .expect("résultat");
    assert_eq!(result.status, ResultStatus::Offline);
    assert_eq!(
        result.failure_reason.as_deref(),
        Some(CATCHUP_EXPIRED_REASON)
    );

    // Revenue ensuite : rien n'est envoyé.
    hub.set_online(fleet.agent(0), true);
    tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::hours(7))
        .await
        .expect("passage");
    assert!(run_orders(&hub, &fleet, 0).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_fenetre_de_maintenance_retient_les_envois() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    let script = script(&db, &fleet).await;
    // Fenêtre chaque jour de 5 h à 6 h UTC.
    let window = db
        .create_maintenance_window(
            &fleet.scope,
            NewMaintenanceWindow {
                name: "Nuit".into(),
                rule: WindowRule {
                    timezone: "UTC".into(),
                    days_mask: 0x7f,
                    start_minute: 5 * 60,
                    duration_minutes: 60,
                },
            },
        )
        .await
        .expect("fenêtre");
    let mut request = daily(&script, machines(&fleet, &[0]));
    request.maintenance_window_id = Some(window.id);
    let task = create(&db, &fleet, request).await;

    tick(&db, hub.as_ref(), OCCURRENCE).await.expect("passage");
    let job = runs(&db, &fleet, &task).await[0];
    assert!(run_orders(&hub, &fleet, 0).is_empty(), "fenêtre fermée");
    assert_eq!(
        status(&db, &fleet, job, fleet.machines[0].id).await,
        ResultStatus::Queued
    );
    tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::hours(2))
        .await
        .expect("passage");
    assert_eq!(run_orders(&hub, &fleet, 0), vec![job], "fenêtre ouverte");

    // La fenêtre utilisée par une tâche ne se supprime pas.
    assert!(matches!(
        db.delete_maintenance_window(&fleet.scope, window.id).await,
        Err(Error::Conflict(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_groupe_est_resolu_a_chaque_passage_et_remplace_les_attentes() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    hub.set_online(fleet.agent(0), false);
    let script = script(&db, &fleet).await;
    let task = create(
        &db,
        &fleet,
        daily(&script, ScheduledTargets::Group(fleet.group.id)),
    )
    .await;

    tick(&db, hub.as_ref(), OCCURRENCE).await.expect("passage");
    let first = runs(&db, &fleet, &task).await[0];
    assert_eq!(
        db.list_command_results(&fleet.scope, first, PageRequest::first(10))
            .await
            .expect("résultats")
            .items
            .len(),
        1
    );

    // Une machine rejoint le groupe : servie au passage suivant.
    let (_, secret) = db
        .create_enrollment_token(
            &fleet.scope,
            NewEnrollmentToken {
                group_id: fleet.group.id,
                label: "nouvelle".into(),
                valid_for: time::Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton");
    let joined = db
        .enroll_agent(secret.expose(), &random_key(), &agent_info("PC-NEW"))
        .await
        .expect("enrôlement")
        .machine;
    hub.set_online(joined.agent_id, true);

    let next = OCCURRENCE + time::Duration::days(1);
    tick(&db, hub.as_ref(), next).await.expect("passage");
    let jobs = runs(&db, &fleet, &task).await;
    assert_eq!(jobs.len(), 2);
    let second = jobs[0];
    assert_eq!(
        db.list_command_results(&fleet.scope, second, PageRequest::first(10))
            .await
            .expect("résultats")
            .items
            .len(),
        2
    );
    assert_eq!(
        status(&db, &fleet, second, joined.id).await,
        ResultStatus::Pending
    );
    // L'attente du premier passage est remplacée par le second.
    let replaced = db
        .get_command_result(&fleet.scope, first, fleet.machines[0].id)
        .await
        .expect("résultat");
    assert_eq!(replaced.status, ResultStatus::Offline);
    assert_eq!(replaced.failure_reason.as_deref(), Some(SUPERSEDED_REASON));
    assert_eq!(
        status(&db, &fleet, second, fleet.machines[0].id).await,
        ResultStatus::Queued
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn fonctionnalite_coupee_ou_passage_manque_saute_le_passage() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    let script = script(&db, &fleet).await;
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0]))).await;

    // Serveur arrêté deux jours : le passage est manqué, le suivant part de maintenant.
    let restart = OCCURRENCE + time::Duration::days(2) + time::Duration::hours(1);
    let outcome = db
        .fire_scheduled_task(&fleet.scope, task.id, restart)
        .await
        .expect("passage");
    assert!(matches!(outcome, Some(FireOutcome::Skipped(_))));
    assert!(runs(&db, &fleet, &task).await.is_empty());
    let after = db
        .get_scheduled_task(&fleet.scope, task.id)
        .await
        .expect("tâche");
    assert_eq!(
        after.next_run_at,
        Some(OCCURRENCE + time::Duration::days(3))
    );

    // Fonctionnalité « scripts » coupée : sauté, même à l'heure.
    db.set_org_features(
        &fleet.scope,
        OrgFeatures {
            scripts: false,
            ..OrgFeatures::default()
        },
    )
    .await
    .expect("interrupteurs");
    let report = tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::days(3))
        .await
        .expect("passage");
    assert!(report.skipped >= 1);
    assert!(runs(&db, &fleet, &task).await.is_empty());
    assert!(run_orders(&hub, &fleet, 0).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn suspendre_supprimer_et_annuler() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    hub.set_online(fleet.agent(0), false);
    let script = script(&db, &fleet).await;
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0]))).await;

    // Le script et le groupe d'une tâche ne se suppriment pas.
    assert!(matches!(
        db.delete_script(&fleet.scope, script.id).await,
        Err(Error::Conflict(_))
    ));

    // Suspendue : plus de passage.
    let paused = db
        .update_scheduled_task(
            &fleet.scope,
            task.id,
            ScheduledTaskUpdate {
                enabled: Some(false),
                ..ScheduledTaskUpdate::default()
            },
            CREATED,
        )
        .await
        .expect("suspendue");
    assert_eq!(paused.next_run_at, None);
    tick(&db, hub.as_ref(), OCCURRENCE).await.expect("passage");
    assert!(runs(&db, &fleet, &task).await.is_empty());

    // Reprise avec une autre récurrence : prochain passage recalculé.
    let resumed = db
        .update_scheduled_task(
            &fleet.scope,
            task.id,
            ScheduledTaskUpdate {
                enabled: Some(true),
                cron: Some("30 4 * * *".into()),
                ..ScheduledTaskUpdate::default()
            },
            OCCURRENCE,
        )
        .await
        .expect("reprise");
    assert_eq!(resumed.next_run_at, Some(datetime!(2026-12-08 04:30 UTC)));

    // Annuler une exécution clôt ses attentes.
    tick(&db, hub.as_ref(), datetime!(2026-12-08 04:30 UTC))
        .await
        .expect("passage");
    let job = runs(&db, &fleet, &task).await[0];
    assert_eq!(
        db.cancel_queued_commands(&fleet.scope, job)
            .await
            .expect("annulation"),
        1
    );
    assert_eq!(
        status(&db, &fleet, job, fleet.machines[0].id).await,
        ResultStatus::Cancelled
    );

    // Supprimée : ses exécutions restent.
    db.delete_scheduled_task(&fleet.scope, task.id)
        .await
        .expect("suppression");
    assert!(matches!(
        db.get_scheduled_task(&fleet.scope, task.id).await,
        Err(Error::NotFound)
    ));
    assert_eq!(runs(&db, &fleet, &task).await, vec![job]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_retouche_ne_fait_pas_sauter_un_passage_echu() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    let script = script(&db, &fleet).await;
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0]))).await;

    // Renommée juste après l'heure, avant le tour du planificateur : le passage reste dû.
    let renamed = db
        .update_scheduled_task(
            &fleet.scope,
            task.id,
            ScheduledTaskUpdate {
                name: Some("Contrôle renommé".into()),
                ..ScheduledTaskUpdate::default()
            },
            OCCURRENCE + time::Duration::seconds(2),
        )
        .await
        .expect("renommée");
    assert_eq!(renamed.next_run_at, Some(OCCURRENCE));
    tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::seconds(5))
        .await
        .expect("passage");
    assert_eq!(runs(&db, &fleet, &task).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_saisie_invalide_est_refusee() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    let script = script(&db, &fleet).await;
    let base = daily(&script, machines(&fleet, &[0]));
    for (label, request) in [
        (
            "trop fréquente",
            NewScheduledTask {
                cron: "* * * * *".into(),
                ..base.clone()
            },
        ),
        (
            "fuseau inconnu",
            NewScheduledTask {
                timezone: "Europe/Atlantide".into(),
                ..base.clone()
            },
        ),
        (
            "rattrapage trop long",
            NewScheduledTask {
                catchup_minutes: 10_081,
                ..base.clone()
            },
        ),
        (
            "aucune machine",
            NewScheduledTask {
                targets: ScheduledTargets::Machines(Vec::new()),
                ..base.clone()
            },
        ),
    ] {
        assert!(
            matches!(
                db.create_scheduled_task(&fleet.scope, request, CREATED)
                    .await,
                Err(Error::Invalid(_))
            ),
            "{label}"
        );
    }
}

fn spec(name: &str, default: Option<&str>, secret: bool) -> ParameterSpec {
    ParameterSpec {
        name: name.into(),
        description: String::new(),
        default: default.map(Into::into),
        secret,
    }
}

/// #97 : un passage planifié porte les valeurs par défaut du script ; un script à paramètre secret
/// ou obligatoire ne se planifie pas (et un passage dont le script l'est devenu est sauté) ; un
/// agent qui ne sait pas recevoir de paramètres n'en reçoit pas l'ordre.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_parametres_par_defaut_sont_envoyes_et_les_secrets_refuses() {
    use rmm_protocol::handshake::AgentCapability;

    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 2).await;
    db.set_machine_connected(
        &fleet.scope,
        fleet.machines[0].id,
        "0.9.0",
        &[AgentCapability::Command, AgentCapability::CommandParameters],
    )
    .await
    .expect("capacités");
    db.set_machine_connected(
        &fleet.scope,
        fleet.machines[1].id,
        "0.1.0",
        &[AgentCapability::Command],
    )
    .await
    .expect("capacités");
    let script = script(&db, &fleet).await;
    let with = |parameters: Vec<ParameterSpec>| ScriptUpdate {
        parameters: Some(parameters),
        ..ScriptUpdate::default()
    };

    // Secret ou obligatoire sans défaut : la planification est refusée.
    for parameters in [
        vec![spec("WIFI_KEY", None, true)],
        vec![spec("CIBLE", None, false)],
    ] {
        let bad = db
            .update_script(&fleet.scope, script.id, with(parameters))
            .await
            .expect("script");
        let refused = db
            .create_scheduled_task(&fleet.scope, daily(&bad, machines(&fleet, &[0])), CREATED)
            .await;
        assert!(matches!(refused, Err(Error::Invalid(_))), "{refused:?}");
    }

    let script = db
        .update_script(
            &fleet.scope,
            script.id,
            with(vec![spec("DRY_RUN", Some("1"), false)]),
        )
        .await
        .expect("script");
    let task = create(&db, &fleet, daily(&script, machines(&fleet, &[0, 1]))).await;
    let report = tick(&db, hub.as_ref(), OCCURRENCE + time::Duration::seconds(5))
        .await
        .expect("passage");
    assert_eq!(report.unsupported, 1);
    let jobs = runs(&db, &fleet, &task).await;
    assert_eq!(jobs.len(), 1);
    let job = db
        .get_command_job(&fleet.scope, jobs[0])
        .await
        .expect("exécution");
    assert_eq!(job.parameters.len(), 1);
    assert_eq!(job.parameters[0].name, "DRY_RUN");
    assert_eq!(job.parameters[0].value.as_deref(), Some("1"));
    let order = hub
        .sent_to(&fleet.agent(0))
        .into_iter()
        .find_map(|message| match message {
            ServerMessage::RunCommand(order) => Some(order),
            _ => None,
        })
        .expect("ordre");
    assert_eq!(order.parameters.len(), 1);
    assert_eq!(order.parameters[0].value.expose(), "1");
    assert!(run_orders(&hub, &fleet, 1).is_empty(), "agent trop ancien");
    assert_eq!(
        status(&db, &fleet, job.id, fleet.machines[1].id).await,
        ResultStatus::Failed
    );

    // Le script devient secret après la planification : le passage suivant est sauté.
    db.update_script(
        &fleet.scope,
        script.id,
        with(vec![spec("WIFI_KEY", None, true)]),
    )
    .await
    .expect("script");
    let report = tick(
        &db,
        hub.as_ref(),
        OCCURRENCE + time::Duration::days(1) + time::Duration::seconds(5),
    )
    .await
    .expect("passage");
    assert!(report.skipped >= 1);
    assert_eq!(runs(&db, &fleet, &task).await.len(), 1);
}
