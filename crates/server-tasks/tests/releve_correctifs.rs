//! Relevé quotidien des correctifs Windows (issue #346) : étalement, bornes, machine hors ligne,
//! échec, relevé manuel, redémarrage du serveur, exclusions.
//!
//! La base est partagée entre les tests : les machines des autres sont hors ligne dans la passerelle
//! simulée de celui-ci, et [`limits`] ajoute aux plafonds les demandes qu'ils ont laissées en cours.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::sync::Arc;

use common::*;
use rmm_protocol::handshake::AgentCapability;
use rmm_protocol::ids::RequestId;
use rmm_protocol::messages::{
    AgentError, AgentErrorCode, AgentMessage, Correlation, ServerMessage,
};
use rmm_server_core::repo::deployments::{DeploymentPayload, DeploymentTargets, NewDeployment};
use rmm_server_core::{AgentEvent, Database, OrgFeatures};
use rmm_server_tasks::{Clock, ManualClock, Scheduler, UpdateScanLimits};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

const NOW: OffsetDateTime = datetime!(2026-12-22 13:00 UTC);

fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(NOW))
}

/// `count` machines Windows en ligne, dont l'agent annonce la capacité `windows_update`.
async fn windows_fleet(db: &Database, hub: &FakeHub, count: usize) -> Fleet {
    let fleet = fleet(db, hub, count).await;
    for machine in &fleet.machines {
        db.set_machine_connected(
            &fleet.scope,
            machine.id,
            "0.11.1",
            &[AgentCapability::WindowsUpdate],
        )
        .await
        .expect("capacités");
    }
    fleet
}

async fn limits(
    db: &Database,
    per_pass: usize,
    max_running: u64,
    max_running_per_org: u64,
) -> UpdateScanLimits {
    db.scheduler_expire_update_scans(NOW).await.expect("échues");
    let left: u64 = db
        .scheduler_running_update_scans()
        .await
        .expect("en cours")
        .values()
        .sum();
    UpdateScanLimits {
        per_pass,
        max_running: left + max_running,
        max_running_per_org,
    }
}

async fn wide(db: &Database) -> UpdateScanLimits {
    limits(db, 100, 100, 100).await
}

fn scheduler_with(
    db: &Database,
    hub: &Arc<FakeHub>,
    clock: &Arc<ManualClock>,
    limits: UpdateScanLimits,
) -> Scheduler {
    scheduler(db, hub, clock, config()).with_update_scans(limits)
}

/// Un passage ; rend le nombre de relevés demandés.
async fn pass(scheduler: &Scheduler) -> u32 {
    scheduler.scan_updates().await.expect("passage").requested
}

/// Demandes de relevé reçues par l'agent `index`. Aucun autre ordre n'est admis (lecture seule).
fn requests(hub: &FakeHub, fleet: &Fleet, index: usize) -> Vec<RequestId> {
    hub.sent_to(&fleet.agent(index))
        .into_iter()
        .map(|message| match message {
            ServerMessage::ListWindowsUpdates { request_id } => request_id,
            other => panic!("ordre inattendu : {other:?}"),
        })
        .collect()
}

/// L'agent `index` a répondu : la passerelle enregistre le relevé.
async fn answer(db: &Database, fleet: &Fleet, index: usize, at: OffsetDateTime) {
    db.store_pending_updates(&fleet.scope, fleet.machines[index].id, &[], at)
        .await
        .expect("relevé");
}

fn error_event(fleet: &Fleet, index: usize, request: RequestId) -> AgentEvent {
    AgentEvent {
        org: fleet.org.clone(),
        machine: fleet.machines[index].id,
        agent: fleet.agent(index),
        message: AgentMessage::Error {
            correlation: Correlation::Request(request),
            error: AgentError {
                code: AgentErrorCode::Internal,
                message: "recherche en échec (code 0x8024402C)".into(),
            },
        },
    }
}

