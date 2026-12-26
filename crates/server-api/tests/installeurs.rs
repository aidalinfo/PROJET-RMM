//! Installeurs de l'agent téléchargés depuis la console (ADR 0015) : publication d'un paquet Linux à
//! côté du binaire, téléchargement authentifié (`manage_enrollment`), refus sans jeton ou sans
//! capacité, version retirée introuvable, téléchargement audité dans l'organisation.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::header::{CONTENT_DISPOSITION, ETAG};
use axum::http::{Method, StatusCode};
use common::*;
use rmm_server_core::OrgScope;

fn unique_version() -> String {
    format!(
        "9.7.0-inst.{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    )
}

/// Publie `body` comme administrateur de l'instance ; rend la version créée (JSON).
async fn publish(
    app: &TestApp,
    admin: &str,
    version: &str,
    query: &str,
    body: &[u8],
) -> serde_json::Value {
    let resp = app
        .call_raw(
            Method::PUT,
            &format!("/agent-releases?version={version}&{query}"),
            admin,
            body.to_vec(),
        )
        .await;
    resp.expect(StatusCode::CREATED);
    resp.json()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_installeur_se_telecharge_authentifie_et_audite() {
    let app = app().await;
    let org = random_org();
    let admin = app.instance_admin_token(&org, &random_user(), "owner");
    let version = unique_version();

    // Un .deb à côté du binaire de la même version, du même système et de la même architecture.
    let binary = publish(
        &app,
        &admin,
        &version,
        "os_family=linux&arch=x86_64&file_name=rmm-agent",
        b"binaire nu",
    )
    .await;
    assert_eq!(binary["kind"], "binary", "type par défaut");
    let deb_bytes = b"paquet debian de l'agent".to_vec();
    let deb_name = format!("rmm-agent_{version}-1_amd64.deb");
    let deb = publish(
        &app,
        &admin,
        &version,
        &format!("os_family=linux&arch=x86_64&kind=deb&file_name={deb_name}"),
        &deb_bytes,
    )
    .await;
    assert_eq!(deb["kind"], "deb");
    let deb_id = deb["id"].as_str().expect("id").to_owned();
    let sha256 = deb["sha256"].as_str().expect("sha256").to_owned();

    // Un paquet Linux pour Windows est refusé.
    let refused = app
        .call_raw(
            Method::PUT,
            &format!(
                "/agent-releases?version={version}&os_family=windows&arch=x86_64&kind=deb&file_name=a.deb"
            ),
            &admin,
            b"x".to_vec(),
        )
        .await;
    refused.expect(StatusCode::BAD_REQUEST);

    // Le technicien (manage_enrollment) télécharge le fichier publié, octet pour octet.
    let uri = format!("/agent-releases/{deb_id}/file");
    let technician = app.token(&org, &random_user(), "technician");
    let resp = app.get(&uri, &technician).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.body.as_ref(), deb_bytes.as_slice());
    assert_eq!(
        resp.headers.get(ETAG).and_then(|v| v.to_str().ok()),
        Some(format!("\"{sha256}\"").as_str())
    );
    assert_eq!(
        resp.headers
            .get(CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
        Some(format!("attachment; filename=\"{deb_name}\"").as_str())
    );

    // Sans jeton : 401. Sans la capacité (lecteur) : 403.
    let anonymous = app
        .call_from(ip(PEER), &[], Method::GET, &uri, None, None)
        .await;
    anonymous.expect(StatusCode::UNAUTHORIZED);
    let viewer = app.token(&org, &random_user(), "viewer");
    let forbidden = app.get(&uri, &viewer).await;
    forbidden.expect(StatusCode::FORBIDDEN);

    // Le téléchargement est audité dans l'organisation du technicien.
    let audit = audit_actions(&app, &OrgScope::system_for(org.clone(), "test")).await;
    assert!(
        audit
            .iter()
            .any(|(action, _, _)| action == "agent_release.download"),
        "téléchargement absent de l'audit : {audit:?}"
    );

    // Retirée : introuvable.
    app.call(
        Method::DELETE,
        &format!("/agent-releases/{deb_id}"),
        &admin,
        None,
    )
    .await
    .expect(StatusCode::NO_CONTENT);
    app.get(&uri, &technician)
        .await
        .expect(StatusCode::NOT_FOUND);
}

/// ADR 0044 : la signature d'une mise à jour est facultative, rendue telle quelle, et refusée si elle
/// est mal formée ou posée sur un fichier qui ne sert pas à l'auto-mise à jour.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_signature_d_une_mise_a_jour_se_publie_avec_le_binaire() {
    let app = app().await;
    let org = random_org();
    let admin = app.instance_admin_token(&org, &random_user(), "owner");
    let version = unique_version();
    let signature = format!("v1:{}", "a5".repeat(64));

    for refused in [
        "os_family=linux&arch=x86_64&file_name=rmm-agent&signature=v1:abcd".to_owned(),
        format!("os_family=linux&arch=x86_64&kind=deb&file_name=a.deb&signature={signature}"),
        format!("os_family=android&arch=aarch64&file_name=a.apk&signature={signature}"),
    ] {
        app.call_raw(
            Method::PUT,
            &format!("/agent-releases?version={version}&{refused}"),
            &admin,
            b"x".to_vec(),
        )
        .await
        .expect(StatusCode::BAD_REQUEST);
    }
    let signed = publish(
        &app,
        &admin,
        &version,
        &format!("os_family=linux&arch=x86_64&file_name=rmm-agent&signature={signature}"),
        b"binaire",
    )
    .await;
    assert_eq!(signed["update_signature"], signature.as_str());
    let unsigned = publish(
        &app,
        &admin,
        &version,
        "os_family=linux&arch=aarch64&file_name=rmm-agent",
        b"binaire",
    )
    .await;
    // Champ toujours présent : l'outil de publication reconnaît ainsi un serveur qui le transporte.
    assert_eq!(
        unsigned.get("update_signature"),
        Some(&serde_json::Value::Null)
    );
}

/// Lot 13 (ADR 0020) : l'APK Android se publie (`.apk` exigé), puis se télécharge **sans compte**
/// depuis le téléphone par un lien à durée limitée créé par qui enrôle ; type MIME de l'APK, audit
/// dans l'organisation du lien (avec l'adresse du téléphone). Un lien inconnu, d'une autre version
/// que l'APK, ou d'une version retirée est refusé.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_apk_android_se_telecharge_sans_compte_par_un_lien_limite() {
    let app = app().await;
    let org = random_org();
    let admin = app.instance_admin_token(&org, &random_user(), "owner");
    let version = unique_version();

    // Android : un fichier qui n'est pas un APK est refusé à la publication.
    app.call_raw(
        Method::PUT,
        &format!(
            "/agent-releases?version={version}&os_family=android&arch=aarch64&file_name=rmm-agent"
        ),
        &admin,
        b"x".to_vec(),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    let apk_bytes = b"PK\x03\x04 apk de l'agent".to_vec();
    let apk = publish(
        &app,
        &admin,
        &version,
        "os_family=android&arch=aarch64&file_name=rmm-agent.apk",
        &apk_bytes,
    )
    .await;
    let apk_id = apk["id"].as_str().expect("id").to_owned();
    let windows = publish(
        &app,
        &admin,
        &version,
        "os_family=windows&arch=x86_64&file_name=rmm-agent.exe",
        b"exe",
    )
    .await;

    // Le lecteur ne crée pas de lien ; le technicien (manage_enrollment), si.
    let links = format!("/agent-releases/{apk_id}/download-links");
    let viewer = app.token(&org, &random_user(), "viewer");
    app.call(Method::POST, &links, &viewer, Some(serde_json::json!({})))
        .await
        .expect(StatusCode::FORBIDDEN);
    let technician = app.token(&org, &random_user(), "technician");
    // Un installeur d'un autre système reste réservé à la console ; au-delà de 7 jours, refusé.
    app.call(
        Method::POST,
        &format!(
            "/agent-releases/{}/download-links",
            windows["id"].as_str().expect("id")
        ),
        &technician,
        Some(serde_json::json!({})),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    app.call(
        Method::POST,
        &links,
        &technician,
        Some(serde_json::json!({ "valid_for_secs": 8 * 86400 })),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    let created = app
        .call(
            Method::POST,
            &links,
            &technician,
            Some(serde_json::json!({})),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let created = created.json();
    let path = created["path"].as_str().expect("chemin").to_owned();
    assert!(
        path.starts_with("/api/v1/agent-downloads/rmm_apk_"),
        "{path}"
    );
    let uri = path.strip_prefix("/api/v1").expect("préfixe").to_owned();

    // Le téléphone télécharge sans aucun jeton, depuis une adresse quelconque.
    let phone: std::net::IpAddr = "198.51.100.7".parse().expect("ip");
    let resp = app
        .call_from(phone, &[], Method::GET, &uri, None, None)
        .await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.body.as_ref(), apk_bytes.as_slice());
    assert_eq!(
        resp.headers
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/vnd.android.package-archive")
    );
    assert_eq!(
        resp.headers
            .get(CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok()),
        Some("attachment; filename=\"rmm-agent.apk\"")
    );
    // Audit dans l'organisation du lien : création et téléchargement, avec l'adresse du téléphone.
    let audit = audit_actions(&app, &OrgScope::system_for(org.clone(), "test")).await;
    assert!(
        audit
            .iter()
            .any(|(action, _, _)| action == "agent_release.link")
    );
    assert!(
        audit
            .iter()
            .any(|(action, _, ip)| action == "agent_release.download"
                && ip.as_deref() == Some("198.51.100.7")),
        "{audit:?}"
    );

    // Lien inconnu ou mal formé : 404, sans dire pourquoi.
    for bogus in [
        "/agent-downloads/rmm_apk_inconnu".to_owned(),
        format!("/agent-downloads/rmm_apk_{}", "A".repeat(43)),
    ] {
        app.call_from(phone, &[], Method::GET, &bogus, None, None)
            .await
            .expect(StatusCode::NOT_FOUND);
    }
    // #59 : un lien sert au plus `max_downloads` fois (l'audit est borné d'autant), puis 404 ; un
    // lien révoqué ne sert plus rien. Le lecteur ne révoque pas.
    let capped = app
        .call(
            Method::POST,
            &links,
            &technician,
            Some(serde_json::json!({ "max_downloads": 2 })),
        )
        .await;
    capped.expect(StatusCode::CREATED);
    let capped = capped.json();
    assert_eq!(capped["max_downloads"], 2);
    let capped_uri = capped["path"]
        .as_str()
        .and_then(|p| p.strip_prefix("/api/v1"))
        .expect("chemin")
        .to_owned();
    for _ in 0..2 {
        app.call_from(phone, &[], Method::GET, &capped_uri, None, None)
            .await
            .expect(StatusCode::OK);
    }
    app.call_from(phone, &[], Method::GET, &capped_uri, None, None)
        .await
        .expect(StatusCode::NOT_FOUND);
    let capped_id = capped["id"].as_str().expect("id");
    let downloads = app
        .db
        .list_audit(
            &OrgScope::system_for(org.clone(), "test"),
            rmm_server_core::PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items
        .into_iter()
        .filter(|e| e.action == "agent_release.download" && e.details["link_id"] == capped_id)
        .count();
    assert_eq!(downloads, 2, "audit borné par le plafond du lien");
    app.call(
        Method::POST,
        &links,
        &technician,
        Some(serde_json::json!({ "max_downloads": 101 })),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);

    let revoke = format!(
        "/agent-download-links/{}/revoke",
        created["id"].as_str().expect("id")
    );
    app.call(Method::POST, &revoke, &viewer, None)
        .await
        .expect(StatusCode::FORBIDDEN);
    app.call(Method::POST, &revoke, &technician, None)
        .await
        .expect(StatusCode::NO_CONTENT);
    app.call_from(phone, &[], Method::GET, &uri, None, None)
        .await
        .expect(StatusCode::NOT_FOUND);
    assert!(
        audit_actions(&app, &OrgScope::system_for(org.clone(), "test"))
            .await
            .iter()
            .any(|(action, _, _)| action == "agent_release.link_revoke")
    );

    // Version retirée : le lien ne sert plus rien.
    app.call(
        Method::DELETE,
        &format!("/agent-releases/{apk_id}"),
        &admin,
        None,
    )
    .await
    .expect(StatusCode::NO_CONTENT);
    app.call_from(phone, &[], Method::GET, &uri, None, None)
        .await
        .expect(StatusCode::NOT_FOUND);
}
