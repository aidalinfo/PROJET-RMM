//! Exécutions (lot 2) : contexte explicite, machines hors ligne signalées et **pas** mises en file
//! (critère 5), suivi en direct par SSE (sortie, code de retour, durée), annulation, bibliothèque.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::*;
use http_body_util::BodyExt;
use rmm_protocol::command::{
    CommandFinished, CommandOutput, CommandStatus, ExecContext, OutputStream, Shell,
};
use rmm_protocol::ids::JobId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_server_core::AgentEvent;
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::repo::maintenance::{NewMaintenanceWindow, WindowRule};
use rmm_server_core::repo::scheduled_tasks::{FireOutcome, NewScheduledTask, ScheduledTargets};
use rmm_server_core::repo::scripts::NewScript;
use serde_json::{Value, json};
use time::OffsetDateTime;

fn run_body(machines: &[uuid::Uuid]) -> Value {
    json!({
        "machine_ids": machines,
        "context": "logged_on_user",
        "shell": "powershell",
        "script": "Get-Process | Select-Object -First 5",
        "timeout_secs": 120
    })
}

fn run_orders(messages: &[ServerMessage]) -> Vec<&rmm_protocol::command::RunCommand> {
    messages
        .iter()
        .filter_map(|m| match m {
            ServerMessage::RunCommand(order) => Some(order),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot2_c5_une_machine_hors_ligne_est_signalee_et_rien_n_est_mis_en_file() {
    let app = app().await;
    let f = fleet(&app, "PC-EN-LIGNE").await;
    let more = enroll(
        &app,
        &f.scope,
        &f.group,
        &["PC-ETEINT".to_owned(), "PC-PARTI".to_owned()],
    )
    .await;
    let (off_db, off_hub) = (&more[0], &more[1]);
    // Hors ligne pour la base (la passerelle l'a vu partir).
    app.db
        .set_machine_status(&f.scope, off_db.id, MachineStatus::Offline, None)
        .await
        .expect("hors ligne");
    app.hub.set_online(off_db.agent_id, false);
    // En ligne pour la base, mais déconnectée de la passerelle au moment de l'envoi.
    app.hub.set_online(off_hub.agent_id, false);

    let user = random_user();
    let token = app.token(&f.org, &user, "technician");
    let resp = app
        .post(
            "/executions",
            &token,
            run_body(&[f.machine.id.0, off_db.id.0, off_hub.id.0]),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let created = resp.json();
    assert_eq!(created["dispatched"], json!([f.machine.id]));
    let mut offline: Vec<String> = created["offline"]
        .as_array()
        .expect("offline")
        .iter()
        .map(|v| v.as_str().expect("id").to_owned())
        .collect();
    offline.sort();
    let mut expected = vec![off_db.id.to_string(), off_hub.id.to_string()];
    expected.sort();
    assert_eq!(offline, expected);
    assert_eq!(created["execution"]["context"], "logged_on_user");

    // Un seul ordre envoyé, au poste en ligne, avec son contexte explicite.
    let sent = app.hub.sent_to(&f.agent());
    let orders = run_orders(&sent);
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].context, ExecContext::LoggedOnUser);
    assert_eq!(orders[0].shell, Shell::PowerShell);
    assert!(app.hub.sent_to(&off_db.agent_id).is_empty());
    assert!(app.hub.sent_to(&off_hub.agent_id).is_empty());

    // Les résultats le disent ; rien n'attend en file.
    let job = created["execution"]["id"].as_str().expect("id");
    let results = app.get(&format!("/executions/{job}/results"), &token).await;
    results.expect(StatusCode::OK);
    for result in results.json()["items"].as_array().expect("items") {
        let machine = result["machine_id"].as_str().expect("machine");
        let status = result["status"].as_str().expect("statut");
        if machine == f.machine.id.to_string() {
            assert_eq!(status, "pending");
            assert_eq!(
                result["hostname"], "PC-EN-LIGNE",
                "nom d'hôte dans le résultat"
            );
        } else {
            assert_eq!(status, "offline", "{machine}");
            assert!(result["hostname"].is_string(), "{result}");
        }
    }

    // Filtre par machine : l'exécution apparaît pour une machine visée, pas pour une autre de
    // l'organisation qu'elle ne vise pas, ni pour une machine d'une autre organisation.
    let untouched = enroll(&app, &f.scope, &f.group, &["PC-HORS-ORDRE".to_owned()])
        .await
        .pop()
        .expect("machine");
    let foreign = fleet(&app, "PC-AUTRE-ORG").await;
    for (machine, expected) in [
        (off_db.id.0, 1),
        (untouched.id.0, 0),
        (foreign.machine.id.0, 0),
    ] {
        let list = app
            .get(&format!("/executions?machine_id={machine}"), &token)
            .await;
        list.expect(StatusCode::OK);
        let items = list.json()["items"].as_array().expect("items").clone();
        assert_eq!(items.len(), expected, "{machine}");
        if expected == 1 {
            assert_eq!(items[0]["id"], job);
            // Bilan de la colonne « Résultat » (#125) : la machine en ligne attend, les autres sont
            // hors ligne ; aucune réussite ni aucun échec.
            let counts = &items[0]["results"];
            assert_eq!(counts["active"], 1, "{counts}");
            assert_eq!(counts["succeeded"], 0, "{counts}");
            assert_eq!(counts["failed"], 0, "{counts}");
            assert_eq!(
                counts["total"].as_u64(),
                counts["offline"].as_u64().map(|n| n + 1),
                "{counts}"
            );
        }
    }

    // Revenue en ligne, la machine ne reçoit rien : il n'y avait pas de file.
    app.hub.set_online(off_hub.agent_id, true);
    assert!(app.hub.sent_to(&off_hub.agent_id).is_empty());

    let audit = audit_actions(&app, &f.scope).await;
    assert!(
        audit.iter().any(|(a, actor, ip)| a == "command.run"
            && actor == &user
            && ip.as_deref() == Some(PEER))
    );
    assert!(audit.iter().any(|(a, _, _)| a == "command.undeliverable"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn toutes_hors_ligne_aucun_ordre_n_est_envoye() {
    let app = app().await;
    let f = fleet(&app, "PC-SEUL").await;
    app.db
        .set_machine_status(&f.scope, f.machine.id, MachineStatus::Offline, None)
        .await
        .expect("hors ligne");
    let token = app.token(&f.org, &random_user(), "admin");
    let resp = app
        .post("/executions", &token, run_body(&[f.machine.id.0]))
        .await;
    resp.expect(StatusCode::CREATED);
    assert_eq!(resp.json()["dispatched"], json!([]));
    assert_eq!(resp.json()["offline"], json!([f.machine.id]));
    assert_eq!(app.hub.sent_count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_contexte_est_obligatoire_et_le_script_vient_de_la_requete_ou_de_la_bibliotheque() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let token = app.token(&f.org, &random_user(), "technician");

    // Sans contexte : refusé, rien créé, rien envoyé.
    let mut body = run_body(&[f.machine.id.0]);
    body.as_object_mut().expect("objet").remove("context");
    let resp = app.post("/executions", &token, body).await;
    assert!(resp.status.is_client_error(), "{}", resp.text());
    assert_eq!(resp.code(), "invalid_body");
    // Ni script ni script_id.
    let resp = app
        .post(
            "/executions",
            &token,
            json!({ "machine_ids": [f.machine.id], "context": "system", "timeout_secs": 10 }),
        )
        .await;
    resp.expect(StatusCode::BAD_REQUEST);
    assert_eq!(app.hub.sent_count(), 0);
    let jobs = app.get("/executions", &token).await;
    assert_eq!(jobs.json()["items"], json!([]));

    // Depuis la bibliothèque : le corps et le shell du script sont copiés dans l'ordre.
    let script = app
        .post(
            "/scripts",
            &token,
            json!({ "name": "Inventaire", "shell": "cmd", "body": "systeminfo", "description": "d" }),
        )
        .await;
    script.expect(StatusCode::CREATED);
    let script_id = script.json()["id"].as_str().expect("id").to_owned();
    let wrong_shell = app
        .post(
            "/executions",
            &token,
            json!({
                "machine_ids": [f.machine.id],
                "context": "system",
                "shell": "bash",
                "script_id": script_id,
                "timeout_secs": 10
            }),
        )
        .await;
    wrong_shell.expect(StatusCode::BAD_REQUEST);
    let resp = app
        .post(
            "/executions",
            &token,
            json!({
                "machine_ids": [f.machine.id],
                "context": "system",
                "script_id": script_id,
                "timeout_secs": 10
            }),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let execution = &resp.json()["execution"];
    assert_eq!(execution["script_id"], script_id.as_str());
    assert_eq!(execution["shell"], "cmd");
    let sent = app.hub.sent_to(&f.agent());
    let orders = run_orders(&sent);
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].script, "systeminfo");
    assert_eq!(orders[0].context, ExecContext::System);
    assert_eq!(orders[0].shell, Shell::Cmd);

    // Bibliothèque : lecture, modification, suppression, auditées.
    let id = &script_id;
    app.get(&format!("/scripts/{id}"), &token)
        .await
        .expect(StatusCode::OK);
    let updated = app
        .call(
            Method::PATCH,
            &format!("/scripts/{id}"),
            &token,
            Some(json!({ "body": "systeminfo /fo csv" })),
        )
        .await;
    updated.expect(StatusCode::OK);
    assert_eq!(updated.json()["body"], "systeminfo /fo csv");
    app.call(Method::DELETE, &format!("/scripts/{id}"), &token, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    let audit = audit_actions(&app, &f.scope).await;
    for action in [
        "script.create",
        "script.update",
        "script.delete",
        "command.run",
    ] {
        assert!(audit.iter().any(|(a, _, _)| a == action), "{action}");
    }
}

/// Lot 2 critère 1 : par machine, la sortie, le code de retour et la durée, en direct.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_flux_sse_porte_sortie_code_de_retour_et_duree_par_machine() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let second = enroll(&app, &f.scope, &f.group, &["PC-02".to_owned()])
        .await
        .pop()
        .expect("machine");
    let token = app.token(&f.org, &random_user(), "viewer");
    let tech = app.token(&f.org, &random_user(), "technician");
    let resp = app
        .post(
            "/executions",
            &tech,
            run_body(&[f.machine.id.0, second.id.0]),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let job: JobId = serde_json::from_value(resp.json()["execution"]["id"].clone()).expect("id");

    // Un lecteur peut suivre l'exécution (ViewMachines).
    let stream = app
        .send(
            ip(PEER),
            &[],
            Method::GET,
            &format!("/executions/{job}/events"),
            Some(&token),
            None,
        )
        .await;
    assert_eq!(stream.status(), StatusCode::OK);
    assert_eq!(
        stream.headers()["content-type"].to_str().expect("type"),
        "text/event-stream"
    );

    let event = |machine: &rmm_server_core::repo::machines::Machine, message| AgentEvent {
        org: f.org.clone(),
        machine: machine.id,
        agent: machine.agent_id,
        message,
    };
    app.hub.emit(event(
        &f.machine,
        AgentMessage::CommandOutput(CommandOutput {
            job_id: job,
            seq: 0,
            stream: OutputStream::Stdout,
            data: "Handles  NPM(K)".into(),
        }),
    ));
    app.hub.emit(event(
        &second,
        AgentMessage::CommandOutput(CommandOutput {
            job_id: job,
            seq: 0,
            stream: OutputStream::Stderr,
            data: "accès refusé".into(),
        }),
    ));
    // Un autre ordre de la même machine : ignoré.
    app.hub.emit(event(
        &f.machine,
        AgentMessage::CommandOutput(CommandOutput {
            job_id: JobId::new_random(),
            seq: 0,
            stream: OutputStream::Stdout,
            data: "AUTRE-ORDRE".into(),
        }),
    ));
    for (machine, status, duration) in [
        (&f.machine, CommandStatus::Completed { exit_code: 0 }, 1_250),
        (&second, CommandStatus::Completed { exit_code: 5 }, 300),
    ] {
        app.hub.emit(event(
            machine,
            AgentMessage::CommandFinished(CommandFinished {
                job_id: job,
                status,
                context: ExecContext::LoggedOnUser,
                started_at: OffsetDateTime::now_utc(),
                duration_ms: duration,
                output_truncated: false,
            }),
        ));
    }

    let body = tokio::time::timeout(Duration::from_secs(10), stream.into_body().collect())
        .await
        .expect("le flux se ferme quand toutes les machines ont fini")
        .expect("flux")
        .to_bytes();
    let text = String::from_utf8_lossy(&body);
    let events: Vec<Value> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).expect("événement JSON"))
        .collect();
    let kinds: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert_eq!(
        kinds,
        [
            "snapshot", "output", "output", "finished", "finished", "end"
        ],
        "{text}"
    );
    assert_eq!(events[0]["results"].as_array().expect("résultats").len(), 2);
    assert_eq!(events[1]["data"], "Handles  NPM(K)");
    assert_eq!(events[2]["stream"], "stderr");
    assert_eq!(events[3]["machine_id"], json!(f.machine.id));
    assert_eq!(events[3]["exit_code"], 0);
    assert_eq!(events[3]["duration_ms"], 1_250);
    assert_eq!(events[4]["exit_code"], 5);
    assert!(!text.contains("AUTRE-ORDRE"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_annulation_est_envoyee_aux_machines_qui_n_ont_pas_fini_et_auditee() {
    let app = app().await;
    let f = fleet(&app, "PC-01").await;
    let user = random_user();
    let token = app.token(&f.org, &user, "technician");
    let resp = app
        .post("/executions", &token, run_body(&[f.machine.id.0]))
        .await;
    resp.expect(StatusCode::CREATED);
    let job = resp.json()["execution"]["id"]
        .as_str()
        .expect("id")
        .to_owned();

    // Un lecteur ne peut pas annuler.
    let viewer = app.token(&f.org, &random_user(), "viewer");
    app.post(&format!("/executions/{job}/cancel"), &viewer, json!({}))
        .await
        .expect(StatusCode::FORBIDDEN);

    let cancel = app
        .post(&format!("/executions/{job}/cancel"), &token, json!({}))
        .await;
    cancel.expect(StatusCode::ACCEPTED);
    assert_eq!(cancel.json()["notified"], json!([f.machine.id]));
    let sent = app.hub.sent_to(&f.agent());
    assert!(sent.iter().any(|m| matches!(
        m,
        ServerMessage::CancelCommand { job_id } if job_id.to_string() == job
    )));
    let audit = audit_actions(&app, &f.scope).await;
    assert!(
        audit
            .iter()
            .any(|(a, actor, _)| a == "command.cancel" && actor == &user)
    );

    // Historique : l'exécution, son auteur et son contexte.
    let detail = app.get(&format!("/executions/{job}"), &viewer).await;
    detail.expect(StatusCode::OK);
    assert_eq!(detail.json()["author"], user.as_str());
    assert_eq!(detail.json()["context"], "logged_on_user");
    let list = app.get("/executions", &viewer).await;
    assert_eq!(list.json()["items"][0]["id"], job.as_str());
}

/// #97 : paramètres d'un script (variables d'environnement), secrets jamais conservés ni
/// journalisés, ordre paramétré jamais envoyé à un agent qui ne sait pas les recevoir.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn les_parametres_d_un_script_partent_en_variables_et_les_secrets_ne_sont_jamais_conserves() {
    use rmm_protocol::handshake::AgentCapability;

    const SECRET: &str = "s3cr3t-wifi-NE-PAS-CONSERVER";
    let app = app().await;
    let f = fleet(&app, "PC-RECENT").await;
    let old = enroll(&app, &f.scope, &f.group, &["PC-ANCIEN".to_owned()])
        .await
        .pop()
        .expect("machine");
    app.db
        .set_machine_connected(
            &f.scope,
            f.machine.id,
            "0.9.0",
            &[AgentCapability::Command, AgentCapability::CommandParameters],
        )
        .await
        .expect("capacités");
    app.db
        .set_machine_connected(&f.scope, old.id, "0.1.0", &[AgentCapability::Command])
        .await
        .expect("capacités");
    let token = app.token(&f.org, &random_user(), "technician");

    // Un secret avec une valeur par défaut la conserverait en clair : refusé.
    app.post(
        "/scripts",
        &token,
        json!({
            "name": "Wi-Fi refusé",
            "shell": "bash",
            "body": "nmcli",
            "parameters": [{ "name": "WIFI_KEY", "secret": true, "default": "clair" }]
        }),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    for bad in ["PATH", "LD_PRELOAD", "1X", "A-B"] {
        app.post(
            "/scripts",
            &token,
            json!({
                "name": format!("Nom {bad}"),
                "shell": "bash",
                "body": "true",
                "parameters": [{ "name": bad }]
            }),
        )
        .await
        .expect(StatusCode::BAD_REQUEST);
    }

    let script = app
        .post(
            "/scripts",
            &token,
            json!({
                "name": "Wi-Fi",
                "shell": "bash",
                "body": "nmcli dev wifi connect \"$RESEAU\" password \"$WIFI_KEY\"",
                "parameters": [
                    { "name": "DRY_RUN", "description": "Simulation", "default": "1" },
                    { "name": "RESEAU" },
                    { "name": "WIFI_KEY", "secret": true }
                ]
            }),
        )
        .await;
    script.expect(StatusCode::CREATED);
    let script = script.json();
    assert_eq!(
        script["parameters"],
        json!([
            { "name": "DRY_RUN", "description": "Simulation", "default": "1", "secret": false },
            { "name": "RESEAU", "description": "", "secret": false },
            { "name": "WIFI_KEY", "description": "", "secret": true }
        ])
    );
    let script_id = script["id"].as_str().expect("id").to_owned();
    let launch = |parameters: Value| {
        json!({
            "machine_ids": [f.machine.id, old.id],
            "context": "system",
            "script_id": script_id,
            "timeout_secs": 60,
            "parameters": parameters
        })
    };

    // Inconnu, obligatoire manquant, doublon : refusés, rien envoyé.
    for bad in [
        json!([{ "name": "RESEAU", "value": "x" }, { "name": "WIFI_KEY", "value": "k" },
               { "name": "AUTRE", "value": "1" }]),
        json!([{ "name": "WIFI_KEY", "value": "k" }]),
        json!([{ "name": "RESEAU", "value": "a" }, { "name": "RESEAU", "value": "b" },
               { "name": "WIFI_KEY", "value": "k" }]),
    ] {
        app.post("/executions", &token, launch(bad))
            .await
            .expect(StatusCode::BAD_REQUEST);
    }
    assert_eq!(app.hub.sent_count(), 0);

    let resp = app
        .post(
            "/executions",
            &token,
            launch(json!([
                { "name": "RESEAU", "value": "Bureau 2" },
                { "name": "WIFI_KEY", "value": SECRET }
            ])),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let created = resp.json();
    assert!(!created.to_string().contains(SECRET), "{created}");
    assert_eq!(created["dispatched"], json!([f.machine.id]));
    assert_eq!(created["unsupported"], json!([old.id]));
    assert_eq!(
        created["execution"]["parameters"],
        json!([
            { "name": "DRY_RUN", "value": "1", "secret": false },
            { "name": "RESEAU", "value": "Bureau 2", "secret": false },
            { "name": "WIFI_KEY", "value": null, "secret": true }
        ])
    );

    // L'agent récent reçoit les valeurs, secret compris ; l'ancien ne reçoit rien.
    let sent = app.hub.sent_to(&f.agent());
    let orders = run_orders(&sent);
    assert_eq!(orders.len(), 1);
    let received: Vec<(&str, &str)> = orders[0]
        .parameters
        .iter()
        .map(|p| (p.name.as_str(), p.value.expose()))
        .collect();
    assert_eq!(
        received,
        [
            ("DRY_RUN", "1"),
            ("RESEAU", "Bureau 2"),
            ("WIFI_KEY", SECRET)
        ]
    );
    assert!(app.hub.sent_to(&old.agent_id).is_empty());

    // Le résultat de l'ancien agent dit pourquoi ; le secret n'est nulle part à la relecture.
    let job = created["execution"]["id"].as_str().expect("id");
    let results = app.get(&format!("/executions/{job}/results"), &token).await;
    results.expect(StatusCode::OK);
    let results = results.json();
    let old_result = results["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|r| r["machine_id"] == json!(old.id))
        .expect("résultat de l'ancien agent")
        .clone();
    assert_eq!(old_result["status"], "failed");
    assert!(
        old_result["failure_reason"]
            .as_str()
            .is_some_and(|r| r.contains("trop ancien")),
        "{old_result}"
    );
    let detail = app.get(&format!("/executions/{job}"), &token).await;
    detail.expect(StatusCode::OK);
    assert!(!detail.text().contains(SECRET));
    let list = app.get("/executions", &token).await;
    assert!(!list.text().contains(SECRET));

    // Journal d'audit : noms et valeurs non secrètes, jamais la valeur secrète.
    let entries = app
        .db
        .list_audit(&f.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items;
    let run = entries
        .iter()
        .find(|e| e.action == "command.run" && e.target_id.as_deref() == Some(job))
        .expect("audit command.run");
    assert_eq!(
        run.details["parameters"],
        json!([
            { "name": "DRY_RUN", "value": "1", "secret": false },
            { "name": "RESEAU", "value": "Bureau 2", "secret": false },
            { "name": "WIFI_KEY", "secret": true }
        ])
    );
    assert_eq!(run.details["parameters_unsupported"], json!([old.id]));
    assert!(!format!("{entries:?}").contains(SECRET));

    // Script en clair : un paramètre est secret si la demande le dit ; nom réservé refusé.
    app.post(
        "/executions",
        &token,
        json!({
            "machine_ids": [f.machine.id],
            "context": "system",
            "shell": "sh",
            "script": "echo",
            "timeout_secs": 10,
            "parameters": [{ "name": "PATH", "value": "/tmp" }]
        }),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    let adhoc = app
        .post(
            "/executions",
            &token,
            json!({
                "machine_ids": [f.machine.id],
                "context": "system",
                "shell": "sh",
                "script": "echo \"$JETON\"",
                "timeout_secs": 10,
                "parameters": [{ "name": "JETON", "value": SECRET, "secret": true }]
            }),
        )
        .await;
    adhoc.expect(StatusCode::CREATED);
    assert!(!adhoc.text().contains(SECRET));

    // Sans paramètre, l'ancien agent reçoit l'ordre comme avant.
    let plain = app
        .post(
            "/executions",
            &token,
            json!({
                "machine_ids": [old.id],
                "context": "system",
                "shell": "sh",
                "script": "id",
                "timeout_secs": 10
            }),
        )
        .await;
    plain.expect(StatusCode::CREATED);
    assert_eq!(plain.json()["dispatched"], json!([old.id]));
    assert_eq!(plain.json()["unsupported"], json!([]));
}

/// Recette du 9/12 (#125) : un passage planifié en attente dit pourquoi il n'est pas parti, par la
/// règle du planificateur (machine désactivée, agent déconnecté, fenêtre de maintenance fermée).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_passage_en_attente_porte_le_motif_de_son_attente() {
    let app = app().await;
    let f = fleet(&app, "PC-PRET").await;
    let more = enroll(
        &app,
        &f.scope,
        &f.group,
        &["PC-ETEINT".to_owned(), "PC-DESACTIVE".to_owned()],
    )
    .await;
    let (off, disabled) = (&more[0], &more[1]);
    app.hub.set_online(f.agent(), true);
    app.hub.set_online(disabled.agent_id, true);
    app.hub.set_online(off.agent_id, false);
    let script = app
        .db
        .create_script(
            &f.scope,
            NewScript {
                name: "Contrôle".into(),
                description: String::new(),
                shell: Shell::PowerShell,
                body: "Get-Date".into(),
                parameters: Vec::new(),
            },
        )
        .await
        .expect("script");
    // Fenêtre fermée maintenant : elle ouvre dans 12 h (UTC) pour 30 minutes.
    let now = OffsetDateTime::now_utc();
    let minute = (u32::from(now.hour()) * 60 + u32::from(now.minute()) + 12 * 60) % (24 * 60);
    let window = app
        .db
        .create_maintenance_window(
            &f.scope,
            NewMaintenanceWindow {
                name: "Nuit".into(),
                rule: WindowRule {
                    timezone: "UTC".into(),
                    days_mask: 0x7f,
                    start_minute: minute,
                    duration_minutes: 30,
                },
            },
        )
        .await
        .expect("fenêtre");
    let fire = |targets: ScheduledTargets, window| {
        let (app, f) = (&app, &f);
        async move {
            let task = app
                .db
                .create_scheduled_task(
                    &f.scope,
                    NewScheduledTask {
                        name: format!("Tâche {}", uuid::Uuid::new_v4()),
                        script_id: script.id,
                        targets,
                        context: ExecContext::System,
                        cron: "0 3 * * *".into(),
                        timezone: "Europe/Paris".into(),
                        catchup_minutes: 60,
                        timeout_secs: 600,
                        maintenance_window_id: window,
                        enabled: true,
                    },
                    now,
                )
                .await
                .expect("tâche");
            let occurrence = task.next_run_at.expect("prochain passage");
            let Some(FireOutcome::Fired { job_id, .. }) = app
                .db
                .fire_scheduled_task(&f.scope, task.id, occurrence)
                .await
                .expect("passage")
            else {
                panic!("le passage devait créer une exécution");
            };
            job_id
        }
    };
    let job = fire(ScheduledTargets::Group(f.group.id), None).await;
    let in_window = fire(
        ScheduledTargets::Machines(vec![f.machine.id]),
        Some(window.id),
    )
    .await;
    // Désactivée après le passage : son attente reste, sans envoi.
    app.db
        .set_machine_disabled(&f.scope, disabled.id, true)
        .await
        .expect("désactivation");

    let token = app.token(&f.org, &random_user(), "technician");
    let reasons = |body: Value| -> Vec<(String, Value)> {
        let mut rows: Vec<(String, Value)> = body["items"]
            .as_array()
            .expect("résultats")
            .iter()
            .map(|r| {
                assert_eq!(r["status"], "queued");
                (
                    r["machine_id"].as_str().expect("id").to_owned(),
                    r["waiting_reason"].clone(),
                )
            })
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    };
    let resp = app
        .get(&format!("/executions/{}/results", job.0), &token)
        .await;
    resp.expect(StatusCode::OK);
    let mut expected = vec![
        (f.machine.id.to_string(), json!("dispatching")),
        (off.id.to_string(), json!("offline")),
        (disabled.id.to_string(), json!("disabled")),
    ];
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(reasons(resp.json()), expected);

    let resp = app
        .get(&format!("/executions/{}/results", in_window.0), &token)
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(
        reasons(resp.json()),
        vec![(f.machine.id.to_string(), json!("maintenance_window"))]
    );
}
