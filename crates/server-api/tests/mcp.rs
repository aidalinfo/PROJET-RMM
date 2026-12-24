//! Serveur MCP (ADR 0018), au niveau HTTP : `POST /mcp` servi par `rmcp` derrière la couche
//! d'authentification, outils appelant les gestionnaires de l'API, réglage d'accès des agents IA.
//!
//! Comprend le test d'étanchéité C3 du MCP (`c3_mcp_…`), exécuté à chaque CI avec les autres tests
//! de ce crate (job `rust-db`).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_server_core::repo::ai_access::AiAccessSettings;
use rmm_server_core::repo::ai_actions::{
    AiActionOutcome, AiActionTargets, NewAiActionRequest, NewAiDesktopRequest,
};
use rmm_server_core::repo::commands::NewCommandJob;
use rmm_server_core::repo::deployments::{DeploymentPayload, DeploymentTargets, NewDeployment};
use rmm_server_core::repo::maintenance::{NewMaintenanceWindow, WindowRule};
use rmm_server_core::repo::packages::NewPackage;
use rmm_server_core::repo::scripts::NewScript;
use rmm_server_core::{OrgId, OrgRole, OrgScope, PageRequest, UserId};
use serde_json::{Value, json};
use time::OffsetDateTime;

/// Code d'un résultat d'outil en erreur (`isError`), ou `None` s'il a réussi.
fn tool_error(result: &Value) -> Option<String> {
    if result["isError"] != json!(true) {
        return None;
    }
    Some(
        result["structuredContent"]["error"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    )
}

#[track_caller]
fn expect_ok(result: &Value) -> &Value {
    assert_eq!(tool_error(result), None, "résultat en erreur : {result}");
    &result["structuredContent"]
}

/// Entrées d'audit de l'organisation : `(action, détails)`.
async fn audit_details(app: &TestApp, org: &OrgId) -> Vec<(String, Value)> {
    app.db
        .list_audit(
            &OrgScope::system_for(org.clone(), "test"),
            PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items
        .into_iter()
        .map(|entry| (entry.action, entry.details))
        .collect()
}

async fn enable_ai_actions(app: &TestApp, org: &OrgId) {
    app.db
        .set_ai_access_settings(
            &OrgScope::system_for(org.clone(), "test"),
            AiAccessSettings {
                enabled: true,
                actions_enabled: true,
                desktop_enabled: false,
            },
        )
        .await
        .expect("actions des agents IA activées");
}

async fn enable_ai_access(app: &TestApp, org: &OrgId) {
    app.db
        .set_ai_access(&OrgScope::system_for(org.clone(), "test"), true)
        .await
        .expect("accès IA activé");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_reglage_d_acces_des_agents_ia_se_lit_et_se_change_par_l_api() {
    let app = app().await;
    let org = random_org();
    let admin = app.token(&org, &random_user(), "admin");
    let technician = app.token(&org, &random_user(), "technician");
    let viewer = app.token(&org, &random_user(), "viewer");

    // Désactivé par défaut.
    let read = app.get("/ai-access", &viewer).await;
    read.expect(StatusCode::OK);
    assert_eq!(
        read.json(),
        json!({ "enabled": false, "actions_enabled": false, "desktop_enabled": false })
    );

    // Un technicien ne le change pas (refus audité).
    let refused = app
        .call(
            Method::PUT,
            "/ai-access",
            &technician,
            Some(json!({ "enabled": true })),
        )
        .await;
    refused.expect(StatusCode::FORBIDDEN);
    assert_eq!(refused.code(), "forbidden");

    // Un admin l'active ; tout membre le lit.
    let changed = app
        .call(
            Method::PUT,
            "/ai-access",
            &admin,
            Some(json!({ "enabled": true })),
        )
        .await;
    changed.expect(StatusCode::OK);
    let enabled_only =
        json!({ "enabled": true, "actions_enabled": false, "desktop_enabled": false });
    assert_eq!(changed.json(), enabled_only);
    let read = app.get("/ai-access", &viewer).await;
    assert_eq!(read.json(), enabled_only);
    // Les actions exigent la lecture : incohérent, refusé.
    let incoherent = app
        .call(
            Method::PUT,
            "/ai-access",
            &admin,
            Some(json!({ "enabled": false, "actions_enabled": true })),
        )
        .await;
    incoherent.expect(StatusCode::BAD_REQUEST);
    // Actions activées, puis lecture coupée sans les nommer : tout est coupé.
    let actions = app
        .call(
            Method::PUT,
            "/ai-access",
            &admin,
            Some(json!({ "enabled": true, "actions_enabled": true })),
        )
        .await;
    actions.expect(StatusCode::OK);
    assert_eq!(actions.json()["actions_enabled"], true);
    let off = app
        .call(
            Method::PUT,
            "/ai-access",
            &admin,
            Some(json!({ "enabled": false })),
        )
        .await;
    off.expect(StatusCode::OK);
    assert_eq!(
        off.json(),
        json!({ "enabled": false, "actions_enabled": false, "desktop_enabled": false })
    );
    app.call(
        Method::PUT,
        "/ai-access",
        &admin,
        Some(json!({ "enabled": true })),
    )
    .await
    .expect(StatusCode::OK);
    let invalid = app
        .call(
            Method::PUT,
            "/ai-access",
            &admin,
            Some(json!({ "enabled": "oui" })),
        )
        .await;
    assert_eq!(invalid.status.as_u16() / 100, 4, "{}", invalid.text());

    let audit = audit_details(&app, &org).await;
    assert!(
        audit
            .iter()
            .any(|(action, details)| action == "ai_access.update"
                && details["enabled"] == json!(true)
                && details["previous"] == json!(false)),
        "{audit:?}"
    );
    assert!(audit.iter().any(|(action, _)| action == "authz.denied"));
    // Les entrées de la console ne portent pas d'origine MCP.
    assert!(
        audit
            .iter()
            .all(|(_, details)| details.get("via").is_none())
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_jeton_mcp_valide_la_reponse_est_401_avec_la_decouverte_oauth() {
    let app = app().await;
    let org = random_org();
    enable_ai_access(&app, &org).await;
    let discover = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} });

    let without = app.mcp_raw(ip(PEER), None, &[], &discover).await;
    without.expect(StatusCode::UNAUTHORIZED);
    let challenge = without
        .headers
        .get("www-authenticate")
        .and_then(|value| value.to_str().ok())
        .expect("WWW-Authenticate");
    assert_eq!(
        challenge,
        format!("Bearer resource_metadata=\"{MCP_METADATA}\"")
    );

    // Jeton de l'API de la console (aud = rmm-server) : refusé sur /mcp.
    let console = app.token(&org, &random_user(), "owner");
    app.mcp_raw(ip(PEER), Some(&console), &[], &discover)
        .await
        .expect(StatusCode::UNAUTHORIZED);
    // Jeton MCP signé d'une autre audience ou expiré : refusé.
    let mut expired = TestApp::mcp_payload(&random_user(), &[(&org, "owner")]);
    expired["exp"] = json!(OffsetDateTime::now_utc().unix_timestamp() - 120);
    app.mcp_raw(ip(PEER), Some(&app.mcp_sign(&expired)), &[], &discover)
        .await
        .expect(StatusCode::UNAUTHORIZED);
    // Jeton MCP sans `typ: at+jwt` (RFC 9068) : refusé, même signé et d'audience correcte.
    let untyped = app.sign(&TestApp::mcp_payload(&random_user(), &[(&org, "owner")]));
    app.mcp_raw(ip(PEER), Some(&untyped), &[], &discover)
        .await
        .expect(StatusCode::UNAUTHORIZED);
    // Jeton MCP présenté à l'API de la console : refusé.
    let mcp = app.mcp_token(&random_user(), &[(&org, "owner")]);
    app.get("/me", &mcp).await.expect(StatusCode::UNAUTHORIZED);
    // Et le jeton MCP passe sur /mcp.
    app.mcp_request(Some(&mcp), "tools/list", json!({}))
        .await
        .expect(StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn decouverte_sans_etat_et_initialisation_des_clients_d_avant() {
    let app = app().await;
    let org = random_org();
    let token = app.mcp_token(&random_user(), &[(&org, "viewer")]);

    let discover = app
        .mcp_request(Some(&token), "server/discover", json!({}))
        .await;
    discover.expect(StatusCode::OK);
    let result = discover.json()["result"].clone();
    assert!(
        result["supportedVersions"]
            .as_array()
            .expect("versions")
            .contains(&json!(MCP_VERSION)),
        "{result}"
    );
    let capabilities = &result["capabilities"];
    assert!(capabilities.get("tools").is_some(), "{result}");
    assert!(capabilities.get("resources").is_some(), "{result}");
    assert!(
        capabilities["extensions"]
            .get("io.modelcontextprotocol/skills")
            .is_some(),
        "{result}"
    );
    assert!(
        result["instructions"]
            .as_str()
            .is_some_and(|text| text.contains("skill://rmm/SKILL.md"))
    );
    assert!(discover.headers.get("mcp-session-id").is_none());

    // Ère `initialize` (2025-06-18) : réponse sans session.
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "ancien-client", "version": "1.0.0" }
        }
    });
    let resp = app.mcp_raw(ip(PEER), Some(&token), &[], &initialize).await;
    resp.expect(StatusCode::OK);
    let result = resp.json()["result"].clone();
    assert_eq!(result["protocolVersion"], "2025-06-18", "{result}");
    assert_eq!(result["serverInfo"]["name"], "rmm");
    assert!(resp.headers.get("mcp-session-id").is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_outils_et_le_skill_sont_servis() {
    let app = app().await;
    let org = random_org();
    let token = app.mcp_token(&random_user(), &[(&org, "viewer")]);

    let tools = app.mcp_request(Some(&token), "tools/list", json!({})).await;
    tools.expect(StatusCode::OK);
    let tools = tools.json()["result"]["tools"].clone();
    let names: Vec<&str> = tools
        .as_array()
        .expect("outils")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(names.len(), 35, "{names:?}");
    for name in [
        "orgs_list",
        "machines_list",
        "machine_event_log",
        "skill_read",
    ] {
        assert!(names.contains(&name), "{name}");
    }

    let skills = app
        .mcp_request(Some(&token), "skills/list", json!({}))
        .await;
    skills.expect(StatusCode::OK);
    let skills = skills.json()["result"].clone();
    assert_eq!(
        skills["skills"][0]["uri"], "skill://rmm/SKILL.md",
        "{skills}"
    );
    let digest = skills["skills"][0]["resources"][0]["digest"]
        .as_str()
        .expect("empreinte")
        .to_owned();
    assert!(digest.starts_with("sha256:"));

    let skill = app
        .mcp_request(
            Some(&token),
            "skills/get",
            json!({ "uri": "skill://rmm/SKILL.md" }),
        )
        .await;
    skill.expect(StatusCode::OK);
    assert_eq!(
        skill.json()["result"]["skill"]["frontmatter"]["name"],
        "rmm"
    );

    let read = app
        .mcp_request(
            Some(&token),
            "resources/read",
            json!({ "uri": "skill://rmm/SKILL.md" }),
        )
        .await;
    read.expect(StatusCode::OK);
    let contents = read.json()["result"]["contents"][0].clone();
    assert_eq!(contents["mimeType"], "text/markdown");
    assert!(
        contents["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("---\nname: rmm\n"))
    );
    let unknown = app
        .mcp_request(
            Some(&token),
            "resources/read",
            json!({ "uri": "skill://rmm/../../etc/passwd" }),
        )
        .await;
    assert!(unknown.json().get("error").is_some(), "{}", unknown.text());

    // Repli pour les clients sans l'extension : même fichier, même empreinte.
    let fallback = app.mcp_tool(&token, "skill_read", json!({})).await;
    let fallback = expect_ok(&fallback);
    assert_eq!(fallback["digest"], json!(digest));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_outil_lit_le_parc_de_l_organisation_et_respecte_le_reglage_et_le_role() {
    let app = app().await;
    let a = fleet(&app, "PC-MCP-A").await;
    let other = random_org();
    let user = random_user();

    // Accès des agents IA désactivé (défaut) : refusé, et audité avec l'origine MCP.
    let token = app.mcp_token(&user, &[(&a.org, "viewer")]);
    let refused = app.mcp_tool(&token, "machines_list", json!({})).await;
    assert_eq!(tool_error(&refused).as_deref(), Some("ai_access_disabled"));
    let audit = audit_details(&app, &a.org).await;
    let denied = audit
        .iter()
        .find(|(action, _)| action == "mcp.denied")
        .map(|(_, details)| details.clone())
        .expect("refus audité");
    assert_eq!(denied["via"], "mcp");
    assert_eq!(denied["client_id"], MCP_CLIENT);
    assert_eq!(denied["reason"], "ai_access_disabled");

    // Activé : l'outil rend les machines de l'organisation, au format de l'API.
    enable_ai_access(&app, &a.org).await;
    let listed = app.mcp_tool(&token, "machines_list", json!({})).await;
    let listed = expect_ok(&listed);
    let ids: Vec<&str> = listed["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|machine| machine["id"].as_str())
        .collect();
    assert_eq!(ids, [a.machine.id.to_string()]);
    let machine = app
        .mcp_tool(
            &token,
            "machine_get",
            json!({ "id": a.machine.id.to_string() }),
        )
        .await;
    assert_eq!(expect_ok(&machine)["hostname"], "PC-MCP-A");
    // Le journal Security (ou son canal, ou ForwardedEvents) n'est jamais lu par le MCP, même par
    // un propriétaire.
    let owner = app.mcp_token(&user, &[(&a.org, "owner")]);
    for args in [
        json!({ "id": a.machine.id.to_string(), "log": "security" }),
        json!({ "id": a.machine.id.to_string(), "log": "channel", "channel": " Security " }),
        json!({ "id": a.machine.id.to_string(), "log": "channel", "channel": "ForwardedEvents" }),
    ] {
        let refused = app
            .mcp_tool(&owner, "machine_event_log", args.clone())
            .await;
        assert_eq!(tool_error(&refused).as_deref(), Some("forbidden"), "{args}");
        assert!(
            refused["structuredContent"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("Security")),
            "{refused}"
        );
    }
    assert!(
        !audit_details(&app, &a.org)
            .await
            .iter()
            .any(|(action, _)| action == "eventlog.security.read"),
        "aucune lecture du journal Security ne doit avoir eu lieu"
    );
    let bad_id = app
        .mcp_tool(&token, "machine_get", json!({ "id": "pas-un-uuid" }))
        .await;
    assert_eq!(tool_error(&bad_id).as_deref(), Some("invalid"));
    let bad_args = app
        .mcp_tool(&token, "machines_list", json!({ "limit": "beaucoup" }))
        .await;
    assert_eq!(tool_error(&bad_args).as_deref(), Some("invalid"));

    // orgs_list : organisations du jeton, rôle, capacités, réglage relu en base.
    let orgs = app.mcp_tool(&token, "orgs_list", json!({})).await;
    let orgs = expect_ok(&orgs);
    assert_eq!(orgs["items"][0]["id"], a.org.as_str());
    assert_eq!(orgs["items"][0]["aiAccess"], true);
    assert!(
        orgs["items"][0]["capabilities"]
            .as_array()
            .expect("capacités")
            .contains(&json!("view_machines"))
    );

    // Rôle sans la capacité de la route (viewer : ni audit ni scripts) : refus audité.
    let audit_refused = app.mcp_tool(&token, "audit_list", json!({})).await;
    assert_eq!(tool_error(&audit_refused).as_deref(), Some("forbidden"));
    let scripts_refused = app.mcp_tool(&token, "scripts_list", json!({})).await;
    assert_eq!(tool_error(&scripts_refused).as_deref(), Some("forbidden"));
    let audit = audit_details(&app, &a.org).await;
    assert!(
        audit
            .iter()
            .any(|(action, details)| action == "authz.denied"
                && details["via"] == "mcp"
                && details["client_id"] == MCP_CLIENT),
        "{audit:?}"
    );

    // Plusieurs organisations sans `org` : refus explicite qui les liste.
    let two = app.mcp_token(&user, &[(&a.org, "viewer"), (&other, "owner")]);
    let ambiguous = app.mcp_tool(&two, "machines_list", json!({})).await;
    assert_eq!(tool_error(&ambiguous).as_deref(), Some("org_required"));
    assert_eq!(
        ambiguous["structuredContent"]["orgs"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let chosen = app
        .mcp_tool(&two, "machines_list", json!({ "org": a.org.as_str() }))
        .await;
    expect_ok(&chosen);

    // Désactivé APRÈS l'émission du jeton : l'appel suivant est refusé.
    app.db
        .set_ai_access(&a.scope, false)
        .await
        .expect("accès IA désactivé");
    let after = app.mcp_tool(&token, "machines_list", json!({})).await;
    assert_eq!(tool_error(&after).as_deref(), Some("ai_access_disabled"));

    // Un outil inconnu est une erreur de protocole.
    let unknown = app
        .mcp_request(
            Some(&token),
            "tools/call",
            json!({ "name": "machine_delete", "arguments": {} }),
        )
        .await;
    assert!(unknown.json().get("error").is_some(), "{}", unknown.text());
}

/// L'IP du client n'est filtrée ni par la liste de l'organisation (décision du commanditaire,
/// ADR 0018), alors que l'API de la console la refuse.
/// #294 : l'argument `id` d'un outil de liste n'entre pas dans `mcp.tool_call`, même long ou porteur
/// d'un caractère NUL ; un outil à paramètre de chemin y inscrit l'UUID analysé. Un corps au-delà
/// de la borne du serveur MCP reçoit 413.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_id_d_un_outil_de_liste_n_entre_pas_dans_le_journal() {
    let app = app().await;
    let a = fleet(&app, "PC-MCP-ID").await;
    enable_ai_access(&app, &a.org).await;
    let user = random_user();
    let token = app.mcp_token(&user, &[(&a.org, "viewer")]);

    let marker = "texte-libre-dans-le-journal";
    let long = format!("{marker}{}", "x".repeat(256 * 1024));
    let calls = [
        ("machines_list", json!({ "q": "PC", "id": marker })),
        ("groups_list", json!({ "id": long })),
        (
            "deployments_list",
            json!({ "id": format!("{marker}\u{0}b") }),
        ),
    ];
    for (tool, args) in &calls {
        expect_ok(&app.mcp_tool(&token, tool, args.clone()).await);
    }
    let machine = app
        .mcp_tool(
            &token,
            "machine_get",
            json!({ "id": a.machine.id.to_string().to_uppercase() }),
        )
        .await;
    expect_ok(&machine);

    let audit = audit_details(&app, &a.org).await;
    let tool_calls: Vec<&Value> = audit
        .iter()
        .filter(|(action, _)| action == "mcp.tool_call")
        .map(|(_, details)| details)
        .collect();
    for (tool, _) in &calls {
        let entry = tool_calls
            .iter()
            .find(|details| details["tool"] == *tool)
            .unwrap_or_else(|| panic!("mcp.tool_call de {tool} : {tool_calls:?}"));
        assert_eq!(entry["status"], "ok");
        assert!(entry.get("id").is_none(), "{tool} : {entry}");
    }
    assert!(
        !tool_calls
            .iter()
            .any(|details| details.to_string().contains(marker)),
        "aucun texte libre dans mcp.tool_call"
    );
    let get = tool_calls
        .iter()
        .find(|details| details["tool"] == "machine_get")
        .expect("mcp.tool_call de machine_get");
    assert_eq!(get["machine_id"], a.machine.id.to_string());

    // Au-delà de la borne du corps : 413, avant tout appel d'outil.
    let oversized = "x".repeat(rmm_server_api::mcp::MAX_REQUEST_BODY_BYTES + 1);
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "machines_list", "arguments": { "q": oversized } },
    });
    let headers = [
        ("mcp-protocol-version", MCP_VERSION),
        ("mcp-method", "tools/call"),
        ("mcp-name", "machines_list"),
    ];
    app.mcp_raw(ip(PEER), Some(&token), &headers, &body)
        .await
        .expect(StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_liste_d_ip_de_l_organisation_ne_s_applique_pas_au_mcp() {
    let app = app().await;
    let a = fleet(&app, "PC-MCP-IP").await;
    enable_ai_access(&app, &a.org).await;
    app.db
        .add_ip_entry(
            &a.scope,
            rmm_server_core::repo::ip_allowlist::NewIpEntry {
                cidr: "198.51.100.0/24".into(),
                label: "bureau".into(),
                expires_at: None,
            },
        )
        .await
        .expect("liste d'IP");
    let user = random_user();
    let console = app.token(&a.org, &user, "owner");
    app.call_from(ip(PEER), &[], Method::GET, "/me", Some(&console), None)
        .await
        .expect(StatusCode::FORBIDDEN);
    let token = app.mcp_token(&user, &[(&a.org, "owner")]);
    let listed = app.mcp_tool(&token, "machines_list", json!({})).await;
    expect_ok(&listed);
}

/// C3 du serveur MCP : un jeton qui n'ouvre que A ne lit rien de B, ni en nommant B, ni par
/// l'identifiant d'une ressource de B. B a une ressource de chaque type que lisent les outils
/// (machine, inventaire et logiciel, correctif en attente, script, exécution, paquet, fenêtre de
/// maintenance, déploiement, audit) ; le test échoue si un outil du catalogue (hors `orgs_list` et
/// `skill_read`) n'y est pas éprouvé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn c3_mcp_un_jeton_de_a_n_atteint_aucune_ressource_de_b() {
    let app = app().await;
    let a = fleet(&app, "PC-ALPHA-MCP").await;
    let b = fleet(&app, "PC-BRAVO-MCP").await;
    enable_ai_access(&app, &a.org).await;
    enable_ai_access(&app, &b.org).await;

    // --- Une ressource de chaque type dans B.
    app.db
        .store_inventory(
            &b.scope,
            b.machine.id,
            &inventory("PC-BRAVO-MCP", &[("Logiciel Bravo MCP", "4.2.0-bravo")]),
        )
        .await
        .expect("inventaire B");
    app.db
        .store_pending_updates(
            &b.scope,
            b.machine.id,
            &[rmm_protocol::package::WindowsUpdate {
                update_id: "upd-bravo-mcp".into(),
                revision: 1,
                title: "Correctif Bravo MCP".into(),
                kb_article_ids: vec!["5049998".into()],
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
    let script_b = app
        .db
        .create_script(
            &b.scope,
            NewScript {
                name: "Script Bravo MCP".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Get-Date".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script B");
    let job_b = app
        .db
        .create_command_job(
            &b.scope,
            NewCommandJob {
                shell: Shell::PowerShell,
                context: ExecContext::System,
                script: "Get-Date".into(),
                parameters: Vec::new(),
                script_id: Some(script_b.id),
                timeout_secs: 60,
                max_output_bytes: 1024,
                machines: vec![b.machine.id],
            },
        )
        .await
        .expect("exécution B")
        .job;
    let package_b = app
        .db
        .create_package(
            &b.scope,
            NewPackage {
                name: "Paquet Bravo MCP".into(),
                description: String::new(),
            },
        )
        .await
        .expect("paquet B");
    let window_b = app
        .db
        .create_maintenance_window(
            &b.scope,
            NewMaintenanceWindow {
                name: "Fenêtre Bravo MCP".into(),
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
    let deployment_b = app
        .db
        .create_deployment(
            &b.scope,
            NewDeployment {
                name: "Déploiement Bravo MCP".into(),
                payload: DeploymentPayload::WindowsUpdates(Vec::new()),
                targets: DeploymentTargets::Machines(vec![b.machine.id]),
                start_at: None,
                expires_at: None,
                maintenance_window: Some(window_b.id),
                max_concurrency: None,
                max_attempts: None,
                timeout_secs: None,
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("déploiement B");

    // Demandes de B proposées par la même personne et le même client OAuth que le jeton de A : la
    // lecture d'une demande par l'agent filtre aussi les deux, seul le filtre d'organisation doit
    // donc l'arrêter.
    let user = random_user();
    let same_person_in_b = OrgScope::from_verified_claims(
        b.org.clone(),
        UserId::new(user.clone()).expect("personne"),
        OrgRole::Owner,
    );
    let request_b = app
        .db
        .create_ai_action_request(
            &same_person_in_b,
            NewAiActionRequest {
                client_id: MCP_CLIENT.into(),
                reason: "Justification Bravo MCP".into(),
                shell: Shell::PowerShell,
                context: ExecContext::System,
                timeout_secs: 60,
                script_id: None,
                script_body: "Script-Bravo-MCP".into(),
                parameters: Vec::new(),
                targets: AiActionTargets::Machines(vec![b.machine.id]),
            },
        )
        .await
        .expect("demande B");
    // Une session de dépannage visuel ouverte dans B, pour les outils `desktop_*`.
    let session_b = app
        .db
        .create_ai_desktop_request(
            &same_person_in_b,
            NewAiDesktopRequest {
                client_id: MCP_CLIENT.into(),
                reason: "Justification Bravo MCP, écran".into(),
                machine: b.machine.id,
                duration_minutes: 15,
            },
        )
        .await
        .expect("demande de session B")
        .id;
    app.db
        .reserve_ai_action_request(&same_person_in_b, session_b)
        .await
        .expect("réservation de la session");
    app.db
        .finish_ai_action_request(
            &same_person_in_b,
            session_b,
            AiActionOutcome::SessionOpened {
                session_id: uuid::Uuid::new_v4(),
            },
        )
        .await
        .expect("session de B ouverte");
    // A ouvre aussi les actions : les outils d'action vont jusqu'à la couche d'accès aux données.
    enable_ai_actions(&app, &a.org).await;

    let token = app.mcp_actions_token(&user, &[(&a.org, "owner")]);
    let markers = [
        request_b.id.to_string(),
        session_b.to_string(),
        "Justification Bravo MCP".to_owned(),
        "Script-Bravo-MCP".to_owned(),
        b.org.as_str().to_owned(),
        b.machine.id.to_string(),
        b.machine.hostname.clone(),
        b.group.id.to_string(),
        b.group.name.clone(),
        "Logiciel Bravo MCP".to_owned(),
        "4.2.0-bravo".to_owned(),
        "upd-bravo-mcp".to_owned(),
        "Correctif Bravo MCP".to_owned(),
        script_b.id.to_string(),
        "Script Bravo MCP".to_owned(),
        job_b.id.to_string(),
        package_b.id.to_string(),
        "Paquet Bravo MCP".to_owned(),
        window_b.id.to_string(),
        "Fenêtre Bravo MCP".to_owned(),
        deployment_b.id.to_string(),
        "Déploiement Bravo MCP".to_owned(),
    ];
    let mut exercised = std::collections::BTreeSet::new();
    let mut call = async |tool: &'static str, args: Value| {
        exercised.insert(tool);
        let result = app.mcp_tool(&token, tool, args).await;
        let text = result.to_string();
        for marker in &markers {
            assert!(
                !text.contains(marker.as_str()),
                "{tool} : la réponse cite {marker} de B : {text}"
            );
        }
        result
    };

    // Nommer B : refusé, quel que soit l'outil.
    for tool in [
        "machines_list",
        "groups_list",
        "audit_list",
        "deployments_list",
    ] {
        let result = call(tool, json!({ "org": b.org.as_str() })).await;
        assert_eq!(
            tool_error(&result).as_deref(),
            Some("org_not_allowed"),
            "{tool}"
        );
    }

    // Identifiant d'une ressource de B, dans A : introuvable.
    let mb = b.machine.id.to_string();
    let by_id: [(&'static str, Value); 10] = [
        ("machine_get", json!({ "id": mb })),
        ("machine_inventory", json!({ "id": mb })),
        ("machine_software", json!({ "id": mb })),
        ("machine_windows_updates", json!({ "id": mb })),
        ("machine_event_log", json!({ "id": mb, "log": "system" })),
        ("script_get", json!({ "id": script_b.id.to_string() })),
        ("execution_get", json!({ "id": job_b.id.to_string() })),
        ("execution_results", json!({ "id": job_b.id.to_string() })),
        (
            "deployment_get",
            json!({ "id": deployment_b.id.to_string() }),
        ),
        (
            "deployment_targets",
            json!({ "id": deployment_b.id.to_string() }),
        ),
    ];
    for (tool, args) in by_id {
        let result = call(tool, args).await;
        assert_eq!(tool_error(&result).as_deref(), Some("not_found"), "{tool}");
    }

    // Outils d'action : rien de B ne se lit, ne se retire, ne s'interrompt ni ne se vise.
    let ma = a.machine.id.to_string();
    let action_by_id: [(&'static str, Value); 6] = [
        ("action_get", json!({ "id": request_b.id.to_string() })),
        ("action_cancel", json!({ "id": request_b.id.to_string() })),
        ("execution_cancel", json!({ "id": job_b.id.to_string() })),
        (
            "execution_propose",
            json!({ "machine_ids": [mb], "context": "system", "shell": "powershell",
                    "script": "Get-Date", "timeout_secs": 60, "reason": "viser B" }),
        ),
        (
            "execution_propose",
            json!({ "group_id": b.group.id.to_string(), "context": "system",
                    "shell": "powershell", "script": "Get-Date", "timeout_secs": 60,
                    "reason": "viser le groupe de B" }),
        ),
        (
            "execution_propose",
            json!({ "machine_ids": [ma], "context": "system",
                    "script_id": script_b.id.to_string(), "timeout_secs": 60,
                    "reason": "script de B" }),
        ),
    ];
    for (tool, args) in action_by_id {
        let result = call(tool, args).await;
        assert_eq!(tool_error(&result).as_deref(), Some("not_found"), "{tool}");
    }

    // Dépannage visuel (lot B) : A l'ouvre aussi ; aucune machine ni demande de B n'est atteinte.
    app.db
        .set_ai_access_settings(
            &OrgScope::system_for(a.org.clone(), "test"),
            rmm_server_core::repo::ai_access::AiAccessSettings {
                enabled: true,
                actions_enabled: true,
                desktop_enabled: true,
            },
        )
        .await
        .expect("dépannage visuel de A");
    let rb = session_b.to_string();
    let desktop_by_id: [(&'static str, Value); 9] = [
        (
            "desktop_session_propose",
            json!({ "machine_id": mb, "reason": "voir l'écran de B" }),
        ),
        ("desktop_screenshot", json!({ "id": rb })),
        ("desktop_click", json!({ "id": rb, "x": 1, "y": 1 })),
        ("desktop_move", json!({ "id": rb, "x": 1, "y": 1 })),
        (
            "desktop_scroll",
            json!({ "id": rb, "x": 1, "y": 1, "dy": 1 }),
        ),
        ("desktop_type", json!({ "id": rb, "text": "a" })),
        ("desktop_key", json!({ "id": rb, "keys": "enter" })),
        ("desktop_select_screen", json!({ "id": rb, "screen": null })),
        ("desktop_session_end", json!({ "id": rb })),
    ];
    for (tool, args) in desktop_by_id {
        let result = call(tool, args).await;
        assert_eq!(tool_error(&result).as_deref(), Some("not_found"), "{tool}");
    }
    let listed = call("actions_list", json!({})).await;
    assert!(
        expect_ok(&listed)["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    let intact = app
        .db
        .get_ai_action_request(&b.scope, request_b.id)
        .await
        .expect("demande B");
    assert_eq!(
        intact.status,
        rmm_server_core::repo::ai_actions::AiActionStatus::Pending
    );
    let intact = app
        .db
        .get_ai_action_request(&b.scope, session_b)
        .await
        .expect("session B");
    assert_eq!(
        intact.status,
        rmm_server_core::repo::ai_actions::AiActionStatus::Approved
    );
    assert!(intact.session_closed_at.is_none());

    // Listes et recherches de A : rien de B (marqueurs vérifiés par `call`).
    for (tool, args) in [
        ("machines_list", json!({ "include_disabled": true })),
        ("groups_list", json!({})),
        ("scripts_list", json!({})),
        ("executions_list", json!({})),
        // Filtre sur une machine de B : liste vide, jamais les exécutions de B.
        ("executions_list", json!({ "machine_id": mb })),
        ("deployments_list", json!({})),
        ("maintenance_windows_list", json!({})),
        ("packages_list", json!({ "include_retired": true })),
        ("audit_list", json!({ "limit": 200 })),
        ("software_search", json!({ "name": "Logiciel Bravo MCP" })),
        (
            "software_search",
            json!({ "name": "bravo", "partial": true }),
        ),
        (
            "software_search",
            json!({ "name": "Logiciel", "partial": true }),
        ),
    ] {
        let result = call(tool, args).await;
        let content = expect_ok(&result);
        if let Some(items) = content["items"].as_array()
            && (tool == "executions_list" || tool == "software_search")
        {
            assert!(items.is_empty(), "{tool} : {content}");
        }
    }

    // Chaque outil du catalogue qui lit une ressource d'organisation a été éprouvé.
    let listed = app.mcp_request(Some(&token), "tools/list", json!({})).await;
    let catalog: std::collections::BTreeSet<String> = listed.json()["result"]["tools"]
        .as_array()
        .expect("outils")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| !matches!(*name, "orgs_list" | "skill_read"))
        .map(str::to_owned)
        .collect();
    let exercised: std::collections::BTreeSet<String> =
        exercised.into_iter().map(str::to_owned).collect();
    assert_eq!(
        exercised, catalog,
        "chaque outil du catalogue doit être éprouvé par le C3 du MCP"
    );

    // orgs_list ne cite que A.
    let orgs = app.mcp_tool(&token, "orgs_list", json!({})).await;
    assert!(!orgs.to_string().contains(b.org.as_str()));

    // B présente dans le jeton mais réglage désactivé : refusée.
    app.db
        .set_ai_access(&b.scope, false)
        .await
        .expect("accès IA de B désactivé");
    let both = app.mcp_token(&user, &[(&a.org, "owner"), (&b.org, "owner")]);
    let result = app
        .mcp_tool(&both, "machines_list", json!({ "org": b.org.as_str() }))
        .await;
    assert_eq!(tool_error(&result).as_deref(), Some("ai_access_disabled"));
}

/// Actions des agents IA (ADR 0022) : l'agent propose, rien ne s'exécute sans la validation de la
/// personne dans la console ; portée `rmm:actions`, réglage, rôle et propriété de la demande
/// vérifiés ; chaque appel d'outil est inscrit au journal sans ses arguments.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_agent_propose_et_seule_la_personne_valide_dans_la_console() {
    let app = app().await;
    let a = fleet(&app, "PC-COMPTA-02").await;
    enable_ai_access(&app, &a.org).await;
    let user = random_user();
    let machine = a.machine.id.to_string();
    let propose_args = json!({
        "machine_ids": [machine],
        "context": "system",
        "shell": "powershell",
        "script": "Restart-Service Spooler -Force",
        "timeout_secs": 60,
        "reason": "Le spouleur est planté sur PC-COMPTA-02",
    });

    // Lecture seule activée, actions coupées : refus explicite.
    let token = app.mcp_actions_token(&user, &[(&a.org, "technician")]);
    let refused = app
        .mcp_tool(&token, "execution_propose", propose_args.clone())
        .await;
    assert_eq!(tool_error(&refused).as_deref(), Some("ai_actions_disabled"));
    enable_ai_actions(&app, &a.org).await;

    // Sans la portée rmm:actions : les outils qui créent ou retirent sont refusés, la lecture non.
    let read_only = app.mcp_token(&user, &[(&a.org, "technician")]);
    for (tool, args) in [
        ("execution_propose", propose_args.clone()),
        (
            "action_cancel",
            json!({ "id": uuid::Uuid::new_v4().to_string() }),
        ),
        (
            "execution_cancel",
            json!({ "id": uuid::Uuid::new_v4().to_string() }),
        ),
    ] {
        let result = app.mcp_tool(&read_only, tool, args).await;
        assert_eq!(
            tool_error(&result).as_deref(),
            Some("insufficient_scope"),
            "{tool}"
        );
        assert_eq!(result["structuredContent"]["required_scope"], "rmm:actions");
    }
    expect_ok(&app.mcp_tool(&read_only, "actions_list", json!({})).await);
    expect_ok(&app.mcp_tool(&read_only, "machines_list", json!({})).await);

    // Un viewer ne propose rien.
    let viewer = app.mcp_actions_token(&random_user(), &[(&a.org, "viewer")]);
    let refused = app
        .mcp_tool(&viewer, "execution_propose", propose_args.clone())
        .await;
    assert_eq!(tool_error(&refused).as_deref(), Some("forbidden"));

    // Proposition : demande en attente, lien de validation, AUCUNE exécution.
    let proposed = app
        .mcp_tool(&token, "execution_propose", propose_args.clone())
        .await;
    let proposed = expect_ok(&proposed).clone();
    let id = proposed["request_id"]
        .as_str()
        .expect("request_id")
        .to_owned();
    assert_eq!(proposed["status"], "pending");
    assert_eq!(
        proposed["approval_url"],
        format!(
            "https://console.rmm.test/ai-actions/{id}?org={}",
            a.org.as_str()
        )
    );
    assert_eq!(proposed["machines"][0]["hostname"], "PC-COMPTA-02");
    assert_eq!(proposed["machines"][0]["status"], "online");
    assert_eq!(app.hub.sent_count(), 0, "rien ne doit partir vers l'agent");
    let executions = app.mcp_tool(&token, "executions_list", json!({})).await;
    assert!(
        expect_ok(&executions)["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );

    // Un autre membre ne voit pas la demande par son agent.
    let other = app.mcp_actions_token(&random_user(), &[(&a.org, "owner")]);
    let hidden = app
        .mcp_tool(&other, "action_get", json!({ "id": id }))
        .await;
    assert_eq!(tool_error(&hidden).as_deref(), Some("not_found"));
    let others = app.mcp_tool(&other, "actions_list", json!({})).await;
    assert!(
        expect_ok(&others)["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );

    // Le jeton MCP ne valide pas (audience) ; la personne valide dans la console.
    app.post(&format!("/ai-actions/{id}/approve"), &token, json!({}))
        .await
        .expect(StatusCode::UNAUTHORIZED);
    let console = app.token(&a.org, &user, "technician");
    app.post(&format!("/ai-actions/{id}/approve"), &console, json!({}))
        .await
        .expect(StatusCode::OK);
    let state = app
        .mcp_tool(&token, "action_get", json!({ "id": id }))
        .await;
    let state = expect_ok(&state).clone();
    assert_eq!(state["status"], "approved");
    let execution = state["execution_id"]
        .as_str()
        .expect("exécution")
        .to_owned();
    let job = app
        .mcp_tool(&token, "execution_get", json!({ "id": execution }))
        .await;
    assert_eq!(expect_ok(&job)["ai_action_request_id"], id.as_str());
    assert_eq!(app.hub.sent_count(), 1);

    // Interrompre : permis sur l'exécution issue de sa demande, refusé sur une autre.
    let stopped = app
        .mcp_tool(&token, "execution_cancel", json!({ "id": execution }))
        .await;
    expect_ok(&stopped);
    let console_job = app
        .post(
            "/executions",
            &console,
            json!({
                "machine_ids": [machine],
                "context": "logged_on_user",
                "shell": "powershell",
                "script": "Get-Date",
                "timeout_secs": 60
            }),
        )
        .await;
    console_job.expect(StatusCode::CREATED);
    let console_job = console_job.json()["execution"]["id"]
        .as_str()
        .expect("exécution")
        .to_owned();
    let refused = app
        .mcp_tool(&token, "execution_cancel", json!({ "id": console_job }))
        .await;
    assert_eq!(tool_error(&refused).as_deref(), Some("forbidden"));

    // Retrait d'une demande en attente.
    let second = app
        .mcp_tool(&token, "execution_propose", propose_args.clone())
        .await;
    let second = expect_ok(&second)["request_id"]
        .as_str()
        .expect("request_id")
        .to_owned();
    let cancelled = app
        .mcp_tool(&token, "action_cancel", json!({ "id": second }))
        .await;
    assert_eq!(expect_ok(&cancelled)["status"], "cancelled");
    let again = app
        .mcp_tool(&token, "action_cancel", json!({ "id": second }))
        .await;
    assert_eq!(tool_error(&again).as_deref(), Some("already_decided"));

    // Journal : proposition avec le script intégral et l'origine MCP ; chaque appel d'outil, sans
    // ses arguments libres.
    let secret = "terme-de-recherche-confidentiel";
    expect_ok(
        &app.mcp_tool(&token, "machines_list", json!({ "q": secret }))
            .await,
    );
    let audit = audit_details(&app, &a.org).await;
    let proposal = audit
        .iter()
        .find(|(action, details)| action == "ai_action.proposed" && details["request_id"] == id)
        .map(|(_, details)| details.clone())
        .expect("ai_action.proposed");
    assert_eq!(proposal["via"], "mcp");
    assert_eq!(proposal["client_id"], MCP_CLIENT);
    assert_eq!(proposal["script"], "Restart-Service Spooler -Force");
    assert_eq!(
        proposal["reason"],
        "Le spouleur est planté sur PC-COMPTA-02"
    );
    let calls: Vec<&Value> = audit
        .iter()
        .filter(|(action, _)| action == "mcp.tool_call")
        .map(|(_, details)| details)
        .collect();
    let list_call = calls
        .iter()
        .find(|details| details["tool"] == "machines_list")
        .expect("mcp.tool_call de machines_list");
    assert_eq!(list_call["status"], "ok");
    assert_eq!(list_call["via"], "mcp");
    assert!(list_call["duration_ms"].is_u64());
    assert!(
        !calls
            .iter()
            .any(|details| details.to_string().contains(secret)),
        "un appel d'outil ne doit pas journaliser ses arguments libres"
    );
    assert!(
        calls
            .iter()
            .any(|details| details["tool"] == "execution_propose"
                && details["status"] == "ok"
                && details["request_id"] == id)
    );
    assert!(
        calls
            .iter()
            .any(|details| details["tool"] == "execution_propose"
                && details["status"] == "insufficient_scope")
    );
}

/// Jeton d'accès MCP de `user` émis pour le client OAuth `client`, portée `rmm:actions` comprise
/// (même forme que celle du fournisseur : `azp` et `client_id` identiques).
fn client_token(app: &TestApp, user: &str, orgs: &[(&OrgId, &str)], client: &str) -> String {
    let mut payload = TestApp::mcp_payload(user, orgs);
    payload["client_id"] = json!(client);
    payload["azp"] = json!(client);
    payload["scope"] = json!("openid profile email offline_access rmm:actions");
    app.mcp_sign(&payload)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_demande_d_action_est_liee_au_client_oauth_qui_l_a_proposee() {
    // Issue #66 (CS-01) : quadruplet organisation, personne, client OAuth et demande. Deux clients
    // A et B de la même personne, mêmes portées, deux organisations.
    let app = app().await;
    let a = fleet(&app, "PC-COMPTA-02").await;
    let b = fleet(&app, "PC-SIEGE-01").await;
    for org in [&a.org, &b.org] {
        enable_ai_actions(&app, org).await;
    }
    let user = random_user();
    let orgs = [(&a.org, "technician"), (&b.org, "technician")];
    let client_a = client_token(&app, &user, &orgs, "client-a");
    let client_b = client_token(&app, &user, &orgs, "client-b");
    let propose_args = json!({
        "org": a.org.as_str(),
        "machine_ids": [a.machine.id.to_string()],
        "context": "system",
        "shell": "powershell",
        "script": "Restart-Service Spooler -Force",
        "timeout_secs": 60,
        "reason": "Le spouleur est planté sur PC-COMPTA-02",
    });
    let in_a = |id: &str| json!({ "org": a.org.as_str(), "id": id });

    // A propose deux demandes dans l'organisation A.
    let mut ids = Vec::new();
    for _ in 0..2 {
        let proposed = app
            .mcp_tool(&client_a, "execution_propose", propose_args.clone())
            .await;
        ids.push(
            expect_ok(&proposed)["request_id"]
                .as_str()
                .expect("request_id")
                .to_owned(),
        );
    }
    let [first, second] = <[String; 2]>::try_from(ids).expect("deux demandes");
    let proposal = expect_ok(&app.mcp_tool(&client_a, "action_get", in_a(&first)).await).clone();
    assert_eq!(proposal["client_id"], "client-a");

    // B ne lit, ne liste ni ne retire les demandes de A : introuvables, et elles restent en
    // attente.
    for tool in ["action_get", "action_cancel"] {
        let refused = app.mcp_tool(&client_b, tool, in_a(&first)).await;
        assert_eq!(tool_error(&refused).as_deref(), Some("not_found"), "{tool}");
    }
    let listed_b = app
        .mcp_tool(&client_b, "actions_list", json!({ "org": a.org.as_str() }))
        .await;
    assert!(
        expect_ok(&listed_b)["items"]
            .as_array()
            .expect("items")
            .is_empty()
    );
    let listed_a = app
        .mcp_tool(&client_a, "actions_list", json!({ "org": a.org.as_str() }))
        .await;
    assert_eq!(
        expect_ok(&listed_a)["items"]
            .as_array()
            .expect("items")
            .len(),
        2
    );
    let still = app.mcp_tool(&client_a, "action_get", in_a(&first)).await;
    assert_eq!(expect_ok(&still)["status"], "pending");

    // Le bon client, mais une autre organisation du jeton, ou une autre personne : introuvable.
    let elsewhere = app
        .mcp_tool(
            &client_a,
            "action_get",
            json!({ "org": b.org.as_str(), "id": first }),
        )
        .await;
    assert_eq!(tool_error(&elsewhere).as_deref(), Some("not_found"));
    let colleague = client_token(&app, &random_user(), &orgs, "client-a");
    let refused = app.mcp_tool(&colleague, "action_get", in_a(&first)).await;
    assert_eq!(tool_error(&refused).as_deref(), Some("not_found"));

    // La personne valide dans la console (quel que soit le client) ; l'ordre part une fois.
    let console = app.token(&a.org, &user, "technician");
    app.post(&format!("/ai-actions/{first}/approve"), &console, json!({}))
        .await
        .expect(StatusCode::OK);
    assert_eq!(app.hub.sent_count(), 1);
    let approved = expect_ok(&app.mcp_tool(&client_a, "action_get", in_a(&first)).await).clone();
    let execution = approved["execution_id"]
        .as_str()
        .expect("exécution")
        .to_owned();

    // B n'interrompt pas l'exécution issue de la demande de A : rien ne part vers l'agent.
    let refused = app
        .mcp_tool(&client_b, "execution_cancel", in_a(&execution))
        .await;
    assert_eq!(tool_error(&refused).as_deref(), Some("forbidden"));
    assert_eq!(app.hub.sent_count(), 1, "aucun ordre remis à l'agent");

    // A, avec un jeton rafraîchi (nouvel `iat`, nouveau `jti`, même client), la lit et l'interrompt.
    let refreshed = client_token(&app, &user, &orgs, "client-a");
    assert_ne!(refreshed, client_a);
    expect_ok(
        &app.mcp_tool(&refreshed, "execution_cancel", in_a(&execution))
            .await,
    );
    let cancelled = app
        .mcp_tool(&refreshed, "action_cancel", in_a(&second))
        .await;
    assert_eq!(expect_ok(&cancelled)["status"], "cancelled");

    // Jeton sans client OAuth, ou dont `azp` et `client_id` divergent : refusé dès la
    // vérification (401), pour tous les outils, lecture comprise.
    let mut without = TestApp::mcp_payload(&user, &orgs);
    let object = without.as_object_mut().expect("objet");
    object.remove("azp");
    object.remove("client_id");
    let mut divergent = TestApp::mcp_payload(&user, &orgs);
    divergent["client_id"] = json!("client-b");
    divergent["azp"] = json!("client-a");
    for payload in [without, divergent] {
        let token = app.mcp_sign(&payload);
        app.mcp_request(
            Some(&token),
            "tools/call",
            json!({ "name": "machines_list", "arguments": { "org": a.org.as_str() } }),
        )
        .await
        .expect(StatusCode::UNAUTHORIZED);
    }

    // Refus tracés dans l'organisation A : client demandeur, client appelant, outil.
    let audit = audit_details(&app, &a.org).await;
    let denied: Vec<&Value> = audit
        .iter()
        .filter(|(action, details)| {
            action == "mcp.denied" && details["reason"] == "foreign_ai_action_request"
        })
        .map(|(_, details)| details)
        .collect();
    for tool in ["action_get", "action_cancel", "execution_cancel"] {
        let entry = denied
            .iter()
            .find(|details| details["tool"] == tool && details["calling_client_id"] == "client-b")
            .unwrap_or_else(|| panic!("refus de {tool} tracé : {denied:?}"));
        assert_eq!(entry["requesting_client_id"], "client-a");
        assert_eq!(entry["mismatch"], "other_client");
        assert_eq!(entry["request_id"], first.as_str());
        assert_eq!(entry["via"], "mcp");
    }
    assert!(
        denied
            .iter()
            .any(|details| details["mismatch"] == "other_user"
                && details["calling_client_id"] == "client-a"),
        "refus d'une autre personne tracé : {denied:?}"
    );
}

/// #97 : un agent IA passe les paramètres non secrets d'un script de la bibliothèque ; ils sont
/// figés dans la demande, montrés à la personne qui valide, puis envoyés tels quels. Un script à
/// paramètre secret ne se propose pas.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_agent_propose_des_parametres_non_secrets_figes_jusqu_a_la_validation() {
    use rmm_protocol::handshake::AgentCapability;
    use rmm_protocol::messages::ServerMessage;

    let app = app().await;
    let a = fleet(&app, "PC-PARAM-01").await;
    app.db
        .set_machine_connected(
            &a.scope,
            a.machine.id,
            "0.9.0",
            &[AgentCapability::Command, AgentCapability::CommandParameters],
        )
        .await
        .expect("capacités");
    enable_ai_access(&app, &a.org).await;
    enable_ai_actions(&app, &a.org).await;
    let user = random_user();
    let console = app.token(&a.org, &user, "technician");
    let token = app.mcp_actions_token(&user, &[(&a.org, "technician")]);
    let create = |name: &str, parameters: Value| {
        json!({ "name": name, "shell": "powershell", "body": "Write-Output $env:DRY_RUN",
                "parameters": parameters })
    };
    let plain = app
        .post(
            "/scripts",
            &console,
            create(
                "Nettoyage",
                json!([{ "name": "DRY_RUN", "default": "1" }, { "name": "CIBLE" }]),
            ),
        )
        .await;
    plain.expect(StatusCode::CREATED);
    let plain = plain.json()["id"].as_str().expect("id").to_owned();
    let secret = app
        .post(
            "/scripts",
            &console,
            create("Wi-Fi", json!([{ "name": "WIFI_KEY", "secret": true }])),
        )
        .await;
    secret.expect(StatusCode::CREATED);
    let secret = secret.json()["id"].as_str().expect("id").to_owned();
    let propose = |script_id: &str, parameters: Value| {
        json!({
            "machine_ids": [a.machine.id],
            "context": "system",
            "script_id": script_id,
            "timeout_secs": 60,
            "reason": "Nettoyage du disque",
            "parameters": parameters
        })
    };

    // Paramètre secret : ni avec une valeur, ni sans.
    for parameters in [json!({ "WIFI_KEY": "clair" }), json!({})] {
        let refused = app
            .mcp_tool(&token, "execution_propose", propose(&secret, parameters))
            .await;
        assert!(tool_error(&refused).is_some(), "{refused}");
    }
    // Paramètre inconnu : refusé.
    let refused = app
        .mcp_tool(
            &token,
            "execution_propose",
            propose(&plain, json!({ "CIBLE": "C:", "AUTRE": "1" })),
        )
        .await;
    assert!(tool_error(&refused).is_some(), "{refused}");

    let proposed = app
        .mcp_tool(
            &token,
            "execution_propose",
            propose(&plain, json!({ "CIBLE": "D:\\Temp" })),
        )
        .await;
    let proposed = expect_ok(&proposed).clone();
    assert_eq!(
        proposed["parameters"],
        json!([
            { "name": "DRY_RUN", "value": "1", "secret": false },
            { "name": "CIBLE", "value": "D:\\Temp", "secret": false }
        ])
    );
    let id = proposed["request_id"].as_str().expect("id").to_owned();
    assert_eq!(app.hub.sent_count(), 0);
    app.post(&format!("/ai-actions/{id}/approve"), &console, json!({}))
        .await
        .expect(StatusCode::OK);
    let sent = app.hub.sent_to(&a.agent());
    let order = sent
        .iter()
        .find_map(|m| match m {
            ServerMessage::RunCommand(order) => Some(order),
            _ => None,
        })
        .expect("ordre");
    let received: Vec<(&str, &str)> = order
        .parameters
        .iter()
        .map(|p| (p.name.as_str(), p.value.expose()))
        .collect();
    assert_eq!(received, [("DRY_RUN", "1"), ("CIBLE", "D:\\Temp")]);
}
