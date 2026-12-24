//! Bornes des déploiements contre une vraie base : dates reçues du client (issue #280) et
//! déploiements actifs par organisation (issue #282).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use common::*;
use rmm_protocol::ids::DeploymentId;
use rmm_server_core::repo::deployments::{
    DeploymentPayload, DeploymentStatus, DeploymentTargets, MAX_ACTIVE_DEPLOYMENTS_PER_ORG,
    NewDeployment, TargetClaim, TargetOutcome, TargetStatus,
};
use rmm_server_core::repo::packages::{NewPackage, NewPackageVersion, PackageKind};
use rmm_server_core::{Database, MachineId, OrgScope, PackageVersionId, PageRequest};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn page() -> PageRequest {
    PageRequest::first(200)
}

async fn version(db: &Database, scope: &OrgScope) -> PackageVersionId {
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
    db.create_package_version(
        scope,
        package.id,
        NewPackageVersion {
            version: "1.0".into(),
            kind: PackageKind::Winget,
            install_args: Vec::new(),
            success_exit_codes: Vec::new(),
            timeout_secs: None,
            winget_id: Some("7zip.7zip".to_owned()),
            winget_version: None,
            winget_source: None,
        },
    )
    .await
    .expect("version")
    .id
}

fn winget_deployment(version: PackageVersionId, machine: MachineId) -> NewDeployment {
    NewDeployment {
        name: "Plafond".into(),
        payload: DeploymentPayload::Package(version),
        targets: DeploymentTargets::Machines(vec![machine]),
        start_at: None,
        expires_at: None,
        maintenance_window: None,
        max_concurrency: None,
        max_attempts: None,
        timeout_secs: None,
    }
}

/// Issue #280 : une date de début proche de l'an 9999 faisait paniquer `create_deployment`
/// (`start_at + 7 jours`), donc s'arrêter le serveur (`panic = "abort"`). Elle est refusée, avec
/// ou sans échéance, et rien n'est créé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn issue280_une_date_de_debut_aberrante_est_refusee_sans_panique() {
    use time::macros::datetime;
    let db = database().await;
    let scope = owner(&random_org());
    let group = group(&db, &scope, "Postes").await;
    let machine = enrolled_machine(&db, &scope, &group, "PC-DATES")
        .await
        .machine
        .id;
    let version = version(&db, &scope).await;
    let now = OffsetDateTime::now_utc();
    for start_at in [
        datetime!(9999-12-31 23:59:59 UTC),
        datetime!(9999-12-31 23:59:59 -23:59),
        now + Duration::days(366),
    ] {
        for expires_at in [None, Some(datetime!(9999-12-31 23:59:59 UTC))] {
            let refused = db
                .create_deployment(
                    &scope,
                    NewDeployment {
                        start_at: Some(start_at),
                        expires_at,
                        ..winget_deployment(version, machine)
                    },
                    now,
                )
                .await;
            assert!(
                matches!(refused, Err(rmm_server_core::Error::Invalid(_))),
                "{start_at} {expires_at:?} : {refused:?}"
            );
        }
    }
    assert!(
        db.list_deployments(&scope, page())
            .await
            .expect("liste")
            .items
            .is_empty(),
        "rien n'est créé"
    );
    // Dans un an : admis.
    db.create_deployment(
        &scope,
        NewDeployment {
            start_at: Some(now + Duration::days(364)),
            ..winget_deployment(version, machine)
        },
        now,
    )
    .await
    .expect("début dans un an");
}

/// Issue #282 : au-delà de [`MAX_ACTIVE_DEPLOYMENTS_PER_ORG`] déploiements programmés ou en cours,
/// une organisation ne peut plus en créer ; une autre n'en est pas gênée, et un déploiement
/// annulé libère une place.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn issue282_les_deploiements_actifs_sont_plafonnes_par_organisation() {
    let db = database().await;
    let (a, b) = (owner(&random_org()), owner(&random_org()));
    let group_a = group(&db, &a, "Postes").await;
    let group_b = group(&db, &b, "Postes").await;
    let machine_a = enrolled_machine(&db, &a, &group_a, "PC-A").await.machine.id;
    let machine_b = enrolled_machine(&db, &b, &group_b, "PC-B").await.machine.id;
    let version_a = version(&db, &a).await;
    let version_b = version(&db, &b).await;
    let now = OffsetDateTime::now_utc();
    let later = NewDeployment {
        start_at: Some(now + Duration::days(300)),
        ..winget_deployment(version_a, machine_a)
    };

    let mut first = None;
    for _ in 0..MAX_ACTIVE_DEPLOYMENTS_PER_ORG {
        let created = db
            .create_deployment(&a, later.clone(), now)
            .await
            .expect("déploiement sous le plafond");
        first.get_or_insert(created.id);
    }
    assert!(
        matches!(
            db.create_deployment(&a, later.clone(), now).await,
            Err(rmm_server_core::Error::Rejected {
                code: "deployment_limit",
                ..
            })
        ),
        "le déploiement de trop est refusé"
    );
    db.create_deployment(&b, winget_deployment(version_b, machine_b), now)
        .await
        .expect("l'autre organisation n'est pas gênée");

    db.cancel_deployment(&a, first.expect("un déploiement"), now)
        .await
        .expect("annulation");
    db.create_deployment(&a, later, now)
        .await
        .expect("une place libérée");
}

