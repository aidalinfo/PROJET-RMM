//! Test d'étanchéité C3 **au niveau HTTP** (CDC §7.5, S7, lot 1 critère 1), à chaque CI (job
//! `rust-db`).
//!
//! Deux organisations A et B. Un propriétaire de A (tous les droits) vise, par identifiant direct,
//! **chaque** route qui prend un identifiant avec une ressource de B : 404, jamais 403. Chaque liste
//! de A ne contient rien de B, et aucune réponse ne cite un identifiant ou un nom de B. Le flux SSE
//! de A ne reçoit aucun message des agents de B.
//!
//! Méta-test : la liste des routes éprouvées doit être exactement celle du contrat OpenAPI. Ajouter
//! une route sans l'ajouter ici fait échouer ce test.
//!
//! Règle de relecture, que le méta-test ne vérifie pas : **chaque identifiant** qu'une route accepte,
//! dans le chemin comme dans le corps, a son cas avec une ressource de B qui existe, dans l'état que
//! la requête attend.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::collections::HashSet;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::*;
use http_body_util::BodyExt;
use rmm_protocol::command::{
    CommandFinished, CommandOutput, CommandStatus, ExecContext, OutputStream, Shell,
};
use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::help::HelpOrigin;
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::AgentMessage;
use rmm_server_core::AgentEvent;
use rmm_server_core::repo::agent_updates::{
    CampaignStatus, CampaignTargets, NewAgentRelease, NewCampaign,
};
use rmm_server_core::repo::ai_actions::{AiActionTargets, NewAiActionRequest};
use rmm_server_core::repo::commands::NewCommandJob;
use rmm_server_core::repo::deployments::{DeploymentPayload, DeploymentTargets, NewDeployment};
use rmm_server_core::repo::download_pages::PasswordChange;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use rmm_server_core::repo::maintenance::{NewMaintenanceWindow, WindowRule};
use rmm_server_core::repo::packages::{NewPackage, NewPackageVersion, PackageKind};
use rmm_server_core::repo::scheduled_tasks::{FireOutcome, NewScheduledTask, ScheduledTargets};
use rmm_server_core::repo::scripts::NewScript;
use rmm_server_core::store::StoredFile;
use rmm_server_core::{OrgFeatures, OrgRole, OrgScope, PageRequest, UpdateCampaignId, UserId};
use serde_json::{Value, json};
use time::OffsetDateTime;

/// Éprouve les routes et retient lesquelles l'ont été.
struct Probe<'a> {
    app: &'a TestApp,
    token: String,
    /// Chaînes de B qui ne doivent apparaître dans aucune réponse faite à A.
    markers: Vec<String>,
    covered: HashSet<(String, String)>,
}

