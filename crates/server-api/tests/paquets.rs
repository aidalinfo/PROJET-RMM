//! Lot 5 par l'API : dépôt du fichier en flux (empreinte calculée par le serveur, taille maximale,
//! quota), retrait sans casser l'historique, fenêtres de maintenance, déploiements (création,
//! suivi, annulation, relance), correctifs Windows (relevé par l'agent, installation déclenchée).

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_protocol::package::WindowsUpdate;
use serde_json::json;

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

    // Machine hors ligne : relevé impossible, rien en file.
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
