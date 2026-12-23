//! Lot 5 (CDC §6.2), critères 1 à 6, et P5 (§7.2) : le planificateur et le dépôt des binaires
//! contre une vraie base, agents joués par [`common::FakeHub`], horloge injectée.
//!
//! Ces tests s'exécutent **l'un après l'autre** (`--test-threads=1` dans le job `rust-db`) : le
//! planificateur parcourt les déploiements de toutes les organisations, et les mesures de
//! simultanéité et de débit ne doivent pas être faussées par un test voisin.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use http_body_util::BodyExt;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::handshake::AgentCapability;
use rmm_protocol::ids::{AgentId, DeploymentId};
use rmm_protocol::messages::{AgentMessage, PackageStage, ServerMessage};
use rmm_protocol::package::{
    INTERRUPTED_BY_RESTART, InstallStatus, InstallUpdatesResult, PackageSource,
    UpdateInstallResult, WindowsUpdate,
};
use rmm_server_core::repo::commands::{NO_RESULT_REASON, NewCommandJob, ResultStatus};
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentStatus, DeploymentTargets, NewDeployment, TargetStatus,
    UPDATES_NEVER_SCANNED_REASON,
};
use rmm_server_core::repo::maintenance::{NewMaintenanceWindow, WindowRule};
use rmm_server_core::repo::packages::{NewPackage, NewPackageVersion, PackageKind};
use rmm_server_core::{AgentEvent, Error, PageRequest, metrics};
use rmm_server_tasks::scheduler::COMMAND_RESULT_GRACE_SECS;
use rmm_server_tasks::{ArtifactService, ManualClock, SchedulerConfig, Throttle, artifact_router};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use time::macros::datetime;
use tower::ServiceExt as _;

/// 14 h à Paris (hiver, UTC+1).
const AFTERNOON: OffsetDateTime = datetime!(2026-12-01 13:00 UTC);
/// 22 h 30 à Paris.
const EVENING: OffsetDateTime = datetime!(2026-12-01 21:30 UTC);

fn page() -> PageRequest {
    PageRequest::first(200)
}

fn clock_at(at: OffsetDateTime) -> Arc<ManualClock> {
    Arc::new(ManualClock::new(at))
}

/// Ordres d'installation de paquet reçus par un agent.
fn installs(hub: &FakeHub, agent: &AgentId) -> Vec<rmm_protocol::package::PackageInstall> {
    hub.sent_to(agent)
        .into_iter()
        .filter_map(|m| match m {
            ServerMessage::InstallPackage(order) => Some(order),
            _ => None,
        })
        .collect()
}

async fn statuses(
    db: &rmm_server_core::Database,
    fleet: &Fleet,
    id: DeploymentId,
) -> HashMap<rmm_server_core::MachineId, TargetStatus> {
    db.list_deployment_targets(&fleet.scope, id, page())
        .await
        .expect("cibles")
        .items
        .into_iter()
        .map(|t| (t.machine_id, t.status))
        .collect()
}

/// Chemin de l'URL d'un artefact, sans l'origine du dépôt.
fn artifact_path(order: &rmm_protocol::package::PackageInstall) -> String {
    match &order.source {
        PackageSource::Msi { artifact }
        | PackageSource::Exe { artifact }
        | PackageSource::Deb { artifact }
        | PackageSource::Rpm { artifact } => artifact
            .url
            .strip_prefix(BASE_URL)
            .expect("URL sur le dépôt des binaires")
            .to_owned(),
        other => panic!("artefact attendu, obtenu {other:?}"),
    }
}

async fn fetch(router: &axum::Router, path: &str, range: Option<&str>) -> (StatusCode, Vec<u8>) {
    let mut request = Request::builder().uri(path);
    if let Some(range) = range {
        request = request.header("range", range);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).expect("requête"))
        .await
        .expect("réponse");
    let status = response.status();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("corps")
        .to_bytes()
        .to_vec();
    (status, body)
}

fn content(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 % 251) as u8).collect()
}

// ------------------------------------------------------------------ critères 1 et 2

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_1_et_2_un_msi_deploye_sur_un_groupe_puis_relance_sans_reinstaller() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let fleet = fleet(&db, &hub, 3).await;
    let bytes = content(4096);
    let version = msi_package(&db, &fleet.scope, &store, "Agent 7-Zip", &bytes).await;
    let scheduler = scheduler(&db, &hub, &clock, config());
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(deployment.counts.pending, 3);
    assert_eq!(deployment.status, DeploymentStatus::Scheduled);

    let report = scheduler.tick().await.expect("passage");
    assert_eq!(report.dispatched, 3);
    let sha: [u8; 32] = Sha256::digest(&bytes).into();
    for (i, machine) in fleet.machines.iter().enumerate() {
        let orders = installs(&hub, &fleet.agent(i));
        assert_eq!(orders.len(), 1, "un ordre par machine");
        let order = &orders[0];
        assert_eq!(order.deployment_id, deployment.id);
        assert_eq!(order.args, vec!["ALLUSERS=1".to_owned()]);
        assert_eq!(order.success_exit_codes, vec![0, 3010]);
        let PackageSource::Msi { artifact } = &order.source else {
            panic!("MSI attendu : {:?}", order.source);
        };
        assert_eq!(artifact.size, 4096);
        assert_eq!(artifact.sha256, sha);
        assert!(
            artifact.url.starts_with(&format!(
                "{BASE_URL}/packages/{}/{}/",
                deployment.id, machine.id
            )),
            "{}",
            artifact.url
        );
    }

    // Réussite, réussite avec redémarrage requis (3010), échec.
    let outcomes = [
        (success(), Some(0)),
        (success(), Some(3010)),
        (failure(), Some(1603)),
    ];
    for (i, (status, code)) in outcomes.into_iter().enumerate() {
        let event = package_result(&fleet, i, deployment.id, status, code);
        assert!(scheduler.handle_event(&event).await.expect("résultat"));
    }
    let targets = db
        .list_deployment_targets(&fleet.scope, deployment.id, page())
        .await
        .expect("cibles")
        .items;
    let by_machine: HashMap<_, _> = targets.iter().map(|t| (t.machine_id, t)).collect();
    let expected = [
        (TargetStatus::Succeeded, Some(0)),
        (TargetStatus::SucceededRebootRequired, Some(3010)),
        (TargetStatus::Failed, Some(1603)),
    ];
    for (i, (status, code)) in expected.into_iter().enumerate() {
        let target = by_machine[&fleet.machines[i].id];
        assert_eq!(target.status, status, "machine {i}");
        assert_eq!(target.exit_code, code, "machine {i}");
        assert!(target.finished_at.is_some(), "date de fin, machine {i}");
        assert!(target.log_tail.contains("journal"), "fin de journal");
        assert_eq!(target.hostname, fleet.machines[i].hostname);
    }
    let done = db
        .get_deployment(&fleet.scope, deployment.id)
        .await
        .expect("déploiement");
    assert_eq!(done.status, DeploymentStatus::Completed);

    // Critère 2 : la relance ne repart que sur la machine en échec.
    let retried = db
        .retry_deployment(&fleet.scope, deployment.id, None, clock.now_for_test())
        .await
        .expect("relance");
    assert_eq!(retried, 1);
    let report = scheduler.tick().await.expect("passage");
    assert_eq!(report.dispatched, 1);
    assert_eq!(installs(&hub, &fleet.agent(0)).len(), 1, "pas réinstallé");
    assert_eq!(installs(&hub, &fleet.agent(1)).len(), 1, "pas réinstallé");
    assert_eq!(installs(&hub, &fleet.agent(2)).len(), 2, "relancé");
    let event = package_result(&fleet, 2, deployment.id, success(), Some(0));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    let statuses = statuses(&db, &fleet, deployment.id).await;
    assert!(statuses.values().all(|s| s.is_success()), "{statuses:?}");
    // Un résultat en double est ignoré.
    let duplicate = package_result(&fleet, 0, deployment.id, failure(), Some(1));
    assert!(!scheduler.handle_event(&duplicate).await.expect("doublon"));
    assert_eq!(
        db.get_deployment(&fleet.scope, deployment.id)
            .await
            .expect("déploiement")
            .status,
        DeploymentStatus::Completed
    );
    // Rien à relancer : refus explicite.
    assert!(matches!(
        db.retry_deployment(&fleet.scope, deployment.id, None, clock.now_for_test())
            .await,
        Err(Error::Conflict(_))
    ));
    // Journal d'exécution : création, envois, résultats, relance, fin.
    let events: Vec<String> = db
        .list_deployment_events(&fleet.scope, deployment.id, page())
        .await
        .expect("journal")
        .items
        .into_iter()
        .map(|e| e.kind)
        .collect();
    for kind in [
        "created",
        "dispatched",
        "succeeded",
        "failed",
        "retried",
        "completed",
    ] {
        assert!(
            events.iter().any(|k| k == kind),
            "{kind} absent de {events:?}"
        );
    }
}