async fn failure(db: &Database, fleet: &Fleet, index: usize) -> Option<(OffsetDateTime, String)> {
    db.pending_updates(&fleet.scope, fleet.machines[index].id)
        .await
        .expect("relevé")
        .last_failure
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_parc_est_etale_et_la_simultaneite_bornee_entre_organisations() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let a = windows_fleet(&db, &hub, 8).await;
    let b = windows_fleet(&db, &hub, 1).await;
    let scheduler = scheduler_with(&db, &hub, &clock, limits(&db, 3, 5, 4).await);

    // Tout le parc est dû et joint : trois envois seulement, l'organisation B servie d'emblée.
    assert_eq!(pass(&scheduler).await, 3);
    assert_eq!(requests(&hub, &b, 0).len(), 1);
    // Deux places au total, puis plus aucune.
    assert_eq!(pass(&scheduler).await, 2);
    assert_eq!(pass(&scheduler).await, 0);
    assert_eq!(hub.sent_count(), 5);

    // B a répondu : une place au total, mais A est à son plafond de quatre.
    answer(&db, &b, 0, NOW).await;
    assert_eq!(pass(&scheduler).await, 0);
    let asked = |index: &usize| !requests(&hub, &a, *index).is_empty();
    let served: Vec<usize> = (0..8).filter(asked).collect();
    assert_eq!(served.len(), 4);
    for index in &served {
        answer(&db, &a, *index, NOW).await;
    }
    assert_eq!(pass(&scheduler).await, 3);
    assert_eq!(pass(&scheduler).await, 1);
    // Chaque machine une fois, puis plus rien jusqu'au lendemain.
    for index in 0..8 {
        assert_eq!(requests(&hub, &a, index).len(), 1);
        answer(&db, &a, index, NOW).await;
    }
    clock.advance(Duration::hours(23));
    assert_eq!(pass(&scheduler).await, 0);
    clock.advance(Duration::hours(1));
    assert_eq!(pass(&scheduler).await, 3);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_hors_ligne_est_relevee_a_son_retour() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 2).await;
    hub.set_online(fleet.agent(0), false);
    // Un seul envoi par passage : l'absente ne prend pas la place de l'autre.
    let scheduler = scheduler_with(&db, &hub, &clock, limits(&db, 1, 100, 100).await);
    assert_eq!(pass(&scheduler).await, 1);
    assert_eq!(requests(&hub, &fleet, 1).len(), 1);
    clock.advance(Duration::minutes(5));
    assert_eq!(pass(&scheduler).await, 0);
    assert_eq!(
        failure(&db, &fleet, 0).await,
        None,
        "absente n'est pas en échec"
    );

    hub.set_online(fleet.agent(0), true);
    assert_eq!(pass(&scheduler).await, 1);
    assert_eq!(requests(&hub, &fleet, 0).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_echec_est_reessaye_apres_un_delai_sans_boucle() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 2).await;
    let scheduler = scheduler_with(&db, &hub, &clock, wide(&db).await);
    assert_eq!(pass(&scheduler).await, 2);

    // L'erreur d'une autre requête du même agent n'est pas celle du relevé.
    let other = error_event(&fleet, 0, RequestId::new_random());
    assert!(!scheduler.handle_event(&other).await.expect("autre erreur"));
    assert_eq!(failure(&db, &fleet, 0).await, None);
    let request = requests(&hub, &fleet, 0)[0];
    scheduler
        .handle_event(&error_event(&fleet, 0, request))
        .await
        .expect("échec");
    assert_eq!(
        failure(&db, &fleet, 0).await,
        Some((NOW, "0x8024402C".to_owned()))
    );

    // L'autre machine ne répond jamais : échec `timeout` après 20 minutes.
    clock.advance(Duration::minutes(19));
    assert_eq!(pass(&scheduler).await, 0);
    assert_eq!(failure(&db, &fleet, 1).await, None);
    clock.advance(Duration::minutes(1));
    assert_eq!(pass(&scheduler).await, 0);
    assert_eq!(
        failure(&db, &fleet, 1).await,
        Some((clock.now(), "timeout".to_owned()))
    );

    // Six heures après chaque échec, un essai et un seul.
    clock.set(NOW + Duration::hours(6) - Duration::minutes(1));
    assert_eq!(pass(&scheduler).await, 0);
    clock.set(NOW + Duration::hours(6));
    assert_eq!(pass(&scheduler).await, 1);
    assert_eq!(pass(&scheduler).await, 0);
    assert_eq!(requests(&hub, &fleet, 0).len(), 2);
    // Un relevé abouti efface l'échec.
    answer(&db, &fleet, 0, clock.now()).await;
    assert_eq!(failure(&db, &fleet, 0).await, None);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_manuel_recent_repousse_l_echeance() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 1).await;
    let scheduler = scheduler_with(&db, &hub, &clock, wide(&db).await);
    answer(&db, &fleet, 0, NOW - Duration::hours(1)).await;
    clock.advance(Duration::hours(22));
    assert_eq!(pass(&scheduler).await, 0);
    clock.advance(Duration::hours(1));
    assert_eq!(pass(&scheduler).await, 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_redemarrage_ne_relance_pas_le_parc() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 3).await;
    let before = scheduler_with(&db, &hub, &clock, wide(&db).await);
    assert_eq!(pass(&before).await, 3);
    // 0 : relevée ; 1 : en échec ; 2 : demande encore en cours à l'arrêt du serveur.
    answer(&db, &fleet, 0, NOW).await;
    let request = requests(&hub, &fleet, 1)[0];
    before
        .handle_event(&error_event(&fleet, 1, request))
        .await
        .expect("échec");
    drop(before);

    // Nouveau serveur, nouvelle passerelle, mêmes agents aussitôt reconnectés.
    let hub = FakeHub::new();
    for machine in &fleet.machines {
        hub.set_online(machine.agent_id, true);
    }
    clock.advance(Duration::minutes(2));
    let after = scheduler_with(&db, &hub, &clock, wide(&db).await);
    assert_eq!(pass(&after).await, 0);
    assert_eq!(hub.sent_count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn seules_les_machines_windows_actives_et_capables_sont_relevees() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 5).await;
    let id = |index: usize| fleet.machines[index].id;
    db.set_machine_disabled(&fleet.scope, id(0), true)
        .await
        .expect("désactivation");
    make_linux(&db, &fleet, 1, "Debian GNU/Linux").await;
    db.set_machine_connected(&fleet.scope, id(2), "0.11.1", &[AgentCapability::Inventory])
        .await
        .expect("sans la capacité");
    db.delete_machine(&fleet.scope, id(3))
        .await
        .expect("retrait");
    let scheduler = scheduler_with(&db, &hub, &clock, wide(&db).await);
    assert_eq!(pass(&scheduler).await, 1);
    assert_eq!(requests(&hub, &fleet, 4).len(), 1);
    assert_eq!(hub.sent_count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn releve_et_installation_de_correctifs_ne_se_croisent_pas() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 1).await;
    let scheduler = scheduler_with(&db, &hub, &clock, wide(&db).await);
    let deploy = async || {
        db.create_deployment(
            &fleet.scope,
            NewDeployment {
                name: "Correctifs".into(),
                payload: DeploymentPayload::WindowsUpdates(vec!["upd-1".into()]),
                targets: DeploymentTargets::Machines(vec![fleet.machines[0].id]),
                start_at: None,
                expires_at: None,
                maintenance_window: None,
                max_concurrency: None,
                max_attempts: Some(1),
                timeout_secs: None,
            },
            clock.now(),
        )
        .await
        .expect("déploiement")
    };
    // Relevé en cours : l'installation attend sa fin.
    assert_eq!(pass(&scheduler).await, 1);
    deploy().await;
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 0);
    answer(&db, &fleet, 0, NOW - Duration::hours(25)).await;
    assert_eq!(scheduler.tick().await.expect("passage").dispatched, 1);
    // Installation en cours : le relevé, pourtant échu, attend.
    assert_eq!(pass(&scheduler).await, 0);
    assert_eq!(hub.sent_count(), 2);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_organisation_resiliee_ou_sans_correctifs_n_est_pas_relevee() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let switched_off = windows_fleet(&db, &hub, 1).await;
    let closed = windows_fleet(&db, &hub, 1).await;
    let open = windows_fleet(&db, &hub, 1).await;
    let packages = async |packages: bool| {
        let features = OrgFeatures {
            packages,
            ..OrgFeatures::default()
        };
        db.set_org_features(&switched_off.scope, features)
            .await
            .expect("interrupteurs");
    };
    packages(false).await;
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    sqlx::query(
        "INSERT INTO rmm.organization_contracts (organization_id, ended_by, purge_due_at) \
         VALUES ($1, 'system:test', now() + interval '30 days')",
    )
    .bind(closed.org.as_str())
    .execute(&pool)
    .await
    .expect("fin de contrat");

    let scheduler = scheduler_with(&db, &hub, &clock, wide(&db).await);
    assert_eq!(pass(&scheduler).await, 1);
    assert_eq!(requests(&hub, &open, 0).len(), 1);
    // Fonctionnalité rallumée : la machine est relevée ; l'organisation résiliée ne l'est toujours pas.
    packages(true).await;
    assert_eq!(pass(&scheduler).await, 1);
    assert_eq!(requests(&hub, &switched_off, 0).len(), 1);
    assert!(requests(&hub, &closed, 0).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn deux_planificateurs_ne_demandent_pas_deux_fois_le_meme_releve() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 12).await;
    let limits = wide(&db).await;
    let one = scheduler_with(&db, &hub, &clock, limits);
    let two = scheduler_with(&db, &hub, &clock, limits);
    let (a, b) = tokio::join!(pass(&one), pass(&two));
    assert_eq!(a + b, 12);
    for index in 0..12 {
        assert_eq!(requests(&hub, &fleet, index).len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_releve_manuel_en_cours_n_est_pas_double() {
    let db = database().await;
    let hub = FakeHub::new();
    let clock = clock();
    let fleet = windows_fleet(&db, &hub, 1).await;
    let scheduler = scheduler_with(&db, &hub, &clock, wide(&db).await);
    db.reserve_manual_update_scan(
        &fleet.scope,
        fleet.machines[0].id,
        RequestId::new_random(),
        NOW,
    )
    .await
    .expect("relevé manuel");
    assert_eq!(pass(&scheduler).await, 0);
}