impl Probe<'_> {
    async fn hit(
        &mut self,
        method: Method,
        template: &str,
        uri: &str,
        body: Option<Value>,
    ) -> Resp {
        self.covered
            .insert((method.as_str().to_owned(), template.to_owned()));
        let resp = self.app.call(method.clone(), uri, &self.token, body).await;
        let text = resp.text();
        for marker in &self.markers {
            assert!(
                !text.contains(marker.as_str()),
                "{method} {uri} : la réponse cite {marker:?} de l'organisation B : {text}"
            );
        }
        resp
    }

    /// Route qui vise une ressource de B : 404 `not_found`.
    async fn not_found(&mut self, method: Method, template: &str, uri: &str, body: Option<Value>) {
        let resp = self.hit(method.clone(), template, uri, body).await;
        assert_eq!(
            resp.status,
            StatusCode::NOT_FOUND,
            "{method} {uri} : 404 attendu, corps {}",
            resp.text()
        );
        assert_eq!(resp.code(), "not_found", "{method} {uri}");
    }

    /// Liste de A : réponse 200, `items` ne contient que des identifiants permis.
    async fn list(&mut self, template: &str, uri: &str, allowed: &[String]) -> Value {
        let resp = self.hit(Method::GET, template, uri, None).await;
        resp.expect(StatusCode::OK);
        let json = resp.json();
        for item in json["items"].as_array().expect("items") {
            let id = item["id"]
                .as_str()
                .or_else(|| item["machine_id"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| item["id"].to_string());
            assert!(
                allowed.contains(&id),
                "GET {uri} : élément inattendu {item}"
            );
        }
        json
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_http_l_organisation_a_n_atteint_aucune_ressource_de_b() {
    let app = app().await;
    let a = fleet(&app, "PC-ALPHA").await;
    let b = fleet(&app, "PC-BRAVO").await;

    // --- Une ressource de chaque type dans B.
    app.db
        .store_inventory(
            &b.scope,
            b.machine.id,
            &inventory("PC-BRAVO", &[("Logiciel Bravo", "1.0")]),
        )
        .await
        .expect("inventaire B");
    let script_b = app
        .db
        .create_script(
            &b.scope,
            NewScript {
                name: "Script Bravo".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Get-Date".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script B");
    let (token_b, _) = app
        .db
        .create_enrollment_token(
            &b.scope,
            NewEnrollmentToken {
                group_id: b.group.id,
                label: "Jeton Bravo".into(),
                valid_for: time::Duration::hours(1),
                max_uses: 1,
            },
        )
        .await
        .expect("jeton B");
    let ip_b = app
        .db
        .add_ip_entry(
            &b.scope,
            NewIpEntry {
                cidr: "198.51.100.0/24".into(),
                label: "Bureau Bravo".into(),
                expires_at: None,
            },
        )
        .await
        .expect("liste d'IP B");
    let job_b = app
        .db
        .create_command_job(
            &b.scope,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "Get-Date".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![b.machine.id],
            },
        )
        .await
        .expect("exécution B")
        .job;
    let task_b = app
        .db
        .create_scheduled_task(
            &b.scope,
            NewScheduledTask {
                name: "Tâche Bravo".into(),
                script_id: script_b.id,
                targets: ScheduledTargets::Group(b.group.id),
                context: ExecContext::System,
                cron: "0 3 * * *".into(),
                timezone: "Europe/Paris".into(),
                catchup_minutes: 60,
                timeout_secs: 600,
                maintenance_window_id: None,
                enabled: true,
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("tâche planifiée B");
    // La tâche de B a tourné une fois : sans passage, le filtre par tâche serait vide de toute façon.
    let Some(FireOutcome::Fired {
        job_id: task_job_b, ..
    }) = app
        .db
        .fire_scheduled_task(
            &b.scope,
            task_b.id,
            task_b.next_run_at.expect("prochain passage de B"),
        )
        .await
        .expect("passage de B")
    else {
        panic!("le passage de B devait créer une exécution");
    };
    assert_eq!(
        app.db
            .list_command_jobs_filtered(&b.scope, None, Some(task_b.id), PageRequest::first(200))
            .await
            .expect("passages de B")
            .items
            .len(),
        1
    );
    let task_window_b = app
        .db
        .create_maintenance_window(
            &b.scope,
            NewMaintenanceWindow {
                name: "Fenêtre Tâche Bravo".into(),
                rule: WindowRule {
                    timezone: "Europe/Paris".into(),
                    days_mask: 0x7f,
                    start_minute: 22 * 60,
                    duration_minutes: 120,
                },
            },
        )
        .await
        .expect("fenêtre B")
        .id;
    let help_b = app
        .db
        .record_help_request(&b.scope, b.machine.id, HelpOrigin::Home, Some("Aide Bravo"))
        .await
        .expect("demande d'aide B")
        .expect("demande d'aide B ouverte");

    let user_a = random_user();
    let mut probe = Probe {
        app: &app,
        token: app.token(&a.org, &user_a, "owner"),
        markers: vec![
            b.org.as_str().to_owned(),
            b.machine.id.to_string(),
            b.machine.agent_id.to_string(),
            b.machine.hostname.clone(),
            b.group.id.to_string(),
            b.group.name.clone(),
            script_b.id.to_string(),
            token_b.id.to_string(),
            ip_b.id.to_string(),
            "198.51.100.0".into(),
            job_b.id.to_string(),
            "Logiciel Bravo".into(),
            "Aide Bravo".into(),
            help_b.id.to_string(),
            task_b.id.to_string(),
            "Tâche Bravo".into(),
            task_job_b.to_string(),
            task_window_b.to_string(),
            "Fenêtre Tâche Bravo".into(),
        ],
        covered: HashSet::new(),
    };
    let (mb, gb, sb, tb, ib, jb) = (
        b.machine.id,
        b.group.id,
        script_b.id,
        token_b.id,
        ip_b.id,
        job_b.id,
    );

    // --- Contexte : l'organisation A, rien de B.
    let me = probe.hit(Method::GET, "/me", "/me", None).await;
    me.expect(StatusCode::OK);
    assert_eq!(me.json()["organization_id"], a.org.as_str());

    // --- Machines.
    let machines_a = vec![a.machine.id.to_string()];
    let all = probe
        .list("/machines", "/machines?include_disabled=true", &machines_a)
        .await;
    assert_eq!(all["total"], 1);
    let by_group = probe
        .list("/machines", &format!("/machines?group_id={gb}"), &[])
        .await;
    assert_eq!(by_group["total"], 0);
    probe.list("/machines", "/machines?q=bravo", &[]).await;
    let asking = probe
        .list(
            "/machines",
            "/machines?help_requested=true&include_disabled=true",
            &[],
        )
        .await;
    assert_eq!(asking["total"], 0);
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/help-request/close",
            &format!("/machines/{mb}/help-request/close"),
            None,
        )
        .await;
    // La demande de B est restée ouverte.
    assert_eq!(
        app.db
            .open_help_requests(&b.scope, &[mb])
            .await
            .expect("demandes de B")
            .get(&mb)
            .map(|r| r.id),
        Some(help_b.id)
    );
    probe
        .not_found(
            Method::GET,
            "/machines/{id}",
            &format!("/machines/{mb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/machines/{id}",
            &format!("/machines/{mb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/machines/{id}/inventory",
            &format!("/machines/{mb}/inventory"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/machines/{id}/software",
            &format!("/machines/{mb}/software"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/disable",
            &format!("/machines/{mb}/disable"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/enable",
            &format!("/machines/{mb}/enable"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PUT,
            "/machines/{id}/group",
            &format!("/machines/{mb}/group"),
            Some(json!({ "group_id": a.group.id })),
        )
        .await;
    // Sa propre machine vers le groupe de B : introuvable aussi.
    probe
        .not_found(
            Method::PUT,
            "/machines/{id}/group",
            &format!("/machines/{}/group", a.machine.id),
            Some(json!({ "group_id": gb })),
        )
        .await;
    for log in ["system", "security"] {
        probe
            .not_found(
                Method::GET,
                "/machines/{id}/event-logs",
                &format!("/machines/{mb}/event-logs?log={log}"),
                None,
            )
            .await;
        probe
            .not_found(
                Method::GET,
                "/machines/{id}/event-logs/export",
                &format!("/machines/{mb}/event-logs/export?format=json&log={log}"),
                None,
            )
            .await;
    }
    let software = probe
        .hit(
            Method::GET,
            "/software",
            "/software?name=Logiciel%20Bravo",
            None,
        )
        .await;
    software.expect(StatusCode::OK);
    assert_eq!(software.json()["items"], json!([]));
    // Recherche partielle : un fragment du nom du logiciel de B ne le révèle pas.
    let partial = probe
        .hit(
            Method::GET,
            "/software",
            "/software?name=bravo&partial=true",
            None,
        )
        .await;
    partial.expect(StatusCode::OK);
    assert_eq!(partial.json()["items"], json!([]));

    // --- Groupes.
    probe
        .list("/groups", "/groups", &[a.group.id.to_string()])
        .await;
    probe
        .not_found(Method::GET, "/groups/{id}", &format!("/groups/{gb}"), None)
        .await;
    probe
        .not_found(
            Method::PATCH,
            "/groups/{id}",
            &format!("/groups/{gb}"),
            Some(json!({ "name": "Volé" })),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/groups/{id}",
            &format!("/groups/{gb}"),
            None,
        )
        .await;
    let created = probe
        .hit(
            Method::POST,
            "/groups",
            "/groups",
            Some(json!({ "name": "Nouveau A", "consent_mode": "notify" })),
        )
        .await;
    created.expect(StatusCode::CREATED);

    // --- Jetons d'enrôlement.
    let tokens_a: Vec<String> = app
        .db
        .list_enrollment_tokens(&a.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("jetons A")
        .items
        .iter()
        .map(|t| t.id.to_string())
        .collect();
    probe
        .list("/enrollment-tokens", "/enrollment-tokens", &tokens_a)
        .await;
    probe
        .not_found(
            Method::GET,
            "/enrollment-tokens/{id}",
            &format!("/enrollment-tokens/{tb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/enrollment-tokens/{id}/revoke",
            &format!("/enrollment-tokens/{tb}/revoke"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/enrollment-tokens",
            "/enrollment-tokens",
            Some(json!({ "group_id": gb, "label": "x", "valid_for_secs": 600, "max_uses": 1 })),
        )
        .await;
    probe
        .hit(
            Method::GET,
            "/enrollment/install-info",
            "/enrollment/install-info",
            None,
        )
        .await
        .expect(StatusCode::OK);

    // --- Scripts.
    probe.list("/scripts", "/scripts", &[]).await;
    probe
        .not_found(
            Method::GET,
            "/scripts/{id}",
            &format!("/scripts/{sb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PATCH,
            "/scripts/{id}",
            &format!("/scripts/{sb}"),
            Some(json!({ "body": "Remove-Item C:\\ -Recurse" })),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/scripts/{id}",
            &format!("/scripts/{sb}"),
            None,
        )
        .await;
    let script_a = probe
        .hit(
            Method::POST,
            "/scripts",
            "/scripts",
            Some(json!({ "name": "Script A", "shell": "powershell", "body": "Get-Date" })),
        )
        .await;
    script_a.expect(StatusCode::CREATED);
    let script_a = script_a.json()["id"].as_str().expect("script A").to_owned();

    // --- Tâches planifiées (issue #98).
    let tkb = task_b.id;
    let task_body = |script: &str, group: &str| {
        json!({
            "name": "Tâche Alpha",
            "script_id": script,
            "group_id": group,
            "context": "system",
            "cron": "0 3 * * *",
            "timezone": "Europe/Paris",
            "catchup_minutes": 60,
            "timeout_secs": 600
        })
    };
    probe
        .list("/scheduled-tasks", "/scheduled-tasks", &[])
        .await;
    probe
        .not_found(
            Method::GET,
            "/scheduled-tasks/{id}",
            &format!("/scheduled-tasks/{tkb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PUT,
            "/scheduled-tasks/{id}",
            &format!("/scheduled-tasks/{tkb}"),
            Some(task_body(&script_a, &a.group.id.to_string())),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/scheduled-tasks/{id}",
            &format!("/scheduled-tasks/{tkb}"),
            None,
        )
        .await;
    // Chaque identifiant du corps, tour à tour remplacé par celui d'une ressource de B.
    let with_b_resource = [
        ("script_id", json!(sb)),
        ("group_id", json!(gb)),
        ("machine_ids", json!([mb])),
        ("machine_ids", json!([a.machine.id, mb])),
        ("maintenance_window_id", json!(task_window_b)),
    ]
    .map(|(field, value)| {
        let mut body = task_body(&script_a, &a.group.id.to_string());
        // Groupe et machines s'excluent.
        if field == "machine_ids" {
            body["group_id"] = Value::Null;
        }
        body[field] = value;
        body
    });
    for body in &with_b_resource {
        probe
            .not_found(
                Method::POST,
                "/scheduled-tasks",
                "/scheduled-tasks",
                Some(body.clone()),
            )
            .await;
    }
    probe
        .list(
            "/executions",
            &format!("/executions?scheduled_task_id={tkb}"),
            &[],
        )
        .await;
    let task_a = probe
        .hit(
            Method::POST,
            "/scheduled-tasks",
            "/scheduled-tasks",
            Some(task_body(&script_a, &a.group.id.to_string())),
        )
        .await;
    task_a.expect(StatusCode::CREATED);
    let task_a = rmm_server_core::ScheduledTaskId(
        task_a.json()["id"]
            .as_str()
            .expect("tâche A")
            .parse()
            .expect("identifiant de la tâche A"),
    );
    let before = app
        .db
        .get_scheduled_task(&a.scope, task_a)
        .await
        .expect("tâche A");
    // Modifier sa propre tâche pour viser une ressource de B : introuvable, et rien ne change.
    for body in with_b_resource {
        probe
            .not_found(
                Method::PUT,
                "/scheduled-tasks/{id}",
                &format!("/scheduled-tasks/{}", task_a.0),
                Some(body),
            )
            .await;
    }
    assert_eq!(
        app.db
            .get_scheduled_task(&a.scope, task_a)
            .await
            .expect("tâche A"),
        before,
        "tâche A modifiée"
    );
    assert_eq!(
        app.db
            .get_scheduled_task(&b.scope, task_b.id)
            .await
            .expect("tâche B intacte")
            .name,
        "Tâche Bravo"
    );

    // --- Exécutions.
    probe
        .not_found(
            Method::POST,
            "/executions",
            "/executions",
            Some(json!({
                "machine_ids": [mb],
                "context": "system",
                "shell": "powershell",
                "script": "Get-Date",
                "timeout_secs": 60
            })),
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/executions",
            "/executions",
            Some(json!({
                "machine_ids": [a.machine.id],
                "context": "system",
                "script_id": sb,
                "timeout_secs": 60
            })),
        )
        .await;
    assert!(
        app.hub.sent_to(&b.agent()).is_empty(),
        "aucun ordre ne doit atteindre l'agent de B"
    );
    let run = probe
        .hit(
            Method::POST,
            "/executions",
            "/executions",
            Some(json!({
                "machine_ids": [a.machine.id],
                "context": "system",
                "shell": "powershell",
                "script": "Get-Date",
                "timeout_secs": 60
            })),
        )
        .await;
    run.expect(StatusCode::CREATED);
    let job_a = run.json()["execution"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    probe
        .list("/executions", "/executions", std::slice::from_ref(&job_a))
        .await;
    // Filtre par une machine de B : rien (ni l'ordre de B, ni celui de A).
    probe
        .list("/executions", &format!("/executions?machine_id={mb}"), &[])
        .await;
    probe
        .not_found(
            Method::GET,
            "/executions/{id}",
            &format!("/executions/{jb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/executions/{id}/results",
            &format!("/executions/{jb}/results"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/executions/{id}/events",
            &format!("/executions/{jb}/events"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/executions/{id}/cancel",
            &format!("/executions/{jb}/cancel"),
            None,
        )
        .await;
    assert!(app.hub.sent_to(&b.agent()).is_empty());

    // --- Liste d'IP.
    probe.list("/ip-allowlist", "/ip-allowlist", &[]).await;
    probe
        .not_found(
            Method::GET,
            "/ip-allowlist/{id}",
            &format!("/ip-allowlist/{ib}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PATCH,
            "/ip-allowlist/{id}",
            &format!("/ip-allowlist/{ib}"),
            Some(json!({ "label": "Volé" })),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/ip-allowlist/{id}",
            &format!("/ip-allowlist/{ib}"),
            None,
        )
        .await;
    // Une entrée qui couvre l'IP de test : A reste joignable.
    probe
        .hit(
            Method::POST,
            "/ip-allowlist",
            "/ip-allowlist",
            Some(json!({ "cidr": "203.0.113.0/24", "label": "Bureau A" })),
        )
        .await
        .expect(StatusCode::CREATED);

    // --- Accès des agents IA : A ne lit ni ne change le réglage de B.
    app.db
        .set_ai_access(&b.scope, true)
        .await
        .expect("accès IA de B");
    let own = probe
        .hit(Method::GET, "/ai-access", "/ai-access", None)
        .await;
    own.expect(StatusCode::OK);
    assert_eq!(own.json()["enabled"], false, "A lit le réglage de B");
    for enabled in [true, false] {
        probe
            .hit(
                Method::PUT,
                "/ai-access",
                "/ai-access",
                Some(json!({ "enabled": enabled })),
            )
            .await
            .expect(StatusCode::OK);
    }
    assert!(
        app.db.ai_access(&b.scope).await.expect("accès IA de B"),
        "A a changé le réglage de B"
    );

    // --- Page de téléchargement (ADR 0027) : A ne lit, ne règle ni ne régénère celle de B, et
    // aucune réponse ne cite son identifiant ; un identifiant inconnu est introuvable côté public.
    let page_b = app
        .db
        .update_download_page(&b.scope, true, PasswordChange::Keep)
        .await
        .expect("page de B");
    probe
        .markers
        .push(page_b.slug.clone().expect("identifiant de B"));
    let own = probe
        .hit(Method::GET, "/download-page", "/download-page", None)
        .await;
    own.expect(StatusCode::OK);
    assert!(own.json()["path"].is_null(), "A lit la page de B");
    probe
        .hit(
            Method::PUT,
            "/download-page",
            "/download-page",
            Some(json!({ "enabled": false })),
        )
        .await
        .expect(StatusCode::OK);
    probe
        .hit(
            Method::POST,
            "/download-page/regenerate",
            "/download-page/regenerate",
            None,
        )
        .await
        .expect(StatusCode::OK);
    assert_eq!(
        app.db.download_page(&b.scope).await.expect("page de B"),
        page_b,
        "A a changé la page de B"
    );
    probe
        .not_found(
            Method::GET,
            "/download-pages/{slug}",
            &format!("/download-pages/{}", "B".repeat(32)),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/download-pages/{slug}/link",
            &format!("/download-pages/{}/link", "B".repeat(32)),
            Some(json!({})),
        )
        .await;

    // --- Interrupteurs des fonctionnalités (ADR 0026) : A ne lit ni ne change ceux de B.
    let b_features = OrgFeatures {
        remote_control: false,
        ..OrgFeatures::default()
    };
    app.db
        .set_org_features(&b.scope, b_features)
        .await
        .expect("interrupteurs de B");
    let own = probe.hit(Method::GET, "/features", "/features", None).await;
    own.expect(StatusCode::OK);
    assert_eq!(
        own.json()["remote_control"],
        true,
        "A lit les interrupteurs de B"
    );
    probe
        .hit(
            Method::PUT,
            "/features",
            "/features",
            Some(json!({
                "remote_control": true,
                "terminal": true,
                "scripts": true,
                "files": true,
                "packages": true,
                "event_logs": true,
            })),
        )
        .await
        .expect(StatusCode::OK);
    assert_eq!(
        app.db
            .org_features(&b.scope)
            .await
            .expect("interrupteurs de B"),
        b_features,
        "A a changé les interrupteurs de B"
    );

    // --- Usage facturable (ADR 0035) : A ne lit que le sien, B a un relevé reconnaissable.
    bill_organization(&b.org).await;
    billing_sql(
        "INSERT INTO rmm.device_usage_daily (organization_id, day, devices, by_os) \
         VALUES ($1, (now() AT TIME ZONE 'UTC')::date, 987654, '{\"linux\": 987654}')",
        &b.org,
    )
    .await;
    let usage = probe
        .hit(Method::GET, "/billing/usage", "/billing/usage", None)
        .await;
    usage.expect(StatusCode::OK);
    assert_eq!(
        usage.json(),
        json!({ "tracked": false, "current": null, "history": [] }),
        "A lit la facturation de B"
    );
    bill_organization(&a.org).await;
    let usage = probe
        .hit(
            Method::GET,
            "/billing/usage",
            "/billing/usage?days=400",
            None,
        )
        .await;
    usage.expect(StatusCode::OK);
    assert_eq!(usage.json()["tracked"], true);
    assert_eq!(usage.json()["current"]["devices"], 1, "machine de A seule");
    assert_eq!(usage.json()["history"], json!([]), "A lit le relevé de B");

    // --- Actions des agents IA : une demande de B ne se lit, ne se liste, ne se valide ni ne se
    // refuse depuis A.
    // Demandée par la même personne, membre des deux organisations : `refuse` et `mine=true`
    // filtrent aussi la personne, seul le filtre d'organisation doit donc les arrêter.
    let same_person_in_b = OrgScope::from_verified_claims(
        b.org.clone(),
        UserId::new(user_a.clone()).expect("personne"),
        OrgRole::Owner,
    );
    let request_b = app
        .db
        .create_ai_action_request(
            &same_person_in_b,
            NewAiActionRequest {
                client_id: "client-bravo".into(),
                reason: "Justification Bravo".into(),
                shell: Shell::PowerShell,
                context: ExecContext::System,
                timeout_secs: 60,
                script_id: None,
                script_body: "Script-Bravo".into(),
                parameters: Vec::new(),
                targets: AiActionTargets::Machines(vec![b.machine.id]),
            },
        )
        .await
        .expect("demande B")
        .id;
    probe.markers.push(request_b.to_string());
    probe.markers.push("Justification Bravo".into());
    probe.markers.push("Script-Bravo".into());
    probe.list("/ai-actions", "/ai-actions", &[]).await;
    probe
        .list("/ai-actions", "/ai-actions?mine=true&status=pending", &[])
        .await;
    probe
        .not_found(
            Method::GET,
            "/ai-actions/{id}",
            &format!("/ai-actions/{request_b}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/ai-actions/{id}/approve",
            &format!("/ai-actions/{request_b}/approve"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/ai-actions/{id}/refuse",
            &format!("/ai-actions/{request_b}/refuse"),
            Some(json!({ "note": "non" })),
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/ai-actions/{id}/stop",
            &format!("/ai-actions/{request_b}/stop"),
            None,
        )
        .await;
    let intact = app
        .db
        .get_ai_action_request(&b.scope, request_b)
        .await
        .expect("demande B");
    assert_eq!(
        intact.status,
        rmm_server_core::repo::ai_actions::AiActionStatus::Pending
    );

    // --- Terminal : une session ouverte dans B est introuvable pour A, par chaque route.
    let session_b = app
        .relay
        .open_session(&b.scope, mb, b.machine.agent_id, terminal_params())
        .await
        .expect("session de terminal B")
        .session_id
        .0;
    probe.markers.push(session_b.to_string());
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/terminal-sessions",
            &format!("/machines/{mb}/terminal-sessions"),
            Some(json!({ "shell": "powershell", "context": "system", "cols": 80, "rows": 24 })),
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/terminal-sessions/{id}/viewers",
            &format!("/terminal-sessions/{session_b}/viewers"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/terminal-sessions/{id}/viewer",
            &format!("/terminal-sessions/{session_b}/viewer"),
            None,
        )
        .await;
    assert!(
        app.relay
            .status(&b.org, rmm_protocol::ids::SessionId(session_b))
            .is_some_and(|s| s.viewers == 0),
        "la session de B est intacte"
    );

    // --- Enregistrement des terminaux (ADR 0024) : A ne lit ni ne change le réglage de B, ne liste,
    // ne lit ni ne relit l'enregistrement de B.
    app.db
        .set_terminal_recording_enabled(&b.scope, false)
        .await
        .expect("réglage de B");
    let own = probe
        .hit(
            Method::GET,
            "/terminal-recording",
            "/terminal-recording",
            None,
        )
        .await;
    own.expect(StatusCode::OK);
    assert_eq!(own.json()["enabled"], true, "A lit le réglage de B");
    probe
        .hit(
            Method::PUT,
            "/terminal-recording",
            "/terminal-recording",
            Some(json!({ "enabled": true })),
        )
        .await
        .expect(StatusCode::OK);
    assert!(
        !app.db
            .terminal_recording_enabled(&b.scope)
            .await
            .expect("réglage de B"),
        "A a changé le réglage de B"
    );
    let recording_b = uuid::Uuid::new_v4();
    app.db
        .create_terminal_recording(
            &b.scope,
            &rmm_server_core::repo::terminal_recordings::NewTerminalRecording {
                id: recording_b,
                machine_id: mb,
                opened_at: OffsetDateTime::now_utc(),
                shell: rmm_protocol::command::Shell::PowerShell,
                context: rmm_protocol::command::ExecContext::System,
                cols: 80,
                rows: 24,
            },
        )
        .await
        .expect("enregistrement B");
    app.db
        .append_terminal_recording_chunk(
            &b.scope,
            recording_b,
            0,
            b"[0,\"o\",\"U2Vjb25kLUJyYXZv\"]\n",
            rmm_server_core::repo::terminal_recordings::RecordingProgress::default(),
        )
        .await
        .expect("lot B");
    probe.markers.push(recording_b.to_string());
    probe.markers.push("U2Vjb25kLUJyYXZv".into());
    probe
        .list("/terminal-recordings", "/terminal-recordings", &[])
        .await;
    probe
        .list(
            "/terminal-recordings",
            &format!("/terminal-recordings?machine_id={mb}"),
            &[],
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/terminal-recordings/{id}",
            &format!("/terminal-recordings/{recording_b}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/terminal-recordings/{id}/events",
            &format!("/terminal-recordings/{recording_b}/events"),
            None,
        )
        .await;

    // --- Bureau distant (lot 4) : la session de B est introuvable pour A, par chaque route, et
    // A ne la rejoint pas en ouvrant un bureau sur la machine de B.
    let desktop_b = app
        .relay
        .open_session(
            &b.scope,
            mb,
            b.machine.agent_id,
            rmm_protocol::relay::ChannelParams::Desktop(rmm_protocol::relay::DesktopParams {
                consent: rmm_protocol::relay::ConsentMode::None,
                operator_name: "b@rmm.test".into(),
                view_only: false,
            }),
        )
        .await
        .expect("session de bureau B")
        .session_id
        .0;
    probe.markers.push(desktop_b.to_string());
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/desktop-sessions",
            &format!("/machines/{mb}/desktop-sessions"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/desktop-sessions/{id}/viewers",
            &format!("/desktop-sessions/{desktop_b}/viewers"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/desktop-sessions/{id}/viewer",
            &format!("/desktop-sessions/{desktop_b}/viewer"),
            None,
        )
        .await;
    assert!(
        app.relay
            .status(&b.org, rmm_protocol::ids::SessionId(desktop_b))
            .is_some_and(|s| s.viewers == 0),
        "la session de bureau de B est intacte"
    );

    // --- Lot 6 : fichiers du poste et transferts. La machine de B est introuvable pour A par
    // chaque route, et un transfert ouvert dans B l'est aussi.
    let transfer_b = app
        .relay
        .open_transfer(
            &b.scope,
            mb,
            b.machine.agent_id,
            rmm_server_relay::TransferSpec {
                transfer_id: rmm_protocol::ids::TransferId::new_random(),
                direction: rmm_protocol::files::TransferDirection::FromAgent,
                remote_path: r"C:\Temp\b.txt".into(),
                expected: None,
                resume_from: 0,
                overwrite: false,
                operator_name: "tech@exemple.fr".into(),
            },
        )
        .await
        .expect("transfert B")
        .session_id
        .0;
    probe.markers.push(transfer_b.to_string());
    probe
        .not_found(
            Method::GET,
            "/machines/{id}/files",
            &format!("/machines/{mb}/files?path=C%3A%5CTemp"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/files/directories",
            &format!("/machines/{mb}/files/directories"),
            Some(json!({ "path": r"C:\Temp\x" })),
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/files/delete",
            &format!("/machines/{mb}/files/delete"),
            Some(json!({ "path": r"C:\Temp\b.txt" })),
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/file-transfers",
            &format!("/machines/{mb}/file-transfers"),
            Some(json!({ "direction": "from_agent", "path": r"C:\Temp\b.txt" })),
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/file-transfers/{id}/viewer",
            &format!("/file-transfers/{transfer_b}/viewer"),
            None,
        )
        .await;
    assert!(
        app.relay
            .status(&b.org, rmm_protocol::ids::SessionId(transfer_b))
            .is_some_and(|s| s.viewers == 0),
        "le transfert de B est intact"
    );

    // --- Lot 5 : paquets, versions, fenêtres, déploiements, correctifs Windows.
    let lot5 = Lot5OfB::create(&app, &b).await;
    probe.markers.extend(lot5.markers());
    lot5_routes(&mut probe, &a, &b, &lot5).await;

    // --- Mécanisme 7 : versions d'agent (catalogue de l'instance) et campagnes de B.
    let (campaign_b, version_b, release_b) = agent_update_campaign_of_b(&app, &b).await;
    probe.markers.push(campaign_b.to_string());
    agent_update_routes(&mut probe, &b, campaign_b, &version_b, release_b).await;

    // --- Audit (C5) : celui de A, sans rien de B (les marqueurs le vérifient).
    let audit = probe
        .hit(Method::GET, "/audit", "/audit?limit=200", None)
        .await;
    audit.expect(StatusCode::OK);
    let entries = audit.json()["items"].clone();
    let entries = entries.as_array().expect("items");
    assert!(entries.iter().any(|e| e["action"] == "group.create"));
    assert!(
        entries
            .iter()
            .filter(|e| e["actor_kind"] == "user")
            .all(|e| e["actor_id"] == user_a.as_str())
    );

    // --- B est intact.
    let still = app.db.get_machine(&b.scope, mb).await.expect("machine B");
    assert!(still.disabled_at.is_none());
    assert_eq!(still.group_id, gb);
    app.db.get_script(&b.scope, sb).await.expect("script B");
    let token = app
        .db
        .get_enrollment_token(&b.scope, tb)
        .await
        .expect("jeton B");
    assert!(token.revoked_at.is_none());
    app.db.get_ip_entry(&b.scope, ib).await.expect("IP B");
    app.db.get_group(&b.scope, gb).await.expect("groupe B");
    lot5.is_intact(&app, &b).await;
    let campaign = app
        .db
        .get_agent_update_campaign(&b.scope, campaign_b)
        .await
        .expect("campagne B");
    assert_eq!(campaign.status, CampaignStatus::Running);
    let releases = app
        .db
        .list_agent_releases(false)
        .await
        .expect("versions publiées");
    assert!(
        releases.iter().any(|r| r.id.0 == release_b),
        "la version envoyée par la campagne de B n'est pas retirée"
    );

    // --- Méta-test : chaque route du contrat a été éprouvée.
    let expected = openapi_operations();
    let missing: Vec<_> = expected.difference(&probe.covered).collect();
    let unknown: Vec<_> = probe.covered.difference(&expected).collect();
    assert!(
        missing.is_empty() && unknown.is_empty(),
        "routes du contrat non couvertes par C3 : {missing:?} ; routes éprouvées inconnues du \
         contrat : {unknown:?}"
    );
}

/// Le flux SSE d'une exécution de A ne porte aucun message d'un agent de B, même s'il cite
/// l'identifiant de l'exécution de A.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_http_le_flux_sse_de_a_ne_recoit_rien_de_b() {
    let app = app().await;
    let a = fleet(&app, "PC-ALPHA").await;
    let b = fleet(&app, "PC-BRAVO").await;
    let token = app.token(&a.org, &random_user(), "technician");
    let run = app
        .post(
            "/executions",
            &token,
            json!({
                "machine_ids": [a.machine.id],
                "context": "system",
                "shell": "powershell",
                "script": "Get-Date",
                "timeout_secs": 60
            }),
        )
        .await;
    run.expect(StatusCode::CREATED);
    let job: JobId = serde_json::from_value(run.json()["execution"]["id"].clone()).expect("id");

    let response = app
        .send(
            ip(PEER),
            &[],
            Method::GET,
            &format!("/executions/{job}/events"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);

    let output = |org: &Fleet, data: &str, seq: u64| AgentEvent {
        org: org.org.clone(),
        machine: org.machine.id,
        agent: org.agent(),
        message: AgentMessage::CommandOutput(CommandOutput {
            job_id: job,
            seq,
            stream: OutputStream::Stdout,
            data: data.into(),
        }),
    };
    // Message d'un agent de B qui cite l'exécution de A : jamais relayé.
    app.hub.emit(output(&b, "FUITE-BRAVO", 0));
    // Message d'une machine de B attribué à l'organisation A (machine hors de l'exécution).
    app.hub.emit(AgentEvent {
        org: a.org.clone(),
        ..output(&b, "FUITE-MACHINE-BRAVO", 1)
    });
    app.hub.emit(output(&a, "sortie alpha", 0));
    app.hub.emit(AgentEvent {
        org: a.org.clone(),
        machine: a.machine.id,
        agent: a.agent(),
        message: AgentMessage::CommandFinished(CommandFinished {
            job_id: job,
            status: CommandStatus::Completed { exit_code: 0 },
            context: ExecContext::System,
            started_at: OffsetDateTime::now_utc(),
            duration_ms: 12,
            output_truncated: false,
        }),
    });

    let body = tokio::time::timeout(Duration::from_secs(10), response.into_body().collect())
        .await
        .expect("le flux se ferme après la fin de l'exécution")
        .expect("flux")
        .to_bytes();
    let text = String::from_utf8_lossy(&body);
    assert!(text.contains("event: snapshot"), "{text}");
    assert!(text.contains("sortie alpha"), "{text}");
    assert!(text.contains("event: finished"), "{text}");
    assert!(text.contains("event: end"), "{text}");
    assert!(!text.contains("FUITE"), "message de B relayé à A : {text}");
    assert!(!text.contains(&b.machine.id.to_string()), "{text}");
}

/// Ressources du lot 5 dans B.
struct Lot5OfB {
    package: uuid::Uuid,
    version: uuid::Uuid,
    window: uuid::Uuid,
    deployment: uuid::Uuid,
}

impl Lot5OfB {
    async fn create(app: &TestApp, b: &Fleet) -> Self {
        let package = app
            .db
            .create_package(
                &b.scope,
                NewPackage {
                    name: "Paquet Bravo".into(),
                    description: "Description Bravo".into(),
                },
            )
            .await
            .expect("paquet B");
        let version = app
            .db
            .create_package_version(
                &b.scope,
                package.id,
                NewPackageVersion {
                    version: "9.9.9-bravo".into(),
                    kind: PackageKind::Msi,
                    install_args: vec!["BRAVO=1".into()],
                    success_exit_codes: Vec::new(),
                    timeout_secs: None,
                    winget_id: None,
                    winget_version: None,
                    winget_source: None,
                },
            )
            .await
            .expect("version B");
        app.db
            .attach_package_file(
                &b.scope,
                version.id,
                "bravo-setup.msi",
                StoredFile {
                    sha256: [0xb7; 32],
                    size: 1234,
                },
                1 << 30,
            )
            .await
            .expect("fichier B");
        let window = app
            .db
            .create_maintenance_window(
                &b.scope,
                NewMaintenanceWindow {
                    name: "Fenêtre Bravo".into(),
                    rule: WindowRule {
                        timezone: "Europe/Paris".into(),
                        days_mask: 0x7f,
                        start_minute: 22 * 60,
                        duration_minutes: 120,
                    },
                },
            )
            .await
            .expect("fenêtre B");
        let deployment = app
            .db
            .create_deployment(
                &b.scope,
                NewDeployment {
                    name: "Déploiement Bravo".into(),
                    payload: DeploymentPayload::Package(version.id),
                    targets: DeploymentTargets::Machines(vec![b.machine.id]),
                    start_at: None,
                    expires_at: None,
                    maintenance_window: Some(window.id),
                    max_concurrency: None,
                    max_attempts: None,
                    timeout_secs: None,
                },
                OffsetDateTime::now_utc(),
            )
            .await
            .expect("déploiement B");
        app.db
            .store_pending_updates(
                &b.scope,
                b.machine.id,
                &[rmm_protocol::package::WindowsUpdate {
                    update_id: "upd-bravo".into(),
                    revision: 1,
                    title: "Correctif Bravo".into(),
                    kb_article_ids: vec!["5049999".into()],
                    classification: None,
                    severity: None,
                    size_bytes: None,
                    is_downloaded: false,
                    reboot_required: false,
                }],
                OffsetDateTime::now_utc(),
            )
            .await
            .expect("correctifs B");
        Self {
            package: package.id.0,
            version: version.id.0,
            window: window.id.0,
            deployment: deployment.id.0,
        }
    }

    fn markers(&self) -> Vec<String> {
        vec![
            self.package.to_string(),
            self.version.to_string(),
            self.window.to_string(),
            self.deployment.to_string(),
            "Paquet Bravo".into(),
            "9.9.9-bravo".into(),
            "bravo-setup.msi".into(),
            "b7".repeat(32),
            "Fenêtre Bravo".into(),
            "Déploiement Bravo".into(),
            "upd-bravo".into(),
            "Correctif Bravo".into(),
        ]
    }

    async fn is_intact(&self, app: &TestApp, b: &Fleet) {
        let package = app
            .db
            .get_package(&b.scope, rmm_server_core::PackageId(self.package))
            .await
            .expect("paquet B");
        assert!(package.retired_at.is_none());
        assert_eq!(package.name, "Paquet Bravo");
        let version = app
            .db
            .get_package_version(&b.scope, rmm_server_core::PackageVersionId(self.version))
            .await
            .expect("version B");
        assert!(version.is_ready());
        app.db
            .get_maintenance_window(&b.scope, rmm_server_core::MaintenanceWindowId(self.window))
            .await
            .expect("fenêtre B");
        let deployment = app
            .db
            .get_deployment(&b.scope, rmm_protocol::ids::DeploymentId(self.deployment))
            .await
            .expect("déploiement B");
        assert!(deployment.status.is_active() && deployment.cancelled_at.is_none());
        let updates = app
            .db
            .pending_updates(&b.scope, b.machine.id)
            .await
            .expect("correctifs B");
        assert_eq!(updates.updates.len(), 1);
    }
}

async fn lot5_routes(probe: &mut Probe<'_>, a: &Fleet, b: &Fleet, lot5: &Lot5OfB) {
    let (pb, vb, wb, db) = (lot5.package, lot5.version, lot5.window, lot5.deployment);
    let (ma, mb, gb) = (a.machine.id, b.machine.id, b.group.id);

    // Paquets et versions.
    probe
        .list("/packages", "/packages?include_retired=true", &[])
        .await;
    probe
        .not_found(
            Method::GET,
            "/packages/{id}",
            &format!("/packages/{pb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PATCH,
            "/packages/{id}",
            &format!("/packages/{pb}"),
            Some(json!({ "name": "Volé" })),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/packages/{id}",
            &format!("/packages/{pb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/packages/{id}/versions",
            &format!("/packages/{pb}/versions"),
            Some(json!({ "version": "6.6.6", "kind": "winget", "winget_id": "Pirate.Pirate" })),
        )
        .await;
    probe
        .not_found(
            Method::GET,
            "/package-versions/{id}",
            &format!("/package-versions/{vb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PUT,
            "/package-versions/{id}",
            &format!("/package-versions/{vb}"),
            Some(json!({ "version": "6.6.6", "install_args": ["/pirate"] })),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/package-versions/{id}",
            &format!("/package-versions/{vb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PUT,
            "/package-versions/{id}/file",
            &format!("/package-versions/{vb}/file?file_name=pirate.msi"),
            None,
        )
        .await;
    let package_a = probe
        .hit(
            Method::POST,
            "/packages",
            "/packages",
            Some(json!({ "name": "Paquet Alpha" })),
        )
        .await;
    package_a.expect(StatusCode::CREATED);
    let pa = package_a.json()["id"].as_str().expect("id").to_owned();
    let version_a = probe
        .hit(
            Method::POST,
            "/packages/{id}/versions",
            &format!("/packages/{pa}/versions"),
            Some(json!({ "version": "24.08", "kind": "winget", "winget_id": "7zip.7zip" })),
        )
        .await;
    version_a.expect(StatusCode::CREATED);
    let va = version_a.json()["id"].as_str().expect("id").to_owned();

    // Fenêtres de maintenance.
    probe
        .list("/maintenance-windows", "/maintenance-windows", &[])
        .await;
    probe
        .not_found(
            Method::GET,
            "/maintenance-windows/{id}",
            &format!("/maintenance-windows/{wb}"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::PATCH,
            "/maintenance-windows/{id}",
            &format!("/maintenance-windows/{wb}"),
            Some(json!({ "start_time": "03:00" })),
        )
        .await;
    probe
        .not_found(
            Method::DELETE,
            "/maintenance-windows/{id}",
            &format!("/maintenance-windows/{wb}"),
            None,
        )
        .await;
    probe
        .hit(
            Method::POST,
            "/maintenance-windows",
            "/maintenance-windows",
            Some(json!({
                "name": "Fenêtre Alpha",
                "timezone": "Europe/Paris",
                "days": ["saturday"],
                "start_time": "08:00",
                "duration_minutes": 60
            })),
        )
        .await
        .expect(StatusCode::CREATED);

    // Déploiements : lecture, suivi, relance, annulation, et création à partir de ressources de B.
    probe.list("/deployments", "/deployments", &[]).await;
    for (method, template, suffix) in [
        (Method::GET, "/deployments/{id}", ""),
        (Method::GET, "/deployments/{id}/targets", "/targets"),
        (Method::GET, "/deployments/{id}/events", "/events"),
        (Method::POST, "/deployments/{id}/retry", "/retry"),
        (Method::POST, "/deployments/{id}/cancel", "/cancel"),
    ] {
        probe
            .not_found(
                method,
                template,
                &format!("/deployments/{db}{suffix}"),
                None,
            )
            .await;
    }
    let attempts = [
        json!({ "name": "x", "package_version_id": vb, "machine_ids": [ma] }),
        json!({ "name": "x", "package_version_id": va, "machine_ids": [mb] }),
        json!({ "name": "x", "package_version_id": va, "machine_ids": [ma, mb] }),
        json!({ "name": "x", "package_version_id": va, "group_id": gb }),
        json!({
            "name": "x",
            "package_version_id": va,
            "machine_ids": [ma],
            "maintenance_window_id": wb
        }),
    ];
    for body in attempts {
        probe
            .not_found(Method::POST, "/deployments", "/deployments", Some(body))
            .await;
    }
    for body in [
        json!({ "name": "x", "machine_ids": [mb] }),
        json!({ "name": "x", "group_id": gb }),
        json!({ "name": "x", "machine_ids": [ma], "maintenance_window_id": wb }),
    ] {
        probe
            .not_found(
                Method::POST,
                "/windows-update-deployments",
                "/windows-update-deployments",
                Some(body),
            )
            .await;
    }
    probe
        .hit(
            Method::POST,
            "/deployments",
            "/deployments",
            Some(json!({ "name": "Alpha", "package_version_id": va, "machine_ids": [ma] })),
        )
        .await
        .expect(StatusCode::CREATED);

    // Correctifs Windows de la machine de B.
    probe
        .not_found(
            Method::GET,
            "/machines/{id}/windows-updates",
            &format!("/machines/{mb}/windows-updates"),
            None,
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/machines/{id}/windows-updates/refresh",
            &format!("/machines/{mb}/windows-updates/refresh"),
            None,
        )
        .await;
    // (La session de terminal ouverte plus haut par le test lui-même a envoyé un `OpenChannel`.)
    assert!(
        probe.app.hub.sent_to(&b.agent()).iter().all(|m| !matches!(
            m,
            rmm_protocol::messages::ServerMessage::ListWindowsUpdates { .. }
                | rmm_protocol::messages::ServerMessage::InstallPackage(_)
                | rmm_protocol::messages::ServerMessage::InstallWindowsUpdates(_)
        )),
        "aucun ordre du lot 5 ne doit atteindre l'agent de B"
    );
}

/// Version publiée (portée système : aucun identifiant d'utilisateur de B dans le catalogue) et
/// campagne de B sur sa machine.
async fn agent_update_campaign_of_b(
    app: &TestApp,
    b: &Fleet,
) -> (UpdateCampaignId, String, uuid::Uuid) {
    let version = format!(
        "9.0.0-c3h.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let release = app
        .db
        .publish_agent_release(
            &OrgScope::system_for(b.org.clone(), "c3"),
            NewAgentRelease {
                version: version.clone(),
                os_family: OsFamily::Windows,
                arch: Arch::X86_64,
                kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
                file_name: "rmm-agent.exe".into(),
                notes: String::new(),
                update_signature: None,
            },
            StoredFile {
                sha256: [0xc4; 32],
                size: 10,
            },
        )
        .await
        .expect("version publiée");
    let campaign = app
        .db
        .create_agent_update_campaign(
            &b.scope,
            NewCampaign {
                name: "Campagne Bravo".into(),
                version: version.clone(),
                targets: CampaignTargets::Machines(vec![b.machine.id]),
                batch_size: None,
                failure_threshold_percent: None,
                rollback_after_secs: None,
                deadline_hours: None,
            },
        )
        .await
        .expect("campagne B");
    (campaign.id, version, release.id.0)
}

async fn agent_update_routes(
    probe: &mut Probe<'_>,
    b: &Fleet,
    campaign_b: UpdateCampaignId,
    version_b: &str,
    release_b: uuid::Uuid,
) {
    // Catalogue de l'instance : lisible, sans rien de B (les marqueurs le vérifient). Publier et
    // retirer sont réservés à l'administrateur de l'instance : 403 pour le propriétaire de A, même
    // sur la version qu'envoie la campagne de B (le retrait, de portée instance, la clorait).
    probe
        .hit(
            Method::GET,
            "/agent-releases",
            "/agent-releases?include_retired=true",
            None,
        )
        .await
        .expect(StatusCode::OK);
    probe
        .hit(
            Method::PUT,
            "/agent-releases",
            "/agent-releases?version=9.9.9&os_family=windows&arch=x86_64&file_name=a.exe",
            None,
        )
        .await
        .expect(StatusCode::FORBIDDEN);
    probe
        .hit(
            Method::DELETE,
            "/agent-releases/{id}",
            &format!("/agent-releases/{release_b}"),
            None,
        )
        .await
        .expect(StatusCode::FORBIDDEN);
    // Téléchargement d'un installeur (ADR 0015) : le catalogue est celui de l'instance, sans
    // organisation ; une version inconnue est introuvable, sans rien citer de B.
    probe
        .not_found(
            Method::GET,
            "/agent-releases/{id}/file",
            &format!("/agent-releases/{}/file", uuid::Uuid::new_v4()),
            None,
        )
        .await;
    // Lien sans compte de l'APK (lot 13) : version inconnue introuvable ; un secret inconnu
    // introuvable, sans rien citer de B.
    probe
        .not_found(
            Method::POST,
            "/agent-releases/{id}/download-links",
            &format!("/agent-releases/{}/download-links", uuid::Uuid::new_v4()),
            Some(json!({})),
        )
        .await;
    // Révocation d'un lien (#59) : le lien réel de B est introuvable pour A, et sert toujours.
    let apk = probe
        .app
        .db
        .publish_agent_release(
            &OrgScope::system_for(b.org.clone(), "c3"),
            NewAgentRelease {
                version: format!("{version_b}-apk"),
                os_family: OsFamily::Android,
                arch: Arch::Aarch64,
                kind: rmm_server_core::repo::agent_updates::ReleaseKind::Binary,
                file_name: "rmm-agent.apk".into(),
                notes: String::new(),
                update_signature: None,
            },
            StoredFile {
                sha256: [0xa5; 32],
                size: 10,
            },
        )
        .await
        .expect("APK publié");
    let (link_b, secret_b) = probe
        .app
        .db
        .create_agent_download_link(&b.scope, apk.id, time::Duration::hours(1), 10)
        .await
        .expect("lien de B");
    probe.markers.push(link_b.id.to_string());
    probe
        .not_found(
            Method::POST,
            "/agent-download-links/{id}/revoke",
            &format!("/agent-download-links/{}/revoke", link_b.id),
            None,
        )
        .await;
    probe
        .app
        .db
        .resolve_agent_download_link(secret_b.expose())
        .await
        .expect("lien de B toujours valable");
    // La version Android ne reste pas au catalogue : la migration 0018, annulée par les tests de
    // migrations, refuse une ligne `android`.
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await.expect("connexion");
    for statement in [
        "DELETE FROM rmm.agent_download_links WHERE release_id = $1",
        "DELETE FROM rmm.agent_releases WHERE id = $1",
    ] {
        sqlx::query(statement)
            .bind(apk.id.0)
            .execute(&pool)
            .await
            .expect("version Android retirée");
    }
    probe
        .not_found(
            Method::GET,
            "/agent-downloads/{token}",
            &format!("/agent-downloads/rmm_apk_{}", "B".repeat(43)),
            None,
        )
        .await;
    // Journal de l'instance (actions de compte, hors organisation) : réservé à l'administrateur
    // de l'instance, 403 pour le propriétaire de A.
    probe
        .hit(Method::GET, "/instance/audit", "/instance/audit", None)
        .await
        .expect(StatusCode::FORBIDDEN);
    // État de l'instance (agrégats de toutes les organisations) : administrateur de l'instance
    // seulement, 403 pour le propriétaire de A.
    probe
        .hit(Method::GET, "/instance/status", "/instance/status", None)
        .await
        .expect(StatusCode::FORBIDDEN);

    // Campagnes : celles de A seulement ; celle de B introuvable.
    probe
        .list("/agent-update-campaigns", "/agent-update-campaigns", &[])
        .await;
    for (method, template, suffix) in [
        (Method::GET, "/agent-update-campaigns/{id}", ""),
        (
            Method::POST,
            "/agent-update-campaigns/{id}/cancel",
            "/cancel",
        ),
    ] {
        probe
            .not_found(
                method,
                template,
                &format!("/agent-update-campaigns/{campaign_b}{suffix}"),
                None,
            )
            .await;
    }
    probe
        .not_found(
            Method::POST,
            "/agent-update-campaigns",
            "/agent-update-campaigns",
            Some(json!({
                "name": "pirate",
                "version": version_b,
                "machine_ids": [b.machine.id],
            })),
        )
        .await;
    probe
        .not_found(
            Method::POST,
            "/agent-update-campaigns",
            "/agent-update-campaigns",
            Some(json!({
                "name": "pirate",
                "version": version_b,
                "group_id": b.group.id,
            })),
        )
        .await;
    assert_eq!(
        probe
            .app
            .db
            .list_agent_update_campaigns(&b.scope, PageRequest::first(200))
            .await
            .expect("campagnes de B")
            .items
            .len(),
        1,
        "aucune campagne créée chez B"
    );
    assert!(
        probe
            .app
            .hub
            .sent_to(&b.agent())
            .iter()
            .all(|m| !matches!(m, rmm_protocol::messages::ServerMessage::UpdateAgent(_))),
        "aucune mise à jour ne doit atteindre l'agent de B"
    );
}
