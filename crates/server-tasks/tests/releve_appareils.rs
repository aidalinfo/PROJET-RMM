//! Relevé quotidien des appareils facturables par le planificateur (ADR 0035, #109) : mode hébergé
//! seulement, jour pris de l'horloge du planificateur.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::sync::Arc;

use common::*;
use rmm_server_core::HostingMode;
use rmm_server_tasks::ManualClock;
use time::Duration;
use time::macros::{date, datetime};

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_releve_n_est_fait_qu_en_mode_heberge() {
    let db = database().await;
    let hub = FakeHub::new();
    let fleet = fleet(&db, &hub, 2).await;
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    sqlx::query(
        "INSERT INTO rmm.organization_billing (organization_id, status, created_at, updated_by) \
         VALUES ($1, 'active', '2099-01-01T00:00:00Z', 'system:test')",
    )
    .bind(fleet.org.as_str())
    .execute(&pool)
    .await
    .expect("facturation");
    let clock = Arc::new(ManualClock::new(datetime!(2099-03-01 23:50 UTC)));
    let history = async || {
        db.device_usage_history(&fleet.scope, date!(2099 - 03 - 01), date!(2099 - 03 - 02))
            .await
            .expect("historique")
    };

    // Sans mode (auto-hébergé), même avec une ligne de facturation : rien.
    let self_hosted = scheduler(&db, &hub, &clock, config());
    assert_eq!(self_hosted.record_device_usage().await.expect("rien"), 0);
    assert!(history().await.is_empty());

    let hosted = scheduler(&db, &hub, &clock, config()).with_hosting(HostingMode::Hosted);
    assert!(hosted.record_device_usage().await.expect("relevé") >= 1);
    assert_eq!(hosted.record_device_usage().await.expect("rejoué"), 0);
    clock.advance(Duration::minutes(20));
    assert!(hosted.record_device_usage().await.expect("lendemain") >= 1);
    let days: Vec<_> = history()
        .await
        .into_iter()
        .map(|daily| (daily.day, daily.usage.devices))
        .collect();
    assert_eq!(
        days,
        [(date!(2099 - 03 - 01), 2), (date!(2099 - 03 - 02), 2)]
    );
}
