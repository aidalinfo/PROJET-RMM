//! Test réel D2 (ADR 0002) : une vraie instance Better Auth (paquet `@rmm/better-auth-fixture`) émet
//! un jeton par `/api/auth/token` et publie son JWKS ; on le vérifie localement avec
//! `rmm-server-auth`. Ce test ÉCHOUE (il ne se saute pas) si `node` ou la fixture manquent.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;

use rmm_server_auth::{AuthError, JwksVerifier, OrgId, StaticJwks, VerifierConfig};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Probe {
    better_auth_version: String,
    token: String,
    token_without_org: String,
    session_token: String,
    session_token_raw: String,
    get_session_jwt: Option<String>,
    jwks: serde_json::Value,
    expected: Expected,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    sub: String,
    email: String,
    org_id: String,
    org_role: String,
    user_role: String,
    iss: String,
    aud: String,
}

fn run_probe() -> Probe {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/better-auth-fixture/probe.mjs");
    assert!(script.is_file(), "fixture absente : {}", script.display());
    let fixture_dir = script.parent().expect("dossier de la fixture");
    assert!(
        fixture_dir.join("node_modules/better-auth").exists(),
        "dépendances de la fixture absentes (pnpm install) dans {}",
        fixture_dir.display()
    );
    let output = Command::new("node")
        .arg(&script)
        .current_dir(fixture_dir)
        .output()
        .expect("impossible de lancer `node` : il est requis par ce test");
    assert!(
        output.status.success(),
        "la sonde Better Auth a échoué ({}) :\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("sortie JSON de la sonde")
}

fn verifier(probe: &Probe) -> JwksVerifier<StaticJwks> {
    let config = VerifierConfig::new(&probe.expected.iss, &probe.expected.aud);
    JwksVerifier::new(StaticJwks::new(probe.jwks.to_string()), config)
}

#[tokio::test]
async fn jeton_better_auth_verifie_localement() {
    let probe = run_probe();
    assert!(
        probe.better_auth_version.starts_with("1.7."),
        "version inattendue : {}",
        probe.better_auth_version
    );
    let verifier = verifier(&probe);

    // /api/auth/token : un JWT vérifiable avec le seul JWKS, sans base ni rappel de Nitro.
    let claims = verifier
        .verify(&probe.token)
        .await
        .expect("jeton /api/auth/token");
    let expected = &probe.expected;
    assert_eq!(claims.user_id, expected.sub);
    assert_eq!(claims.email, expected.email);
    assert_eq!(
        claims.user_role.as_deref(),
        Some(expected.user_role.as_str())
    );
    assert_eq!(claims.org_id, Some(OrgId::new(&expected.org_id)));
    assert_eq!(claims.org_role.as_deref(), Some(expected.org_role.as_str()));
    let org = claims.require_org().expect("organisation active");
    assert_eq!(org.org_id.as_str(), expected.org_id);
    assert_eq!(org.org_role, expected.org_role);

    // En-tête `set-auth-jwt` de /get-session : même nature de jeton, mêmes revendications.
    let header_jwt = probe
        .get_session_jwt
        .as_deref()
        .expect("en-tête set-auth-jwt");
    let from_header = verifier
        .verify(header_jwt)
        .await
        .expect("jeton set-auth-jwt");
    assert_eq!(from_header.org_id, claims.org_id);
}

#[tokio::test]
async fn jeton_sans_organisation_active_refuse_par_require_org() {
    let probe = run_probe();
    let claims = verifier(&probe)
        .verify(&probe.token_without_org)
        .await
        .expect("jeton émis avant toute organisation");
    assert_eq!(claims.org_id, None);
    assert_eq!(claims.require_org(), Err(AuthError::NoActiveOrganization));
}

#[tokio::test]
async fn jeton_de_session_opaque_non_verifiable() {
    let probe = run_probe();
    let verifier = verifier(&probe);
    // Cookie `better-auth.session_token` = `<jeton>.<signature HMAC>` : deux segments, pas un JWS.
    // Le refus doit être « mal formé », pas « signature invalide » : c'est ce qui documente
    // l'opacité du jeton de session.
    for opaque in [&probe.session_token, &probe.session_token_raw] {
        let result = verifier.verify(opaque).await;
        assert!(
            matches!(result, Err(AuthError::Malformed(_))),
            "jeton de session accepté ou mal classé : {result:?}"
        );
    }
}

#[tokio::test]
async fn jeton_better_auth_refuse_pour_une_autre_audience() {
    let probe = run_probe();
    let config = VerifierConfig::new(&probe.expected.iss, "autre-service");
    let verifier = JwksVerifier::new(StaticJwks::new(probe.jwks.to_string()), config);
    assert_eq!(
        verifier.verify(&probe.token).await,
        Err(AuthError::InvalidAudience)
    );
}