/// Déploiement sur `machines` dont la première a échoué : terminé s'il n'y en a qu'une, encore
/// actif sinon.
async fn failed_deployment(
    db: &Database,
    scope: &OrgScope,
    version: PackageVersionId,
    machines: Vec<MachineId>,
    now: OffsetDateTime,
) -> DeploymentId {
    let first = machines[0];
    let id = db
        .create_deployment(
            scope,
            NewDeployment {
                targets: DeploymentTargets::Machines(machines),
                ..winget_deployment(version, first)
            },
            now,
        )
        .await
        .expect("déploiement")
        .id;
    let claimed = db
        .claim_targets(
            scope,
            id,
            &[TargetClaim {
                machine_id: first,
                download_token_hash: None,
            }],
            10,
            now,
            now + Duration::hours(1),
        )
        .await
        .expect("réservation");
    assert_eq!(claimed.len(), 1);
    let outcome = TargetOutcome::failure("échec");
    assert_eq!(
        db.record_target_outcome(scope, id, first, None, outcome, now)
            .await
            .expect("issue"),
        TargetStatus::Failed
    );
    id
}

async fn status_of(db: &Database, scope: &OrgScope, id: DeploymentId) -> DeploymentStatus {
    db.get_deployment(scope, id)
        .await
        .expect("déploiement")
        .status
}

fn at_limit<T>(result: &rmm_server_core::Result<T>) -> bool {
    matches!(
        result,
        Err(rmm_server_core::Error::Rejected {
            code: "deployment_limit",
            ..
        })
    )
}

/// Relancer un déploiement terminé demande une place, comme une création ; un déploiement encore
/// actif garde la sienne. Création et relance simultanées ne se partagent pas la dernière place.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_relance_respecte_le_plafond_des_deploiements_actifs() {
    let db = database().await;
    let scope = owner(&random_org());
    let group = group(&db, &scope, "Postes").await;
    let one = enrolled_machine(&db, &scope, &group, "PC-1")
        .await
        .machine
        .id;
    let two = enrolled_machine(&db, &scope, &group, "PC-2")
        .await
        .machine
        .id;
    let version = version(&db, &scope).await;
    let now = OffsetDateTime::now_utc();

    let completed = failed_deployment(&db, &scope, version, vec![one], now).await;
    assert_eq!(
        status_of(&db, &scope, completed).await,
        DeploymentStatus::Completed
    );
    let active = failed_deployment(&db, &scope, version, vec![one, two], now).await;
    assert_eq!(
        status_of(&db, &scope, active).await,
        DeploymentStatus::Running
    );
    let later = NewDeployment {
        start_at: Some(now + Duration::days(300)),
        ..winget_deployment(version, one)
    };
    let mut others = Vec::new();
    for _ in 1..MAX_ACTIVE_DEPLOYMENTS_PER_ORG {
        let created = db
            .create_deployment(&scope, later.clone(), now)
            .await
            .expect("déploiement sous le plafond");
        others.push(created.id);
    }

    // Plafond atteint : le déploiement terminé n'est pas relancé, et rien ne change.
    let refused = db.retry_deployment(&scope, completed, None, now).await;
    assert!(at_limit(&refused), "{refused:?}");
    assert_eq!(
        status_of(&db, &scope, completed).await,
        DeploymentStatus::Completed
    );
    // Le déploiement actif ne se compte pas lui-même.
    assert_eq!(
        db.retry_deployment(&scope, active, None, now)
            .await
            .expect("relance d'un déploiement actif"),
        1
    );

    // Une place libérée, une création et une relance ensemble : une seule passe.
    db.cancel_deployment(&scope, others[0], now)
        .await
        .expect("annulation");
    let (created, retried) = tokio::join!(
        db.create_deployment(&scope, later, now),
        db.retry_deployment(&scope, completed, None, now),
    );
    assert_ne!(created.is_ok(), retried.is_ok(), "{created:?} {retried:?}");
    assert!(at_limit(&created) || at_limit(&retried));

    // Une autre place libérée : la relance passe si ce n'est déjà fait.
    if retried.is_err() {
        db.cancel_deployment(&scope, others[1], now)
            .await
            .expect("annulation");
        db.retry_deployment(&scope, completed, None, now)
            .await
            .expect("relance dans la place libérée");
    }
    // Actif de nouveau : « programmé » tant qu'aucune machine n'est repartie.
    assert!(status_of(&db, &scope, completed).await.is_active());
}
