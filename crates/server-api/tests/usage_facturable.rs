//! `GET /billing/usage` (ADR 0035, #109) : absente en auto-hébergement, propriétaire seul, compte
//! courant et relevés. Étanchéité entre organisations : `c3_http.rs`.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::json;
use time::{Duration, OffsetDateTime};

const RECORD: &str = "INSERT INTO rmm.device_usage_daily (organization_id, day, devices, by_os) \
     SELECT $1, (now() AT TIME ZONE 'UTC')::date - ago, 10 + ago, \
            jsonb_build_object('windows', 10 + ago) \
     FROM unnest(ARRAY[0, 1, 40]) AS ago";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn en_auto_hebergement_la_route_n_existe_pas() {
    let app = self_hosted_app().await;
    let fleet = fleet(&app, "PC-1").await;
    bill_organization(&fleet.org).await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let resp = app.get("/billing/usage", &owner).await;
    resp.expect(StatusCode::NOT_FOUND);
    assert_eq!(resp.code(), "not_found");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_proprietaire_lit_le_compte_courant_et_les_releves() {
    let app = app().await;
    let fleet = fleet(&app, "PC-1").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");

    // Hors facturation (organisation interne, créée par l'opérateur) : rien n'est compté.
    let resp = app.get("/billing/usage", &owner).await;
    resp.expect(StatusCode::OK);
    assert_eq!(
        resp.json(),
        json!({ "tracked": false, "current": null, "history": [] })
    );

    bill_organization(&fleet.org).await;
    billing_sql(RECORD, &fleet.org).await;
    let today = OffsetDateTime::now_utc().date();
    let resp = app.get("/billing/usage", &owner).await;
    resp.expect(StatusCode::OK);
    let body = resp.json();
    assert_eq!(body["tracked"], true);
    assert_eq!(
        body["current"],
        json!({ "devices": 1, "by_os": { "windows": 1 } })
    );
    assert_eq!(
        body["history"],
        json!([
            { "day": (today - Duration::days(1)).to_string(), "devices": 11, "by_os": { "windows": 11 } },
            { "day": today.to_string(), "devices": 10, "by_os": { "windows": 10 } },
        ])
    );
    // Aucun état de facturation dans la réponse.
    assert!(!resp.text().contains("active"), "{}", resp.text());

    for (query, rows) in [("days=1", 1), ("days=41", 3), ("days=400", 3)] {
        let resp = app.get(&format!("/billing/usage?{query}"), &owner).await;
        resp.expect(StatusCode::OK);
        assert_eq!(
            resp.json()["history"].as_array().expect("relevés").len(),
            rows,
            "{query}"
        );
    }
    for query in ["days=0", "days=401", "days=-1", "days=x"] {
        app.get(&format!("/billing/usage?{query}"), &owner)
            .await
            .expect(StatusCode::BAD_REQUEST);
    }
    for role in ["admin", "technician", "viewer"] {
        let token = app.token(&fleet.org, &random_user(), role);
        app.get("/billing/usage", &token)
            .await
            .expect(StatusCode::FORBIDDEN);
    }
}
