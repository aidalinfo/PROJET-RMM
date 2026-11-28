//! Machine désactivée ou retirée (CDC §7.5, lot 1) : sa session en cours est coupée dans la
//! passerelle, et les ordres qui lui seraient envoyés (terminal, bureau distant, journaux
//! d'événements, Windows Update) sont refusés par `409 machine_disabled`, rien n'étant envoyé.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn desactiver_une_machine_coupe_sa_session_et_refuse_ses_ordres() {
    let app = app().await;
    let fleet = fleet(&app, "PC-COUPE").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let id = fleet.machine.id;
    let agent = fleet.agent();

    app.post(&format!("/machines/{id}/disable"), &owner, json!({}))
        .await
        .expect(StatusCode::OK);
    assert_eq!(app.hub.disconnected(), vec![agent], "session coupée");

    // La passerelle simulée garde l'agent « en ligne » : seul le contrôle de désactivation
    // refuse ces ordres.
    let terminal = json!({ "shell": "powershell", "context": "system", "cols": 80, "rows": 24 });
    let refused = [
        (
            Method::POST,
            format!("/machines/{id}/terminal-sessions"),
            Some(terminal.clone()),
        ),
        (
            Method::POST,
            format!("/machines/{id}/desktop-sessions"),
            None,
        ),
        (
            Method::GET,
            format!("/machines/{id}/event-logs?log=system"),
            None,
        ),
        (
            Method::GET,
            format!("/machines/{id}/event-logs/export?format=csv&log=system"),
            None,
        ),
        (
            Method::POST,
            format!("/machines/{id}/windows-updates/refresh"),
            None,
        ),
    ];
    for (method, uri, body) in refused {
        let resp = app.call(method, &uri, &owner, body).await;
        resp.expect(StatusCode::CONFLICT);
        assert_eq!(resp.code(), "machine_disabled", "{uri}");
    }
    assert_eq!(
        app.hub.sent_count(),
        0,
        "aucun ordre envoyé à la machine désactivée"
    );

    // Réactivée : les ordres repartent, et la réactivation ne coupe rien.
    app.post(&format!("/machines/{id}/enable"), &owner, json!({}))
        .await
        .expect(StatusCode::OK);
    app.post(
        &format!("/machines/{id}/terminal-sessions"),
        &owner,
        terminal,
    )
    .await
    .expect(StatusCode::CREATED);
    assert_eq!(app.hub.disconnected(), vec![agent]);

    // Retirée du parc : sa session est coupée aussi.
    app.call(Method::DELETE, &format!("/machines/{id}"), &owner, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    assert_eq!(app.hub.disconnected(), vec![agent, agent]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_d_une_autre_organisation_n_est_ni_coupee_ni_desactivee() {
    let app = app().await;
    let a = fleet(&app, "PC-A").await;
    let b = fleet(&app, "PC-B").await;
    let owner_a = app.token(&a.org, &random_user(), "owner");
    let id_b = b.machine.id;
    app.post(&format!("/machines/{id_b}/disable"), &owner_a, json!({}))
        .await
        .expect(StatusCode::NOT_FOUND);
    app.call(Method::DELETE, &format!("/machines/{id_b}"), &owner_a, None)
        .await
        .expect(StatusCode::NOT_FOUND);
    assert!(app.hub.disconnected().is_empty(), "rien de B n'est coupé");
}