// ------------------------------------------------------------------ critère 3

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_3_programme_a_22_h_il_ne_demarre_pas_a_14_h() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());

    // Fenêtre de maintenance 22 h – 2 h, heure de Paris, tous les jours.
    let windowed = fleet(&db, &hub, 2).await;
    let version = msi_package(&db, &windowed.scope, &store, "Fenêtre", &content(64)).await;
    let window = db
        .create_maintenance_window(
            &windowed.scope,
            NewMaintenanceWindow {
                name: "Nuit".into(),
                rule: WindowRule {
                    timezone: "Europe/Paris".into(),
                    days_mask: 0x7f,
                    start_minute: 22 * 60,
                    duration_minutes: 4 * 60,
                },
            },
        )
        .await
        .expect("fenêtre");
    let by_window = db
        .create_deployment(
            &windowed.scope,
            NewDeployment {
                maintenance_window: Some(window.id),
                ..new_deployment(version.id, DeploymentTargets::Group(windowed.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement en fenêtre");

    // Début programmé à 22 h (heure de Paris), sans fenêtre.
    let scheduled = fleet(&db, &hub, 1).await;
    let version_b = msi_package(&db, &scheduled.scope, &store, "Programmé", &content(64)).await;
    let at_22h = db
        .create_deployment(
            &scheduled.scope,
            NewDeployment {
                start_at: Some(datetime!(2026-12-01 21:00 UTC)),
                ..new_deployment(version_b.id, DeploymentTargets::Group(scheduled.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement programmé");

    // 14 h : rien ne part.
    let report = scheduler.tick().await.expect("passage");
    assert_eq!(report.dispatched, 0);
    assert_eq!(hub.sent_count(), 0, "aucun ordre à 14 h");
    for (fleet, id) in [(&windowed, by_window.id), (&scheduled, at_22h.id)] {
        let deployment = db.get_deployment(&fleet.scope, id).await.expect("lecture");
        assert_eq!(deployment.status, DeploymentStatus::Scheduled);
        assert_eq!(deployment.counts.pending, deployment.counts.total());
    }
    // 21 h 59 : toujours rien.
    clock.set(datetime!(2026-12-01 20:59 UTC));
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);

    // 22 h 30 : les deux partent.
    clock.set(EVENING);
    let report = scheduler.tick().await.expect("passage");
    assert_eq!(report.dispatched, 3);
    assert_eq!(installs(&hub, &windowed.agent(0)).len(), 1);
    assert_eq!(installs(&hub, &windowed.agent(1)).len(), 1);
    assert_eq!(installs(&hub, &scheduled.agent(0)).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_fenetre_fermee_ne_demarre_rien_de_plus_mais_laisse_finir_les_installations() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(EVENING);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 2).await;
    let version = msi_package(&db, &fleet.scope, &store, "Fenêtre courte", &content(64)).await;
    let window = db
        .create_maintenance_window(
            &fleet.scope,
            NewMaintenanceWindow {
                name: "Courte".into(),
                rule: WindowRule {
                    timezone: "Europe/Paris".into(),
                    days_mask: 0x7f,
                    start_minute: 22 * 60,
                    duration_minutes: 60,
                },
            },
        )
        .await
        .expect("fenêtre");
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                maintenance_window: Some(window.id),
                max_concurrency: Some(1),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    // 23 h 15 : la fenêtre est close ; le résultat de l'installation en cours est enregistré, mais
    // la seconde machine attend la prochaine ouverture.
    clock.set(datetime!(2026-12-01 22:15 UTC));
    let first = fleet
        .machines
        .iter()
        .position(|m| !installs(&hub, &m.agent_id).is_empty())
        .expect("machine servie");
    let event = package_result(&fleet, first, deployment.id, success(), Some(0));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
    // Le lendemain à 22 h 10 : elle part.
    clock.set(datetime!(2026-12-02 21:10 UTC));
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
}

// ------------------------------------------------------------------ critère 4

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_4_les_correctifs_en_attente_sont_installes_sur_ordre() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 2).await;
    let update = |id: &str| WindowsUpdate {
        update_id: id.into(),
        revision: 200,
        title: format!("Mise à jour cumulative {id}"),
        kb_article_ids: vec!["5046617".into()],
        classification: Some("Security Updates".into()),
        severity: Some("Critical".into()),
        size_bytes: Some(1 << 20),
        is_downloaded: true,
        reboot_required: true,
    };
    let m0 = fleet.machines[0].id;
    db.store_pending_updates(
        &fleet.scope,
        m0,
        &[update("upd-1"), update("upd-2")],
        clock.now_for_test(),
    )
    .await
    .expect("relevé");
    // Relevé vide sur la seconde machine : « rien en attente », distinct de « jamais relevé ».
    db.store_pending_updates(
        &fleet.scope,
        fleet.machines[1].id,
        &[],
        clock.now_for_test(),
    )
    .await
    .expect("relevé vide");
    let listed = db.pending_updates(&fleet.scope, m0).await.expect("liste");
    assert_eq!(listed.updates.len(), 2);
    assert!(listed.collected_at.is_some());
    let empty = db
        .pending_updates(&fleet.scope, fleet.machines[1].id)
        .await
        .expect("liste");
    assert!(empty.updates.is_empty() && empty.collected_at.is_some());

    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                name: "Correctifs de décembre".into(),
                payload: DeploymentPayload::WindowsUpdates(Vec::new()),
                targets: DeploymentTargets::Group(fleet.group.id),
                start_at: None,
                expires_at: None,
                maintenance_window: None,
                max_concurrency: None,
                max_attempts: None,
                timeout_secs: None,
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement de correctifs");
    let report = scheduler.tick().await.expect("passage");
    assert_eq!(
        report.dispatched, 1,
        "la machine sans correctif n'a rien à faire"
    );
    let orders: Vec<_> = hub
        .sent_to(&fleet.agent(0))
        .into_iter()
        .filter_map(|m| match m {
            ServerMessage::InstallWindowsUpdates(order) => Some(order),
            _ => None,
        })
        .collect();
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].update_ids, vec!["upd-1", "upd-2"]);
    assert_eq!(orders[0].deployment_id, deployment.id);

    let event = AgentEvent {
        org: fleet.org.clone(),
        machine: m0,
        agent: fleet.agent(0),
        message: AgentMessage::WindowsUpdatesInstalled(InstallUpdatesResult {
            deployment_id: deployment.id,
            results: ["upd-1", "upd-2"]
                .into_iter()
                .map(|id| UpdateInstallResult {
                    update_id: id.into(),
                    status: InstallStatus::Succeeded {
                        reboot_required: true,
                    },
                    hresult: Some(0),
                })
                .collect(),
            reboot_required: true,
            started_at: clock.now_for_test(),
            duration_ms: 120_000,
            attempt: None,
        }),
    };
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    let statuses = statuses(&db, &fleet, deployment.id).await;
    assert_eq!(statuses[&m0], TargetStatus::SucceededRebootRequired);
    assert_eq!(statuses[&fleet.machines[1].id], TargetStatus::Succeeded);
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, m0)
        .await
        .expect("cible");
    assert!(target.update_results.is_some());
    assert!(
        db.pending_updates(&fleet.scope, m0)
            .await
            .expect("liste")
            .updates
            .is_empty(),
        "les correctifs installés ne sont plus en attente"
    );
    // L'installation est attribuée dans l'audit (S8).
    let audit = db.list_audit(&fleet.scope, page()).await.expect("audit");
    assert!(
        audit
            .items
            .iter()
            .any(|e| e.action == "windows_updates.install")
    );
}

/// #337 : une machine dont les correctifs n'ont jamais été relevés n'est pas « à jour ». Avant : le
/// déploiement finissait « réussi » sans que l'agent ait été interrogé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn des_correctifs_jamais_releves_ne_finissent_pas_reussis() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 2).await;
    let (never, up_to_date) = (fleet.machines[0].id, fleet.machines[1].id);
    db.store_pending_updates(&fleet.scope, up_to_date, &[], clock.now_for_test())
        .await
        .expect("relevé vide");
    assert_eq!(
        db.pending_update_ids(&fleet.scope, never)
            .await
            .expect("ids"),
        None
    );
    assert_eq!(
        db.pending_update_ids(&fleet.scope, up_to_date)
            .await
            .expect("ids"),
        Some(Vec::new())
    );

    let request = |update_ids: Vec<String>, targets| NewDeployment {
        name: "Correctifs".into(),
        payload: DeploymentPayload::WindowsUpdates(update_ids),
        targets,
        start_at: None,
        expires_at: None,
        maintenance_window: None,
        max_concurrency: None,
        max_attempts: Some(1),
        timeout_secs: None,
    };
    let deployment = db
        .create_deployment(
            &fleet.scope,
            request(Vec::new(), DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
    let states = statuses(&db, &fleet, deployment.id).await;
    assert_eq!(states[&never], TargetStatus::Failed);
    assert_eq!(states[&up_to_date], TargetStatus::Succeeded);
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, never)
        .await
        .expect("cible");
    assert_eq!(
        target.failure_reason.as_deref(),
        Some(UPDATES_NEVER_SCANNED_REASON)
    );

    // Des correctifs nommés partent quand même : l'agent les cherche lui-même.
    db.create_deployment(
        &fleet.scope,
        request(
            vec!["upd-1".into()],
            DeploymentTargets::Machines(vec![never]),
        ),
        clock.now_for_test(),
    )
    .await
    .expect("déploiement nommé");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
}

// ------------------------------------------------------------------ critère 5 / P5

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_5_cent_machines_jamais_plus_de_n_installations_simultanees() {
    const N: u32 = 10;
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 100).await;
    let version = msi_package(&db, &fleet.scope, &store, "Cent postes", &content(1024)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                max_concurrency: Some(N),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    let index: HashMap<AgentId, usize> = (0..100).map(|i| (fleet.agent(i), i)).collect();
    let mut answered = 0usize;
    let mut max_in_flight = 0usize;
    let mut rounds = 0;
    let begin = Instant::now();
    loop {
        rounds += 1;
        assert!(rounds <= 40, "le déploiement ne se termine pas");
        scheduler.tick().await.expect("passage");
        let sent = hub.sent();
        let in_flight = sent.len() - answered;
        let current = db
            .get_deployment(&fleet.scope, deployment.id)
            .await
            .expect("lecture");
        assert!(
            in_flight <= N as usize && current.counts.running <= N,
            "{in_flight} ordres sans réponse, {} en cours : plafond {N} dépassé",
            current.counts.running
        );
        max_in_flight = max_in_flight.max(in_flight);
        if current.status == DeploymentStatus::Completed {
            break;
        }
        // Les agents répondent, avec des durées différentes : la moitié seulement à ce tour.
        for (agent, _) in sent.iter().skip(answered).take(in_flight.div_ceil(2)) {
            let event = package_result(&fleet, index[agent], deployment.id, success(), Some(0));
            assert!(scheduler.handle_event(&event).await.expect("résultat"));
            answered += 1;
        }
    }
    let sent = hub.sent();
    let distinct: HashSet<AgentId> = sent.iter().map(|(a, _)| *a).collect();
    assert_eq!(sent.len(), 100, "une installation par machine, pas plus");
    assert_eq!(distinct.len(), 100);
    assert_eq!(
        max_in_flight, N as usize,
        "le plafond est atteint, jamais dépassé"
    );
    println!(
        "P5 : 100 machines, simultanéité plafonnée à {N}, {rounds} passages, \
         {:?} de planification",
        begin.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_5_le_plafond_global_borne_tous_les_deploiements_ensemble() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let already =
        u32::try_from(db.scheduler_running_targets().await.expect("compte")).expect("compte");
    let scheduler = scheduler(
        &db,
        &hub,
        &clock,
        SchedulerConfig {
            max_running: already + 4,
            ..config()
        },
    );
    let mut fleets = Vec::new();
    for name in ["Global A", "Global B"] {
        let fleet = fleet(&db, &hub, 6).await;
        let version = msi_package(&db, &fleet.scope, &store, name, &content(64)).await;
        db.create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
        fleets.push(fleet);
    }
    let report = scheduler.tick().await.expect("passage");
    assert_eq!(report.dispatched, 4);
    assert_eq!(hub.sent_count(), 4);
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
}

/// Un déploiement annulé pendant des installations dont le résultat ne revient jamais ne garde pas
/// ses places du plafond global : elles sont libérées à l'échéance de résultat, et un déploiement
/// d'une autre organisation démarre.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_5_un_deploiement_annule_rend_ses_places_a_l_echeance() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    // Restes des tests précédents : échus à cette heure, ils sont clos avant la mesure.
    scheduler(&db, &hub, &clock, config())
        .tick()
        .await
        .expect("passage");
    let already =
        u32::try_from(db.scheduler_running_targets().await.expect("compte")).expect("compte");
    let scheduler = scheduler(
        &db,
        &hub,
        &clock,
        SchedulerConfig {
            max_running: already + 2,
            ..config()
        },
    );
    let cancelled = fleet(&db, &hub, 2).await;
    let version = msi_package(&db, &cancelled.scope, &store, "Annulé", &content(64)).await;
    let first = db
        .create_deployment(
            &cancelled.scope,
            new_deployment(version.id, DeploymentTargets::Group(cancelled.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 2);
    db.cancel_deployment(&cancelled.scope, first.id, clock.now_for_test())
        .await
        .expect("annulation");

    let other = fleet(&db, &hub, 2).await;
    let version = msi_package(&db, &other.scope, &store, "Suivant", &content(64)).await;
    let second = db
        .create_deployment(
            &other.scope,
            new_deployment(version.id, DeploymentTargets::Group(other.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    // Les installations annulées tournent encore : leurs places restent prises.
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);

    // Aucun résultat ne revient ; l'échéance (600 s + 600 s de grâce) passe.
    clock.set(AFTERNOON + time::Duration::minutes(30));
    let report = scheduler.tick().await.expect("passage");
    assert!(report.overdue >= 2, "{report:?}");
    assert!(
        statuses(&db, &cancelled, first.id)
            .await
            .values()
            .all(|s| *s == TargetStatus::Failed),
        "installations sans résultat closes en échec"
    );
    let current = db
        .get_deployment(&cancelled.scope, first.id)
        .await
        .expect("lecture");
    assert_eq!(current.status, DeploymentStatus::Cancelled);
    assert_eq!(current.counts.running, 0);
    assert_eq!(
        (0..2)
            .filter(|i| !installs(&hub, &other.agent(*i)).is_empty())
            .count(),
        2,
        "le déploiement suivant a démarré"
    );
    let next = db
        .get_deployment(&other.scope, second.id)
        .await
        .expect("lecture");
    assert_eq!(next.counts.running, 2);
}

/// #161 : une organisation dont les machines ne rendent jamais de résultat ne prend pas toutes les
/// places du plafond global. Avant : A, servie la première, prenait les 50 places ; le déploiement
/// d'une machine créé ensuite par B attendait l'échéance (délai + marge), et A, plus ancienne,
/// reprenait les places libérées.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_organisation_ne_tient_pas_toutes_les_places_quand_une_autre_attend() {
    const GLOBAL: u32 = 50;
    const PER_ORG: u32 = 40;
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    // Restes des tests précédents : échus à cette heure, ils sont clos avant la mesure.
    scheduler(&db, &hub, &clock, config())
        .tick()
        .await
        .expect("passage");
    let already =
        u32::try_from(db.scheduler_running_targets().await.expect("compte")).expect("compte");
    let scheduler = scheduler(
        &db,
        &hub,
        &clock,
        SchedulerConfig {
            max_running: already + GLOBAL,
            max_running_per_org: PER_ORG,
            ..config()
        },
    );
    // A : 60 machines en ligne et muettes, simultanéité 60, plusieurs tentatives.
    let a = fleet(&db, &hub, 60).await;
    let version = msi_package(&db, &a.scope, &store, "Muet", &content(64)).await;
    let first = db
        .create_deployment(
            &a.scope,
            NewDeployment {
                max_concurrency: Some(60),
                max_attempts: Some(3),
                ..new_deployment(version.id, DeploymentTargets::Group(a.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(
        scheduler.tick().await.expect("passage").dispatched,
        PER_ORG,
        "A s'arrête à sa part, pas au plafond global"
    );

    // B crée ensuite un déploiement d'une machine : servi au passage suivant.
    let b = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &b.scope, &store, "Attend", &content(64)).await;
    let second = db
        .create_deployment(
            &b.scope,
            new_deployment(version.id, DeploymentTargets::Group(b.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    assert_eq!(installs(&hub, &b.agent(0)).len(), 1, "B est servi");
    let running = |fleet: &Fleet, id| {
        let db = db.clone();
        let scope = fleet.scope.clone();
        async move {
            db.get_deployment(&scope, id)
                .await
                .expect("lecture")
                .counts
                .running
        }
    };
    assert_eq!(running(&a, first.id).await, PER_ORG);
    assert_eq!(running(&b, second.id).await, 1);

    // Échéance passée (600 s + 600 s de marge) : les installations muettes de A sont closes et
    // relancées, mais A ne reprend que sa part.
    clock.set(AFTERNOON + time::Duration::minutes(30));
    let report = scheduler.tick().await.expect("passage");
    assert!(report.overdue >= PER_ORG, "{report:?}");
    assert!(running(&a, first.id).await <= PER_ORG);
    assert!(
        u32::try_from(db.scheduler_running_targets().await.expect("compte")).expect("compte")
            < already + GLOBAL,
        "des places restent libres pour les autres organisations"
    );
}

/// Une fenêtre de maintenance supprimée après la fin d'un déploiement : sa relance ne part jamais
/// hors fenêtre, elle est refusée.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_relance_d_un_deploiement_dont_la_fenetre_est_supprimee_est_refusee() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(EVENING);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Fenêtre perdue", &content(64)).await;
    let window = db
        .create_maintenance_window(
            &fleet.scope,
            NewMaintenanceWindow {
                name: "Nuit".into(),
                rule: WindowRule {
                    timezone: "Europe/Paris".into(),
                    days_mask: 0x7f,
                    start_minute: 22 * 60,
                    duration_minutes: 60,
                },
            },
        )
        .await
        .expect("fenêtre");
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                maintenance_window: Some(window.id),
                max_attempts: Some(1),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    let event = package_result(&fleet, 0, deployment.id, failure(), Some(1603));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    let done = db
        .get_deployment(&fleet.scope, deployment.id)
        .await
        .expect("lecture");
    assert_eq!(done.status, DeploymentStatus::Completed);

    // Un déploiement terminé ne retient pas sa fenêtre…
    db.delete_maintenance_window(&fleet.scope, window.id)
        .await
        .expect("suppression");
    // … mais il ne peut plus être relancé : sans fenêtre, il partirait à toute heure (14 h).
    clock.set(AFTERNOON + time::Duration::days(1));
    let retry = db
        .retry_deployment(&fleet.scope, deployment.id, None, clock.now_for_test())
        .await;
    assert!(matches!(retry, Err(Error::Conflict(_))), "{retry:?}");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
    assert_eq!(installs(&hub, &fleet.agent(0)).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_5_le_debit_de_telechargement_est_plafonne_et_mesure() {
    const RATE: u64 = 1024 * 1024;
    const SIZE: usize = 256 * 1024;
    const MACHINES: usize = 8;
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, MACHINES).await;
    let bytes = content(SIZE);
    let version = msi_package(&db, &fleet.scope, &store, "Débit", &bytes).await;
    db.create_deployment(
        &fleet.scope,
        new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
        clock.now_for_test(),
    )
    .await
    .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 8);
    let router = artifact_router(Arc::new(ArtifactService::new(
        db.clone(),
        store.clone(),
        Arc::new(Throttle::new(RATE)),
        clock.clone(),
    )));
    let paths: Vec<String> = (0..MACHINES)
        .map(|i| artifact_path(&installs(&hub, &fleet.agent(i))[0]))
        .collect();
    let begin = Instant::now();
    let mut downloads = Vec::new();
    for path in paths {
        let router = router.clone();
        downloads.push(tokio::spawn(
            async move { fetch(&router, &path, None).await },
        ));
    }
    let mut total = 0usize;
    for download in downloads {
        let (status, body) = download.await.expect("téléchargement");
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, bytes);
        total += body.len();
    }
    let elapsed = begin.elapsed();
    let measured = total as f64 / elapsed.as_secs_f64();
    println!(
        "P5 : {MACHINES} téléchargements simultanés, {total} octets en {elapsed:?}, \
         débit mesuré {measured:.0} o/s pour un plafond de {RATE} o/s"
    );
    // Le premier morceau part sans attendre : borne inférieure (total − 64 Kio) / débit.
    let floor = Duration::from_secs_f64((total - 64 * 1024) as f64 / RATE as f64);
    assert!(
        elapsed >= floor,
        "{elapsed:?} < {floor:?} : débit non plafonné"
    );
    assert!(
        measured <= RATE as f64 * 1.1,
        "débit {measured:.0} o/s au-dessus du plafond"
    );
    assert!(elapsed < Duration::from_secs(20), "{elapsed:?}");
}

/// #160 : un même jeton ne tient qu'un petit nombre de téléchargements simultanés ; au-delà, `503`
/// avec `Retry-After`, et la place revient quand un flux se termine.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_meme_jeton_ne_tient_qu_un_petit_nombre_de_telechargements_simultanes() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 1).await;
    let bytes = content(256 * 1024);
    let version = msi_package(&db, &fleet.scope, &store, "Simultanéité", &bytes).await;
    db.create_deployment(
        &fleet.scope,
        new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
        clock.now_for_test(),
    )
    .await
    .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    let router = artifact_router(Arc::new(ArtifactService::new(
        db.clone(),
        store.clone(),
        Arc::new(Throttle::new(1024)),
        clock.clone(),
    )));
    let path = artifact_path(&installs(&hub, &fleet.agent(0))[0]);
    let open = |router: axum::Router, path: String| async move {
        router
            .oneshot(
                Request::builder()
                    .uri(path)
                    .body(Body::empty())
                    .expect("requête"),
            )
            .await
            .expect("réponse")
    };
    // Corps non lus : les flux restent ouverts et tiennent leur permis.
    let mut held = Vec::new();
    for _ in 0..rmm_server_tasks::MAX_DOWNLOADS_PER_TARGET {
        let response = open(router.clone(), path.clone()).await;
        assert_eq!(response.status(), StatusCode::OK);
        held.push(response);
    }
    let refused = open(router.clone(), path.clone()).await;
    assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(refused.headers().contains_key("retry-after"));
    // Un flux abandonné (client parti) rend sa place.
    drop(held.pop());
    let again = open(router.clone(), path.clone()).await;
    assert_eq!(again.status(), StatusCode::OK);
}

// ------------------------------------------------------------------ critère 6

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_6_retirer_un_paquet_ne_casse_pas_l_historique() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 1).await;
    let bytes = content(512);
    let version = msi_package(&db, &fleet.scope, &store, "Ancien logiciel", &bytes).await;
    let sha: [u8; 32] = Sha256::digest(&bytes).into();
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    // Retrait refusé tant que le déploiement est actif.
    assert!(matches!(
        db.retire_package(&fleet.scope, version.package_id).await,
        Err(Error::Conflict(_))
    ));
    scheduler.tick().await.expect("passage");
    let event = package_result(&fleet, 0, deployment.id, success(), Some(0));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));

    let files = db
        .retire_package(&fleet.scope, version.package_id)
        .await
        .expect("retrait");
    assert_eq!(files, vec![sha]);
    assert!(!db.package_file_in_use(&sha).await.expect("usage"));
    store.remove(&sha).await.expect("suppression du fichier");

    // L'historique reste lisible : nom, version, empreinte, état par machine.
    let history = db
        .get_deployment(&fleet.scope, deployment.id)
        .await
        .expect("historique");
    let package = history.package.expect("copie du paquet");
    assert_eq!(package.name, "Ancien logiciel");
    assert_eq!(package.version, "1.0.0");
    assert_eq!(package.sha256, Some(sha));
    assert_eq!(history.counts.succeeded, 1);
    assert!(
        db.list_deployments(&fleet.scope, page())
            .await
            .expect("liste")
            .items
            .iter()
            .any(|d| d.id == deployment.id)
    );
    let retired = db
        .get_package_version(&fleet.scope, version.id)
        .await
        .expect("version retirée");
    assert!(retired.retired_at.is_some() && !retired.is_ready());
    assert!(
        db.list_packages(&fleet.scope, false, page())
            .await
            .expect("paquets")
            .items
            .is_empty()
    );
    assert_eq!(
        db.list_packages(&fleet.scope, true, page())
            .await
            .expect("paquets")
            .items
            .len(),
        1
    );
    // Le quota ne compte plus le fichier retiré, et on ne redéploie pas une version retirée.
    assert_eq!(db.package_bytes_used(&fleet.scope).await.expect("quota"), 0);
    assert!(matches!(
        db.create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await,
        Err(Error::Invalid(_))
    ));
    // Le nom est libre pour un nouveau paquet.
    db.create_package(
        &fleet.scope,
        NewPackage {
            name: "Ancien logiciel".into(),
            description: String::new(),
        },
    )
    .await
    .expect("nom réutilisable");
}

// ------------------------------------------------------------------ hors ligne, relance, reprise

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_hors_ligne_est_servie_a_son_retour_ou_marquee_hors_ligne_a_l_echeance() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 3).await;
    hub.set_online(fleet.agent(1), false);
    hub.set_online(fleet.agent(2), false);
    let version = msi_package(&db, &fleet.scope, &store, "Hors ligne", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                expires_at: Some(AFTERNOON + time::Duration::hours(2)),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
    // Une machine revient : elle est servie.
    // (avant l'échéance de résultat de la première : délai 600 s + marge 600 s)
    clock.advance(time::Duration::minutes(5));
    hub.set_online(fleet.agent(1), true);
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    assert_eq!(installs(&hub, &fleet.agent(1)).len(), 1);
    for i in [0, 1] {
        let event = package_result(&fleet, i, deployment.id, success(), Some(0));
        assert!(scheduler.handle_event(&event).await.expect("résultat"));
    }
    // L'autre ne revient pas avant l'échéance : état explicite `offline`.
    clock.advance(time::Duration::hours(2));
    let report = scheduler.tick().await.expect("passage");
    assert!(report.expired >= 1);
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, fleet.machines[2].id)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Offline);
    assert!(target.failure_reason.is_some());
    assert!(installs(&hub, &fleet.agent(2)).is_empty());
    assert_eq!(
        db.get_deployment(&fleet.scope, deployment.id)
            .await
            .expect("lecture")
            .status,
        DeploymentStatus::Completed
    );
    // Relance : la machine hors ligne repart, les autres non.
    hub.set_online(fleet.agent(2), true);
    assert_eq!(
        db.retry_deployment(&fleet.scope, deployment.id, None, clock.now_for_test())
            .await
            .expect("relance"),
        1
    );
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    assert_eq!(installs(&hub, &fleet.agent(0)).len(), 1);
    assert_eq!(installs(&hub, &fleet.agent(2)).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_redemarrage_du_planificateur_ne_renvoie_rien_et_l_echeance_clot_les_silences() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let fleet = fleet(&db, &hub, 3).await;
    let version = msi_package(&db, &fleet.scope, &store, "Reprise", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                max_attempts: Some(2),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    {
        let before = scheduler(&db, &hub, &clock, config());
        assert_eq!(before.tick().await.expect("passage").dispatched, 3);
    }
    // « Redémarrage » : un nouveau planificateur sur la même base.
    let after = scheduler(&db, &hub, &clock, config());
    assert_eq!(after.tick().await.expect("passage").dispatched, 0);
    assert_eq!(hub.sent_count(), 3, "aucun double envoi");
    // Les résultats des installations lancées avant le redémarrage sont repris.
    let event = package_result(&fleet, 0, deployment.id, success(), Some(0));
    assert!(after.handle_event(&event).await.expect("résultat"));
    // Échec avec une tentative restante : relancé automatiquement au passage suivant.
    let event = package_result(&fleet, 1, deployment.id, failure(), Some(1603));
    assert!(after.handle_event(&event).await.expect("résultat"));
    assert_eq!(after.tick().await.expect("passage").dispatched, 1);
    assert_eq!(installs(&hub, &fleet.agent(1)).len(), 2);
    let event = package_result(&fleet, 1, deployment.id, success(), Some(0));
    assert!(after.handle_event(&event).await.expect("résultat"));
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, fleet.machines[1].id)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Succeeded);
    assert_eq!(target.attempts, 2);

    // La machine 2 ne répond jamais : à l'échéance (délai + marge), échec explicite et nouvelle
    // tentative ; puis échec définitif.
    clock.advance(time::Duration::seconds(600 + 600 + 1));
    let report = after.tick().await.expect("passage");
    assert!(report.overdue >= 1);
    assert_eq!(
        installs(&hub, &fleet.agent(2)).len(),
        2,
        "seconde tentative"
    );
    clock.advance(time::Duration::seconds(600 + 600 + 1));
    after.tick().await.expect("passage");
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, fleet.machines[2].id)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Failed);
    assert_eq!(
        target.failure_reason.as_deref(),
        Some("aucun résultat de l'agent dans le délai")
    );
    assert_eq!(
        installs(&hub, &fleet.agent(2)).len(),
        2,
        "pas de troisième envoi"
    );
    // Le résultat tardif d'une installation close est ignoré.
    let late = package_result(&fleet, 2, deployment.id, success(), Some(0));
    assert!(!after.handle_event(&late).await.expect("tardif"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn m2_le_resultat_tardif_de_la_tentative_1_ne_clot_pas_la_tentative_2() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Tentatives", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                max_attempts: Some(2),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    let scheduler = scheduler(&db, &hub, &clock, config());
    let machine = fleet.machines[0].id;

    // Tentative 1 : l'ordre porte son numéro ; l'agent ne répond pas dans le délai.
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    clock.advance(time::Duration::seconds(600 + 600 + 1));
    let report = scheduler.tick().await.expect("passage");
    assert!(report.overdue >= 1);
    let orders = installs(&hub, &fleet.agent(0));
    let numbers: Vec<u32> = orders.iter().filter_map(|o| o.attempt).collect();
    assert_eq!(numbers.len(), 2, "chaque ordre porte son numéro");
    assert_ne!(numbers[0], numbers[1]);

    // Le résultat tardif de la tentative 1 (recopiée par l'agent) arrive pendant la tentative 2 :
    // ignoré, la tentative 2 reste en cours.
    let with_attempt = |status, attempt| {
        let mut event = package_result(&fleet, 0, deployment.id, status, Some(1603));
        if let AgentMessage::PackageResult(result) = &mut event.message {
            result.attempt = Some(attempt);
        }
        event
    };
    let late = with_attempt(failure(), numbers[0]);
    assert!(!scheduler.handle_event(&late).await.expect("tardif"));
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, machine)
        .await
        .expect("cible");
    assert_eq!((target.status, target.attempts), (TargetStatus::Running, 2));
    assert!(target.failure_reason.is_none());

    // Le résultat de la tentative 2 clôt l'installation.
    let current = with_attempt(success(), numbers[1]);
    assert!(scheduler.handle_event(&current).await.expect("résultat"));
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, machine)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Succeeded);
}

