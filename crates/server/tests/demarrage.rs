//! Démarrage du binaire refusé sans JWKS de la console (pas de base nécessaire : la configuration
//! est lue avant toute connexion).

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

use std::process::Command;

fn serve(vars: &[(&str, &str)]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rmm-server"));
    command.arg("serve").env_clear();
    for (name, value) in vars {
        command.env(name, value);
    }
    command.output().expect("lancement de rmm-server")
}

#[test]
fn sans_jwks_le_serveur_refuse_de_demarrer_avec_un_message_clair() {
    let output = serve(&[("DATABASE_URL", "postgres://rmm:mdp-de-test@127.0.0.1:1/rmm")]);
    assert!(!output.status.success(), "code de sortie non nul attendu");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("RMM_CONSOLE_JWKS_URL"), "{stderr}");
    assert!(stderr.contains("RMM_CONSOLE_API_DISABLED"), "{stderr}");
    assert!(
        !stderr.contains("mdp-de-test"),
        "aucun secret dans le message"
    );
}

#[test]
fn la_desactivation_contradictoire_est_refusee() {
    let output = serve(&[
        ("DATABASE_URL", "postgres://rmm:mdp-de-test@127.0.0.1:1/rmm"),
        ("RMM_CONSOLE_API_DISABLED", "true"),
        ("RMM_CONSOLE_JWKS_URL", "http://console:3000/api/auth/jwks"),
        ("RMM_JWT_ISSUER", "http://console:3000"),
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("RMM_CONSOLE_API_DISABLED"), "{stderr}");
}
