//! Validation des actions des agents IA dans la console (MCP v2, ADR 0022) : `/api/v1/ai-actions`.
//!
//! Le jeton MCP n'y ouvre rien ; seule la personne pour qui l'agent agit valide, avec une connexion
//! de moins de 15 minutes ; ce qui est exécuté est exactement ce qui a été proposé (texte figé,
//! machines de la demande) ; un réglage coupé ou une machine retirée entre-temps refuse la demande
//! sans rien exécuter.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::StatusCode;
use common::*;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::messages::ServerMessage;
use rmm_server_core::repo::ai_access::AiAccessSettings;
use rmm_server_core::repo::ai_actions::{AiActionTargets, NewAiActionRequest};
use rmm_server_core::repo::scripts::{NewScript, ScriptUpdate};
use rmm_server_core::{OrgRole, OrgScope, ScriptId, UserId};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

async fn enable_actions(app: &TestApp, f: &Fleet) {
    app.db
        .set_ai_access_settings(
            &f.scope,
            AiAccessSettings {
                enabled: true,
                actions_enabled: true,
                desktop_enabled: false,
            },
        )
        .await
        .expect("actions des agents IA activées");
}

/// Proposition enregistrée au nom de `user` (comme le ferait l'outil MCP `execution_propose`).
async fn propose(
    app: &TestApp,
    f: &Fleet,
    user: &str,
    script_id: Option<ScriptId>,
    body: &str,
) -> Uuid {
    let scope = OrgScope::from_verified_claims(
        f.org.clone(),
        UserId::new(user).expect("utilisateur"),
        OrgRole::Technician,
    );
    app.db
        .create_ai_action_request(
            &scope,
            NewAiActionRequest {
                client_id: MCP_CLIENT.into(),
                reason: "Le spouleur est planté".into(),
                shell: Shell::PowerShell,
                context: ExecContext::System,
                timeout_secs: 60,
                script_id,
                script_body: body.into(),
                parameters: Vec::new(),
                targets: AiActionTargets::Machines(vec![f.machine.id]),
            },
        )
        .await
        .expect("proposition")
        .id
}

fn scripts_sent(app: &TestApp, f: &Fleet) -> Vec<String> {
    app.hub
        .sent_to(&f.agent())
        .into_iter()
        .filter_map(|message| match message {
            ServerMessage::RunCommand(order) => Some(order.script),
            _ => None,
        })
        .collect()
}

