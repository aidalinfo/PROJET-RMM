//! Enregistrement du contenu des sessions terminal par l'API (ADR 0024) : une session ouverte est
//! enregistrée en base par le relais, son contenu se relit par owner et admin (chaque lecture
//! journalisée), jamais par technicien ni observateur ; le réglage coupé, rien n'est enregistré.
//! L'enregistrement lui-même (lots, plafond, saturation) est éprouvé par `crates/server-relay`.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_server_core::repo::terminal_recordings::RecordingProgress;
use serde_json::{Value, json};
use uuid::Uuid;

async fn open_terminal(app: &TestApp, fleet: &Fleet, token: &str) -> Value {
    let resp = app
        .post(
            &format!("/machines/{}/terminal-sessions", fleet.machine.id),
            token,
            json!({ "shell": "powershell", "context": "system", "cols": 120, "rows": 30 }),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    resp.json()
}

/// Lectures du contenu journalisées dans l'organisation : `(acteur, cible)`.
async fn reads(app: &TestApp, fleet: &Fleet) -> Vec<(String, Option<String>)> {
    app.db
        .list_audit(&fleet.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|e| e.action == "terminal.recording.read")
        .map(|e| (e.actor_id, e.target_id))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_session_est_enregistree_et_relue_par_l_admin_chaque_lecture_auditee() {
    let app = app().await;
    let fleet = fleet(&app, "PC-REC").await;
    let tech = random_user();
    let tech_token = app.token(&fleet.org, &tech, "technician");

    // Réglage par défaut : activé, lisible par tout membre ; la session l'annonce.
    let resp = app.get("/terminal-recording", &tech_token).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["enabled"], true);
    let session = open_terminal(&app, &fleet, &tech_token).await;
    assert_eq!(session["recorded"], true);
    assert_eq!(session["viewer"]["recorded"], true);
    let id: Uuid = session["session_id"]
        .as_str()
        .expect("session")
        .parse()
        .expect("uuid");

    // Le relais ouvre l'enregistrement en base, au nom du technicien.
    let recording = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(recording) = app.db.get_terminal_recording(&fleet.scope, id).await {
                return recording;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("enregistrement ouvert par le relais");
    assert_eq!(recording.opened_by, tech);
    assert_eq!((recording.cols, recording.rows), (120, 30));
    // Un lot de contenu (la session n'a rien échangé : le relais n'a rien écrit).
    let content = b"[5,\"o\",\"UFMgQzpcPiA=\"]\n[900,\"i\",\"bW90ZGVwYXNzZQ0=\",\"tech\"]\n";
    app.db
        .append_terminal_recording_chunk(
            &fleet.scope,
            id,
            0,
            content,
            RecordingProgress {
                bytes_out: 7,
                bytes_in: 11,
                truncated: false,
            },
        )
        .await
        .expect("lot");

    // Ni technicien ni observateur ne lisent les enregistrements.
    let viewer_token = app.token(&fleet.org, &random_user(), "viewer");
    for token in [&tech_token, &viewer_token] {
        for uri in [
            "/terminal-recordings".to_owned(),
            format!("/terminal-recordings/{id}"),
            format!("/terminal-recordings/{id}/events"),
        ] {
            let resp = app.get(&uri, token).await;
            resp.expect(StatusCode::FORBIDDEN);
        }
    }
    assert!(reads(&app, &fleet).await.is_empty(), "aucun contenu servi");

    // L'admin liste, lit les métadonnées, puis le contenu.
    let admin = random_user();
    let admin_token = app.token(&fleet.org, &admin, "admin");
    let resp = app
        .get(
            &format!("/terminal-recordings?machine_id={}", fleet.machine.id),
            &admin_token,
        )
        .await;
    resp.expect(StatusCode::OK);
    let items = resp.json()["items"].clone();
    assert!(
        items
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["id"] == id.to_string() && item["opened_by"] == tech.as_str())
    );
    let resp = app
        .get(
            &format!("/terminal-recordings?user_id={admin}"),
            &admin_token,
        )
        .await;
    resp.expect(StatusCode::OK);
    assert!(resp.json()["items"].as_array().expect("items").is_empty());
    let resp = app
        .get(&format!("/terminal-recordings/{id}"), &admin_token)
        .await;
    resp.expect(StatusCode::OK);
    let meta = resp.json();
    assert_eq!(meta["machine_name"], "PC-REC");
    assert_eq!(meta["shell"], "powershell");
    assert_eq!(meta["bytes_in"], 11);
    assert!(
        reads(&app, &fleet).await.is_empty(),
        "les métadonnées ne sont pas le contenu"
    );

    let resp = app
        .get(&format!("/terminal-recordings/{id}/events"), &admin_token)
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(
        resp.headers
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("application/x-ndjson")
    );
    let text = resp.text();
    let mut lines = text.lines();
    let header: Value = serde_json::from_str(lines.next().expect("en-tête")).expect("json");
    assert_eq!(header["format"], "rmm-terminal-recording");
    assert_eq!(header["time_unit"], "ms");
    assert_eq!(
        (header["width"].clone(), header["height"].clone()),
        (json!(120), json!(30))
    );
    let events: Vec<Value> = lines
        .map(|line| serde_json::from_str(line).expect("événement"))
        .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1][1], "i");

    // Chaque lecture du contenu est journalisée, au nom du lecteur.
    let audited = reads(&app, &fleet).await;
    assert_eq!(audited, [(admin.clone(), Some(id.to_string()))]);
    let resp = app
        .get(&format!("/terminal-recordings/{id}/events"), &admin_token)
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(reads(&app, &fleet).await.len(), 2);

    // Inconnu : 404.
    let resp = app
        .get(
            &format!("/terminal-recordings/{}/events", Uuid::new_v4()),
            &admin_token,
        )
        .await;
    resp.expect(StatusCode::NOT_FOUND);
}

