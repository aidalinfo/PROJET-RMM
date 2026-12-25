//! Renouvellement des épingles du serveur, vu de l'agent (issue #70, AG-CRYPTO-01).
//!
//! Tests de **caractérisation** : ils décrivent ce que fait l'agent aujourd'hui quand le certificat ou
//! la clé d'identité du serveur change, pas une politique. Aucune transition automatique n'existe :
//! l'agent refuse, réessaie, et ne change d'épingle que si un administrateur du poste modifie sa
//! configuration ou son état, puis relance l'agent.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use common::{
    AgentFiles, FakeServer, RunningAgent, STEP, TlsIdentity, is_connected, random_signing_key,
};
use rmm_agent::{ConnectError, KeyStore};

const TOKEN: &str = "jeton-de-groupe-70";

/// Enrôle un agent neuf auprès de `server`, puis ferme la connexion.
async fn enroll(server: &FakeServer) -> AgentFiles {
    let files = AgentFiles::new(&server.url(), server.tls().fingerprint(), Some(TOKEN), "");
    let mut agent = files.agent();
    let (enrolled, _) = tokio::join!(agent.connect_once(), server.accept_session(30));
    enrolled.expect("enrôlement");
    files
}

/// Remplace l'épingle dans `agent.toml`, comme un administrateur du poste.
fn change_pin(files: &AgentFiles, from: &TlsIdentity, to: &TlsIdentity) {
    let before = files.config_text();
    let after = before.replace(
        &hex::encode(from.fingerprint()),
        &hex::encode(to.fingerprint()),
    );
    assert_ne!(before, after, "l'ancienne épingle figure dans agent.toml");
    std::fs::write(&files.config_path, after).expect("écriture de la configuration");
}

/// Une tentative de l'agent vers `server` échoue pendant TLS : aucune donnée applicative ne passe.
async fn refused_by_pin(files: &AgentFiles, server: &FakeServer) {
    let mut agent = files.agent();
    let (agent_side, server_side) = tokio::join!(
        tokio::time::timeout(STEP, agent.connect_once()),
        server.accept_tls(),
    );
    let error = agent_side.expect("délai").err().expect("refus attendu");
    assert!(matches!(error, ConnectError::Tls(_)), "{error:?}");
    assert!(server_side.is_err(), "la poignée de main TLS n'aboutit pas");
}

/// Une tentative de l'agent vers `server` échoue parce que la clé d'identité n'est pas la sienne.
async fn refused_by_server_key(files: &AgentFiles, server: &FakeServer) {
    let mut agent = files.agent();
    let (agent_side, _) = tokio::join!(agent.connect_once(), server.accept_session(30));
    let error = agent_side.err().expect("refus attendu");
    assert!(
        matches!(error, ConnectError::ServerKeyMismatch),
        "{error:?}"
    );
}

/// Certificat remplacé sous un agent en marche : il refuse et insiste ; l'ancien certificat remis en
/// place le ramène seul, sans intervention sur le poste.
#[tokio::test]
async fn un_agent_en_marche_refuse_le_nouveau_certificat_et_revient_avec_l_ancien() {
    let server = FakeServer::start().await;
    let files = enroll(&server).await;
    let mut agent = RunningAgent::start(files.agent());
    let (conn, _) = server.accept_session(30).await;
    agent.wait_for(is_connected).await;

    let (addr, old_tls, key) = (server.addr, server.tls().clone(), server.server_key.clone());
    drop(conn);
    drop(server);
    let renewed = FakeServer::start_with(TlsIdentity::generate(), key.clone(), Some(addr)).await;
    for _ in 0..3 {
        assert!(
            renewed.accept_tls().await.is_err(),
            "nouveau certificat refusé à chaque tentative"
        );
    }
    drop(renewed);

    let restored = FakeServer::start_with(old_tls, key, Some(addr)).await;
    let (_conn, auth) = restored.accept_session(30).await;
    assert_eq!(auth.enrollment_token, None);
    agent.wait_for(is_connected).await;
    agent.stop().await;
}