/// #339 : « Relancer » remet le rang à zéro ; l'ancien résultat, renvoyé par l'agent à sa
/// reconnexion, ne clôt pas la nouvelle tentative n° 1.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn apres_relancer_un_ancien_resultat_ne_clot_pas_la_nouvelle_tentative() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Relance", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                max_attempts: Some(1),
                ..new_deployment(version.id, DeploymentTargets::Group(fleet.group.id))
            },
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    let scheduler = scheduler(&db, &hub, &clock, config());
    let machine = fleet.machines[0].id;
    let result_of = |order: usize, status| {
        let number = installs(&hub, &fleet.agent(0))[order].attempt;
        assert!(number.is_some(), "l'ordre porte son numéro");
        let mut event = package_result(&fleet, 0, deployment.id, status, Some(1603));
        if let AgentMessage::PackageResult(result) = &mut event.message {
            result.attempt = number;
        }
        event
    };

    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    let old = result_of(0, failure());
    assert!(scheduler.handle_event(&old).await.expect("échec"));
    clock.advance(time::Duration::seconds(5));
    db.retry_deployment(&fleet.scope, deployment.id, None, clock.now_for_test())
        .await
        .expect("relance");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);

    assert!(!scheduler.handle_event(&old).await.expect("renvoyé"));
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, machine)
        .await
        .expect("cible");
    assert_eq!((target.status, target.attempts), (TargetStatus::Running, 1));
    assert!(target.failure_reason.is_none());

    let current = result_of(1, success());
    assert!(scheduler.handle_event(&current).await.expect("résultat"));
    assert_eq!(
        statuses(&db, &fleet, deployment.id).await[&machine],
        TargetStatus::Succeeded
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_agent_ne_rapporte_que_pour_sa_machine_et_son_organisation() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let a = fleet(&db, &hub, 1).await;
    let b = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &a.scope, &store, "Cloisonné", &content(64)).await;
    let deployment = db
        .create_deployment(
            &a.scope,
            new_deployment(version.id, DeploymentTargets::Group(a.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    let genuine = package_result(&a, 0, deployment.id, success(), Some(0));
    // Un agent de B, dans son organisation, qui cite le déploiement de A.
    let from_b = AgentEvent {
        org: b.org.clone(),
        machine: b.machines[0].id,
        agent: b.agent(0),
        ..genuine.clone()
    };
    assert!(!scheduler.handle_event(&from_b).await.expect("ignoré"));
    // L'agent de B qui prétend parler pour la machine de A.
    let spoofed = AgentEvent {
        agent: b.agent(0),
        ..genuine.clone()
    };
    assert!(!scheduler.handle_event(&spoofed).await.expect("ignoré"));
    let target = db
        .get_deployment_target(&a.scope, deployment.id, a.machines[0].id)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Running);
    assert!(scheduler.handle_event(&genuine).await.expect("résultat"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_paquet_winget_part_par_identifiant_sans_fichier_ni_jeton() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock_at(AFTERNOON);
    // Pas d'URL du dépôt : winget n'en a pas besoin.
    let scheduler = scheduler(
        &db,
        &hub,
        &clock,
        SchedulerConfig {
            artifact_base_url: None,
            ..config()
        },
    );
    let fleet = fleet(&db, &hub, 1).await;
    let package = db
        .create_package(
            &fleet.scope,
            NewPackage {
                name: "7-Zip".into(),
                description: "par winget".into(),
            },
        )
        .await
        .expect("paquet");
    let version = db
        .create_package_version(
            &fleet.scope,
            package.id,
            NewPackageVersion {
                version: "24.08".into(),
                kind: PackageKind::Winget,
                install_args: Vec::new(),
                success_exit_codes: Vec::new(),
                timeout_secs: None,
                winget_id: Some("7zip.7zip".into()),
                winget_version: Some("24.08".into()),
                // Source précisée : transmise telle quelle à l'agent (défaut X1, ADR 0005).
                winget_source: Some("msstore".into()),
            },
        )
        .await
        .expect("version winget");
    assert!(version.is_ready());
    db.create_deployment(
        &fleet.scope,
        new_deployment(
            version.id,
            DeploymentTargets::Machines(vec![fleet.machines[0].id]),
        ),
        clock.now_for_test(),
    )
    .await
    .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    let order = &installs(&hub, &fleet.agent(0))[0];
    assert_eq!(
        order.source,
        PackageSource::Winget {
            id: "7zip.7zip".into(),
            version: Some("24.08".into()),
            source: Some("msstore".into())
        }
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_url_du_depot_un_msi_echoue_explicitement() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(
        &db,
        &hub,
        &clock,
        SchedulerConfig {
            artifact_base_url: None,
            ..config()
        },
    );
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Sans dépôt", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, fleet.machines[0].id)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Failed);
    assert!(
        target
            .failure_reason
            .as_deref()
            .is_some_and(|r| r.contains("RMM_PACKAGES_PUBLIC_URL"))
    );
}

// ------------------------------------------------------------------ téléchargement

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_jeton_de_telechargement_ne_sert_que_sa_machine_pendant_l_installation() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 2).await;
    let bytes = content(200_000);
    let version = msi_package(&db, &fleet.scope, &store, "Téléchargé", &bytes).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 2);
    let router = artifact_router(Arc::new(ArtifactService::new(
        db.clone(),
        store.clone(),
        Arc::new(Throttle::new(0)),
        clock.clone(),
    )));
    let path0 = artifact_path(&installs(&hub, &fleet.agent(0))[0]);
    let path1 = artifact_path(&installs(&hub, &fleet.agent(1))[0]);
    let token0 = path0.rsplit('/').next().expect("jeton").to_owned();

    // Le fichier entier, puis une reprise.
    let (status, body) = fetch(&router, &path0, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, bytes);
    let (status, body) = fetch(&router, &path0, Some("bytes=100000-")).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, bytes[100_000..]);
    let (status, _) = fetch(&router, &path0, Some("bytes=999999-")).await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);

    // Le jeton de la machine 0 présenté pour la machine 1, ou pour un autre déploiement : refusé.
    let other_machine = format!(
        "/packages/{}/{}/{token0}",
        deployment.id, fleet.machines[1].id
    );
    assert_eq!(
        fetch(&router, &other_machine, None).await.0,
        StatusCode::FORBIDDEN
    );
    let other_deployment = format!(
        "/packages/{}/{}/{token0}",
        DeploymentId::new_random(),
        fleet.machines[0].id
    );
    assert_eq!(
        fetch(&router, &other_deployment, None).await.0,
        StatusCode::FORBIDDEN
    );
    // Jeton inconnu, mal formé, absent : refusé. Pas d'accès anonyme au dépôt.
    let unknown = format!(
        "/packages/{}/{}/{}",
        deployment.id,
        fleet.machines[0].id,
        "A".repeat(43)
    );
    assert_eq!(
        fetch(&router, &unknown, None).await.0,
        StatusCode::FORBIDDEN
    );
    let malformed = format!("/packages/{}/{}/x%2Fy", deployment.id, fleet.machines[0].id);
    assert_eq!(
        fetch(&router, &malformed, None).await.0,
        StatusCode::FORBIDDEN
    );
    let anonymous = format!("/packages/{}/{}", deployment.id, fleet.machines[0].id);
    assert_ne!(fetch(&router, &anonymous, None).await.0, StatusCode::OK);

    // Installation finie (machine 1) : son jeton ne sert plus.
    let event = package_result(&fleet, 1, deployment.id, success(), Some(0));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    assert_eq!(fetch(&router, &path1, None).await.0, StatusCode::FORBIDDEN);

    // Jeton expiré (échéance passée, avant même le passage du planificateur) : refusé.
    clock.advance(time::Duration::seconds(600 + 600 + 1));
    assert_eq!(fetch(&router, &path0, None).await.0, StatusCode::FORBIDDEN);
}