/// #51 : la relecture sert les lots un par un, dans l'ordre, derrière l'en-tête (le serveur ne
/// recopie plus l'enregistrement entier dans un tampon).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_relecture_sert_chaque_lot_dans_l_ordre() {
    use rmm_protocol::command::{ExecContext, Shell};
    use rmm_server_core::repo::terminal_recordings::NewTerminalRecording;

    let app = app().await;
    let fleet = fleet(&app, "PC-REC-LOTS").await;
    let id = Uuid::new_v4();
    app.db
        .create_terminal_recording(
            &fleet.scope,
            &NewTerminalRecording {
                id,
                machine_id: fleet.machine.id,
                opened_at: time::OffsetDateTime::now_utc(),
                shell: Shell::Bash,
                context: ExecContext::System,
                cols: 80,
                rows: 24,
            },
        )
        .await
        .expect("enregistrement");
    // Écrits dans le désordre : la lecture suit `seq`.
    for seq in [2_u32, 0, 4, 1, 3] {
        let line = format!("[{seq},\"o\",\"\"]\n");
        app.db
            .append_terminal_recording_chunk(
                &fleet.scope,
                id,
                seq,
                line.as_bytes(),
                RecordingProgress::default(),
            )
            .await
            .expect("lot");
    }
    let admin_token = app.token(&fleet.org, &random_user(), "admin");
    let resp = app
        .get(&format!("/terminal-recordings/{id}/events"), &admin_token)
        .await;
    resp.expect(StatusCode::OK);
    let text = resp.text();
    let mut lines = text.lines();
    let header: Value = serde_json::from_str(lines.next().expect("en-tête")).expect("json");
    assert_eq!(header["id"], id.to_string());
    let times: Vec<u64> = lines
        .map(|line| {
            let event: Value = serde_json::from_str(line).expect("événement");
            event[0].as_u64().expect("temps")
        })
        .collect();
    assert_eq!(times, [0, 1, 2, 3, 4]);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn reglage_coupe_par_l_admin_les_sessions_suivantes_ne_sont_pas_enregistrees() {
    let app = app().await;
    let fleet = fleet(&app, "PC-NOREC").await;
    let tech_token = app.token(&fleet.org, &random_user(), "technician");
    let admin_token = app.token(&fleet.org, &random_user(), "admin");

    let resp = app
        .call(
            Method::PUT,
            "/terminal-recording",
            &tech_token,
            Some(json!({ "enabled": false })),
        )
        .await;
    resp.expect(StatusCode::FORBIDDEN);
    let resp = app
        .call(
            Method::PUT,
            "/terminal-recording",
            &admin_token,
            Some(json!({ "enabled": false })),
        )
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["enabled"], false);
    let resp = app.get("/terminal-recording", &tech_token).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["enabled"], false);
    assert!(
        audit_actions(&app, &fleet.scope)
            .await
            .iter()
            .any(|(action, _, _)| action == "terminal_recording.update")
    );

    let session = open_terminal(&app, &fleet, &tech_token).await;
    assert_eq!(session["recorded"], false);
    assert_eq!(session["viewer"]["recorded"], false);
    let id: Uuid = session["session_id"]
        .as_str()
        .expect("session")
        .parse()
        .expect("uuid");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(matches!(
        app.db.get_terminal_recording(&fleet.scope, id).await,
        Err(rmm_server_core::Error::NotFound)
    ));
}