/// Jeton de session dont la connexion date de `age_secs` secondes (ou sans `auth_time`).
fn token_with_login_age(app: &TestApp, f: &Fleet, user: &str, age_secs: Option<i64>) -> String {
    let mut payload = TestApp::payload(Some(&f.org), user, Some("technician"));
    match age_secs {
        Some(age) => {
            payload["auth_time"] = json!(OffsetDateTime::now_utc().unix_timestamp() - age);
        }
        None => {
            payload.as_object_mut().expect("objet").remove("auth_time");
        }
    }
    app.sign(&payload)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_personne_valide_et_l_execution_porte_le_texte_fige_et_son_origine() {
    let app = app().await;
    let f = fleet(&app, "PC-COMPTA-02").await;
    enable_actions(&app, &f).await;
    let user = random_user();
    let script = app
        .db
        .create_script(
            &f.scope,
            NewScript {
                name: "Spouleur".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Restart-Service Spooler -Force".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script");
    let id = propose(
        &app,
        &f,
        &user,
        Some(script.id),
        "Restart-Service Spooler -Force",
    )
    .await;
    // Le script de la bibliothèque change après la proposition : la validation exécute la copie.
    app.db
        .update_script(
            &f.scope,
            script.id,
            ScriptUpdate {
                body: Some("Remove-Item C:\\ -Recurse".into()),
                ..ScriptUpdate::default()
            },
        )
        .await
        .expect("script modifié");

    // Jeton MCP de la même personne : refusé par la chaîne d'authentification de l'API.
    let mcp = app.mcp_token(&user, &[(&f.org, "technician")]);
    for uri in [
        format!("/ai-actions/{id}"),
        "/ai-actions".to_owned(),
        format!("/ai-actions/{id}/approve"),
    ] {
        let method = if uri.ends_with("approve") {
            axum::http::Method::POST
        } else {
            axum::http::Method::GET
        };
        app.call(method, &uri, &mcp, None)
            .await
            .expect(StatusCode::UNAUTHORIZED);
    }

    let token = app.token(&f.org, &user, "technician");
    let read = app.get(&format!("/ai-actions/{id}"), &token).await;
    read.expect(StatusCode::OK);
    let read = read.json();
    assert_eq!(read["status"], "pending");
    assert_eq!(read["mine"], true);
    assert_eq!(read["script_body"], "Restart-Service Spooler -Force");
    assert_eq!(read["context"], "system");
    assert_eq!(read["machines"][0]["hostname"], "PC-COMPTA-02");
    assert_eq!(read["machines"][0]["status"], "online");
    assert_eq!(read["machines"][0]["available"], true);
    let mine = app
        .get("/ai-actions?mine=true&status=pending", &token)
        .await;
    mine.expect(StatusCode::OK);
    assert_eq!(mine.json()["items"].as_array().map(Vec::len), Some(1));

    let approved = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    approved.expect(StatusCode::OK);
    let approved = approved.json();
    assert_eq!(approved["status"], "approved");
    let execution = approved["execution_id"]
        .as_str()
        .expect("exécution")
        .to_owned();
    assert_eq!(scripts_sent(&app, &f), ["Restart-Service Spooler -Force"]);
    let job = app.get(&format!("/executions/{execution}"), &token).await;
    job.expect(StatusCode::OK);
    let job = job.json();
    assert_eq!(job["ai_action_request_id"], id.to_string());
    assert_eq!(job["author"], user);
    assert_eq!(job["script"], "Restart-Service Spooler -Force");
    assert_eq!(job["script_id"], script.id.to_string());

    // Déjà décidée : 409, rien de plus n'est exécuté.
    let again = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    again.expect(StatusCode::CONFLICT);
    assert_eq!(again.code(), "already_decided");
    assert_eq!(scripts_sent(&app, &f).len(), 1);

    // Audit : validation, puis exécution avec son origine et le script intégral.
    let audit: Vec<(String, Value)> = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .map(|e| (e.action, e.details))
        .collect();
    assert!(
        audit
            .iter()
            .any(|(action, details)| action == "ai_action.approved"
                && details["execution_id"] == execution.as_str())
    );
    assert!(audit.iter().any(|(action, details)| action == "command.run"
        && details["ai_action_request_id"] == id.to_string()
        && details["script"] == "Restart-Service Spooler -Force"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn ni_un_autre_membre_ni_une_connexion_ancienne_ne_valident() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    enable_actions(&app, &f).await;
    let user = random_user();
    let id = propose(&app, &f, &user, None, "Get-Date").await;

    // Un autre membre, même propriétaire : 403, la demande reste en attente.
    let owner = app.token(&f.org, &random_user(), "owner");
    let other = app
        .post(&format!("/ai-actions/{id}/approve"), &owner, json!({}))
        .await;
    other.expect(StatusCode::FORBIDDEN);
    assert_eq!(other.code(), "forbidden");
    let other = app
        .post(&format!("/ai-actions/{id}/refuse"), &owner, json!({}))
        .await;
    other.expect(StatusCode::FORBIDDEN);
    let read = app.get(&format!("/ai-actions/{id}"), &owner).await.json();
    assert_eq!(read["mine"], false);
    assert_eq!(read["status"], "pending");

    // Connexion de plus de 15 minutes, ou sans âge connu : reconnexion exigée, demande intacte.
    for age in [Some(16 * 60), None] {
        let stale = token_with_login_age(&app, &f, &user, age);
        let refused = app
            .post(&format!("/ai-actions/{id}/approve"), &stale, json!({}))
            .await;
        refused.expect(StatusCode::FORBIDDEN);
        assert_eq!(refused.code(), "reauth_required", "{age:?}");
    }
    assert!(scripts_sent(&app, &f).is_empty());

    // La personne refuse, avec un motif.
    let token = token_with_login_age(&app, &f, &user, Some(60));
    let refused = app
        .post(
            &format!("/ai-actions/{id}/refuse"),
            &token,
            json!({ "note": "Pas maintenant" }),
        )
        .await;
    refused.expect(StatusCode::OK);
    assert_eq!(refused.json()["status"], "refused");
    assert_eq!(refused.json()["decision_note"], "Pas maintenant");
    let late = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    late.expect(StatusCode::CONFLICT);
    assert_eq!(late.code(), "already_decided");
    assert!(scripts_sent(&app, &f).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_changement_entre_proposition_et_validation_refuse_sans_rien_executer() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    enable_actions(&app, &f).await;
    let user = random_user();
    let token = app.token(&f.org, &user, "technician");

    // Expirée : 409 `expired`.
    let expired = propose(&app, &f, &user, None, "Get-Date").await;
    let system = OrgScope::system_for(f.org.clone(), "scheduler");
    app.db
        .expire_ai_action_requests(
            &system,
            OffsetDateTime::now_utc() + time::Duration::minutes(16),
        )
        .await
        .expect("expiration");
    let resp = app
        .post(&format!("/ai-actions/{expired}/approve"), &token, json!({}))
        .await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "expired");

    // Réglage coupé entre-temps : refusée, motif `ai_actions_disabled`.
    let id = propose(&app, &f, &user, None, "Get-Date").await;
    app.db
        .set_ai_access_settings(
            &f.scope,
            AiAccessSettings {
                enabled: true,
                actions_enabled: false,
                desktop_enabled: false,
            },
        )
        .await
        .expect("actions coupées");
    let resp = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "ai_actions_disabled");
    let read = app.get(&format!("/ai-actions/{id}"), &token).await.json();
    assert_eq!(read["status"], "refused");
    assert!(read["execution_id"].is_null());
    enable_actions(&app, &f).await;

    // Script de la bibliothèque supprimé : l'exécution a lieu avec le texte figé, sans provenance.
    let script = app
        .db
        .create_script(
            &f.scope,
            NewScript {
                name: "Éphémère".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Get-Service Spooler".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script");
    let id = propose(&app, &f, &user, Some(script.id), "Get-Service Spooler").await;
    app.db
        .delete_script(&f.scope, script.id)
        .await
        .expect("script supprimé");
    let resp = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    resp.expect(StatusCode::OK);
    let execution = resp.json()["execution_id"]
        .as_str()
        .expect("exécution")
        .to_owned();
    let job = app
        .get(&format!("/executions/{execution}"), &token)
        .await
        .json();
    assert!(job["script_id"].is_null());
    assert_eq!(job["script"], "Get-Service Spooler");

    // Machine retirée du parc entre-temps : refusée, motif `machines_changed`, rien d'envoyé.
    let sent = scripts_sent(&app, &f).len();
    let id = propose(&app, &f, &user, None, "Get-Date").await;
    app.db
        .delete_machine(&f.scope, f.machine.id)
        .await
        .expect("machine retirée");
    let resp = app
        .post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "machines_changed");
    let read = app.get(&format!("/ai-actions/{id}"), &token).await.json();
    assert_eq!(read["status"], "refused");
    assert_eq!(read["machines"][0]["available"], false);
    assert!(read["machines"][0]["hostname"].is_null());
    assert_eq!(scripts_sent(&app, &f).len(), sent);

    // Un viewer ne lit pas les demandes (droit d'exécuter exigé).
    let viewer = app.token(&f.org, &random_user(), "viewer");
    app.get("/ai-actions", &viewer)
        .await
        .expect(StatusCode::FORBIDDEN);
}
