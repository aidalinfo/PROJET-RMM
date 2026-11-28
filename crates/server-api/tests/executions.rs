//! Exécutions (lot 2) : contexte explicite, machines hors ligne signalées et **pas** mises en file
//! (critère 5), suivi en direct par SSE (sortie, code de retour, durée), annulation, bibliothèque.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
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