/// #18 : désactiver une machine pendant une installation coupe son jeton de téléchargement, sans
/// attendre l'échéance ; les autres machines du déploiement continuent d'être servies.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_desactivee_ne_telecharge_plus_meme_avec_un_jeton_valable() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 2).await;
    let bytes = content(10_000);
    let version = msi_package(&db, &fleet.scope, &store, "Désactivée", &bytes).await;
    db.create_deployment(
        &fleet.scope,
        new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
        clock.now_for_test(),
    )
    .await
    .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 2);
    let router = artifact_router(Arc::new(ArtifactService::new(
        db.clone(),
        store.clone(),
        Arc::new(Throttle::new(0)),
        clock.clone(),
    )));
    let path0 = artifact_path(&installs(&hub, &fleet.agent(0))[0]);
    let path1 = artifact_path(&installs(&hub, &fleet.agent(1))[0]);
    assert_eq!(fetch(&router, &path0, None).await.0, StatusCode::OK);

    db.set_machine_disabled(&fleet.scope, fleet.machines[0].id, true)
        .await
        .expect("désactivation");
    assert_eq!(
        fetch(&router, &path0, None).await.0,
        StatusCode::FORBIDDEN,
        "machine désactivée, jeton encore dans son échéance"
    );
    let (status, body) = fetch(&router, &path1, None).await;
    assert_eq!(status, StatusCode::OK, "l'autre machine reste servie");
    assert_eq!(body, bytes);
}

