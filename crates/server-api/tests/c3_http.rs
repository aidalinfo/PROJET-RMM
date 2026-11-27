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

mod common;

use std::collections::HashSet;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::*;
use http_body_util::BodyExt;
use rmm_protocol::command::{
    CommandFinished, CommandOutput, CommandStatus, ExecContext, OutputStream, Shell,
};
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::AgentMessage;
use rmm_server_core::AgentEvent;
use rmm_server_core::repo::commands::NewCommandJob;
use rmm_server_core::repo::enrollment::NewEnrollmentToken;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use rmm_server_core::repo::scripts::NewScript;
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
                script_id: None,
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![b.machine.id],
            },
        )
        .await
        .expect("exécution B")
        .job;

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
    probe
        .hit(
            Method::POST,
            "/scripts",
            "/scripts",
            Some(json!({ "name": "Script A", "shell": "powershell", "body": "Get-Date" })),
        )
        .await
        .expect(StatusCode::CREATED);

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
