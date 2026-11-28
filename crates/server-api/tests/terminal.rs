//! Ouverture d'un terminal interactif par l'API (lot 2, mode B) : ordre envoyé à l'agent avec un
//! contexte explicite, machine hors ligne signalée, paramètres contrôlés, jambe spectateur réservée
//! aux ouvertures de WebSocket. Le relais lui-même (jambes réelles, multiplexage, jetons) est éprouvé
//! par `crates/server-relay` et, de bout en bout, par `crates/server/tests/terminal_e2e.rs`.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::messages::ServerMessage;
use rmm_protocol::relay::{ChannelKind, ChannelParams};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn ouvrir_un_terminal_envoie_l_ordre_avec_son_contexte() {
    let app = app().await;
    let fleet = fleet(&app, "PC-TERM").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let uri = format!("/machines/{}/terminal-sessions", fleet.machine.id);

    let resp = app
        .post(
            &uri,
            &token,
            json!({ "shell": "powershell", "context": "logged_on_user", "cols": 120, "rows": 30 }),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let body = resp.json();
    let session_id = body["session_id"].as_str().expect("session").to_owned();
    assert_eq!(body["context"], "logged_on_user");
    let viewer = &body["viewer"];
    assert_eq!(viewer["subprotocol"], "rmm.relay.v1");
    assert_eq!(viewer["relay_protocol_version"], 1);
    assert_eq!(
        viewer["path"],
        format!("/api/v1/terminal-sessions/{session_id}/viewer")
    );
    assert!(viewer["token"].as_str().is_some_and(|t| t.len() >= 43));
    assert!(viewer["expires_in_secs"].as_u64().is_some_and(|s| s > 0));

    let orders = app.hub.sent_to(&fleet.agent());
    let [ServerMessage::OpenChannel { relay, params }] = orders.as_slice() else {
        panic!("un OpenChannel attendu : {orders:?}");
    };
    assert_eq!(relay.session_id.0.to_string(), session_id);
    assert_eq!(relay.kind, ChannelKind::Terminal);
    assert_ne!(
        relay.token,
        viewer["token"].as_str().expect("jeton"),
        "jetons distincts par jambe"
    );
    let ChannelParams::Terminal(params) = params else {
        panic!("paramètres de terminal attendus");
    };
    assert_eq!(params.shell, Shell::PowerShell);
    assert_eq!(params.context, ExecContext::LoggedOnUser);
    assert_eq!((params.cols, params.rows), (120, 30));

    // Un second spectateur reçoit son propre jeton.
    let resp = app
        .post(
            &format!("/terminal-sessions/{session_id}/viewers"),
            &token,
            json!({}),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    assert_ne!(resp.json()["token"], viewer["token"]);

    // La jambe spectateur n'est qu'une ouverture de WebSocket.
    let resp = app
        .get(&format!("/terminal-sessions/{session_id}/viewer"), &token)
        .await;
    resp.expect(StatusCode::BAD_REQUEST);
    assert_eq!(resp.code(), "websocket_required");

    // L'ouverture est journalisée, avec le contexte et l'IP du technicien.
    let audit = audit_actions(&app, &fleet.scope).await;
    assert!(
        audit
            .iter()
            .any(|(action, _, ip)| action == "terminal.open" && ip.as_deref() == Some(PEER))
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_hors_ligne_est_signalee_et_les_parametres_sont_controles() {
    let app = app().await;
    let fleet = fleet(&app, "PC-OFF").await;
    let token = app.token(&fleet.org, &random_user(), "admin");
    let uri = format!("/machines/{}/terminal-sessions", fleet.machine.id);

    for body in [
        json!({ "shell": "bash", "context": "system", "cols": 0, "rows": 24 }),
        json!({ "shell": "bash", "context": "system", "cols": 80, "rows": 5000 }),
        json!({ "shell": "bash", "cols": 80, "rows": 24 }),
    ] {
        let resp = app.post(&uri, &token, body.clone()).await;
        assert!(
            resp.status.is_client_error() && resp.status != StatusCode::NOT_FOUND,
            "{body} : {} {}",
            resp.status,
            resp.text()
        );
    }
    assert_eq!(app.hub.sent_count(), 0, "rien n'est parti");

    app.hub.set_online(fleet.agent(), false);
    let resp = app
        .post(
            &uri,
            &token,
            json!({ "shell": "bash", "context": "system", "cols": 80, "rows": 24 }),
        )
        .await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "machine_offline");
    assert_eq!(app.hub.sent_count(), 0, "rien en file d'attente");
    assert_eq!(app.relay.session_count(), 0);

    // Session inconnue : 404.
    let resp = app
        .call(
            Method::POST,
            &format!("/terminal-sessions/{}/viewers", uuid::Uuid::new_v4()),
            &token,
            None,
        )
        .await;
    resp.expect(StatusCode::NOT_FOUND);
}
