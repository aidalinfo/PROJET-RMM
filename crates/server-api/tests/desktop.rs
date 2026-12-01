//! Bureau distant par l'API (lot 4) : ordre envoyé à l'agent avec le consentement du groupe (S9,
//! critère 7) et le nom du technicien, session rejointe par un second technicien (un seul encodage,
//! critère 4), sessions cloisonnées par nature (une capacité n'ouvre que les sessions de sa
//! nature), jambe spectateur soumise au filtrage du plan opérateur (S14, critère 8). Le relais
//! lui-même (image clé, multiplexage, contrôle des trames) est éprouvé par `crates/server-relay`
//! et, de bout en bout, par `crates/server/tests/terminal_e2e.rs`.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_protocol::messages::ServerMessage;
use rmm_protocol::relay::{ChannelKind, ChannelParams, ConsentMode};
use rmm_server_core::OrgScope;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use serde_json::json;

/// Paramètres de bureau du dernier `OpenChannel` envoyé à l'agent.
fn desktop_orders(app: &TestApp, fleet: &Fleet) -> Vec<(String, ConsentMode, String)> {
    app.hub
        .sent_to(&fleet.agent())
        .into_iter()
        .filter_map(|message| match message {
            ServerMessage::OpenChannel {
                relay,
                params: ChannelParams::Desktop(params),
            } => {
                assert_eq!(relay.kind, ChannelKind::Desktop);
                Some((
                    relay.session_id.0.to_string(),
                    params.consent,
                    params.operator_name,
                ))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn ouvrir_un_bureau_envoie_le_consentement_du_groupe_et_le_second_technicien_rejoint() {
    let app = app().await;
    let fleet = fleet(&app, "PC-BUREAU").await;
    let first_user = random_user();
    let first = app.token(&fleet.org, &first_user, "technician");
    let uri = format!("/machines/{}/desktop-sessions", fleet.machine.id);

    let resp = app.call(Method::POST, &uri, &first, None).await;
    resp.expect(StatusCode::CREATED);
    let body = resp.json();
    let session_id = body["session_id"].as_str().expect("session").to_owned();
    assert_eq!(body["consent_mode"], "prompt");
    assert_eq!(body["joined"], false);
    let viewer = &body["viewer"];
    assert_eq!(viewer["subprotocol"], "rmm.relay.v1");
    assert_eq!(
        viewer["path"],
        format!("/api/v1/desktop-sessions/{session_id}/viewer")
    );
    let orders = desktop_orders(&app, &fleet);
    assert_eq!(
        orders,
        vec![(
            session_id.clone(),
            ConsentMode::Ask,
            format!("{first_user}@rmm.test"),
        )],
        "« demander » du groupe devient `ask`, avec le nom du technicien"
    );

    // Un second technicien rejoint la même session : aucun nouvel ordre, aucun second encodage.
    let second = app.token(&fleet.org, &random_user(), "technician");
    let resp = app.call(Method::POST, &uri, &second, None).await;
    resp.expect(StatusCode::CREATED);
    assert_eq!(resp.json()["session_id"], session_id.as_str());
    assert_eq!(resp.json()["joined"], true);
    assert_ne!(resp.json()["viewer"]["token"], viewer["token"]);
    assert_eq!(desktop_orders(&app, &fleet).len(), 1);

    let resp = app
        .call(
            Method::POST,
            &format!("/desktop-sessions/{session_id}/viewers"),
            &second,
            None,
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let resp = app
        .get(&format!("/desktop-sessions/{session_id}/viewer"), &second)
        .await;
    resp.expect(StatusCode::BAD_REQUEST);
    assert_eq!(resp.code(), "websocket_required");

    // Une capacité n'ouvre que les sessions de sa nature : les routes du terminal ignorent la
    // session de bureau.
    let more = format!("/terminal-sessions/{session_id}/viewers");
    let leg = format!("/terminal-sessions/{session_id}/viewer");
    for (method, path) in [(Method::POST, &more), (Method::GET, &leg)] {
        app.call(method, path, &first, None)
            .await
            .expect(StatusCode::NOT_FOUND);
    }

    let audit = audit_actions(&app, &fleet.scope).await;
    assert!(
        audit
            .iter()
            .any(|(action, actor, ip)| action == "desktop.open"
                && *actor == first_user
                && ip.as_deref() == Some(PEER)),
        "{audit:?}"
    );
}

/// S9, critère 7 : les trois modes du groupe arrivent à l'agent.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_trois_modes_de_consentement_du_groupe_arrivent_a_l_agent() {
    let app = app().await;
    let fleet = fleet(&app, "PC-CONSENT").await;
    let admin = app.token(&fleet.org, &random_user(), "admin");
    let uri = format!("/machines/{}/desktop-sessions", fleet.machine.id);
    for (mode, expected) in [
        ("notify", ConsentMode::Notify),
        ("none", ConsentMode::None),
        ("prompt", ConsentMode::Ask),
    ] {
        app.call(
            Method::PATCH,
            &format!("/groups/{}", fleet.group.id),
            &admin,
            Some(json!({ "consent_mode": mode })),
        )
        .await
        .expect(StatusCode::OK);
        let resp = app.call(Method::POST, &uri, &admin, None).await;
        resp.expect(StatusCode::CREATED);
        assert_eq!(resp.json()["consent_mode"], mode);
        let session_id = resp.json()["session_id"]
            .as_str()
            .expect("session")
            .to_owned();
        let order = desktop_orders(&app, &fleet)
            .into_iter()
            .find(|(id, _, _)| *id == session_id)
            .expect("ordre de la session");
        assert_eq!(order.1, expected, "mode {mode}");
        // Ferme la session pour que la suivante soit une nouvelle ouverture.
        app.relay.close_all("test");
        let closed = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while app.relay.session_count() > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(closed.is_ok(), "session fermée");
    }
}

/// Les routes du bureau ignorent une session de terminal, une machine hors ligne n'ouvre rien.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_session_de_terminal_est_introuvable_par_les_routes_du_bureau() {
    let app = app().await;
    let fleet = fleet(&app, "PC-NATURE").await;
    let admin = app.token(&fleet.org, &random_user(), "admin");
    let terminal = app
        .relay
        .open_session(
            &fleet.scope,
            fleet.machine.id,
            fleet.machine.agent_id,
            terminal_params(),
        )
        .await
        .expect("terminal")
        .session_id
        .0;
    let more = format!("/desktop-sessions/{terminal}/viewers");
    let leg = format!("/desktop-sessions/{terminal}/viewer");
    for (method, path) in [(Method::POST, &more), (Method::GET, &leg)] {
        app.call(method, path, &admin, None)
            .await
            .expect(StatusCode::NOT_FOUND);
    }

    app.relay.close_all("test");
    app.hub.set_online(fleet.agent(), false);
    let resp = app
        .call(
            Method::POST,
            &format!("/machines/{}/desktop-sessions", fleet.machine.id),
            &admin,
            None,
        )
        .await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "machine_offline");
}

/// Lot 4 critère 8, S14 : la jambe spectateur du bureau appartient au plan opérateur. Depuis une
/// IP non listée, même avec un `X-Forwarded-For` forgé pointant une IP listée, l'ouverture est
/// rejetée avant toute ouverture de WebSocket ; depuis l'IP listée, elle passe la chaîne.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s14_la_jambe_spectateur_du_bureau_est_filtree_par_ip() {
    let app = app_with_proxy().await;
    let fleet = fleet(&app, "PC-S14").await;
    let scope = OrgScope::system_for(fleet.org.clone(), "test");
    app.db
        .add_ip_entry(
            &scope,
            NewIpEntry {
                cidr: "198.51.100.0/24".into(),
                label: "Bureau".into(),
                expires_at: None,
            },
        )
        .await
        .expect("liste");
    let token = app.token(&fleet.org, &random_user(), "technician");
    let session = app
        .call_from(
            ip("198.51.100.20"),
            &[],
            Method::POST,
            &format!("/machines/{}/desktop-sessions", fleet.machine.id),
            Some(&token),
            None,
        )
        .await;
    session.expect(StatusCode::CREATED);
    let path = format!(
        "/desktop-sessions/{}/viewer",
        session.json()["session_id"].as_str().expect("session")
    );

    // IP non listée qui se déclare listée, en direct puis derrière le proxy de confiance.
    for (peer, forwarded) in [
        ("203.0.113.7", "198.51.100.20"),
        (PROXY, "198.51.100.20, 203.0.113.7"),
    ] {
        let resp = app
            .call_from(
                ip(peer),
                &[forwarded],
                Method::GET,
                &path,
                Some(&token),
                None,
            )
            .await;
        resp.expect(StatusCode::FORBIDDEN);
        assert_eq!(resp.code(), "ip_not_allowed");
    }
    // L'IP listée passe la chaîne (puis le relais exige une vraie ouverture de WebSocket).
    let listed = ip("198.51.100.20");
    let resp = app
        .call_from(listed, &[], Method::GET, &path, Some(&token), None)
        .await;
    resp.expect(StatusCode::BAD_REQUEST);
    assert_eq!(resp.code(), "websocket_required");
}

/// Lot 13 (ADR 0020) : `?view_only=true` part dans l'ordre d'ouverture et dans l'audit
/// `desktop.open` ; un second technicien qui rejoint hérite de la vue seule. Sur un téléphone
/// Android, le consentement est toujours demandé, même si le groupe ne le demande pas.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn vue_seule_et_consentement_toujours_demande_sur_android() {
    let app = app().await;
    let fleet = fleet(&app, "PIXEL-VUE").await;
    let admin = app.token(&fleet.org, &random_user(), "admin");
    app.call(
        Method::PATCH,
        &format!("/groups/{}", fleet.group.id),
        &admin,
        Some(json!({ "consent_mode": "none" })),
    )
    .await
    .expect(StatusCode::OK);
    let mut phone = inventory("PIXEL-VUE", &[]);
    phone.os.family = rmm_protocol::handshake::OsFamily::Android;
    app.db
        .store_inventory(&fleet.scope, fleet.machine.id, &phone)
        .await
        .expect("inventaire");

    let tech = app.token(&fleet.org, &random_user(), "technician");
    let uri = format!("/machines/{}/desktop-sessions", fleet.machine.id);
    let resp = app
        .call(Method::POST, &format!("{uri}?view_only=true"), &tech, None)
        .await;
    resp.expect(StatusCode::CREATED);
    let body = resp.json();
    assert_eq!(body["view_only"], true);
    assert_eq!(body["consent_mode"], "prompt", "Android : toujours demandé");
    let order = app
        .hub
        .sent_to(&fleet.agent())
        .into_iter()
        .find_map(|message| match message {
            ServerMessage::OpenChannel {
                params: ChannelParams::Desktop(params),
                ..
            } => Some(params),
            _ => None,
        })
        .expect("ordre d'ouverture");
    assert!(order.view_only);
    assert_eq!(order.consent, ConsentMode::Ask);

    // Le second technicien demande la main : il rejoint la session en vue seule.
    let other = app.token(&fleet.org, &random_user(), "technician");
    let resp = app.call(Method::POST, &uri, &other, None).await;
    resp.expect(StatusCode::CREATED);
    assert_eq!(resp.json()["joined"], true);
    assert_eq!(resp.json()["view_only"], true);

    let opened = app
        .db
        .list_audit(&fleet.scope, rmm_server_core::PageRequest::first(50))
        .await
        .expect("audit")
        .items
        .into_iter()
        .find(|e| e.action == "desktop.open")
        .expect("desktop.open");
    assert_eq!(
        opened.details["params"]["view_only"], true,
        "{:?}",
        opened.details
    );

    // Valeur illisible : 400.
    app.call(
        Method::POST,
        &format!("{uri}?view_only=peut-etre"),
        &tech,
        None,
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
}

/// Demande d'aide de l'utilisateur du poste (lot 13) : visible sur la fiche et dans la liste
/// filtrée, close par un technicien (pas par un lecteur), et prise en charge par l'ouverture d'une
/// prise en main.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_demande_d_aide_se_voit_se_clot_et_est_prise_en_charge_par_la_session() {
    use rmm_protocol::help::HelpOrigin;

    let app = app().await;
    let fleet = fleet(&app, "TEL-AIDE").await;
    let machine = fleet.machine.id;
    let viewer = app.token(&fleet.org, &random_user(), "viewer");
    let technician = app.token(&fleet.org, &random_user(), "technician");
    let open = |origin| {
        let db = &app.db;
        let scope = &fleet.scope;
        async move {
            db.record_help_request(scope, machine, origin, Some("Plus de son"))
                .await
                .expect("demande")
                .expect("ouverte")
        }
    };

    let request = open(HelpOrigin::Home).await;
    let resp = app.get(&format!("/machines/{machine}"), &viewer).await;
    resp.expect(StatusCode::OK);
    let help = &resp.json()["help_request"];
    assert_eq!(help["id"], request.id.to_string());
    assert_eq!(help["origin"], "home");
    assert_eq!(help["message"], "Plus de son");
    let asking = app.get("/machines?help_requested=true", &viewer).await;
    asking.expect(StatusCode::OK);
    assert_eq!(asking.json()["total"], 1);
    assert_eq!(
        asking.json()["items"][0]["help_request"]["id"],
        request.id.to_string()
    );

    // Un lecteur ne clôt pas ; un technicien oui, une fois.
    let close = format!("/machines/{machine}/help-request/close");
    app.call(Method::POST, &close, &viewer, None)
        .await
        .expect(StatusCode::FORBIDDEN);
    app.call(Method::POST, &close, &technician, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    app.call(Method::POST, &close, &technician, None)
        .await
        .expect(StatusCode::NOT_FOUND);
    let resp = app.get(&format!("/machines/{machine}"), &viewer).await;
    assert!(resp.json()["help_request"].is_null());
    assert_eq!(
        app.get("/machines?help_requested=true", &viewer)
            .await
            .json()["total"],
        0
    );

    // Une nouvelle demande est prise en charge par l'ouverture d'une prise en main.
    open(HelpOrigin::SessionEnd).await;
    app.call(
        Method::POST,
        &format!("/machines/{machine}/desktop-sessions"),
        &technician,
        None,
    )
    .await
    .expect(StatusCode::CREATED);
    let resp = app.get(&format!("/machines/{machine}"), &viewer).await;
    assert!(resp.json()["help_request"].is_null());
    let history = app
        .db
        .list_help_requests(&fleet.scope, machine)
        .await
        .expect("historique");
    assert_eq!(history.len(), 2);
    assert_eq!(
        history[0].close_reason,
        Some(rmm_server_core::repo::help_requests::HelpCloseReason::Session)
    );
    let audit = audit_actions(&app, &fleet.scope).await;
    assert!(
        audit
            .iter()
            .any(|(action, _, _)| action == "machine.help_request_close"),
        "{audit:?}"
    );
}
