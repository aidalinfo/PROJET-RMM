//! Chaîne d'accès (annexe C.7) : jeton, organisation active (C1), liste d'IP de l'organisation et
//! `X-Forwarded-For` (S14, lot 1 critère 6), contexte courant.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use rmm_server_core::OrgScope;
use rmm_server_core::repo::ip_allowlist::NewIpEntry;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn sans_jeton_valide_tout_est_refuse_en_401() {
    let app = app().await;
    let org = random_org();
    let resp = app
        .call_from(ip(PEER), &[], Method::GET, "/machines", None, None)
        .await;
    resp.expect(StatusCode::UNAUTHORIZED);
    assert_eq!(resp.code(), "unauthenticated");

    for bad in ["n-importe-quoi", "a.b.c", ""] {
        let resp = app.get("/machines", bad).await;
        resp.expect(StatusCode::UNAUTHORIZED);
    }

    // Jeton signé par une autre clé.
    let other = common::app().await;
    let forged = other.token(&org, &random_user(), "owner");
    app.get("/me", &forged)
        .await
        .expect(StatusCode::UNAUTHORIZED);

    // Jeton expiré.
    let mut payload = TestApp::payload(Some(&org), &random_user(), Some("owner"));
    payload["exp"] = json!(1_000_000);
    app.get("/me", &app.sign(&payload))
        .await
        .expect(StatusCode::UNAUTHORIZED);

    // Mauvaise audience.
    let mut payload = TestApp::payload(Some(&org), &random_user(), Some("owner"));
    payload["aud"] = json!("autre-service");
    app.get("/me", &app.sign(&payload))
        .await
        .expect(StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_requete_sans_organisation_active_ou_a_role_inconnu_est_refusee() {
    let app = app().await;
    let token = app.sign(&TestApp::payload(None, &random_user(), None));
    let resp = app.get("/machines", &token).await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "no_active_organization");

    let org = random_org();
    let resp = app
        .get("/me", &app.token(&org, &random_user(), "superuser"))
        .await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "unknown_role");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_contexte_donne_le_role_les_capacites_et_l_ip() {
    let app = app().await;
    let org = random_org();
    let user = random_user();
    let resp = app.get("/me", &app.token(&org, &user, "technician")).await;
    resp.expect(StatusCode::OK);
    let me = resp.json();
    assert_eq!(me["user_id"], user.as_str());
    assert_eq!(me["email"], format!("{user}@rmm.test"));
    assert_eq!(me["organization_id"], org.as_str());
    assert_eq!(me["role"], "technician");
    assert_eq!(me["client_ip"], PEER);
    let caps: Vec<&str> = me["capabilities"]
        .as_array()
        .expect("capacités")
        .iter()
        .filter_map(|c| c.as_str())
        .collect();
    assert!(caps.contains(&"run_commands"));
    assert!(caps.contains(&"read_event_logs"));
    assert!(!caps.contains(&"read_security_log"));
    assert!(!caps.contains(&"manage_members"));
    assert!(!caps.contains(&"view_audit"));
}

/// S14 : IP non listée + `X-Forwarded-For` forgé pointant une IP listée → 403, en direct comme
/// derrière le proxy de confiance ; la vraie IP listée passe.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn s14_une_ip_non_listee_avec_un_x_forwarded_for_forge_est_rejetee() {
    let app = app_with_proxy().await;
    let org = random_org();
    let scope = OrgScope::system_for(org.clone(), "test");
    app.db
        .add_ip_entry(
            &scope,
            NewIpEntry {
                cidr: "198.51.100.0/24".into(),
                label: "Bureau".into(),
                expires_at: None,
            },
        )
        .await
        .expect("liste");
    let token = app.token(&org, &random_user(), "owner");
    let call = |peer: &'static str, xff: &'static [&'static str]| {
        let token = token.clone();
        let app = &app;
        async move {
            app.call_from(ip(peer), xff, Method::GET, "/me", Some(&token), None)
                .await
        }
    };

    // Client direct, non listé, qui se déclare listé.
    let resp = call("203.0.113.7", &["198.51.100.20"]).await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "ip_not_allowed");
    // Derrière le proxy de confiance : l'en-tête forgé est à gauche de la vraie IP.
    let resp = call(PROXY, &["198.51.100.20, 203.0.113.7"]).await;
    resp.expect(StatusCode::FORBIDDEN);
    assert_eq!(resp.code(), "ip_not_allowed");
    // Plusieurs en-têtes : même règle.
    let resp = call(PROXY, &["198.51.100.20", "203.0.113.7"]).await;
    resp.expect(StatusCode::FORBIDDEN);
    // En-tête illisible venant du proxy : refusé.
    let resp = call(PROXY, &["n'importe quoi"]).await;
    resp.expect(StatusCode::BAD_REQUEST);

    // La vraie IP listée passe, directement ou par le proxy.
    let resp = call("198.51.100.20", &[]).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["client_ip"], "198.51.100.20");
    let resp = call(PROXY, &["198.51.100.21"]).await;
    resp.expect(StatusCode::OK);
    assert_eq!(resp.json()["client_ip"], "198.51.100.21");

    // Le refus est audité avec l'IP réelle.
    let audit = audit_actions(&app, &scope).await;
    assert!(
        audit
            .iter()
            .any(|(action, _, ip)| action == "operator_ip.denied"
                && ip.as_deref() == Some("203.0.113.7")),
        "{audit:?}"
    );

    // Une autre organisation, sans liste, n'est pas restreinte.
    let other = random_org();
    let resp = app
        .call_from(
            ip("203.0.113.7"),
            &[],
            Method::GET,
            "/me",
            Some(&app.token(&other, &random_user(), "viewer")),
            None,
        )
        .await;
    resp.expect(StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn la_liste_d_ip_se_gere_par_l_api_avec_des_cidr_valides_et_audites() {
    let app = app().await;
    let org = random_org();
    let scope = OrgScope::system_for(org.clone(), "test");
    let user = random_user();
    let token = app.token(&org, &user, "admin");

    let list = app.get("/ip-allowlist", &token).await;
    list.expect(StatusCode::OK);
    assert_eq!(list.json()["restricted"], false);
    assert_eq!(list.json()["client_ip"], PEER);

    for bad in ["10.0.0.1/24", "10.0.0.0/33", "exemple.fr", ""] {
        let resp = app
            .post(
                "/ip-allowlist",
                &token,
                json!({ "cidr": bad, "label": "x" }),
            )
            .await;
        resp.expect(StatusCode::BAD_REQUEST);
    }
    let created = app
        .post(
            "/ip-allowlist",
            &token,
            json!({ "cidr": "203.0.113.10", "label": "Poste admin" }),
        )
        .await;
    created.expect(StatusCode::CREATED);
    let entry = created.json();
    assert_eq!(entry["cidr"], "203.0.113.10/32");
    assert_eq!(entry["active"], true);
    let id = entry["id"].as_str().expect("id").to_owned();

    let list = app.get("/ip-allowlist", &token).await;
    assert_eq!(list.json()["restricted"], true);

    app.call(
        Method::PATCH,
        &format!("/ip-allowlist/{id}"),
        &token,
        Some(json!({ "label": "Poste admin (renommé)", "expires_at": "2099-01-01T00:00:00Z" })),
    )
    .await
    .expect(StatusCode::OK);
    let both = app
        .call(
            Method::PATCH,
            &format!("/ip-allowlist/{id}"),
            &token,
            Some(json!({ "clear_expiration": true, "expires_at": "2099-01-01T00:00:00Z" })),
        )
        .await;
    both.expect(StatusCode::BAD_REQUEST);
    app.call(Method::DELETE, &format!("/ip-allowlist/{id}"), &token, None)
        .await
        .expect(StatusCode::NO_CONTENT);

    let audit = audit_actions(&app, &scope).await;
    for action in [
        "ip_allowlist.add",
        "ip_allowlist.update",
        "ip_allowlist.delete",
    ] {
        assert!(
            audit
                .iter()
                .any(|(a, actor, ip)| a == action && actor == &user && ip.as_deref() == Some(PEER)),
            "{action} absent de l'audit : {audit:?}"
        );
    }
}
