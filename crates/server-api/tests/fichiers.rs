//! Fichiers du poste par l'API (lot 6) : liste, création, suppression auditées, ouverture d'un
//! transfert (ordre `StartFileTransfer` avec taille et empreinte), chemins vérifiés avant tout envoi,
//! plafond de taille, machine hors ligne. Le relais est éprouvé par `crates/server-relay` et, de bout
//! en bout avec un vrai agent, par `crates/server/tests/files_e2e.rs`.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use rmm_protocol::files::{FilesRequest, TransferDirection};
use rmm_protocol::messages::ServerMessage;
use rmm_protocol::relay::ChannelKind;
use rmm_server_core::Outcome;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lister_creer_supprimer_passent_par_l_agent_et_sont_audites() {
    let app = app().await;
    let fleet = fleet(&app, "PC-FICHIERS").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let base = format!("/machines/{}/files", fleet.machine.id);

    // Racines, puis un répertoire.
    let resp = app.get(&base, &token).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["result"], "listing");
    let resp = app.get(&format!("{base}?path=C%3A%5CTemp"), &token).await;
    resp.expect(StatusCode::OK);
    let body = resp.json();
    assert_eq!(body["path"], r"C:\Temp");
    assert_eq!(body["entries"][0]["name"], "setup.msi");
    assert_eq!(body["entries"][0]["kind"], "file");
    assert_eq!(body["entries"][0]["size"], 42);
    let orders = app.hub.sent_to(&fleet.agent());
    assert!(orders.iter().any(|order| matches!(
        order,
        ServerMessage::FilesRequest { request: FilesRequest::List { path: Some(path) }, .. }
            if path == r"C:\Temp"
    )));

    // Chemin hors des règles (machine Windows) : refusé avant tout envoi.
    let sent = app.hub.sent_count();
    for bad in [
        "%5C%5Cserveur%5Cpartage",
        "C%3A%5Ca%5C..%5Cb",
        "%2Fetc%2Fshadow",
    ] {
        let resp = app.get(&format!("{base}?path={bad}"), &token).await;
        resp.expect(StatusCode::BAD_REQUEST);
        assert_eq!(resp.code(), "invalid_path");
    }
    assert_eq!(app.hub.sent_count(), sent, "rien n'est parti");

    // Création, suppression, refus de l'agent : chacune auditée avec son issue.
    let resp = app
        .post(
            &format!("{base}/directories"),
            &token,
            json!({ "path": r"C:\Temp\Nouveau" }),
        )
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["result"], "created");
    let resp = app
        .post(
            &format!("{base}/delete"),
            &token,
            json!({ "path": r"C:\Temp\setup.msi" }),
        )
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["result"], "deleted");
    let resp = app
        .post(
            &format!("{base}/delete"),
            &token,
            json!({ "path": r"C:\Refus\x.txt" }),
        )
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["result"], "failed");
    assert_eq!(resp.json()["code"], "access_denied");
    let audit = audit_actions(&app, &fleet.scope).await;
    let count = |action: &str| audit.iter().filter(|(a, _, _)| a == action).count();
    assert_eq!(count("file.mkdir"), 1);
    assert_eq!(count("file.delete"), 2);

    // Machine hors ligne : 409, rien en file.
    app.hub.set_online(fleet.agent(), false);
    let resp = app.get(&base, &token).await;
    resp.expect(StatusCode::CONFLICT);
    assert_eq!(resp.code(), "machine_offline");
}

/// #7 et #29 : le parcours d'un poste est audité (`file.list`), et une création ou une suppression
/// dont l'agent ne répond pas dans le délai l'est aussi, en échec avec la cause.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn parcours_et_modifications_sans_reponse_sont_audites() {
    let app = app().await;
    let fleet = fleet(&app, "PC-MUET").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let base = format!("/machines/{}/files", fleet.machine.id);

    app.get(&format!("{base}?path=C%3A%5CTemp"), &token)
        .await
        .expect(StatusCode::OK);
    let resp = app
        .post(
            &format!("{base}/delete"),
            &token,
            json!({ "path": r"C:\Muet\x.txt" }),
        )
        .await;
    resp.expect(StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(resp.code(), "agent_timeout");
    let resp = app
        .post(
            &format!("{base}/directories"),
            &token,
            json!({ "path": r"C:\Muet\Nouveau" }),
        )
        .await;
    resp.expect(StatusCode::GATEWAY_TIMEOUT);

    let entries = app
        .db
        .list_audit(&fleet.scope, rmm_server_core::PageRequest::first(200))
        .await
        .expect("audit")
        .items;
    let entry = |action: &str| {
        entries
            .iter()
            .find(|e| e.action == action)
            .unwrap_or_else(|| panic!("entrée {action} absente"))
    };
    let list = entry("file.list");
    assert_eq!(list.outcome, Outcome::Success);
    assert_eq!(list.details["path"], r"C:\Temp");
    assert_eq!(list.details["entries"], 1);
    for action in ["file.delete", "file.mkdir"] {
        let e = entry(action);
        assert_eq!(e.outcome, Outcome::Failure, "{action}");
        assert_eq!(e.details["reason"], "agent_timeout", "{action}");
    }
}

