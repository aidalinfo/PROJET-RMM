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

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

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
        "GET",
        "/scheduled-tasks",
        "/scheduled-tasks",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/scheduled-tasks",
        "/scheduled-tasks",
        Some(RunCommands),
    ),
    (
        "GET",
        "/scheduled-tasks/{id}",
        "/scheduled-tasks/{id}",
        Some(ViewMachines),
    ),
    (
        "PUT",
        "/scheduled-tasks/{id}",
        "/scheduled-tasks/{id}",
        Some(RunCommands),
    ),
    (
        "DELETE",
        "/scheduled-tasks/{id}",
        "/scheduled-tasks/{id}",
        Some(RunCommands),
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
    (
        "POST",
        "/machines/{id}/desktop-sessions",
        "/machines/{id}/desktop-sessions",
        Some(RemoteControl),
    ),
    // Demande d'aide de l'utilisateur (lot 13) : se clôt avec le droit de prendre la main.
    (
        "POST",
        "/machines/{id}/help-request/close",
        "/machines/{id}/help-request/close",
        Some(RemoteControl),
    ),
    (
        "POST",
        "/desktop-sessions/{id}/viewers",
        "/desktop-sessions/{id}/viewers",
        Some(RemoteControl),
    ),
    (
        "GET",
        "/desktop-sessions/{id}/viewer",
        "/desktop-sessions/{id}/viewer",
        Some(RemoteControl),
    ),
    (
        "GET",
        "/machines/{id}/files",
        "/machines/{id}/files",
        Some(TransferFiles),
    ),
    (
        "POST",
        "/machines/{id}/files/directories",
        "/machines/{id}/files/directories",
        Some(TransferFiles),
    ),
    (
        "POST",
        "/machines/{id}/files/delete",
        "/machines/{id}/files/delete",
        Some(TransferFiles),
    ),
    (
        "POST",
        "/machines/{id}/file-transfers",
        "/machines/{id}/file-transfers",
        Some(TransferFiles),
    ),
    (
        "GET",
        "/file-transfers/{id}/viewer",
        "/file-transfers/{id}/viewer",
        Some(TransferFiles),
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
    // Accès des agents IA (serveur MCP, ADR 0018) : lu par tous, changé par owner et admin.
    ("GET", "/ai-access", "/ai-access", Some(ViewMachines)),
    ("PUT", "/ai-access", "/ai-access", Some(ManageAiAccess)),
    // Usage facturable (ADR 0035) : propriétaire seul.
    (
        "GET",
        "/billing/usage",
        "/billing/usage",
        Some(ManageBilling),
    ),
    ("GET", "/features", "/features", Some(ViewMachines)),
    ("PUT", "/features", "/features", Some(ManageFeatures)),
    // Enregistrement des terminaux (ADR 0024) : réglage lu par tous, changé par owner et admin ;
    // enregistrements lus avec le droit de lire l'audit.
    (
        "GET",
        "/terminal-recording",
        "/terminal-recording",
        Some(ViewMachines),
    ),
    (
        "PUT",
        "/terminal-recording",
        "/terminal-recording",
        Some(ManageTerminalRecording),
    ),
    (
        "GET",
        "/terminal-recordings",
        "/terminal-recordings",
        Some(ViewAudit),
    ),
    (
        "GET",
        "/terminal-recordings/{id}",
        "/terminal-recordings/{id}",
        Some(ViewAudit),
    ),
    (
        "GET",
        "/terminal-recordings/{id}/events",
        "/terminal-recordings/{id}/events",
        Some(ViewAudit),
    ),
    // Actions des agents IA (ADR 0022) : lues, validées et refusées avec le droit d'exécuter.
    ("GET", "/ai-actions", "/ai-actions", Some(RunCommands)),
    (
        "GET",
        "/ai-actions/{id}",
        "/ai-actions/{id}",
        Some(RunCommands),
    ),
    (
        "POST",
        "/ai-actions/{id}/approve",
        "/ai-actions/{id}/approve",
        Some(RunCommands),
    ),
    (
        "POST",
        "/ai-actions/{id}/refuse",
        "/ai-actions/{id}/refuse",
        Some(RunCommands),
    ),
    // Arrêt d'une session de dépannage visuel (lot B) : tout membre qui lit les demandes.
    (
        "POST",
        "/ai-actions/{id}/stop",
        "/ai-actions/{id}/stop",
        Some(RunCommands),
    ),
    // Lot 5 : dépôt de paquets, fenêtres, déploiements, correctifs Windows. Relance et annulation
    // exigent le droit du type du déploiement (ManagePackages et InstallPatches ont la même table).
    ("GET", "/packages", "/packages", Some(ViewMachines)),
    ("POST", "/packages", "/packages", Some(ManagePackages)),
    (
        "GET",
        "/packages/{id}",
        "/packages/{id}",
        Some(ViewMachines),
    ),
    (
        "PATCH",
        "/packages/{id}",
        "/packages/{id}",
        Some(ManagePackages),
    ),
    (
        "DELETE",
        "/packages/{id}",
        "/packages/{id}",
        Some(ManagePackages),
    ),
    (
        "POST",
        "/packages/{id}/versions",
        "/packages/{id}/versions",
        Some(ManagePackages),
    ),
    (
        "GET",
        "/package-versions/{id}",
        "/package-versions/{id}",
        Some(ViewMachines),
    ),
    (
        "PUT",
        "/package-versions/{id}",
        "/package-versions/{id}",
        Some(ManagePackages),
    ),
    (
        "DELETE",
        "/package-versions/{id}",
        "/package-versions/{id}",
        Some(ManagePackages),
    ),
    (
        "PUT",
        "/package-versions/{id}/file",
        "/package-versions/{id}/file?file_name=setup.msi",
        Some(ManagePackages),
    ),
    (
        "GET",
        "/maintenance-windows",
        "/maintenance-windows",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/maintenance-windows",
        "/maintenance-windows",
        Some(ManagePackages),
    ),
    (
        "GET",
        "/maintenance-windows/{id}",
        "/maintenance-windows/{id}",
        Some(ViewMachines),
    ),
    (
        "PATCH",
        "/maintenance-windows/{id}",
        "/maintenance-windows/{id}",
        Some(ManagePackages),
    ),
    (
        "DELETE",
        "/maintenance-windows/{id}",
        "/maintenance-windows/{id}",
        Some(ManagePackages),
    ),
    ("GET", "/deployments", "/deployments", Some(ViewMachines)),
    ("POST", "/deployments", "/deployments", Some(ManagePackages)),
    (
        "POST",
        "/windows-update-deployments",
        "/windows-update-deployments",
        Some(InstallPatches),
    ),
    (
        "GET",
        "/deployments/{id}",
        "/deployments/{id}",
        Some(ViewMachines),
    ),
    (
        "GET",
        "/deployments/{id}/targets",
        "/deployments/{id}/targets",
        Some(ViewMachines),
    ),
    (
        "GET",
        "/deployments/{id}/events",
        "/deployments/{id}/events",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/deployments/{id}/retry",
        "/deployments/{id}/retry",
        Some(ManagePackages),
    ),
    (
        "POST",
        "/deployments/{id}/cancel",
        "/deployments/{id}/cancel",
        Some(ManagePackages),
    ),
    (
        "GET",
        "/machines/{id}/windows-updates",
        "/machines/{id}/windows-updates",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/machines/{id}/windows-updates/refresh",
        "/machines/{id}/windows-updates/refresh",
        Some(InstallPatches),
    ),
    // Mécanisme 7 : campagnes de mise à jour des agents.
    (
        "GET",
        "/agent-releases",
        "/agent-releases",
        Some(ViewMachines),
    ),
    // ADR 0015 : téléchargement d'un installeur (catalogue de l'instance), pour qui enrôle.
    (
        "GET",
        "/agent-releases/{id}/file",
        "/agent-releases/{id}/file",
        Some(ManageEnrollment),
    ),
    // Lot 13 : lien sans compte de l'APK, créé par qui enrôle ; le téléchargement par le lien ne
    // demande aucun droit (le secret du lien est l'autorisation) : 404 pour un secret inconnu.
    (
        "POST",
        "/agent-releases/{id}/download-links",
        "/agent-releases/{id}/download-links",
        Some(ManageEnrollment),
    ),
    (
        "POST",
        "/agent-download-links/{id}/revoke",
        "/agent-download-links/{id}/revoke",
        Some(ManageEnrollment),
    ),
    (
        "GET",
        "/agent-downloads/{token}",
        "/agent-downloads/rmm_apk_inconnu",
        None,
    ),
    // Page publique de téléchargement (ADR 0027) : réglée par owner et admin ; la page elle-même
    // ne demande aucun droit (son identifiant est la clé) : 404 pour un identifiant inconnu.
    (
        "GET",
        "/download-page",
        "/download-page",
        Some(ManageDownloadPage),
    ),
    (
        "PUT",
        "/download-page",
        "/download-page",
        Some(ManageDownloadPage),
    ),
    (
        "POST",
        "/download-page/regenerate",
        "/download-page/regenerate",
        Some(ManageDownloadPage),
    ),
    (
        "GET",
        "/download-pages/{slug}",
        "/download-pages/inconnu",
        None,
    ),
    (
        "POST",
        "/download-pages/{slug}/link",
        "/download-pages/inconnu/link",
        None,
    ),
    (
        "GET",
        "/agent-update-campaigns",
        "/agent-update-campaigns",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/agent-update-campaigns",
        "/agent-update-campaigns",
        Some(ManageMachines),
    ),
    (
        "GET",
        "/agent-update-campaigns/{id}",
        "/agent-update-campaigns/{id}",
        Some(ViewMachines),
    ),
    (
        "POST",
        "/agent-update-campaigns/{id}/cancel",
        "/agent-update-campaigns/{id}/cancel",
        Some(ManageMachines),
    ),
];

/// Routes de l'**instance** (versions d'agent publiées) : réservées à l'administrateur de
/// l'instance (rôle global), refusées à tout rôle d'organisation, propriétaire compris.
const INSTANCE_ADMIN_ROUTES: &[(&str, &str, &str)] = &[
    (
        "PUT",
        "/agent-releases",
        "/agent-releases?version=0.0.0-roles&os_family=linux&arch=x86_64&file_name=rmm-agent",
    ),
    ("DELETE", "/agent-releases/{id}", "/agent-releases/{id}"),
    // Journal des actions de compte et d'instance (ADR 0011).
    ("GET", "/instance/audit", "/instance/audit"),
    // État de l'instance (écran « Serveur » de la console).
    ("GET", "/instance/status", "/instance/status"),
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
        ("POST", "/scheduled-tasks") | ("PUT", "/scheduled-tasks/{id}") => Some(json!({
            "name": unique,
            "script_id": Uuid::new_v4(),
            "group_id": Uuid::new_v4(),
            "context": "system",
            "cron": "0 3 * * *",
            "timezone": "Europe/Paris",
            "catchup_minutes": 60,
            "timeout_secs": 600
        })),
        ("POST", "/machines/{id}/terminal-sessions") => Some(json!({
            "shell": "powershell",
            "context": "system",
            "cols": 80,
            "rows": 24
        })),
        ("POST", "/machines/{id}/files/directories" | "/machines/{id}/files/delete") => {
            Some(json!({ "path": r"C:\Temp\x" }))
        }
        ("POST", "/machines/{id}/file-transfers") => Some(json!({
            "direction": "from_agent",
            "path": r"C:\Temp\x"
        })),
        // Couvre l'IP de test : l'organisation reste joignable après l'ajout.
        ("POST", "/ip-allowlist") => Some(json!({ "cidr": "203.0.113.0/24", "label": "test" })),
        ("PATCH", "/ip-allowlist/{id}") => Some(json!({ "label": "maj" })),
        ("PUT", "/ai-access") => Some(json!({ "enabled": false })),
        ("PUT", "/terminal-recording") => Some(json!({ "enabled": true })),
        ("PUT", "/features") => Some(json!({
            "remote_control": true,
            "terminal": true,
            "scripts": true,
            "files": true,
            "packages": true,
            "event_logs": true,
        })),
        ("POST", "/ai-actions/{id}/refuse") => Some(json!({ "note": "non" })),
        ("POST", "/packages") => Some(json!({ "name": unique })),
        ("PATCH", "/packages/{id}") => Some(json!({ "description": "maj" })),
        ("POST", "/packages/{id}/versions") => Some(json!({
            "version": "1.0",
            "kind": "winget",
            "winget_id": "7zip.7zip"
        })),
        ("PUT", "/package-versions/{id}") => Some(json!({ "version": "2.0" })),
        ("POST", "/maintenance-windows") => Some(json!({
            "name": unique,
            "timezone": "Europe/Paris",
            "days": ["monday", "friday"],
            "start_time": "22:00",
            "duration_minutes": 120
        })),
        ("PATCH", "/maintenance-windows/{id}") => Some(json!({ "name": "maj" })),
        ("POST", "/deployments") => Some(json!({
            "name": "déploiement",
            "package_version_id": Uuid::new_v4(),
            "machine_ids": [Uuid::new_v4()]
        })),
        ("POST", "/windows-update-deployments") => Some(json!({
            "name": "correctifs",
            "machine_ids": [Uuid::new_v4()]
        })),
        ("POST", "/agent-releases/{id}/download-links") => Some(json!({})),
        ("PUT", "/download-page") => Some(json!({ "enabled": false })),
        ("POST", "/download-pages/{slug}/link") => Some(json!({})),
        ("POST", "/agent-update-campaigns") => Some(json!({
            "name": "campagne",
            "version": "0.0.0-roles",
            "machine_ids": [Uuid::new_v4()]
        })),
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

/// Les routes de l'instance : 403 pour chaque rôle d'organisation (refus audité), accordées à
/// l'administrateur de l'instance quel que soit son rôle dans l'organisation.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_routes_de_l_instance_sont_reservees_a_son_administrateur() {
    let app = app().await;
    let org = random_org();
    for (role_name, _) in ROLES {
        let member = app.token(&org, &random_user(), role_name);
        let admin = app.instance_admin_token(&org, &random_user(), role_name);
        for &(method, _, uri) in INSTANCE_ADMIN_ROUTES {
            let uri = uri.replace("{id}", &Uuid::new_v4().to_string());
            let method: Method = method.parse().expect("méthode");
            let refused = app.call(method.clone(), &uri, &member, None).await;
            assert_eq!(
                refused.status,
                StatusCode::FORBIDDEN,
                "{role_name} {method} {uri} : refus attendu, obtenu {}",
                refused.text()
            );
            assert_eq!(refused.code(), "forbidden");
            let granted = app.call(method.clone(), &uri, &admin, None).await;
            assert!(
                granted.status != StatusCode::FORBIDDEN
                    && granted.status != StatusCode::UNAUTHORIZED
                    && !granted.status.is_server_error(),
                "administrateur de l'instance ({role_name}) {method} {uri} : obtenu {} {}",
                granted.status,
                granted.text()
            );
        }
    }
    let scope = rmm_server_core::OrgScope::system_for(org.clone(), "test");
    let audit = audit_actions(&app, &scope).await;
    assert!(audit.iter().any(|(action, _, _)| action == "authz.denied"));
}

#[test]
fn la_table_des_droits_couvre_exactement_le_contrat() {
    let table: HashSet<(String, String)> = ROUTES
        .iter()
        .map(|(method, template, _, _)| ((*method).to_owned(), (*template).to_owned()))
        .chain(
            INSTANCE_ADMIN_ROUTES
                .iter()
                .map(|(method, template, _)| ((*method).to_owned(), (*template).to_owned())),
        )
        .collect();
    let contract = openapi_operations();
    let missing: Vec<_> = contract.difference(&table).collect();
    let unknown: Vec<_> = table.difference(&contract).collect();
    assert!(
        missing.is_empty() && unknown.is_empty(),
        "routes sans droit déclaré : {missing:?} ; routes inconnues du contrat : {unknown:?}"
    );
}

/// #31 : un membre qui boucle sur une route interdite ne noie pas le journal. Les refus restent des
/// refus, mais au-delà de la limite de la fenêtre ils sont comptés sans être écrits ; un autre
/// membre garde son propre compte.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_refus_en_rafale_sont_audites_dans_une_limite() {
    let app = app().await;
    let org = random_org();
    let looping = random_user();
    let token = app.token(&org, &looping, "viewer");
    for _ in 0..200 {
        app.get("/scripts", &token)
            .await
            .expect(StatusCode::FORBIDDEN);
    }
    let other = random_user();
    app.get("/scripts", &app.token(&org, &other, "viewer"))
        .await
        .expect(StatusCode::FORBIDDEN);

    let scope = rmm_server_core::OrgScope::system_for(org.clone(), "test");
    let audit = audit_actions(&app, &scope).await;
    let count = |action: &str, actor: &str| {
        audit
            .iter()
            .filter(|(a, who, _)| a == action && who == actor)
            .count()
    };
    assert_eq!(count("authz.denied", looping.as_str()), 10, "{audit:?}");
    assert_eq!(count("audit.denials_throttled", looping.as_str()), 1);
    assert_eq!(count("authz.denied", other.as_str()), 1);
}
