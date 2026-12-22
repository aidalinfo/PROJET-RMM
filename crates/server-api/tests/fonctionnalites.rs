//! Interrupteurs des fonctionnalités de l'organisation (ADR 0026) : tout activé par défaut ; une
//! fonctionnalité coupée est refusée à tous les rôles, owner compris (403 `feature_disabled`,
//! refus audité), disparaît des capacités de `GET /me` et du serveur MCP, et ses sessions ouvertes
//! sont fermées. Seuls owner et admin changent les interrupteurs, chaque changement audité.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_protocol::ids::SessionId;
use rmm_server_core::{OrgFeatures, OrgScope, PageRequest};
use serde_json::{Value, json};

fn all_on() -> Value {
    json!({
        "remote_control": true,
        "terminal": true,
        "scripts": true,
        "files": true,
        "packages": true,
        "event_logs": true,
    })
}

fn with(off: &[&str]) -> Value {
    let mut body = all_on();
    for key in off {
        body[*key] = json!(false);
    }
    body
}

async fn put_features(app: &TestApp, token: &str, body: Value) -> Resp {
    app.call(Method::PUT, "/features", token, Some(body)).await
}

async fn capabilities(app: &TestApp, token: &str) -> Vec<Value> {
    let resp = app.get("/me", token).await;
    resp.expect(StatusCode::OK);
    resp.json()["capabilities"]
        .as_array()
        .expect("capacités")
        .clone()
}

