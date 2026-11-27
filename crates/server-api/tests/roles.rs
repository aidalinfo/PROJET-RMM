//! Droits par route (lot 1 critère 2, S10) : chaque route est vérifiée contre la matrice
//! rôle × capacité de `authz::decide`, pour les quatre rôles.
//!
//! La table [`ROUTES`] nomme la capacité exigée par chaque route ; le test exige qu'elle couvre
//! exactement les routes du contrat OpenAPI. Pour chaque rôle : 403 `forbidden` si `decide` refuse,
//! autre chose (404 sur un identifiant inconnu, 200, 201, 409…) s'il accorde. Le refus est rendu
//! **avant** la lecture du corps et des données.
//!
//! Routes sans rôle refusé : celles qui n'exigent que `ViewMachines` ou `ReadEventLogs` (accordées
//! à tous les rôles) et `/me` (authentification seule). Leur refus est vérifié par les tests
//! d'authentification (`acces.rs`).

mod common;

use std::collections::HashSet;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_server_core::{Capability, Decision, OrgRole, decide};
use serde_json::{Value, json};
use uuid::Uuid;

use Capability::*;

/// `(méthode, chemin du contrat, requête concrète, capacité exigée)`. `{id}` est remplacé par un
/// identifiant inconnu.
const ROUTES: &[(&str, &str, &str, Option<Capability>)] = &[
    ("GET", "/me", "/me", None),
    ("GET", "/machines", "/machines", Some(ViewMachines)),
    (
        "GET",
        "/machines/{id}",
        "/machines/{id}",
        Some(ViewMachines),
    ),
    (
        "DELETE",
        "/machines/{id}",
        "/machines/{id}",
        Some(ManageMachines),
    ),
    (
        "GET",
        "/machines/{id}/inventory",
        "/machines/{id}/inventory",
        Some(ViewMachines),
    ),
    (
        "GET",
        "/machines/{id}/software",
        "/machines/{id}/software",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/machines/{id}/disable",
        "/machines/{id}/disable",
        Some(ManageMachines),
    ),
    (
        "POST",
        "/machines/{id}/enable",
        "/machines/{id}/enable",
        Some(ManageMachines),
    ),
    (
        "PUT",
        "/machines/{id}/group",
        "/machines/{id}/group",
        Some(ManageMachines),
    ),
    (
        "GET",
        "/machines/{id}/event-logs",
        "/machines/{id}/event-logs?log=system",
        Some(ReadEventLogs),
    ),
    (
        "GET",
        "/machines/{id}/event-logs",
        "/machines/{id}/event-logs?log=security",
        Some(ReadSecurityLog),
    ),
    (
        "GET",
        "/machines/{id}/event-logs/export",
        "/machines/{id}/event-logs/export?format=csv&log=application",
        Some(ReadEventLogs),
    ),
    (
        "GET",
        "/machines/{id}/event-logs/export",
        "/machines/{id}/event-logs/export?format=json&log=security",
        Some(ReadSecurityLog),
    ),
    (
        "GET",
        "/software",
        "/software?name=7-Zip",
        Some(ViewMachines),
    ),
    ("GET", "/groups", "/groups", Some(ViewMachines)),
    ("POST", "/groups", "/groups", Some(ManageMachines)),
    ("GET", "/groups/{id}", "/groups/{id}", Some(ViewMachines)),
    (
        "PATCH",
        "/groups/{id}",
        "/groups/{id}",
        Some(ManageMachines),
    ),
    (
        "DELETE",
        "/groups/{id}",
        "/groups/{id}",
        Some(ManageMachines),
    ),
    (
        "GET",
        "/enrollment-tokens",
        "/enrollment-tokens",
        Some(ManageEnrollment),
    ),
    (
        "POST",
        "/enrollment-tokens",
        "/enrollment-tokens",
        Some(ManageEnrollment),
    ),
    (
        "GET",
        "/enrollment-tokens/{id}",
        "/enrollment-tokens/{id}",
        Some(ManageEnrollment),
    ),
    (
        "POST",
        "/enrollment-tokens/{id}/revoke",
        "/enrollment-tokens/{id}/revoke",
        Some(ManageEnrollment),
    ),
    (
        "GET",
        "/enrollment/install-info",
        "/enrollment/install-info",
        Some(ManageEnrollment),
    ),
    ("GET", "/executions", "/executions", Some(ViewMachines)),
    ("POST", "/executions", "/executions", Some(RunCommands)),
    (
        "GET",
        "/executions/{id}",
        "/executions/{id}",
        Some(ViewMachines),
    ),
    (
        "GET",
        "/executions/{id}/results",
        "/executions/{id}/results",
        Some(ViewMachines),
    ),
    (
        "GET",
        "/executions/{id}/events",
        "/executions/{id}/events",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/executions/{id}/cancel",
        "/executions/{id}/cancel",
        Some(RunCommands),
    ),
    ("GET", "/scripts", "/scripts", Some(RunCommands)),
    ("POST", "/scripts", "/scripts", Some(ManageScripts)),
    ("GET", "/scripts/{id}", "/scripts/{id}", Some(RunCommands)),
    (
        "PATCH",
        "/scripts/{id}",
        "/scripts/{id}",
        Some(ManageScripts),
    ),
    (
        "DELETE",
        "/scripts/{id}",
        "/scripts/{id}",
        Some(ManageScripts),
    ),
    (
        "POST",
        "/machines/{id}/terminal-sessions",
        "/machines/{id}/terminal-sessions",
        Some(OpenTerminal),
    ),
    (
        "POST",
        "/terminal-sessions/{id}/viewers",
        "/terminal-sessions/{id}/viewers",
        Some(OpenTerminal),
    ),
    (
        "GET",
        "/terminal-sessions/{id}/viewer",
        "/terminal-sessions/{id}/viewer",
        Some(OpenTerminal),
    ),
    ("GET", "/audit", "/audit", Some(ViewAudit)),
    (
        "GET",
        "/ip-allowlist",
        "/ip-allowlist",
        Some(ManageIpAllowlist),
    ),
    (
        "POST",
        "/ip-allowlist",
        "/ip-allowlist",
        Some(ManageIpAllowlist),
    ),
    (
        "GET",
        "/ip-allowlist/{id}",
        "/ip-allowlist/{id}",
        Some(ManageIpAllowlist),
    ),
    (
        "PATCH",
        "/ip-allowlist/{id}",
        "/ip-allowlist/{id}",
        Some(ManageIpAllowlist),
    ),
    (
        "DELETE",
        "/ip-allowlist/{id}",
        "/ip-allowlist/{id}",
        Some(ManageIpAllowlist),
    ),
];