/// Issue #7, contre-revue : le client ferme la connexion pendant que le serveur attend l'agent.
/// Le gestionnaire HTTP est alors abandonné, mais l'ordre est parti et l'agent supprime le fichier :
/// l'entrée `file.delete` (puis `file.mkdir`) doit être écrite quand même. Avant le correctif,
/// l'audit suivait l'attente dans le gestionnaire et disparaissait avec lui.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_modification_abandonnee_par_le_client_reste_auditee() {
    let app = app().await;
    let fleet = fleet(&app, "PC-LENT").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let base = format!("/machines/{}/files", fleet.machine.id);

    for (action, uri, path) in [
        ("file.delete", format!("{base}/delete"), r"C:\Lent\x.txt"),
        (
            "file.mkdir",
            format!("{base}/directories"),
            r"C:\Lent\Nouveau",
        ),
    ] {
        let sent_before = app.hub.sent_to(&fleet.agent()).len();
        let mut call = Box::pin(app.post(&uri, &token, json!({ "path": path })));
        // Le client attend que l'ordre soit parti vers l'agent, puis ferme la connexion (la requête
        // est abandonnée avant la réponse de l'agent).
        let deadline = tokio::time::Instant::now() + SLOW_FILES_REPLY;
        loop {
            tokio::select! {
                response = &mut call => panic!("{action} : réponse avant l'abandon ({})", response.text()),
                () = tokio::time::sleep(Duration::from_millis(10)) => {}
            }
            if app.hub.sent_to(&fleet.agent()).len() > sent_before {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "{action} : ordre jamais parti"
            );
        }
        // Abandon de la requête : le futur du gestionnaire est détruit, comme quand hyper perd le
        // client.
        drop(call);

        // L'agent répond plus tard ; l'entrée d'audit arrive quand même.
        let found = async {
            loop {
                let entries = app
                    .db
                    .list_audit(&fleet.scope, rmm_server_core::PageRequest::first(200))
                    .await
                    .expect("audit")
                    .items;
                if let Some(entry) = entries
                    .into_iter()
                    .find(|e| e.action == action && e.details["path"] == path)
                {
                    return entry;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        let entry = tokio::time::timeout(SLOW_FILES_REPLY * 4, found)
            .await
            .unwrap_or_else(|_| panic!("{action} : aucune entrée d'audit après l'abandon"));
        assert_eq!(entry.outcome, Outcome::Success, "{action}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn ouvrir_un_transfert_envoie_l_ordre_avec_taille_et_empreinte() {
    let app = app().await;
    let fleet = fleet(&app, "PC-TRANSFERT").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let uri = format!("/machines/{}/file-transfers", fleet.machine.id);
    let sha = "ab".repeat(32);

    // Envoi : taille et empreinte obligatoires, plafond appliqué, empreinte lisible.
    for (body, status) in [
        (
            json!({ "direction": "to_agent", "path": r"C:\Temp\a.bin" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "direction": "to_agent", "path": r"C:\Temp\a.bin", "size": 3, "sha256": "xyz" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "direction": "to_agent", "path": r"C:\Temp\a.bin", "size": 2_000_000, "sha256": sha }),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
        (
            json!({ "direction": "to_agent", "path": r"\\serveur\partage\a.bin", "size": 3, "sha256": sha }),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let resp = app.post(&uri, &token, body.clone()).await;
        assert_eq!(resp.status, status, "{body} : {}", resp.text());
    }
    assert_eq!(app.hub.sent_count(), 0, "rien n'est parti");

    let transfer_id = uuid::Uuid::new_v4();
    let resp = app
        .post(
            &uri,
            &token,
            json!({
                "direction": "to_agent",
                "path": r"C:\Temp\a.bin",
                "size": 3,
                "sha256": sha,
                "overwrite": true,
                "transfer_id": transfer_id,
                "resume_from": 1
            }),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let body = resp.json();
    assert_eq!(body["transfer_id"], transfer_id.to_string());
    assert_eq!(body["max_bytes"], 1024 * 1024);
    let session_id = body["session_id"].as_str().expect("session").to_owned();
    assert_eq!(
        body["viewer"]["path"],
        format!("/api/v1/file-transfers/{session_id}/viewer")
    );
    let orders = app.hub.sent_to(&fleet.agent());
    let [ServerMessage::StartFileTransfer(order)] = orders.as_slice() else {
        panic!("un StartFileTransfer attendu : {orders:?}");
    };
    assert_eq!(order.transfer_id.0, transfer_id);
    assert_eq!(order.direction, TransferDirection::ToAgent);
    assert_eq!(order.remote_path, r"C:\Temp\a.bin");
    assert_eq!(order.resume_from, 1);
    assert!(order.overwrite);
    let expected = order.expected.expect("empreinte attendue");
    assert_eq!((expected.size, expected.sha256), (3, [0xab; 32]));
    assert_eq!(order.relay.kind, ChannelKind::Files);
    assert_eq!(order.relay.session_id.0.to_string(), session_id);

    // La jambe spectateur n'est qu'une ouverture de WebSocket.
    let resp = app
        .get(&format!("/file-transfers/{session_id}/viewer"), &token)
        .await;
    resp.expect(StatusCode::BAD_REQUEST);
    assert_eq!(resp.code(), "websocket_required");

    // Récupération : sans taille ni empreinte, l'ouverture est auditée.
    let resp = app
        .post(
            &uri,
            &token,
            json!({ "direction": "from_agent", "path": r"C:\Temp\setup.msi" }),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    let audit = audit_actions(&app, &fleet.scope).await;
    assert_eq!(
        audit.iter().filter(|(a, _, _)| a == "files.open").count(),
        2
    );

    // Un lecteur (viewer) n'a pas le droit de transférer.
    let viewer = app.token(&fleet.org, &random_user(), "viewer");
    let resp = app
        .post(
            &uri,
            &viewer,
            json!({ "direction": "from_agent", "path": r"C:\Temp\setup.msi" }),
        )
        .await;
    resp.expect(StatusCode::FORBIDDEN);
}