/// Renouvellement du seul certificat : l'épingle écrite d'avance dans `agent.toml` ne dérange pas
/// l'agent en marche, qui ne relit pas sa configuration ; elle prend effet au redémarrage de
/// l'agent. L'identité est gardée, sans jeton, et l'ancien certificat est ensuite refusé.
#[tokio::test]
async fn une_nouvelle_epingle_ne_prend_effet_qu_au_redemarrage_de_l_agent() {
    let server = FakeServer::start().await;
    let files = enroll(&server).await;
    let mut agent = RunningAgent::start(files.agent());
    let (conn, before) = server.accept_session(30).await;
    agent.wait_for(is_connected).await;

    let (addr, old_tls, key) = (server.addr, server.tls().clone(), server.server_key.clone());
    let new_tls = TlsIdentity::generate();
    change_pin(&files, &old_tls, &new_tls);
    // Même serveur, simple coupure : l'ancienne épingle, gardée en mémoire, sert toujours.
    drop(conn);
    let (conn, _) = server.accept_session(30).await;
    agent.wait_for(is_connected).await;

    // Bascule du serveur : l'agent en marche refuse, il n'a pas relu sa configuration.
    drop(conn);
    drop(server);
    let renewed = FakeServer::start_with(new_tls.clone(), key.clone(), Some(addr)).await;
    assert!(
        renewed.accept_tls().await.is_err(),
        "épingle non relue tant que l'agent n'est pas relancé"
    );
    agent.stop().await;
    drop(renewed);

    // Agent relancé (écouteur neuf : aucune tentative de l'ancien processus n'y attend).
    let renewed = FakeServer::start_with(new_tls, key.clone(), Some(addr)).await;
    let mut agent = files.agent();
    let (connected, (_conn, after)) =
        tokio::join!(agent.connect_once(), renewed.accept_session(30));
    connected.expect("connexion avec la nouvelle épingle");
    assert_eq!(after.enrollment_token, None);
    assert_eq!(after.agent_public_key, before.agent_public_key);
    drop(renewed);

    // Pas de retour à l'ancien certificat : l'agent n'a qu'une épingle.
    let old = FakeServer::start_with(old_tls, key, Some(addr)).await;
    refused_by_pin(&files, &old).await;
}

/// Clé d'identité du serveur remplacée, certificat inchangé : redémarrer l'agent n'y change rien. Une
/// fois `server.pub` effacé sur le poste, l'agent enregistre la clé présentée par le serveur dont le
/// certificat est épinglé, garde sa propre identité, et refuse ensuite l'ancienne clé.
#[tokio::test]
async fn une_nouvelle_cle_serveur_exige_l_effacement_de_l_ancienne_sur_le_poste() {
    let server = FakeServer::start().await;
    let files = enroll(&server).await;
    let agent_key = files.key_store().load_agent_key().expect("clé de l'agent");
    let (addr, tls, old_key) = (server.addr, server.tls().clone(), server.server_key.clone());
    drop(server);

    let new_key = random_signing_key();
    let renewed = FakeServer::start_with(tls.clone(), new_key.clone(), Some(addr)).await;
    refused_by_server_key(&files, &renewed).await;
    refused_by_server_key(&files, &renewed).await;
    assert_eq!(
        files.key_store().load_server_key().expect("lecture"),
        Some(old_key.verifying_key().to_bytes()),
        "un refus ne remplace pas la clé enregistrée"
    );

    std::fs::remove_file(files.key_store().server_key_path()).expect("effacement de server.pub");
    let mut agent = files.agent();
    let (connected, (_conn, auth)) = tokio::join!(agent.connect_once(), renewed.accept_session(30));
    connected.expect("remise en confiance");
    assert_eq!(auth.enrollment_token, None, "aucun jeton présenté");
    assert_eq!(
        files.key_store().load_agent_key().expect("clé de l'agent"),
        agent_key,
        "l'identité de l'agent est gardée"
    );
    assert_eq!(
        files.key_store().load_server_key().expect("lecture"),
        Some(new_key.verifying_key().to_bytes())
    );
    drop(renewed);

    let old = FakeServer::start_with(tls, old_key, Some(addr)).await;
    refused_by_server_key(&files, &old).await;
}

/// Agent resté hors ligne pendant tout le renouvellement : à son retour il refuse le nouveau
/// matériel, et son état reste intact pour une remise en confiance ultérieure.
#[tokio::test]
async fn un_agent_absent_pendant_le_renouvellement_reste_bloque_a_son_retour() {
    let server = FakeServer::start().await;
    let files = enroll(&server).await;
    let (addr, old_tls) = (server.addr, server.tls().clone());
    drop(server);
    let config = files.config_text();

    let renewed =
        FakeServer::start_with(TlsIdentity::generate(), random_signing_key(), Some(addr)).await;
    refused_by_pin(&files, &renewed).await;
    assert_eq!(files.config_text(), config, "configuration inchangée");

    // La nouvelle épingle seule ne suffit pas quand la clé d'identité a changé aussi.
    change_pin(&files, &old_tls, renewed.tls());
    refused_by_server_key(&files, &renewed).await;
}