// ------------------------------------------------------------------ boucle

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_boucle_envoie_et_consomme_les_resultats_du_flux_des_agents() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = Arc::new(scheduler(
        &db,
        &hub,
        &clock,
        SchedulerConfig {
            tick: Duration::from_millis(100),
            ..config()
        },
    ));
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Boucle", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    let shutdown = tokio_util::sync::CancellationToken::new();
    let task = tokio::spawn(Arc::clone(&scheduler).run(shutdown.clone()));
    let deadline = Instant::now() + Duration::from_secs(10);
    while installs(&hub, &fleet.agent(0)).is_empty() {
        assert!(
            Instant::now() < deadline,
            "aucun ordre envoyé par la boucle"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    hub.emit(package_result(&fleet, 0, deployment.id, success(), Some(0)));
    loop {
        let status = db
            .get_deployment(&fleet.scope, deployment.id)
            .await
            .expect("lecture")
            .status;
        if status == DeploymentStatus::Completed {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "résultat non consommé par la boucle"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    shutdown.cancel();
    task.await.expect("arrêt de la boucle");
}

// ------------------------------------------------------------------ lot 9 : paquets Linux

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot_9_un_deb_deploye_sur_une_machine_linux_aboutit() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let fleet = fleet(&db, &hub, 1).await;
    make_linux(&db, &fleet, 0, "Debian GNU/Linux").await;
    let bytes = content(3000);
    let version = file_package(
        &db,
        &fleet.scope,
        &store,
        "Agent de sauvegarde",
        PackageKind::Deb,
        "agent_1.0.0-1_amd64.deb",
        &bytes,
    )
    .await;
    assert!(version.is_ready());
    let scheduler = scheduler(&db, &hub, &clock, config());
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(
                version.id,
                DeploymentTargets::Machines(vec![fleet.machines[0].id]),
            ),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(deployment.counts.pending, 1);
    assert_eq!(
        deployment.package.as_ref().map(|p| p.kind),
        Some(PackageKind::Deb)
    );

    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    let orders = installs(&hub, &fleet.agent(0));
    assert_eq!(orders.len(), 1);
    let PackageSource::Deb { artifact } = &orders[0].source else {
        panic!(".deb attendu : {:?}", orders[0].source);
    };
    let sha: [u8; 32] = Sha256::digest(&bytes).into();
    assert_eq!(artifact.sha256, sha);
    assert_eq!(artifact.size, 3000);
    // Le fichier est servi à l'agent par le dépôt des binaires, intact.
    let router = artifact_router(Arc::new(ArtifactService::new(
        db.clone(),
        store.clone(),
        Arc::new(Throttle::new(1 << 30)),
        clock.clone(),
    )));
    let (status, body) = fetch(&router, &artifact_path(&orders[0]), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, bytes);

    let event = package_result(&fleet, 0, deployment.id, success(), Some(0));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    let done = db
        .get_deployment(&fleet.scope, deployment.id)
        .await
        .expect("déploiement");
    assert_eq!(done.status, DeploymentStatus::Completed);
    assert_eq!(done.counts.succeeded, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot_9_un_paquet_ne_va_jamais_a_un_systeme_qui_ne_sait_pas_l_installer() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    // Machines 0 et 1 : Debian et Rocky Linux ; machine 2 : Windows.
    let fleet = fleet(&db, &hub, 3).await;
    make_linux(&db, &fleet, 0, "Debian GNU/Linux").await;
    make_linux(&db, &fleet, 1, "Rocky Linux").await;
    let (debian, rocky, windows) = (
        fleet.machines[0].id,
        fleet.machines[1].id,
        fleet.machines[2].id,
    );
    let msi = msi_package(&db, &fleet.scope, &store, "Lecteur PDF", &content(500)).await;
    let rpm = file_package(
        &db,
        &fleet.scope,
        &store,
        "Agent RPM",
        PackageKind::Rpm,
        "agent-1.0.0-1.x86_64.rpm",
        &content(600),
    )
    .await;
    let scheduler = scheduler(&db, &hub, &clock, config());

    // Machines désignées : un MSI vers Linux, un .rpm vers Debian, des correctifs Windows vers
    // Linux sont refusés à la création ; rien n'est créé, rien n'est envoyé.
    let refusals = [
        (DeploymentPayload::Package(msi.id), debian),
        (DeploymentPayload::Package(rpm.id), debian),
        (DeploymentPayload::Package(rpm.id), windows),
        (DeploymentPayload::WindowsUpdates(Vec::new()), rocky),
    ];
    for (payload, machine) in refusals {
        let request = NewDeployment {
            payload,
            ..new_deployment(msi.id, DeploymentTargets::Machines(vec![machine]))
        };
        let refused = db
            .create_deployment(&fleet.scope, request, clock.now_for_test())
            .await;
        let Err(Error::IncompatibleTargets(message)) = refused else {
            panic!("refus attendu pour {machine} : {refused:?}");
        };
        let hostname = &fleet
            .machines
            .iter()
            .find(|m| m.id == machine)
            .expect("machine")
            .hostname;
        assert!(message.contains(hostname.as_str()), "{message}");
    }
    assert!(
        db.list_deployments(&fleet.scope, page())
            .await
            .expect("liste")
            .items
            .is_empty()
    );

    // Groupe mixte : les machines Linux sont « non applicables », seule la Windows est servie.
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(msi.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(deployment.counts.pending, 1);
    assert_eq!(deployment.counts.not_applicable, 2);
    assert_eq!(deployment.counts.failed, 0);
    assert_eq!(deployment.status, DeploymentStatus::Scheduled);
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    assert_eq!(installs(&hub, &fleet.agent(2)).len(), 1);
    assert!(
        hub.sent_to(&fleet.agent(0)).is_empty(),
        "rien vers la Debian"
    );
    assert!(
        hub.sent_to(&fleet.agent(1)).is_empty(),
        "rien vers la Rocky"
    );
    let event = package_result(&fleet, 2, deployment.id, success(), Some(0));
    assert!(scheduler.handle_event(&event).await.expect("résultat"));
    let statuses = statuses(&db, &fleet, deployment.id).await;
    assert_eq!(statuses[&windows], TargetStatus::Succeeded);
    assert_eq!(statuses[&debian], TargetStatus::NotApplicable);
    assert_eq!(statuses[&rocky], TargetStatus::NotApplicable);
    assert_eq!(
        db.get_deployment(&fleet.scope, deployment.id)
            .await
            .expect("déploiement")
            .status,
        DeploymentStatus::Completed
    );
    // Les machines non applicables ne se relancent pas.
    assert!(matches!(
        db.retry_deployment(&fleet.scope, deployment.id, None, clock.now_for_test())
            .await,
        Err(Error::Conflict(_))
    ));

    // Un .rpm sur Rocky Linux (famille RPM) : accepté.
    let only_linux = db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                payload: DeploymentPayload::Package(rpm.id),
                ..new_deployment(rpm.id, DeploymentTargets::Machines(vec![rocky]))
            },
            clock.now_for_test(),
        )
        .await
        .expect(".rpm sur Rocky Linux");
    assert_eq!(only_linux.counts.pending, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_passage_clot_les_executions_de_commandes_restees_sans_fin() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 1).await;
    let machine = fleet.machines[0].id;
    let created = db
        .create_command_job(
            &fleet.scope,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "Start-Sleep 30".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![machine],
            },
        )
        .await
        .expect("ordre");
    let clock = clock_at(OffsetDateTime::now_utc());
    let scheduler = scheduler(&db, &hub, &clock, config());
    scheduler.tick().await.expect("passage");
    let result = db
        .get_command_result(&fleet.scope, created.job.id, machine)
        .await
        .expect("résultat");
    assert_eq!(result.status, ResultStatus::Pending, "pas encore échue");
    // L'agent ne rapporte jamais la fin : close au-delà du délai et de la marge.
    clock.advance(time::Duration::seconds(
        60 + i64::from(COMMAND_RESULT_GRACE_SECS) + 5,
    ));
    let report = scheduler.tick().await.expect("passage");
    assert!(report.commands_expired >= 1, "{report:?}");
    let result = db
        .get_command_result(&fleet.scope, created.job.id, machine)
        .await
        .expect("résultat");
    assert_eq!(result.status, ResultStatus::Failed);
    assert_eq!(result.failure_reason.as_deref(), Some(NO_RESULT_REASON));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_jauge_des_deploiements_actifs_ne_compte_pas_les_annules() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Jauge", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    // Annulé avec une installation en cours : encore parcouru (pour la clore à son échéance),
    // mais plus compté parmi les déploiements actifs.
    db.cancel_deployment(&fleet.scope, deployment.id, clock.now_for_test())
        .await
        .expect("annulation");
    // Deux passages : le premier peut encore clore des déploiements laissés par d'autres tests ;
    // le second mesure un état stable.
    scheduler.tick().await.expect("passage");
    scheduler.tick().await.expect("passage");
    let listed = db
        .scheduler_active_deployments()
        .await
        .expect("déploiements parcourus");
    let ours = listed
        .iter()
        .find(|d| d.id == deployment.id)
        .expect("annulé encore parcouru");
    assert!(!ours.active);
    let active = listed.iter().filter(|d| d.active).count();
    assert_eq!(
        metrics::DEPLOY_DEPLOYMENTS_ACTIVE.get(&[]),
        i64::try_from(active).expect("nombre")
    );
}

/// Lecture de l'horloge de test (évite d'importer le trait dans chaque test).
trait NowForTest {
    fn now_for_test(&self) -> OffsetDateTime;
}

impl NowForTest for Arc<ManualClock> {
    fn now_for_test(&self) -> OffsetDateTime {
        rmm_server_tasks::Clock::now(self.as_ref())
    }
}

/// Demandes d'arrêt reçues par un agent.
fn stops(hub: &FakeHub, agent: &AgentId) -> Vec<DeploymentId> {
    hub.sent_to(agent)
        .into_iter()
        .filter_map(|message| match message {
            ServerMessage::CancelDeployment { deployment_id } => Some(deployment_id),
            _ => None,
        })
        .collect()
}

/// #339 : annuler un déploiement en cours fait arrêter l'installation par les agents qui savent le
/// faire (et redemander tant qu'ils n'ont pas répondu), le dit pour les autres, et ne touche ni un
/// autre déploiement ni une autre organisation.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn annuler_un_deploiement_arrete_ses_installations_en_cours() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 2).await;
    let recent = [AgentCapability::Packages, AgentCapability::DeploymentCancel];
    db.set_machine_connected(&fleet.scope, fleet.machines[0].id, "9.9.9", &recent)
        .await
        .expect("agent récent");
    let version = msi_package(&db, &fleet.scope, &store, "Bloqué", &content(64)).await;
    let mut ids = Vec::new();
    for _ in 0..2 {
        let deployment = db
            .create_deployment(
                &fleet.scope,
                new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
                clock.now_for_test(),
            )
            .await
            .expect("déploiement");
        ids.push(deployment.id);
    }
    let (cancelled, other) = (ids[0], ids[1]);
    scheduler.tick().await.expect("passage");
    assert!(
        db.stoppable_targets(&fleet.scope, cancelled)
            .await
            .expect("lecture")
            .is_empty(),
        "un déploiement actif ne s'arrête pas"
    );

    // L'agent est hors ligne au moment de l'annulation : la demande part à son retour.
    let (capable, old) = (fleet.agent(0), fleet.agent(1));
    hub.set_online(capable, false);
    db.cancel_deployment(&fleet.scope, cancelled, clock.now_for_test())
        .await
        .expect("annulation");
    scheduler.tick().await.expect("passage");
    assert!(stops(&hub, &capable).is_empty());
    hub.set_online(capable, true);
    scheduler.tick().await.expect("passage");
    assert_eq!(stops(&hub, &capable), vec![cancelled]);
    assert!(stops(&hub, &old).is_empty(), "agent sans la fonction");

    let events = db
        .list_deployment_events(&fleet.scope, cancelled, page())
        .await
        .expect("journal")
        .items;
    let machine_of = |kind: &str| {
        events
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.machine_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(machine_of("stop_requested"), [Some(fleet.machines[0].id)]);
    assert_eq!(machine_of("stop_unsupported"), [Some(fleet.machines[1].id)]);

    // Trop tard pour arrêter : dit une seule fois, par machine, sans clore la cible.
    let stop_of = async |machine| {
        db.get_deployment_target(&fleet.scope, cancelled, machine)
            .await
            .expect("cible")
            .stop
    };
    let capable_machine = fleet.machines[0].id;
    assert_eq!(
        stop_of(capable_machine).await.as_deref(),
        Some("stop_requested")
    );
    for deployment_id in [cancelled, cancelled, other] {
        let message = AgentMessage::PackageProgress {
            deployment_id,
            stage: PackageStage::StopTooLate,
        };
        db.record_agent_deployment_message(
            &fleet.scope,
            capable_machine,
            capable,
            &message,
            clock.now_for_test(),
        )
        .await
        .expect("réponse de l'agent");
    }
    assert_eq!(
        stop_of(capable_machine).await.as_deref(),
        Some("stop_too_late")
    );
    assert_eq!(
        stop_of(fleet.machines[1].id).await.as_deref(),
        Some("stop_unsupported")
    );
    let too_late = |events: Vec<rmm_server_core::repo::deployments::DeploymentEvent>| {
        events.iter().filter(|e| e.kind == "stop_too_late").count()
    };
    for (id, expected) in [(cancelled, 1), (other, 0)] {
        let events = db
            .list_deployment_events(&fleet.scope, id, page())
            .await
            .expect("journal")
            .items;
        assert_eq!(too_late(events), expected);
    }

    // L'agent a arrêté l'installeur : cible annulée, motif gardé. L'ancien va au bout.
    let stopped = InstallStatus::Cancelled {
        detail: "arrêtée".into(),
    };
    scheduler
        .handle_event(&package_result(&fleet, 0, cancelled, stopped, None))
        .await
        .expect("résultat");
    scheduler
        .handle_event(&package_result(&fleet, 1, cancelled, success(), Some(0)))
        .await
        .expect("résultat");
    let target = db
        .get_deployment_target(&fleet.scope, cancelled, fleet.machines[0].id)
        .await
        .expect("cible");
    assert_eq!(target.status, TargetStatus::Cancelled);
    assert_eq!(target.failure_reason.as_deref(), Some("arrêtée"));
    assert!(target.finished_at.is_some());
    assert_eq!(target.stop, None, "plus en cours");
    let states = statuses(&db, &fleet, cancelled).await;
    assert_eq!(states[&fleet.machines[1].id], TargetStatus::Succeeded);

    // Répondu : plus rien à redemander. L'autre déploiement tourne toujours.
    scheduler.tick().await.expect("passage");
    assert_eq!(stops(&hub, &capable), vec![cancelled]);
    assert!(
        statuses(&db, &fleet, other)
            .await
            .values()
            .all(|s| *s == TargetStatus::Running)
    );
}

/// #339 : l'échec rapporté par un agent relancé clôt sa tentative ; le rapport d'une tentative
/// passée ne touche pas celle en cours.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_installation_perdue_au_redemarrage_de_l_agent_est_close() {
    let db = database().await;
    let hub = FakeHub::new();
    let store = temp_store();
    let clock = clock_at(AFTERNOON);
    let scheduler = scheduler(&db, &hub, &clock, config());
    let fleet = fleet(&db, &hub, 1).await;
    let version = msi_package(&db, &fleet.scope, &store, "Perdu", &content(64)).await;
    let deployment = db
        .create_deployment(
            &fleet.scope,
            new_deployment(version.id, DeploymentTargets::Group(fleet.group.id)),
            clock.now_for_test(),
        )
        .await
        .expect("déploiement");
    scheduler.tick().await.expect("passage");
    let report = |attempt: u32| {
        let status = InstallStatus::Failed {
            reason: INTERRUPTED_BY_RESTART.into(),
        };
        let mut event = package_result(&fleet, 0, deployment.id, status, None);
        if let AgentMessage::PackageResult(result) = &mut event.message {
            result.attempt = Some(attempt);
        }
        event
    };
    let machine = fleet.machines[0].id;
    scheduler.handle_event(&report(7)).await.expect("ignoré");
    assert_eq!(
        statuses(&db, &fleet, deployment.id).await[&machine],
        TargetStatus::Running
    );
    // Rang seul : ordre parti avant la mise à jour du serveur, toujours accepté.
    scheduler.handle_event(&report(1)).await.expect("résultat");
    let target = db
        .get_deployment_target(&fleet.scope, deployment.id, machine)
        .await
        .expect("cible");
    assert_ne!(target.status, TargetStatus::Running);
    assert_eq!(
        target.failure_reason.as_deref(),
        Some(INTERRUPTED_BY_RESTART)
    );
}
