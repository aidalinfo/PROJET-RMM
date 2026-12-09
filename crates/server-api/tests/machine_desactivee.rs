//! Machine désactivée ou retirée (CDC §7.5, lot 1) : sa session en cours est coupée dans la
//! passerelle, et les ordres qui lui seraient envoyés (terminal, bureau distant, journaux
//! d'événements, Windows Update) sont refusés par `409 machine_disabled`, rien n'étant envoyé.
//! Retirée du parc (suppression logique, ADR 0012), elle disparaît des routes du parc (404) et son
//! historique (exécutions, déploiements, audit) reste lisible sous son nom d'hôte.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_server_core::repo::deployments::{DeploymentPayload, DeploymentTargets, NewDeployment};
use serde_json::{Value, json};
use time::OffsetDateTime;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn desactiver_une_machine_coupe_sa_session_et_refuse_ses_ordres() {
    let app = app().await;
    let fleet = fleet(&app, "PC-COUPE").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let id = fleet.machine.id;
    let agent = fleet.agent();

    app.post(&format!("/machines/{id}/disable"), &owner, json!({}))
        .await
        .expect(StatusCode::OK);
    assert_eq!(app.hub.disconnected(), vec![agent], "session coupée");

    // La passerelle simulée garde l'agent « en ligne » : seul le contrôle de désactivation
    // refuse ces ordres.
    let terminal = json!({ "shell": "powershell", "context": "system", "cols": 80, "rows": 24 });
    let refused = [
        (
            Method::POST,
            format!("/machines/{id}/terminal-sessions"),
            Some(terminal.clone()),
        ),
        (
            Method::POST,
            format!("/machines/{id}/desktop-sessions"),
            None,
        ),
        (
            Method::GET,
            format!("/machines/{id}/event-logs?log=system"),
            None,
        ),
        (
            Method::GET,
            format!("/machines/{id}/event-logs/export?format=csv&log=system"),
            None,
        ),
        (
            Method::POST,
            format!("/machines/{id}/windows-updates/refresh"),
            None,
        ),
    ];
    for (method, uri, body) in refused {
        let resp = app.call(method, &uri, &owner, body).await;
        resp.expect(StatusCode::CONFLICT);
        assert_eq!(resp.code(), "machine_disabled", "{uri}");
    }
    assert_eq!(
        app.hub.sent_count(),
        0,
        "aucun ordre envoyé à la machine désactivée"
    );

    // Réactivée : les ordres repartent, et la réactivation ne coupe rien.
    app.post(&format!("/machines/{id}/enable"), &owner, json!({}))
        .await
        .expect(StatusCode::OK);
    app.post(
        &format!("/machines/{id}/terminal-sessions"),
        &owner,
        terminal,
    )
    .await
    .expect(StatusCode::CREATED);
    assert_eq!(app.hub.disconnected(), vec![agent]);

    // Retirée du parc : sa session est coupée aussi.
    app.call(Method::DELETE, &format!("/machines/{id}"), &owner, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    assert_eq!(app.hub.disconnected(), vec![agent, agent]);
    app.get(&format!("/machines/{id}"), &owner)
        .await
        .expect(StatusCode::NOT_FOUND);
}

fn item_of(page: &Value, machine: uuid::Uuid) -> Value {
    page["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["machine_id"] == machine.to_string())
        .cloned()
        .unwrap_or_else(|| panic!("{machine} absente de {page}"))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_retiree_sort_du_parc_et_garde_son_historique_lisible() {
    let app = app().await;
    let fleet = fleet(&app, "PC-HISTO").await;
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let id = fleet.machine.id;

    let created = app
        .post(
            "/executions",
            &owner,
            json!({
                "machine_ids": [id],
                "context": "system",
                "shell": "powershell",
                "script": "hostname",
                "timeout_secs": 60
            }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let job = created.json()["execution"]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let deployment = app
        .db
        .create_deployment(
            &fleet.scope,
            NewDeployment {
                name: "Correctifs".into(),
                payload: DeploymentPayload::WindowsUpdates(Vec::new()),
                targets: DeploymentTargets::Machines(vec![id]),
                start_at: None,
                expires_at: None,
                maintenance_window: None,
                max_concurrency: None,
                max_attempts: None,
                timeout_secs: None,
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("déploiement");

    app.call(Method::DELETE, &format!("/machines/{id}"), &owner, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    assert_eq!(
        app.hub.disconnected(),
        vec![fleet.agent()],
        "session coupée"
    );

    // Hors du parc : détail, inventaire, logiciels en 404 ; absente de la liste.
    for uri in [
        format!("/machines/{id}"),
        format!("/machines/{id}/inventory"),
        format!("/machines/{id}/software"),
    ] {
        app.get(&uri, &owner).await.expect(StatusCode::NOT_FOUND);
    }
    let list = app.get("/machines?include_disabled=true", &owner).await;
    list.expect(StatusCode::OK);
    assert_eq!(list.json()["total"], 0, "{}", list.json());
    app.call(Method::DELETE, &format!("/machines/{id}"), &owner, None)
        .await
        .expect(StatusCode::NOT_FOUND);
    app.post(
        "/executions",
        &owner,
        json!({
            "machine_ids": [id],
            "context": "system",
            "shell": "powershell",
            "script": "hostname",
            "timeout_secs": 60
        }),
    )
    .await
    .expect(StatusCode::NOT_FOUND);

    // Historique d'exécution : lisible, sous le nom d'hôte, marqué retiré, clos.
    app.get(&format!("/executions/{job}"), &owner)
        .await
        .expect(StatusCode::OK);
    let results = app.get(&format!("/executions/{job}/results"), &owner).await;
    results.expect(StatusCode::OK);
    let result = item_of(&results.json(), id.0);
    assert_eq!(result["hostname"], "PC-HISTO");
    assert_eq!(result["machine_deleted"], true);
    assert_eq!(result["status"], "cancelled");
    let by_machine = app
        .get(&format!("/executions?machine_id={id}"), &owner)
        .await;
    by_machine.expect(StatusCode::OK);
    assert_eq!(by_machine.json()["items"][0]["id"], job.as_str());
    // Annulée, la machine n'est pas un échec : elle est comptée à part (#125).
    let counts = &by_machine.json()["items"][0]["results"];
    assert_eq!(counts["cancelled"], 1, "{counts}");
    assert_eq!(counts["failed"], 0, "{counts}");

    // Déploiement : la cible reste, sous son nom d'hôte, marquée retirée.
    let targets = app
        .get(&format!("/deployments/{}/targets", deployment.id), &owner)
        .await;
    targets.expect(StatusCode::OK);
    let target = item_of(&targets.json(), id.0);
    assert_eq!(target["hostname"], "PC-HISTO");
    assert_eq!(target["machine_deleted"], true);
    assert_eq!(target["status"], "cancelled");

    // Audit : le retrait reste.
    let audit = app.get("/audit?limit=200", &owner).await;
    audit.expect(StatusCode::OK);
    assert!(
        audit.json()["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|e| e["action"] == "machine.delete" && e["target_id"] == id.to_string()),
        "machine.delete absent de l'audit"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_machine_d_une_autre_organisation_n_est_ni_coupee_ni_desactivee() {
    let app = app().await;
    let a = fleet(&app, "PC-A").await;
    let b = fleet(&app, "PC-B").await;
    let owner_a = app.token(&a.org, &random_user(), "owner");
    let id_b = b.machine.id;
    app.post(&format!("/machines/{id_b}/disable"), &owner_a, json!({}))
        .await
        .expect(StatusCode::NOT_FOUND);
    app.call(Method::DELETE, &format!("/machines/{id_b}"), &owner_a, None)
        .await
        .expect(StatusCode::NOT_FOUND);
    assert!(app.hub.disconnected().is_empty(), "rien de B n'est coupé");
}
