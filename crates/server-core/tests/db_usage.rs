//! Appareils facturables et relevé quotidien (ADR 0035, issue #109), contre une vraie base : ce qui
//! compte, pas de double compte (réenrôlement, transfert), relevé rejouable, organisations sans
//! facturation jamais relevées.
//!
//! Un relevé parcourt toutes les organisations de la base, partagée entre tests : chacun relève un
//! jour tiré au hasard, loin dans l'avenir, et ne lit que ce jour-là.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::collections::BTreeMap;

use common::*;
use rmm_protocol::handshake::{AgentInfo, OsFamily};
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::groups::MachineGroup;
use rmm_server_core::repo::machines::MachineFilter;
use rmm_server_core::repo::retention::PurgeMode;
use rmm_server_core::repo::usage::{DeviceUsage, usage_day};
use rmm_server_core::{Database, MachineId, OrgScope};
use time::macros::datetime;
use time::{Duration, OffsetDateTime};

async fn pool() -> sqlx::PgPool {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL (job rust-db)");
    sqlx::PgPool::connect(&url).await.expect("connexion")
}

/// Midi UTC d'un jour propre au test.
fn random_noon() -> OffsetDateTime {
    let days = uuid::Uuid::new_v4().as_u128() % 2_000_000;
    datetime!(2200-01-01 12:00 UTC) + Duration::days(i64::try_from(days).expect("jours"))
}

/// Inscrit l'organisation à la facturation à `since` (ce que fera la console).
async fn bill(scope: &OrgScope, since: OffsetDateTime) {
    sqlx::query(
        "INSERT INTO rmm.organization_billing (organization_id, status, created_at, updated_by) \
         VALUES ($1, 'active', $2, 'system:test')",
    )
    .bind(scope.org_id().as_str())
    .bind(since)
    .execute(&pool().await)
    .await
    .expect("facturation");
}

async fn enroll(
    db: &Database,
    scope: &OrgScope,
    group: &MachineGroup,
    key: &[u8; 32],
    os: OsFamily,
) -> MachineId {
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
    let info = AgentInfo {
        os,
        ..agent_info("POSTE")
    };
    db.enroll_agent(secret.expose(), key, &info)
        .await
        .expect("enrôlement")
        .machine
        .id
}

fn usage(by_os: &[(&str, u64)]) -> DeviceUsage {
    DeviceUsage {
        devices: by_os.iter().map(|(_, n)| n).sum(),
        by_os: by_os
            .iter()
            .map(|(os, n)| ((*os).to_owned(), *n))
            .collect::<BTreeMap<_, _>>(),
    }
}

