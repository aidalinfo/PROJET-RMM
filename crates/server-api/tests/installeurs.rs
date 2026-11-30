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
