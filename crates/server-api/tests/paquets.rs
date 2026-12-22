//! Lot 5 par l'API : dépôt du fichier en flux (empreinte calculée par le serveur, taille maximale,
//! quota), retrait sans casser l'historique, fenêtres de maintenance, déploiements (création,
//! suivi, annulation, relance), correctifs Windows (relevé par l'agent, installation déclenchée),
//! paquets Linux (`.deb`, `.rpm`) et cohérence du système des machines visées (lot 9).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_protocol::handshake::AgentCapability;
use rmm_protocol::ids::DeploymentId;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentError, AgentErrorCode, ServerMessage};
use rmm_protocol::package::WindowsUpdate;
use rmm_server_core::repo::deployments::TargetClaim;
use rmm_server_core::repo::machines::Machine;
use rmm_server_core::{DispatchError, OrgScope};
use serde_json::json;
use time::OffsetDateTime;

fn unhex(text: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hexadécimal");
    }
    out
}

async fn msi_version(app: &TestApp, token: &str, name: &str) -> (String, String) {
    let package = app.post("/packages", token, json!({ "name": name })).await;
    package.expect(StatusCode::CREATED);
    let package_id = package.json()["id"].as_str().expect("id").to_owned();
    let version = app
        .post(
            &format!("/packages/{package_id}/versions"),
            token,
            json!({ "version": "1.0", "kind": "msi", "install_args": ["ALLUSERS=1"] }),
        )
        .await;
    version.expect(StatusCode::CREATED);
    assert_eq!(version.json()["ready"], false, "pas encore de fichier");
    let version_id = version.json()["id"].as_str().expect("id").to_owned();
    (package_id, version_id)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_fichier_se_depose_en_flux_avec_empreinte_taille_et_quota() {
    let app = app().await;
    let fleet = fleet(&app, "PC-PAQUETS").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let (package_id, version_id) = msi_version(&app, &token, "Lecteur PDF").await;
    let content: Vec<u8> = (0..40_000u32).map(|i| (i % 253) as u8).collect();
    let uri = format!("/package-versions/{version_id}/file?file_name=lecteur.msi");

    // Au-delà (quota encore libre) de la taille maximale : 413.
    let (_, big) = msi_version(&app, &token, "Gros paquet").await;
    let too_big = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{big}/file?file_name=gros.msi"),
            &token,
            vec![7; usize::try_from(MAX_PACKAGE_FILE).expect("taille") + 1],
        )
        .await;
    too_big.expect(StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(too_big.code(), "too_large");

    let uploaded = app
        .call_raw(Method::PUT, &uri, &token, content.clone())
        .await;
    uploaded.expect(StatusCode::OK);
    let body = uploaded.json();
    assert_eq!(body["size_bytes"], 40_000);
    assert_eq!(body["file_name"], "lecteur.msi");
    assert_eq!(body["ready"], true);
    let sha_hex = body["sha256"].as_str().expect("empreinte").to_owned();
    let sha = unhex(&sha_hex);
    // Stocké hors base, sous l'empreinte calculée par le serveur, contenu intact.
    let stored = std::fs::read(app.store.path_of(&sha)).expect("fichier stocké");
    assert_eq!(stored, content);

    // Une version n'a qu'un fichier.
    let again = app.call_raw(Method::PUT, &uri, &token, vec![1, 2, 3]).await;
    again.expect(StatusCode::CONFLICT);

    // Quota : 40 000 + 40 000 passent, le troisième dépasse les 100 Kio de l'organisation.
    let second = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{big}/file?file_name=gros.msi"),
            &token,
            vec![9; 40_000],
        )
        .await;
    second.expect(StatusCode::OK);
    let (_, third) = msi_version(&app, &token, "Paquet de trop").await;
    let over = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{third}/file?file_name=trop.msi"),
            &token,
            vec![5; 30_000],
        )
        .await;
    over.expect(StatusCode::CONFLICT);
    assert_eq!(over.code(), "quota_exceeded");

    // Nom de fichier avec un chemin : refusé.
    let path = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{third}/file?file_name=..%2Fx.msi"),
            &token,
            vec![5; 10],
        )
        .await;
    path.expect(StatusCode::BAD_REQUEST);

    // Un lecteur ne dépose rien, même sans corps lisible.
    let viewer = app.token(&fleet.org, &random_user(), "viewer");
    app.call_raw(Method::PUT, &uri, &viewer, vec![1])
        .await
        .expect(StatusCode::FORBIDDEN);

    // Déploiement, puis retrait refusé tant qu'il est actif ; annulé, le retrait passe et
    // l'historique garde nom, version, empreinte (critère 6).
    let created = app
        .post(
            "/deployments",
            &token,
            json!({
                "name": "Lecteur PDF partout",
                "package_version_id": version_id,
                "group_id": fleet.group.id,
                "max_concurrency": 5
            }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let deployment = created.json();
    let deployment_id = deployment["id"].as_str().expect("id").to_owned();
    assert_eq!(deployment["status"], "scheduled");
    assert_eq!(deployment["counts"]["pending"], 1);
    assert_eq!(deployment["package"]["sha256"], sha_hex.as_str());
    app.call(
        Method::DELETE,
        &format!("/packages/{package_id}"),
        &token,
        None,
    )
    .await
    .expect(StatusCode::CONFLICT);
    let cancelled = app
        .post(
            &format!("/deployments/{deployment_id}/cancel"),
            &token,
            json!({}),
        )
        .await;
    cancelled.expect(StatusCode::OK);
    assert_eq!(cancelled.json()["status"], "cancelled");
    assert_eq!(cancelled.json()["counts"]["cancelled"], 1);
    app.post(
        &format!("/deployments/{deployment_id}/cancel"),
        &token,
        json!({}),
    )
    .await
    .expect(StatusCode::CONFLICT);
    app.post(
        &format!("/deployments/{deployment_id}/retry"),
        &token,
        json!({}),
    )
    .await
    .expect(StatusCode::CONFLICT);
    app.call(
        Method::DELETE,
        &format!("/packages/{package_id}"),
        &token,
        None,
    )
    .await
    .expect(StatusCode::NO_CONTENT);
    assert!(
        !app.store.path_of(&sha).exists(),
        "fichier orphelin supprimé"
    );
    let history = app
        .get(&format!("/deployments/{deployment_id}"), &token)
        .await;
    history.expect(StatusCode::OK);
    assert_eq!(history.json()["package"]["name"], "Lecteur PDF");
    assert_eq!(history.json()["package"]["version"], "1.0");
    assert_eq!(history.json()["package"]["sha256"], sha_hex.as_str());
    let targets = app
        .get(&format!("/deployments/{deployment_id}/targets"), &token)
        .await;
    targets.expect(StatusCode::OK);
    let target = &targets.json()["items"][0];
    assert_eq!(target["machine_id"], fleet.machine.id.to_string());
    assert_eq!(target["hostname"], "PC-PAQUETS");
    assert_eq!(target["status"], "cancelled");
    let events = app
        .get(&format!("/deployments/{deployment_id}/events"), &token)
        .await;
    events.expect(StatusCode::OK);
    assert!(
        events.json()["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|e| e["kind"] == "cancelled")
    );
    let packages = app.get("/packages", &token).await;
    assert!(
        packages.json()["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|p| p["id"] != package_id.as_str())
    );
    let retired = app
        .get("/packages?include_retired=true", &token)
        .await
        .json();
    assert!(
        retired["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|p| p["id"] == package_id.as_str() && !p["retired_at"].is_null())
    );
    // Une version retirée ne se redéploie pas.
    app.post(
        "/deployments",
        &token,
        json!({ "name": "x", "package_version_id": version_id, "group_id": fleet.group.id }),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_fenetre_de_maintenance_porte_son_fuseau_et_sa_prochaine_ouverture() {
    let app = app().await;
    let fleet = fleet(&app, "PC-FENETRE").await;
    let token = app.token(&fleet.org, &random_user(), "admin");
    let created = app
        .post(
            "/maintenance-windows",
            &token,
            json!({
                "name": "Nuit",
                "timezone": "Europe/Paris",
                "days": ["monday", "tuesday", "wednesday", "thursday", "friday"],
                "start_time": "22:00",
                "duration_minutes": 240
            }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let window = created.json();
    assert_eq!(window["start_time"], "22:00");
    assert!(window["next_opening_at"].is_string());
    let id = window["id"].as_str().expect("id").to_owned();
    let patched = app
        .call(
            Method::PATCH,
            &format!("/maintenance-windows/{id}"),
            &token,
            Some(json!({ "start_time": "23:30", "days": ["saturday"] })),
        )
        .await;
    patched.expect(StatusCode::OK);
    assert_eq!(patched.json()["start_time"], "23:30");
    assert_eq!(patched.json()["days"], json!(["saturday"]));
    assert_eq!(patched.json()["timezone"], "Europe/Paris");
    for bad in [
        json!({ "name": "x", "timezone": "Mars/Olympus", "days": ["monday"], "start_time": "22:00", "duration_minutes": 60 }),
        json!({ "name": "x", "timezone": "Europe/Paris", "days": [], "start_time": "22:00", "duration_minutes": 60 }),
        json!({ "name": "x", "timezone": "Europe/Paris", "days": ["monday"], "start_time": "25:00", "duration_minutes": 60 }),
    ] {
        app.post("/maintenance-windows", &token, bad)
            .await
            .expect(StatusCode::BAD_REQUEST);
    }
    // Utilisée par un déploiement actif : suppression refusée.
    let package = app
        .post("/packages", &token, json!({ "name": "7-Zip" }))
        .await
        .json();
    let version = app
        .post(
            &format!("/packages/{}/versions", package["id"].as_str().expect("id")),
            &token,
            json!({ "version": "24.08", "kind": "winget", "winget_id": "7zip.7zip" }),
        )
        .await;
    version.expect(StatusCode::CREATED);
    // Source winget non précisée : nulle (l'agent passe `--source winget`, défaut X1).
    assert!(version.json()["winget_source"].is_null());
    let versions_path = format!("/packages/{}/versions", package["id"].as_str().expect("id"));
    let store = app
        .post(
            &versions_path,
            &token,
            json!({ "version": "store", "kind": "winget", "winget_id": "9NBLGGH4NNS1",
                    "winget_source": "msstore" }),
        )
        .await;
    store.expect(StatusCode::CREATED);
    assert_eq!(store.json()["winget_source"], "msstore");
    for bad in [
        json!({ "version": "x1", "kind": "winget", "winget_id": "7zip.7zip", "winget_source": "--force" }),
        json!({ "version": "x2", "kind": "msi", "winget_source": "msstore" }),
    ] {
        app.post(&versions_path, &token, bad)
            .await
            .expect(StatusCode::BAD_REQUEST);
    }
    let deployment = app
        .post(
            "/deployments",
            &token,
            json!({
                "name": "7-Zip la nuit",
                "package_version_id": version.json()["id"],
                "machine_ids": [fleet.machine.id],
                "maintenance_window_id": id
            }),
        )
        .await;
    deployment.expect(StatusCode::CREATED);
    assert_eq!(deployment.json()["maintenance_window_id"], id.as_str());
    app.call(
        Method::DELETE,
        &format!("/maintenance-windows/{id}"),
        &token,
        None,
    )
    .await
    .expect(StatusCode::CONFLICT);
    // Cible ambiguë : refusée.
    app.post(
        "/deployments",
        &token,
        json!({
            "name": "x",
            "package_version_id": version.json()["id"],
            "machine_ids": [fleet.machine.id],
            "group_id": fleet.group.id
        }),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn critere_4_les_correctifs_se_relevent_puis_s_installent_depuis_la_console() {
    let app = app().await;
    let fleet = fleet(&app, "PC-CORRECTIFS").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let machine = fleet.machine.id;

    let never = app
        .get(&format!("/machines/{machine}/windows-updates"), &token)
        .await;
    never.expect(StatusCode::OK);
    assert!(never.json()["collected_at"].is_null());

    app.hub.set_windows_updates(vec![WindowsUpdate {
        update_id: "upd-2026-12".into(),
        revision: 201,
        title: "Mise à jour cumulative de décembre".into(),
        kb_article_ids: vec!["5048667".into()],
        classification: Some("Security Updates".into()),
        severity: Some("Critical".into()),
        size_bytes: Some(700 << 20),
        is_downloaded: false,
        reboot_required: true,
    }]);
    let refreshed = app
        .post(
            &format!("/machines/{machine}/windows-updates/refresh"),
            &token,
            json!({}),
        )
        .await;
    refreshed.expect(StatusCode::OK);
    let pending = refreshed.json();
    assert!(pending["collected_at"].is_string());
    assert_eq!(pending["updates"][0]["update_id"], "upd-2026-12");
    assert_eq!(pending["updates"][0]["kb_article_ids"], json!(["5048667"]));
    assert!(app.hub.sent_to(&fleet.agent()).iter().any(|m| matches!(
        m,
        rmm_protocol::messages::ServerMessage::ListWindowsUpdates { .. }
    )));
    let stored = app
        .get(&format!("/machines/{machine}/windows-updates"), &token)
        .await;
    assert_eq!(
        stored.json()["updates"][0]["title"],
        "Mise à jour cumulative de décembre"
    );
    assert!(stored.json()["last_failure_at"].is_null());

    // Un échec se lit après coup, par son seul code, sans perdre le relevé ; un succès l'efface (#346).
    app.hub
        .set_windows_updates_error(Some(DispatchError::Agent(AgentError {
            code: AgentErrorCode::Internal,
            message: "Search : échec sur PC-CORRECTIFS (code 0x8024402C)".into(),
        })));
    let path = format!("/machines/{machine}/windows-updates");
    let refresh = format!("{path}/refresh");
    app.post(&refresh, &token, json!({}))
        .await
        .expect(StatusCode::BAD_GATEWAY);
    let failed = app.get(&path, &token).await.json();
    assert!(failed["last_failure_at"].is_string());
    assert_eq!(failed["last_failure_code"], "0x8024402C");
    assert_eq!(failed["collected_at"], stored.json()["collected_at"]);
    app.hub.set_windows_updates_error(None);
    app.post(&refresh, &token, json!({}))
        .await
        .expect(StatusCode::OK);
    let recovered = app.get(&path, &token).await.json();
    assert!(recovered["last_failure_at"].is_null() && recovered["last_failure_code"].is_null());

    // File d'envoi pleine : rien n'est parti, aucune réservation. Délai dépassé : l'agent cherche
    // peut-être encore, la réservation reste. Même réponse à l'utilisateur.
    for (error, reserved) in [
        (DispatchError::QueueFull, false),
        (DispatchError::Timeout, true),
    ] {
        app.hub.set_windows_updates_error(Some(error));
        let resp = app.post(&refresh, &token, json!({})).await;
        resp.expect(StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(resp.code(), "agent_timeout");
        let scanning = app
            .db
            .machines_scanning_updates(&fleet.scope)
            .await
            .expect("relevés en cours");
        assert_eq!(scanning.contains(&machine), reserved);
        assert!(app.get(&path, &token).await.json()["last_failure_at"].is_null());
    }
    app.hub.set_windows_updates_error(None);
    app.post(&refresh, &token, json!({}))
        .await
        .expect(StatusCode::OK);

    let install = app
        .post(
            "/windows-update-deployments",
            &token,
            json!({ "name": "Correctifs de décembre", "machine_ids": [machine] }),
        )
        .await;
    install.expect(StatusCode::CREATED);
    assert_eq!(install.json()["kind"], "windows_updates");
    assert_eq!(install.json()["counts"]["pending"], 1);

    // Machine hors ligne : relevé impossible, rien en file, aucune réservation laissée (#346).
    app.hub.set_online(fleet.agent(), false);
    let offline = app
        .post(
            &format!("/machines/{machine}/windows-updates/refresh"),
            &token,
            json!({}),
        )
        .await;
    offline.expect(StatusCode::CONFLICT);
    assert_eq!(offline.code(), "machine_offline");
    assert!(
        app.db
            .machines_scanning_updates(&fleet.scope)
            .await
            .expect("relevés en cours")
            .is_empty()
    );

    // Un lecteur voit le relevé, ne déclenche rien.
    let viewer = app.token(&fleet.org, &random_user(), "viewer");
    app.get(&format!("/machines/{machine}/windows-updates"), &viewer)
        .await
        .expect(StatusCode::OK);
    app.post(
        "/windows-update-deployments",
        &viewer,
        json!({ "name": "x", "machine_ids": [machine] }),
    )
    .await
    .expect(StatusCode::FORBIDDEN);
    let audit = audit_actions(&app, &fleet.scope).await;
    for action in ["windows_updates.scan", "windows_updates.install"] {
        assert!(
            audit.iter().any(|(a, _, _)| a == action),
            "{action} absent de l'audit"
        );
    }
}

/// Fait d'une machine enrôlée une machine Linux de la distribution `os_name` (inventaire remonté).
async fn make_linux(app: &TestApp, fleet: &Fleet, machine: &Machine, os_name: &str) {
    let inventory: Inventory = serde_json::from_value(json!({
        "collected_at": "2026-11-26T10:00:00Z",
        "hostname": machine.hostname,
        "os": {
            "family": "linux",
            "name": os_name,
            "version": "12 (bookworm)",
            "build": "6.1.0-27-amd64",
            "arch": "x86_64"
        }
    }))
    .expect("inventaire Linux");
    app.db
        .store_inventory(&fleet.scope, machine.id, &inventory)
        .await
        .expect("inventaire");
}

/// Paquet d'une version de type `kind`, fichier `file_name` déposé : rend l'identifiant de version.
async fn file_version(
    app: &TestApp,
    token: &str,
    name: &str,
    kind: &str,
    file_name: &str,
) -> String {
    let package = app.post("/packages", token, json!({ "name": name })).await;
    package.expect(StatusCode::CREATED);
    let package_id = package.json()["id"].as_str().expect("id").to_owned();
    let version = app
        .post(
            &format!("/packages/{package_id}/versions"),
            token,
            json!({ "version": "2.1-1", "kind": kind }),
        )
        .await;
    version.expect(StatusCode::CREATED);
    assert_eq!(version.json()["kind"], kind);
    assert_eq!(version.json()["ready"], false, "pas encore de fichier");
    let version_id = version.json()["id"].as_str().expect("id").to_owned();
    let uploaded = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{version_id}/file?file_name={file_name}"),
            token,
            vec![0x21; 2_000],
        )
        .await;
    uploaded.expect(StatusCode::OK);
    assert_eq!(uploaded.json()["ready"], true);
    assert_eq!(uploaded.json()["size_bytes"], 2_000);
    assert_eq!(
        uploaded.json()["sha256"].as_str().map(str::len),
        Some(64),
        "empreinte calculée au dépôt"
    );
    version_id
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot_9_deb_et_rpm_vont_aux_machines_linux_compatibles_seulement() {
    let app = app().await;
    let fleet = fleet(&app, "PC-WINDOWS").await;
    let linux = enroll(
        &app,
        &fleet.scope,
        &fleet.group,
        &["SRV-DEBIAN".to_owned(), "SRV-ROCKY".to_owned()],
    )
    .await;
    let (debian, rocky) = (&linux[0], &linux[1]);
    make_linux(&app, &fleet, debian, "Debian GNU/Linux").await;
    make_linux(&app, &fleet, rocky, "Rocky Linux").await;
    let token = app.token(&fleet.org, &random_user(), "technician");

    let deb = file_version(
        &app,
        &token,
        "Agent de sauvegarde",
        "deb",
        "agent_2.1-1_amd64.deb",
    )
    .await;
    let rpm = file_version(
        &app,
        &token,
        "Agent de sauvegarde RPM",
        "rpm",
        "agent-2.1-1.x86_64.rpm",
    )
    .await;
    let (_, msi) = msi_version(&app, &token, "Lecteur PDF Windows").await;
    app.call_raw(
        Method::PUT,
        &format!("/package-versions/{msi}/file?file_name=lecteur.msi"),
        &token,
        vec![3; 1_000],
    )
    .await
    .expect(StatusCode::OK);

    // Un .deb sur la Debian : accepté.
    let created = app
        .post(
            "/deployments",
            &token,
            json!({ "name": "deb", "package_version_id": deb, "machine_ids": [debian.id] }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    assert_eq!(created.json()["package"]["kind"], "deb");
    assert_eq!(created.json()["counts"]["pending"], 1);
    assert_eq!(created.json()["counts"]["not_applicable"], 0);

    // Machines désignées incompatibles : refus nommant chacune, rien n'est créé.
    let before = app.get("/deployments", &token).await.json()["total"].clone();
    for (version, machine) in [
        (&msi, debian),
        (&deb, &fleet.machine),
        (&rpm, debian),
        (&deb, rocky),
    ] {
        let refused = app
            .post(
                "/deployments",
                &token,
                json!({ "name": "x", "package_version_id": version, "machine_ids": [machine.id] }),
            )
            .await;
        refused.expect(StatusCode::BAD_REQUEST);
        assert_eq!(refused.code(), "incompatible_targets");
        assert!(
            refused.json()["message"]
                .as_str()
                .is_some_and(|m| m.contains(&machine.hostname)),
            "{}",
            refused.text()
        );
    }
    let refused = app
        .post(
            "/windows-update-deployments",
            &token,
            json!({ "name": "x", "machine_ids": [fleet.machine.id, rocky.id] }),
        )
        .await;
    refused.expect(StatusCode::BAD_REQUEST);
    assert_eq!(refused.code(), "incompatible_targets");
    assert_eq!(
        app.get("/deployments", &token).await.json()["total"],
        before
    );

    // Groupe mixte : la machine incompatible est « non applicable », pas en échec.
    let group = app
        .post(
            "/deployments",
            &token,
            json!({ "name": "rpm", "package_version_id": rpm, "group_id": fleet.group.id }),
        )
        .await;
    group.expect(StatusCode::CREATED);
    let counts = &group.json()["counts"];
    assert_eq!(counts["pending"], 1, "{counts}");
    assert_eq!(counts["not_applicable"], 2, "{counts}");
    assert_eq!(counts["failed"], 0, "{counts}");
    assert_eq!(counts["total"], 3, "{counts}");
    assert_eq!(group.json()["status"], "scheduled");
    let id = group.json()["id"].as_str().expect("id").to_owned();
    let targets = app.get(&format!("/deployments/{id}/targets"), &token).await;
    for target in targets.json()["items"].as_array().expect("items") {
        if target["machine_id"] == rocky.id.to_string() {
            assert_eq!(target["status"], "pending");
        } else {
            assert_eq!(target["status"], "not_applicable");
            assert!(target["failure_reason"].is_string(), "motif : {target}");
        }
    }
    // Rien de non applicable n'est relancé.
    app.post(&format!("/deployments/{id}/retry"), &token, json!({}))
        .await
        .expect(StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_version_se_corrige_sauf_pendant_un_deploiement_actif() {
    let app = app().await;
    let fleet = fleet(&app, "PC-CORRECTION").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let (_, version_id) = msi_version(&app, &token, "Éditeur").await;
    let uri = format!("/package-versions/{version_id}");

    // Libellé, arguments, codes et délai remplacés ; type inchangé.
    let fixed = app
        .call(
            Method::PUT,
            &uri,
            &token,
            Some(json!({
                "version": " 1.0.1 ",
                "install_args": ["ALLUSERS=1", "REBOOT=ReallySuppress"],
                "success_exit_codes": [0, 1641],
                "timeout_secs": 900
            })),
        )
        .await;
    fixed.expect(StatusCode::OK);
    let body = fixed.json();
    assert_eq!(body["version"], "1.0.1");
    assert_eq!(body["kind"], "msi");
    assert_eq!(
        body["install_args"],
        json!(["ALLUSERS=1", "REBOOT=ReallySuppress"])
    );
    assert_eq!(body["success_exit_codes"], json!([0, 1641]));
    assert_eq!(body["timeout_secs"], 900);
    // Codes vides : 0 et 3010, comme à la création.
    let defaults = app
        .call(
            Method::PUT,
            &uri,
            &token,
            Some(json!({ "version": "1.0.1" })),
        )
        .await;
    defaults.expect(StatusCode::OK);
    assert_eq!(defaults.json()["success_exit_codes"], json!([0, 3010]));
    assert_eq!(defaults.json()["install_args"], json!([]));

    // Mêmes règles qu'à la création : pas d'identifiant winget sur un MSI, libellé requis.
    app.call(
        Method::PUT,
        &uri,
        &token,
        Some(json!({ "version": "1.0.1", "winget_id": "7zip.7zip" })),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    app.call(Method::PUT, &uri, &token, Some(json!({ "version": "  " })))
        .await
        .expect(StatusCode::BAD_REQUEST);

    // Un lecteur ne corrige rien.
    let viewer = app.token(&fleet.org, &random_user(), "viewer");
    app.call(Method::PUT, &uri, &viewer, Some(json!({ "version": "9" })))
        .await
        .expect(StatusCode::FORBIDDEN);

    // Pendant un déploiement actif : refusé, l'installation ne change pas en route.
    app.call_raw(
        Method::PUT,
        &format!("{uri}/file?file_name=editeur.msi"),
        &token,
        vec![3; 1_000],
    )
    .await
    .expect(StatusCode::OK);
    let created = app
        .post(
            "/deployments",
            &token,
            json!({
                "name": "Éditeur partout",
                "package_version_id": version_id,
                "group_id": fleet.group.id,
                "max_concurrency": 5
            }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let deployment_id = created.json()["id"].as_str().expect("id").to_owned();
    let busy = app
        .call(
            Method::PUT,
            &uri,
            &token,
            Some(json!({ "version": "1.0.2", "install_args": ["/pirate"] })),
        )
        .await;
    busy.expect(StatusCode::CONFLICT);
    app.post(
        &format!("/deployments/{deployment_id}/cancel"),
        &token,
        json!({}),
    )
    .await
    .expect(StatusCode::OK);
    let after = app
        .call(
            Method::PUT,
            &uri,
            &token,
            Some(json!({ "version": "1.0.2", "install_args": ["ALLUSERS=1"] })),
        )
        .await;
    after.expect(StatusCode::OK);
    assert_eq!(after.json()["ready"], true, "le fichier reste");

    // Retirée : introuvable.
    app.call(Method::DELETE, &uri, &token, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    app.call(
        Method::PUT,
        &uri,
        &token,
        Some(json!({ "version": "1.0.3" })),
    )
    .await
    .expect(StatusCode::NOT_FOUND);
}

// ---------------------------------------------------------------- #281 : dépôts en cours bornés

/// Dépôt dont le corps part par morceaux envoyés à la main : rend l'émetteur, tenu par le test, et
/// la réponse attendue en tâche de fond.
fn held_upload(
    app: &TestApp,
    token: &str,
    version: &str,
    announced: Option<u64>,
) -> (
    tokio::sync::mpsc::Sender<Vec<u8>>,
    tokio::task::JoinHandle<axum::http::StatusCode>,
    tokio::task::JoinHandle<String>,
) {
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    let (tx, rx) = tokio::sync::mpsc::channel::<Vec<u8>>(4);
    let chunks = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|chunk| (Ok::<_, std::io::Error>(axum::body::Bytes::from(chunk)), rx))
    });
    let mut builder = axum::http::Request::builder();
    if let Some(size) = announced {
        builder = builder.header("content-length", size);
    }
    let mut request = builder
        .method(Method::PUT)
        .uri(format!(
            "/package-versions/{version}/file?file_name=lent.msi"
        ))
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/octet-stream")
        .body(Body::from_stream(chunks))
        .expect("requête");
    request
        .extensions_mut()
        .insert(ConnectInfo(std::net::SocketAddr::new(ip(PEER), 40_001)));
    let router = app.router.clone();
    let (status_tx, status_rx) = tokio::sync::oneshot::channel();
    let response = tokio::spawn(async move {
        let response = router.oneshot(request).await.expect("réponse");
        // Le statut d'abord : le test le lit sans attendre le corps.
        let status = response.status();
        let body = response
            .into_body()
            .collect()
            .await
            .map(|b| b.to_bytes())
            .unwrap_or_default();
        if status_tx.send(status).is_err() {
            return String::new();
        }
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        json["code"].as_str().unwrap_or_default().to_owned()
    });
    let status = tokio::spawn(async move { status_rx.await.expect("statut") });
    (tx, status, response)
}

/// #281 : un dépôt en cours réserve sa taille au quota de l'organisation ; un second dépôt sur la
/// même version est refusé ; un envoi muet est abandonné au délai d'inactivité, son temporaire
/// supprimé, et la réservation rendue.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_depot_en_cours_compte_au_quota_et_s_abandonne_s_il_se_tait() {
    let app = app().await;
    let fleet = fleet(&app, "PC-DEPOTS").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let (_, held) = msi_version(&app, &token, "Envoi lent").await;
    let (_, other) = msi_version(&app, &token, "Autre paquet").await;

    let (tx, status, code) = held_upload(&app, &token, &held, None);
    tx.send(vec![1; 10_000]).await.expect("premier morceau");
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(
        std::fs::read_dir(app.store.root().join("tmp"))
            .expect("tmp")
            .count(),
        1,
        "un temporaire pour le dépôt en cours"
    );

    // Même version : refusé avant lecture du corps.
    let twice = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{held}/file?file_name=lent.msi"),
            &token,
            vec![2; 10],
        )
        .await;
    twice.expect(StatusCode::CONFLICT);
    assert_eq!(twice.code(), "upload_in_progress");

    // Le dépôt en cours réserve 64 Kio des 100 Kio : 40 000 octets de plus dépassent le quota.
    let over = app
        .call_raw(
            Method::PUT,
            &format!("/package-versions/{other}/file?file_name=autre.msi"),
            &token,
            vec![9; 40_000],
        )
        .await;
    over.expect(StatusCode::CONFLICT);
    assert_eq!(over.code(), "quota_exceeded");

    // Plus rien ne vient : abandon au délai d'inactivité, temporaire supprimé.
    let status = tokio::time::timeout(std::time::Duration::from_secs(5), status)
        .await
        .expect("abandon dans le délai")
        .expect("statut");
    assert_eq!(status, StatusCode::BAD_REQUEST);
    drop(tx);
    assert_eq!(code.await.expect("code"), "upload_timeout");
    assert_eq!(
        std::fs::read_dir(app.store.root().join("tmp"))
            .expect("tmp")
            .count(),
        0,
        "temporaire supprimé"
    );

    // Réservation rendue : le second dépôt passe.
    app.call_raw(
        Method::PUT,
        &format!("/package-versions/{other}/file?file_name=autre.msi"),
        &token,
        vec![9; 40_000],
    )
    .await
    .expect(StatusCode::OK);
}

/// #320 : un dépôt en cours ne réserve que la taille qu'il annonce ; une annonce qui ne tient pas
/// au quota est refusée avant lecture du corps, et un corps plus grand que l'annonce est refusé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_depot_reserve_sa_taille_annoncee_et_pas_davantage() {
    let app = app().await;
    let fleet = fleet(&app, "PC-TAILLES").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let (_, held) = msi_version(&app, &token, "Envoi lent").await;
    let (_, other) = msi_version(&app, &token, "Autre paquet").await;
    let (_, third) = msi_version(&app, &token, "Troisième paquet").await;

    let (slow, slow_status, _) = held_upload(&app, &token, &held, Some(60_000));
    slow.send(vec![1; 1_000]).await.expect("premier morceau");
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    // 60 000 retenus sur 100 Kio : 50 000 de plus ne tiennent pas.
    let (tx, status, code) = held_upload(&app, &token, &other, Some(50_000));
    assert_eq!(status.await.expect("statut"), StatusCode::CONFLICT);
    assert_eq!(code.await.expect("code"), "quota_exceeded");
    drop(tx);

    // 40 000 tiennent à côté (la taille au plus d'un fichier, 64 Kio, ne l'aurait pas permis).
    let (tx, status, _) = held_upload(&app, &token, &other, Some(40_000));
    tx.send(vec![2; 40_000]).await.expect("corps");
    drop(tx);
    assert_eq!(status.await.expect("statut"), StatusCode::OK);

    // Annonce fausse : refusé dès que le corps la dépasse.
    let (tx, status, code) = held_upload(&app, &token, &third, Some(10));
    tx.send(vec![3; 5_000]).await.expect("corps");
    drop(tx);
    assert_eq!(status.await.expect("statut"), StatusCode::BAD_REQUEST);
    assert_eq!(code.await.expect("code"), "invalid");

    drop(slow);
    slow_status.abort();
}

/// #339 : « Annuler » pendant une installation demande tout de suite son arrêt à l'agent, pour ce
/// seul déploiement, et l'audit dit à qui.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn annuler_un_deploiement_en_cours_previent_l_agent() {
    let app = app().await;
    let fleet = fleet(&app, "PC-ANNULATION").await;
    let token = app.token(&fleet.org, &random_user(), "technician");
    let scope = OrgScope::system_for(fleet.org.clone(), "test");
    app.hub.set_online(fleet.machine.agent_id, true);
    app.db
        .set_machine_connected(
            &scope,
            fleet.machine.id,
            "9.9.9",
            &[AgentCapability::Packages, AgentCapability::DeploymentCancel],
        )
        .await
        .expect("agent récent");
    let (_, version_id) = msi_version(&app, &token, "Bloqué").await;
    app.call_raw(
        Method::PUT,
        &format!("/package-versions/{version_id}/file?file_name=bloque.msi"),
        &token,
        vec![9; 1_000],
    )
    .await
    .expect(StatusCode::OK);
    let mut ids = Vec::new();
    for name in ["Annulé", "Gardé"] {
        let created = app
            .post(
                "/deployments",
                &token,
                json!({
                    "name": name,
                    "package_version_id": version_id,
                    "group_id": fleet.group.id,
                    "max_concurrency": 5
                }),
            )
            .await;
        created.expect(StatusCode::CREATED);
        let id = DeploymentId(
            created.json()["id"]
                .as_str()
                .expect("id")
                .parse()
                .expect("uuid"),
        );
        let now = OffsetDateTime::now_utc();
        let claim = TargetClaim {
            machine_id: fleet.machine.id,
            download_token_hash: None,
        };
        let claimed = app
            .db
            .claim_targets(&scope, id, &[claim], 5, now, now + time::Duration::hours(1))
            .await
            .expect("réservation");
        assert_eq!(claimed.len(), 1);
        ids.push(id);
    }
    let cancelled = app
        .post(
            &format!("/deployments/{}/cancel", ids[0]),
            &token,
            json!({}),
        )
        .await;
    cancelled.expect(StatusCode::OK);
    assert_eq!(cancelled.json()["counts"]["running"], 1);
    let stops: Vec<_> = app
        .hub
        .sent_to(&fleet.machine.agent_id)
        .into_iter()
        .filter(|message| matches!(message, ServerMessage::CancelDeployment { .. }))
        .collect();
    assert_eq!(
        stops,
        [ServerMessage::CancelDeployment {
            deployment_id: ids[0]
        }]
    );
}
