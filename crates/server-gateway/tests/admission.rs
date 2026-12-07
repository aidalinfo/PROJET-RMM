//! Admission des connexions du plan agent (#3), contre une vraie base (job `rust-db`) : des pairs
//! anonymes muets ou bavards ne retiennent ni les permis de poignée de main ni la mémoire du
//! serveur, et une poignée de main légitime aboutit pendant qu'ils s'accrochent.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::{Duration, Instant};

use common::*;
use futures_util::{SinkExt, StreamExt};
use rmm_agent::tls::PinnedConnector;
use rmm_protocol::PROTOCOL_VERSION;
use rmm_protocol::codec;
use rmm_protocol::handshake::AgentHello;
use rmm_server_core::AgentHub;
use rmm_server_gateway::GatewayConfig;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

/// Délai qu'une poignée de main légitime ne doit pas dépasser pendant l'attaque.
const LEGITIMATE_LIMIT: Duration = Duration::from_secs(5);

/// Avant : 32 permis pris dès l'acceptation TCP et gardés 15 s. Quarante connexions muettes les
/// prenaient tous ; ici un seul permis suffit, car un pair muet n'en prend jamais.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn des_connexions_muettes_ne_retardent_pas_une_poignee_de_main() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let config = GatewayConfig {
        max_concurrent_handshakes: 1,
        ..test_config()
    };
    let gateway = TestGateway::start_with(dir.path(), None, config).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    // Muettes dès TCP.
    let mut mute = Vec::new();
    for _ in 0..40 {
        mute.push(TcpStream::connect(gateway.addr).await.expect("tcp"));
    }
    // Muettes après l'ouverture WebSocket, avant `AgentHello`.
    let mut silent = Vec::new();
    for _ in 0..5 {
        let connector =
            PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
        let (ws, _) = connector.connect(&gateway.url()).await.expect("ouverture");
        silent.push(ws);
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    let started = Instant::now();
    let agent = SimAgent::new("PC-LEGITIME");
    let connected = tokio::time::timeout(
        LEGITIMATE_LIMIT,
        agent.connect(&gateway.url(), gateway.fingerprint, Some(&secret)),
    )
    .await
    .expect("poignée de main légitime retardée par des connexions muettes");
    let (_ws, _) = connected.expect("poignée de main légitime");
    println!("poignée de main légitime en {:?}", started.elapsed());
    assert!(gateway.hub.is_online(&agent.agent_id()));
    drop(mute);
    drop(silent);
    gateway.stop().await;
}

/// Au-delà du plafond de connexions en cours d'admission, une connexion est fermée tout de suite
/// (sans tâche ni TLS) ; les connexions muettes sont fermées au bout du délai d'étape, et le
/// service revient de lui-même.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn le_plafond_des_connexions_en_cours_d_admission_est_tenu_puis_libere() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let config = GatewayConfig {
        max_pending_connections: 8,
        preauth_timeout: Duration::from_secs(1),
        ..test_config()
    };
    let gateway = TestGateway::start_with(dir.path(), None, config).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    let mut mute = Vec::new();
    for _ in 0..8 {
        mute.push(TcpStream::connect(gateway.addr).await.expect("tcp"));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    // La neuvième est fermée sans attendre le délai d'étape.
    let mut extra = TcpStream::connect(gateway.addr).await.expect("tcp");
    let mut buffer = [0u8; 16];
    let closed = tokio::time::timeout(Duration::from_millis(600), extra.read(&mut buffer)).await;
    assert!(
        matches!(closed, Ok(Ok(0) | Err(_))),
        "connexion au-delà du plafond non fermée tout de suite : {closed:?}"
    );

    // Les muettes sont fermées au bout du délai d'étape (1 s) : les places reviennent.
    for stream in &mut mute {
        let closed = tokio::time::timeout(STEP, stream.read(&mut buffer)).await;
        assert!(
            matches!(closed, Ok(Ok(0) | Err(_))),
            "connexion muette gardée : {closed:?}"
        );
    }
    let agent = SimAgent::new("PC-APRES");
    let (_ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("poignée de main après l'attaque");
    gateway.stop().await;
}

/// Avant : une trame de 8 Mio était acceptée avant toute authentification, et un `AgentHello`
/// rembourré d'un mébioctet recevait son défi. Le budget de lecture avant l'admission la refuse.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_trame_d_un_mebioctet_avant_l_authentification_est_refusee() {
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(dir.path(), None).await;
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (mut ws, seen) = connector.connect(&gateway.url()).await.expect("ouverture");
    let hello = AgentHello {
        protocol_version: PROTOCOL_VERSION,
        server_certificate_sha256: seen,
        agent_nonce: [3u8; 32],
    };
    // Enveloppe valide, rembourrée d'un champ inconnu (ignoré par le décodage).
    let mut padded: serde_json::Value =
        serde_json::from_str(&codec::encode(&hello).expect("encodage")).expect("json");
    padded["padding"] = serde_json::Value::String("x".repeat(1 << 20));
    // L'envoi peut déjà échouer : le serveur coupe pendant la réception.
    let sent = ws.send(Message::text(padded.to_string())).await;
    let answer = tokio::time::timeout(STEP, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(text))) => return Some(text.to_string()),
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                Some(Ok(_)) => {}
            }
        }
    })
    .await
    .expect("aucune fin de connexion");
    assert!(
        answer.is_none(),
        "défi envoyé à un pair qui a fait lire 1 Mio avant l'authentification (envoi : {sent:?})"
    );
    gateway.stop().await;
}