/// Entrées d'audit de l'organisation : `(action, détails)`.
async fn audit(app: &TestApp, fleet: &Fleet) -> Vec<(String, Value)> {
    app.db
        .list_audit(
            &OrgScope::system_for(fleet.org.clone(), "test"),
            PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items
        .into_iter()
        .map(|e| (e.action, e.details))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_fonctionnalite_coupee_est_refusee_a_tous_les_roles_et_rallumable() {
    let app = app().await;
    let fleet = fleet(&app, "PC-FEAT").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let admin = app.token(&fleet.org, &random_user(), "admin");
    let tech = app.token(&fleet.org, &random_user(), "technician");
    let viewer = app.token(&fleet.org, &random_user(), "viewer");

    // Par défaut : tout activé, lisible par tout membre.
    for token in [&owner, &tech, &viewer] {
        let resp = app.get("/features", token).await;
        resp.expect(StatusCode::OK);
        assert_eq!(resp.json(), all_on());
    }
    assert!(
        capabilities(&app, &tech)
            .await
            .contains(&json!("open_terminal"))
    );

    // Ni technicien ni observateur ne changent les interrupteurs.
    for token in [&tech, &viewer] {
        let resp = put_features(&app, token, with(&["terminal"])).await;
        resp.expect(StatusCode::FORBIDDEN);
        assert_eq!(resp.code(), "forbidden");
    }
    assert_eq!(
        app.db
            .org_features(&fleet.scope)
            .await
            .expect("interrupteurs"),
        OrgFeatures::default()
    );
    // Corps incomplet : refusé, rien ne change.
    put_features(&app, &admin, json!({ "terminal": false }))
        .await
        .expect(StatusCode::UNPROCESSABLE_ENTITY);

    // L'admin coupe terminal et scripts.
    let resp = put_features(&app, &admin, with(&["terminal", "scripts"])).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json(), with(&["terminal", "scripts"]));

    // Refus à tous les rôles, owner compris, avec le code propre aux interrupteurs.
    let terminal = json!({ "shell": "powershell", "context": "system", "cols": 80, "rows": 24 });
    for token in [&owner, &admin, &tech] {
        let resp = app
            .post(
                &format!("/machines/{}/terminal-sessions", fleet.machine.id),
                token,
                terminal.clone(),
            )
            .await;
        resp.expect(StatusCode::FORBIDDEN);
        assert_eq!(resp.code(), "feature_disabled");
        let resp = app.get("/scripts", token).await;
        resp.expect(StatusCode::FORBIDDEN);
        assert_eq!(resp.code(), "feature_disabled");
    }
    // Un rôle à qui le rôle refuse déjà reste sur `forbidden`.
    let resp = app.get("/scripts", &viewer).await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "forbidden");
    // Le reste passe.
    app.get("/machines", &tech).await.expect(StatusCode::OK);

    // `GET /me` ne donne plus les capacités coupées, ni à l'owner.
    let caps = capabilities(&app, &owner).await;
    for cut in ["open_terminal", "run_commands", "manage_scripts"] {
        assert!(!caps.contains(&json!(cut)), "{cut} encore accordée");
    }
    for kept in ["remote_control", "transfer_files", "manage_features"] {
        assert!(caps.contains(&json!(kept)), "{kept} retirée");
    }

    // Changement et refus audités, avec la fonctionnalité en cause.
    let entries = audit(&app, &fleet).await;
    let update = entries
        .iter()
        .find(|(action, _)| action == "org_features.update")
        .expect("changement audité");
    assert_eq!(update.1["features"]["terminal"], false);
    assert_eq!(update.1["previous"]["terminal"], true);
    assert!(
        entries
            .iter()
            .any(|(action, details)| action == "authz.denied" && details["feature"] == "terminal"),
        "{entries:?}"
    );

    // L'owner rallume tout : le terminal s'ouvre de nouveau.
    put_features(&app, &owner, all_on())
        .await
        .expect(StatusCode::OK);
    app.post(
        &format!("/machines/{}/terminal-sessions", fleet.machine.id),
        &tech,
        terminal,
    )
    .await
    .expect(StatusCode::CREATED);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn couper_le_terminal_ferme_les_sessions_ouvertes_de_l_organisation() {
    let app = app().await;
    let fleet = fleet(&app, "PC-FEAT-SESS").await;
    let admin = app.token(&fleet.org, &random_user(), "admin");
    let resp = app
        .post(
            &format!("/machines/{}/terminal-sessions", fleet.machine.id),
            &admin,
            json!({ "shell": "bash", "context": "system", "cols": 80, "rows": 24 }),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let session = SessionId(
        resp.json()["session_id"]
            .as_str()
            .expect("session")
            .parse()
            .expect("uuid"),
    );
    assert!(app.relay.status(&fleet.org, session).is_some());

    // Couper une autre fonctionnalité ne touche pas au terminal.
    put_features(&app, &admin, with(&["files"]))
        .await
        .expect(StatusCode::OK);
    assert!(app.relay.status(&fleet.org, session).is_some());

    put_features(&app, &admin, with(&["files", "terminal"]))
        .await
        .expect(StatusCode::OK);
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while app.relay.status(&fleet.org, session).is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(closed.is_ok(), "session terminal fermée");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_serveur_mcp_applique_les_interrupteurs() {
    let app = app().await;
    let fleet = fleet(&app, "PC-FEAT-MCP").await;
    app.db
        .set_ai_access(&fleet.scope, true)
        .await
        .expect("accès IA");
    app.db
        .set_org_features(
            &fleet.scope,
            OrgFeatures {
                scripts: false,
                ..OrgFeatures::default()
            },
        )
        .await
        .expect("interrupteurs");
    let token = app.mcp_token(&random_user(), &[(&fleet.org, "owner")]);

    let orgs = app.mcp_tool(&token, "orgs_list", json!({})).await;
    let capabilities = orgs["structuredContent"]["items"][0]["capabilities"]
        .as_array()
        .expect("capacités")
        .clone();
    assert!(!capabilities.contains(&json!("run_commands")));
    assert!(capabilities.contains(&json!("view_machines")));

    let refused = app.mcp_tool(&token, "scripts_list", json!({})).await;
    assert_eq!(refused["isError"], json!(true));
    assert_eq!(
        refused["structuredContent"]["error"],
        json!("feature_disabled")
    );
}

/// #57 : couper une fonctionnalité empêche de lancer, jamais d'arrêter. Après la coupure de
/// `scripts` et `packages`, une exécution en cours s'annule, les demandes d'agents IA se lisent et
/// s'arrêtent, un déploiement s'annule ; lancer reste refusé, et le rôle décide toujours.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn couper_une_fonctionnalite_laisse_arreter_ce_qui_tourne() {
    let app = app().await;
    let fleet = fleet(&app, "PC-ARRET").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let tech = app.token(&fleet.org, &random_user(), "technician");
    let viewer = app.token(&fleet.org, &random_user(), "viewer");
    let run = json!({
        "machine_ids": [fleet.machine.id],
        "context": "system",
        "shell": "powershell",
        "script": "Start-Sleep 600",
        "timeout_secs": 900
    });
    let resp = app.post("/executions", &tech, run.clone()).await;
    resp.expect(StatusCode::CREATED);
    let job = resp.json()["execution"]["id"]
        .as_str()
        .expect("id")
        .to_owned();

    put_features(&app, &owner, with(&["scripts", "packages"]))
        .await
        .expect(StatusCode::OK);

    // Lancer : refusé.
    let resp = app.post("/executions", &tech, run).await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "feature_disabled");
    // `GET /me` (#311) : la capacité coupée ne figure plus dans `capabilities`, mais reste dans
    // `role_capabilities`, pour que la console garde ses boutons d'arrêt ; un lecteur ne l'a nulle part.
    let me = app.get("/me", &tech).await;
    me.expect(StatusCode::OK);
    let me = me.json();
    let listed = |field: &str, capability: &str| {
        me[field]
            .as_array()
            .expect(field)
            .iter()
            .any(|c| c == capability)
    };
    assert!(!listed("capabilities", "run_commands"), "{me}");
    assert!(listed("role_capabilities", "run_commands"), "{me}");
    assert!(!listed("capabilities", "manage_packages"), "{me}");
    assert!(listed("role_capabilities", "manage_packages"), "{me}");
    let viewer_me = app.get("/me", &viewer).await.json();
    assert!(
        !viewer_me["role_capabilities"]
            .as_array()
            .expect("role_capabilities")
            .iter()
            .any(|c| c == "run_commands"),
        "{viewer_me}"
    );
    // Arrêter : permis au rôle.
    let resp = app
        .post(&format!("/executions/{job}/cancel"), &tech, json!({}))
        .await;
    resp.expect(StatusCode::ACCEPTED);
    assert_eq!(resp.json()["notified"], json!([fleet.machine.id]));
    app.get("/ai-actions", &tech).await.expect(StatusCode::OK);
    let unknown = uuid::Uuid::new_v4();
    app.post(&format!("/ai-actions/{unknown}/stop"), &tech, json!({}))
        .await
        .expect(StatusCode::NOT_FOUND);
    app.post(&format!("/deployments/{unknown}/cancel"), &owner, json!({}))
        .await
        .expect(StatusCode::NOT_FOUND);
    // Le rôle décide toujours : l'observateur ne peut ni annuler ni arrêter.
    let resp = app
        .post(&format!("/executions/{job}/cancel"), &viewer, json!({}))
        .await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "forbidden");
    let resp = app
        .post(
            &format!("/deployments/{unknown}/cancel"),
            &viewer,
            json!({}),
        )
        .await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "forbidden");
}

/// #346 : « paquets et correctifs » coupé, le relevé manuel est refusé à tous, sans joindre l'agent
/// ni laisser de réservation.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_paquets_et_correctifs_le_releve_manuel_est_refuse() {
    let app = app().await;
    let fleet = fleet(&app, "PC-SANS-CORRECTIFS").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let tech = app.token(&fleet.org, &random_user(), "technician");
    put_features(&app, &owner, with(&["packages"]))
        .await
        .expect(StatusCode::OK);
    let path = format!("/machines/{}/windows-updates/refresh", fleet.machine.id);
    for token in [&owner, &tech] {
        let resp = app.post(&path, token, json!({})).await;
        resp.expect(StatusCode::FORBIDDEN);
        assert_eq!(resp.code(), "feature_disabled");
    }
    assert!(app.hub.sent_to(&fleet.agent()).is_empty());
    assert!(
        app.db
            .machines_scanning_updates(&fleet.scope)
            .await
            .expect("relevés en cours")
            .is_empty()
    );
}
