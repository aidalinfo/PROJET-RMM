//! État de l'instance (`GET /instance/status`, écran « Serveur » de la console) : réservé à
//! l'administrateur de l'instance, agrégats seulement (aucun identifiant ni nom de machine ou
//! d'organisation), dernière sauvegarde déclarée par `rmm-server record-backup`.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::StatusCode;
use common::*;
use rmm_server_core::repo::instance::BackupRecord;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_etat_de_l_instance_agrege_le_parc_sans_rien_nommer() {
    let app = app().await;
    let hostname = format!("poste-instance-{}", uuid::Uuid::new_v4().simple());
    let fleet = fleet(&app, &hostname).await;
    let name = format!("rmm-test-{}", uuid::Uuid::new_v4().simple());
    app.db
        .record_backup(
            &BackupRecord {
                name: name.clone(),
                size_bytes: Some(4096),
                packages: Some(3),
            },
            "9.9.9",
        )
        .await
        .expect("sauvegarde déclarée");

    // Propriétaire de l'organisation : 403, comme tout rôle d'organisation.
    let owner = app.token(&fleet.org, &random_user(), "owner");
    let refused = app.get("/instance/status", &owner).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text());

    let admin = app.instance_admin_token(&fleet.org, &random_user(), "viewer");
    let resp = app.get("/instance/status", &admin).await;
    resp.expect(StatusCode::OK);
    let status = resp.json();

    // Parc : la machine enrôlée (en ligne) est comptée ; les tests tournent en parallèle sur la
    // même base, d'où les bornes basses.
    let machines = &status["machines"];
    assert!(
        machines["total"].as_i64().expect("total") >= 1,
        "{machines}"
    );
    assert!(machines["online"].as_i64().expect("en ligne") >= 1);
    assert!(machines["enrolled_last_24h"].as_i64().expect("enrôlées") >= 1);
    assert!(machines["organizations"].as_i64().expect("organisations") >= 1);
    let windows = status["machines_by_os"]
        .as_array()
        .expect("par système")
        .iter()
        .find(|row| row["os_family"] == "windows")
        .expect("Windows compté");
    assert!(windows["total"].as_i64().expect("total") >= 1);
    assert!(
        status["agent_versions"]
            .as_array()
            .expect("versions")
            .iter()
            .any(|row| row["version"] == "0.1.0")
    );

    // Serveur, plan agent, base.
    assert_eq!(status["server"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(
        status["server"]["uptime_seconds"]
            .as_i64()
            .expect("disponibilité")
            >= 0
    );
    assert_eq!(status["agent_plane"]["url"], "wss://agents.rmm.test");
    assert_eq!(status["agent_plane"]["certificate_sha256"], "sha256:00ff");
    let database = &status["database"];
    assert!(
        !database["server_version"]
            .as_str()
            .expect("version")
            .is_empty()
    );
    assert!(database["size_bytes"].as_i64().expect("taille") > 0);
    assert_eq!(
        database["migrations_applied"], database["migrations_embedded"],
        "toutes les migrations embarquées sont appliquées"
    );
    assert!(database["pool_max"].as_i64().expect("pool") >= 1);
    assert_eq!(status["storage"]["configured"], true);
    assert_eq!(
        status["storage"]["org_quota_bytes"].as_u64(),
        Some(PACKAGE_QUOTA)
    );

    // Dernière sauvegarde déclarée : la nôtre (la plus récente), ou une plus récente d'un autre
    // test ; dans les deux cas, au moins une dans les 30 derniers jours.
    let backup = &status["backup"];
    assert!(backup["last_30_days"].as_i64().expect("30 jours") >= 1);
    assert!(backup["last"]["completed_at"].is_string(), "{backup}");

    // Agrégats seulement : ni le nom de la machine, ni son identifiant, ni l'organisation.
    let text = resp.text();
    for secret in [
        hostname.as_str(),
        fleet.org.as_str(),
        &fleet.machine.id.0.to_string(),
    ] {
        assert!(
            !text.contains(secret),
            "« {secret} » dans l'état de l'instance"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_derniere_sauvegarde_declaree_est_rendue_avec_ses_details() {
    let app = app().await;
    let org = random_org();
    let name = format!("rmm-derniere-{}", uuid::Uuid::new_v4().simple());
    app.db
        .record_backup(
            &BackupRecord {
                name: name.clone(),
                size_bytes: Some(123_456),
                packages: None,
            },
            "9.9.9",
        )
        .await
        .expect("sauvegarde déclarée");
    let admin = app.instance_admin_token(&org, &random_user(), "owner");
    let status = app.get("/instance/status", &admin).await.json();
    let last = &status["backup"]["last"];
    // Un autre test a pu déclarer la sienne juste après : on ne vérifie les détails que si c'est
    // bien la nôtre, et la forme dans tous les cas.
    if last["name"] == name.as_str() {
        assert_eq!(last["size_bytes"], 123_456);
        assert!(last["packages"].is_null());
        assert_eq!(last["server_version"], "9.9.9");
    } else {
        assert!(last["name"].is_string(), "{last}");
    }

    // Un nom hors de [A-Za-z0-9._:-] est refusé avant toute écriture.
    let refused = app
        .db
        .record_backup(
            &BackupRecord {
                name: "../<script>".into(),
                size_bytes: None,
                packages: None,
            },
            "9.9.9",
        )
        .await;
    assert!(refused.is_err());
}