/// Corps valide pour la route : un rôle accordé ne doit pas échouer sur le corps.
fn body_for(method: &str, template: &str) -> Option<Value> {
    let unique = Uuid::new_v4().simple().to_string();
    match (method, template) {
        ("PUT", "/machines/{id}/group") => Some(json!({ "group_id": Uuid::new_v4() })),
        ("POST", "/groups") => Some(json!({ "name": unique, "consent_mode": "prompt" })),
        ("PATCH", "/groups/{id}") => Some(json!({ "consent_mode": "none" })),
        ("POST", "/enrollment-tokens") => Some(json!({
            "group_id": Uuid::new_v4(),
            "label": "jeton",
            "valid_for_secs": 3600,
            "max_uses": 1
        })),
        ("POST", "/executions") => Some(json!({
            "machine_ids": [Uuid::new_v4()],
            "context": "logged_on_user",
            "shell": "powershell",
            "script": "Get-Date",
            "timeout_secs": 30
        })),
        ("POST", "/scripts") => Some(json!({ "name": unique, "shell": "bash", "body": "date" })),
        ("PATCH", "/scripts/{id}") => Some(json!({ "description": "maj" })),
        ("POST", "/machines/{id}/terminal-sessions") => Some(json!({
            "shell": "powershell",
            "context": "system",
            "cols": 80,
            "rows": 24
        })),
        // Couvre l'IP de test : l'organisation reste joignable après l'ajout.
        ("POST", "/ip-allowlist") => Some(json!({ "cidr": "203.0.113.0/24", "label": "test" })),
        ("PATCH", "/ip-allowlist/{id}") => Some(json!({ "label": "maj" })),
        _ => None,
    }
}

const ROLES: [(&str, OrgRole); 4] = [
    ("owner", OrgRole::Owner),
    ("admin", OrgRole::Admin),
    ("technician", OrgRole::Technician),
    ("viewer", OrgRole::Viewer),
];

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn chaque_route_respecte_la_matrice_role_capacite() {
    let app = app().await;
    let org = random_org();
    let mut granted_somewhere = HashSet::new();
    let mut denied_somewhere = HashSet::new();
    for (role_name, role) in ROLES {
        let token = app.token(&org, &random_user(), role_name);
        for &(method, template, uri, capability) in ROUTES {
            let uri = uri.replace("{id}", &Uuid::new_v4().to_string());
            let method: Method = method.parse().expect("méthode");
            let resp = app
                .call(
                    method.clone(),
                    &uri,
                    &token,
                    body_for(method.as_str(), template),
                )
                .await;
            let allowed = capability.is_none_or(|c| decide(role, c) == Decision::Allow);
            if allowed {
                granted_somewhere.insert(template);
                assert!(
                    resp.status != StatusCode::FORBIDDEN
                        && resp.status != StatusCode::UNAUTHORIZED
                        && !resp.status.is_server_error(),
                    "{role_name} {method} {uri} : accordé par la matrice, obtenu {} {}",
                    resp.status,
                    resp.text()
                );
            } else {
                denied_somewhere.insert(template);
                assert_eq!(
                    resp.status,
                    StatusCode::FORBIDDEN,
                    "{role_name} {method} {uri} : refusé par la matrice, obtenu {}",
                    resp.text()
                );
                assert_eq!(resp.code(), "forbidden", "{role_name} {method} {uri}");
            }
        }
    }

    // Chaque route avec une capacité réservée a au moins un rôle refusé ; chaque route, un accordé.
    for &(_, template, _, capability) in ROUTES {
        if let Some(c) = capability
            && OrgRole::ALL.iter().any(|r| decide(*r, c) == Decision::Deny)
        {
            assert!(
                denied_somewhere.contains(template),
                "{template} jamais refusée"
            );
        }
    }
    assert!(!granted_somewhere.is_empty());

    // Les refus sont audités (S8).
    let scope = rmm_server_core::OrgScope::system_for(org.clone(), "test");
    let audit = audit_actions(&app, &scope).await;
    assert!(
        audit
            .iter()
            .any(|(action, _, ip)| { action == "authz.denied" && ip.as_deref() == Some(PEER) })
    );
    assert!(
        audit
            .iter()
            .any(|(action, _, _)| action == "eventlog.security.read")
    );
}

#[test]
fn la_table_des_droits_couvre_exactement_le_contrat() {
    let table: HashSet<(String, String)> = ROUTES
        .iter()
        .map(|(method, template, _, _)| ((*method).to_owned(), (*template).to_owned()))
        .collect();
    let contract = openapi_operations();
    let missing: Vec<_> = contract.difference(&table).collect();
    let unknown: Vec<_> = table.difference(&contract).collect();
    assert!(
        missing.is_empty() && unknown.is_empty(),
        "routes sans droit déclaré : {missing:?} ; routes inconnues du contrat : {unknown:?}"
    );
}