/// Relevé du jour de `now` pour l'organisation, s'il existe.
async fn recorded(db: &Database, scope: &OrgScope, now: OffsetDateTime) -> Option<DeviceUsage> {
    let day = usage_day(now);
    let mut history = db
        .device_usage_history(scope, day, day)
        .await
        .expect("historique");
    assert!(history.len() <= 1, "une ligne par jour au plus");
    history.pop().map(|daily| daily.usage)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn seules_les_machines_actives_comptent_quel_que_soit_le_systeme() {
    let db = database().await;
    let scope = owner(&random_org());
    let group = group(&db, &scope, "Postes").await;
    assert_eq!(
        db.billable_devices(&scope).await.expect("compte"),
        DeviceUsage::default()
    );
    let mut machines = Vec::new();
    for os in [
        OsFamily::Windows,
        OsFamily::Windows,
        OsFamily::Linux,
        OsFamily::Macos,
        OsFamily::Android,
    ] {
        machines.push(enroll(&db, &scope, &group, &random_key(), os).await);
    }
    assert_eq!(
        db.billable_devices(&scope).await.expect("compte"),
        usage(&[("android", 1), ("linux", 1), ("macos", 1), ("windows", 2)])
    );

    db.set_machine_disabled(&scope, machines[0], true)
        .await
        .expect("désactivée");
    db.delete_machine(&scope, machines[2])
        .await
        .expect("supprimée");
    let counted = db.billable_devices(&scope).await.expect("compte");
    assert_eq!(
        counted,
        usage(&[("android", 1), ("macos", 1), ("windows", 1)])
    );
    // Même définition que la liste des machines (ADR 0035 § 2.1).
    assert_eq!(
        counted.devices,
        db.count_machines(&scope, &MachineFilter::default())
            .await
            .expect("liste")
    );

    db.set_machine_disabled(&scope, machines[0], false)
        .await
        .expect("réactivée");
    assert_eq!(
        db.billable_devices(&scope).await.expect("compte").devices,
        4
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_poste_reenrole_ne_compte_qu_une_fois() {
    let db = database().await;
    let scope = owner(&random_org());
    let group = group(&db, &scope, "Postes").await;
    let now = random_noon();
    bill(&scope, now - Duration::days(2)).await;
    let key = random_key();
    for _ in 0..3 {
        let machine = enroll(&db, &scope, &group, &key, OsFamily::Windows).await;
        assert_eq!(
            db.billable_devices(&scope).await.expect("compte"),
            usage(&[("windows", 1)])
        );
        db.delete_machine(&scope, machine).await.expect("supprimée");
    }
    enroll(&db, &scope, &group, &key, OsFamily::Windows).await;
    db.record_daily_device_usage(now).await.expect("relevé");
    assert_eq!(
        recorded(&db, &scope, now).await,
        Some(usage(&[("windows", 1)]))
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_transferee_ne_compte_que_dans_une_organisation() {
    let db = database().await;
    let (a, b) = (owner(&random_org()), owner(&random_org()));
    let group_a = group(&db, &a, "Postes").await;
    let group_b = group(&db, &b, "Postes").await;
    let now = random_noon();
    bill(&a, now - Duration::days(2)).await;
    // B n'est facturée que depuis ce matin.
    bill(&b, now - Duration::hours(1)).await;
    let machine = enroll(&db, &a, &group_a, &random_key(), OsFamily::Linux).await;
    db.record_daily_device_usage(now).await.expect("relevé");
    assert_eq!(recorded(&db, &a, now).await, Some(usage(&[("linux", 1)])));

    // Même chemin que `rmm-server transfer-machine` : désactivée, transférée, puis réactivée.
    db.set_machine_disabled(&a, machine, true)
        .await
        .expect("désactivée");
    db.transfer_machine(&a, &b, machine, group_b.id)
        .await
        .expect("transfert");
    assert_eq!(
        db.billable_devices(&b).await.expect("B"),
        DeviceUsage::default(),
        "désactivée à son arrivée"
    );
    db.set_machine_disabled(&b, machine, false)
        .await
        .expect("réactivée");
    assert_eq!(
        db.billable_devices(&a).await.expect("A"),
        DeviceUsage::default()
    );
    assert_eq!(
        db.billable_devices(&b).await.expect("B"),
        usage(&[("linux", 1)])
    );

    // Relevé rejoué le même jour : la machine reste à A, B n'entre dans le relevé que demain.
    db.record_daily_device_usage(now + Duration::hours(1))
        .await
        .expect("rejoué");
    assert_eq!(recorded(&db, &a, now).await, Some(usage(&[("linux", 1)])));
    assert_eq!(recorded(&db, &b, now).await, None);

    let tomorrow = now + Duration::days(1);
    db.record_daily_device_usage(tomorrow)
        .await
        .expect("lendemain");
    assert_eq!(
        recorded(&db, &a, tomorrow).await,
        Some(DeviceUsage::default()),
        "parc vide : ligne à zéro"
    );
    assert_eq!(
        recorded(&db, &b, tomorrow).await,
        Some(usage(&[("linux", 1)]))
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_releve_rejoue_ou_simultane_n_ecrit_qu_une_ligne_par_jour() {
    let db = database().await;
    let scope = owner(&random_org());
    let group = group(&db, &scope, "Postes").await;
    let now = random_noon();
    bill(&scope, now - Duration::days(2)).await;
    enroll(&db, &scope, &group, &random_key(), OsFamily::Windows).await;
    let (first, second) = tokio::join!(
        db.record_daily_device_usage(now),
        db.record_daily_device_usage(now)
    );
    first.expect("relevé");
    second.expect("relevé simultané");
    enroll(&db, &scope, &group, &random_key(), OsFamily::Windows).await;
    db.record_daily_device_usage(now).await.expect("rejoué");
    assert_eq!(
        recorded(&db, &scope, now).await,
        Some(usage(&[("windows", 1)])),
        "le premier relevé du jour reste"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_organisation_sans_facturation_n_est_jamais_relevee() {
    let db = database().await;
    let scope = owner(&random_org());
    let group = group(&db, &scope, "Postes").await;
    enroll(&db, &scope, &group, &random_key(), OsFamily::Windows).await;
    let now = random_noon();
    db.record_daily_device_usage(now).await.expect("relevé");
    assert!(!db.device_usage_tracked(&scope).await.expect("inscription"));
    assert_eq!(recorded(&db, &scope, now).await, None);
}

/// Un état de facturation, quel qu'il soit, ne change rien à ce que l'organisation peut faire (N6).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_etat_de_facturation_ne_bloque_aucun_enrolement() {
    let db = database().await;
    for status in ["trial", "active", "past_due"] {
        let scope = owner(&random_org());
        let group = group(&db, &scope, "Postes").await;
        bill(&scope, OffsetDateTime::now_utc()).await;
        sqlx::query("UPDATE rmm.organization_billing SET status = $2 WHERE organization_id = $1")
            .bind(scope.org_id().as_str())
            .bind(status)
            .execute(&pool().await)
            .await
            .expect("état");
        for _ in 0..3 {
            enroll(&db, &scope, &group, &random_key(), OsFamily::Windows).await;
        }
        assert_eq!(
            db.billable_devices(&scope).await.expect("compte").devices,
            3,
            "{status}"
        );
    }
}

/// La fin de contrat (ADR 0034) retire l'usage et la ligne de facturation, malgré la clé sans cascade.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_fin_de_contrat_retire_l_usage_et_la_facturation() {
    let db = database().await;
    let scope = owner(&random_org());
    // Après tous les jours de `random_noon` : aucun relevé d'un autre test n'écrit pendant la purge.
    let day = datetime!(9000-01-03 12:00 UTC);
    bill(&scope, day - Duration::days(2)).await;
    db.record_daily_device_usage(day).await.expect("relevé");
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        "INSERT INTO rmm.organization_contracts (organization_id, ended_at, ended_by, purge_due_at) \
         VALUES ($1, $2, 'system:test', $3)",
    )
    .bind(scope.org_id().as_str())
    .bind(now - Duration::days(31))
    .bind(now - Duration::days(1))
    .execute(&pool().await)
    .await
    .expect("fin de contrat");
    let purge = db
        .purge_ended_organization(scope.org_id(), now, PurgeMode::Apply)
        .await
        .expect("purge")
        .expect("échue");
    assert_eq!(purge.counts.get("device_usage_daily").copied(), Some(1));
    assert_eq!(purge.counts.get("organization_billing").copied(), Some(1));
    assert_eq!(recorded(&db, &scope, day).await, None);
}
