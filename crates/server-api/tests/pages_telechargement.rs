//! Page publique de téléchargement de l'agent Android, une par organisation (ADR 0027) : réglage
//! réservé à owner et admin, page servie sans compte, mot de passe vérifié et jamais rendu ni
//! audité, essais bornés, régénération qui tue l'ancien lien, et rien d'autre que l'APK.
//!
//! Binaire de test à part : il est seul à publier une version Android **active** pendant qu'il
//! tourne (la page sert la plus haute de l'instance).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use axum::http::header::RETRY_AFTER;
use axum::http::{Method, StatusCode};
use common::*;
use rmm_server_core::OrgScope;
use rmm_server_core::repo::download_pages::{Attempt, MAX_ATTEMPTS};
use serde_json::json;

const PASSWORD: &str = "Téléphones du parc 2026";

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_page_publique_sert_l_apk_courant_et_seulement_lui() {
    let app = app().await;
    let org = random_org();
    let owner = app.instance_admin_token(&org, &random_user(), "owner");
    let phone = ip("198.51.100.42");
    let public = |method: Method, uri: String, body: Option<serde_json::Value>| {
        let app = &app;
        async move { app.call_from(phone, &[], method, &uri, None, body).await }
    };

    // Réglage réservé à owner et admin.
    for role in ["technician", "viewer"] {
        let token = app.token(&org, &random_user(), role);
        app.get("/download-page", &token)
            .await
            .expect(StatusCode::FORBIDDEN);
    }
    let initial = app.get("/download-page", &owner).await;
    initial.expect(StatusCode::OK);
    assert_eq!(initial.json()["enabled"], false);
    assert!(initial.json()["path"].is_null());

    // Activée sans mot de passe : un lien `/d/<32 caractères>`.
    let page = app
        .call(
            Method::PUT,
            "/download-page",
            &owner,
            Some(json!({ "enabled": true })),
        )
        .await;
    page.expect(StatusCode::OK);
    let path = page.json()["path"].as_str().expect("chemin").to_owned();
    let slug = path.strip_prefix("/d/").expect("/d/…").to_owned();
    assert_eq!(slug.len(), 32, "{slug}");

    // La page répond avant toute publication de ce test ; puis un APK plus récent est publié.
    let none = public(Method::GET, format!("/download-pages/{slug}"), None).await;
    none.expect(StatusCode::OK);
    let latest_before = none.json()["apk"].clone();
    let version = format!(
        "99.{}.0",
        u16::from_le_bytes(random_key()[..2].try_into().expect("2 octets"))
    );
    let apk_bytes = b"APK de la page publique".to_vec();
    let published = app
        .call_raw(
            Method::PUT,
            &format!(
                "/agent-releases?version={version}&os_family=android&arch=aarch64&file_name=rmm-agent-{version}.apk"
            ),
            &owner,
            apk_bytes.clone(),
        )
        .await;
    published.expect(StatusCode::CREATED);
    let published = published.json();
    let apk_id = published["id"].as_str().expect("id").to_owned();
    assert_ne!(latest_before["version"], json!(version));

    // Sans compte, depuis le téléphone : version, taille, SHA-256 de l'APK courant.
    let shown = public(Method::GET, format!("/download-pages/{slug}"), None).await;
    shown.expect(StatusCode::OK);
    let shown = shown.json();
    assert_eq!(shown["password_required"], false);
    assert_eq!(shown["apk"]["version"], json!(version));
    assert_eq!(shown["apk"]["size_bytes"], json!(apk_bytes.len()));
    assert_eq!(shown["apk"]["sha256"], published["sha256"]);
    assert_eq!(
        shown.as_object().map(|o| o.len()),
        Some(2),
        "la page ne dit rien d'autre : {shown}"
    );

    // Télécharger : un lien à durée limitée vers l'APK, rien d'autre.
    let link = public(
        Method::POST,
        format!("/download-pages/{slug}/link"),
        Some(json!({})),
    )
    .await;
    link.expect(StatusCode::CREATED);
    let link = link.json();
    let download = link["path"].as_str().expect("chemin").to_owned();
    assert!(
        download.starts_with("/api/v1/agent-downloads/rmm_apk_"),
        "{download}"
    );
    assert!(!link.to_string().contains("rmm_enr_"), "{link}");
    let file = public(
        Method::GET,
        download
            .strip_prefix("/api/v1")
            .expect("préfixe")
            .to_owned(),
        None,
    )
    .await;
    file.expect(StatusCode::OK);
    assert_eq!(file.body.as_ref(), apk_bytes.as_slice());

    // Un mot de passe : trop court refusé ; défini, il n'est jamais rendu.
    app.call(
        Method::PUT,
        "/download-page",
        &owner,
        Some(json!({ "enabled": true, "password": "court" })),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    app.call(
        Method::PUT,
        "/download-page",
        &owner,
        Some(json!({ "enabled": true, "password": PASSWORD, "remove_password": true })),
    )
    .await
    .expect(StatusCode::BAD_REQUEST);
    let protected = app
        .call(
            Method::PUT,
            "/download-page",
            &owner,
            Some(json!({ "enabled": true, "password": PASSWORD })),
        )
        .await;
    protected.expect(StatusCode::OK);
    assert_eq!(protected.json()["password_set"], true);
    assert_eq!(protected.json()["path"], json!(path), "même lien");
    assert!(!protected.text().contains(PASSWORD));

    // Protégée : rien de l'APK avant le mot de passe.
    let locked = public(Method::GET, format!("/download-pages/{slug}"), None).await;
    locked.expect(StatusCode::OK);
    assert_eq!(locked.json()["password_required"], true);
    assert!(locked.json()["apk"].is_null());
    let missing = public(
        Method::POST,
        format!("/download-pages/{slug}/link"),
        Some(json!({})),
    )
    .await;
    missing.expect(StatusCode::UNAUTHORIZED);
    assert_eq!(missing.code(), "password_required");
    let wrong = public(
        Method::POST,
        format!("/download-pages/{slug}/link"),
        Some(json!({ "password": "pas le bon mot de passe" })),
    )
    .await;
    wrong.expect(StatusCode::FORBIDDEN);
    assert_eq!(wrong.code(), "invalid_password");
    // NFKC, comme Better Auth : « é » décomposé est le même mot de passe.
    let decomposed = PASSWORD.replace('é', "e\u{301}");
    let granted = public(
        Method::POST,
        format!("/download-pages/{slug}/link"),
        Some(json!({ "password": decomposed })),
    )
    .await;
    granted.expect(StatusCode::CREATED);
    assert_eq!(granted.json()["apk"]["version"], json!(version));

    // Essais épuisés (réservés directement : chaque essai HTTP coûte un calcul scrypt) : 429 avec
    // Retry-After, même avec le bon mot de passe.
    for _ in 0..MAX_ATTEMPTS {
        assert!(matches!(
            app.db
                .reserve_download_page_attempt(&slug)
                .await
                .expect("essai"),
            Attempt::Reserved { .. }
        ));
    }
    let throttled = public(
        Method::POST,
        format!("/download-pages/{slug}/link"),
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    throttled.expect(StatusCode::TOO_MANY_REQUESTS);
    let retry: u64 = throttled
        .headers
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .expect("Retry-After");
    assert!((1..=15 * 60).contains(&retry), "{retry}");

    // Régénérer : l'ancien lien est mort, le nouveau repart sans essai consommé.
    let regenerated = app
        .call(Method::POST, "/download-page/regenerate", &owner, None)
        .await;
    regenerated.expect(StatusCode::OK);
    let new_path = regenerated.json()["path"]
        .as_str()
        .expect("chemin")
        .to_owned();
    assert_ne!(new_path, path);
    assert_eq!(regenerated.json()["password_set"], true);
    let new_slug = new_path.strip_prefix("/d/").expect("/d/…").to_owned();
    let old = public(Method::GET, format!("/download-pages/{slug}"), None).await;
    old.expect(StatusCode::NOT_FOUND);
    let unknown = public(
        Method::GET,
        format!("/download-pages/{}", "A".repeat(32)),
        None,
    )
    .await;
    unknown.expect(StatusCode::NOT_FOUND);
    assert_eq!(old.body, unknown.body, "même réponse : aucune énumération");
    public(
        Method::POST,
        format!("/download-pages/{new_slug}/link"),
        Some(json!({ "password": PASSWORD })),
    )
    .await
    .expect(StatusCode::CREATED);

    // Mot de passe retiré, puis page désactivée : introuvable.
    let open = app
        .call(
            Method::PUT,
            "/download-page",
            &owner,
            Some(json!({ "enabled": false, "remove_password": true })),
        )
        .await;
    open.expect(StatusCode::OK);
    assert_eq!(open.json()["password_set"], false);
    public(Method::GET, format!("/download-pages/{new_slug}"), None)
        .await
        .expect(StatusCode::NOT_FOUND);
    public(
        Method::POST,
        format!("/download-pages/{new_slug}/link"),
        Some(json!({})),
    )
    .await
    .expect(StatusCode::NOT_FOUND);

    // Audit de l'organisation : réglages, régénération, essai faux (adresse du téléphone) et liens ;
    // jamais le mot de passe ni son haché.
    let entries = app
        .db
        .list_audit(
            &OrgScope::system_for(org.clone(), "test"),
            rmm_server_core::PageRequest::first(200),
        )
        .await
        .expect("audit")
        .items;
    let actions: Vec<&str> = entries.iter().map(|e| e.action.as_str()).collect();
    for expected in [
        "download_page.update",
        "download_page.regenerate",
        "download_page.unlock_failed",
        "agent_release.link",
        "agent_release.download",
    ] {
        assert!(
            actions.contains(&expected),
            "{expected} absent : {actions:?}"
        );
    }
    assert!(
        entries
            .iter()
            .any(|e| e.action == "download_page.unlock_failed"
                && e.source_ip.map(|ip| ip.to_string()).as_deref() == Some("198.51.100.42"))
    );
    for entry in &entries {
        let details = entry.details.to_string();
        assert!(!details.contains(PASSWORD), "{details}");
        assert!(!details.contains("pas le bon"), "{details}");
        // Un haché a la forme `<32 hex>:<128 hex>` : aucune suite de 128 chiffres hexadécimaux.
        let longest_hex = details
            .split(|c: char| !c.is_ascii_hexdigit())
            .map(str::len)
            .max()
            .unwrap_or(0);
        assert!(longest_hex < 128, "{details}");
    }

    // L'APK de ce test ne survit pas au test.
    app.call(
        Method::DELETE,
        &format!("/agent-releases/{apk_id}"),
        &owner,
        None,
    )
    .await
    .expect(StatusCode::NO_CONTENT);
}
