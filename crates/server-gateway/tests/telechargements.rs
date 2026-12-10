//! Places de téléchargement de l'écouteur agents (#115), contre une vraie base (job `rust-db`) :
//! une connexion `/packages/…` ne sert qu'une requête puis se ferme, refus compris. Avant, un
//! `403` laissait la connexion ouverte et réarmait le délai des en-têtes (30 s) à chaque requête :
//! 512 connexions anonymes tenues ainsi prenaient toutes les places, communes à toutes les
//! organisations, et plus aucun agent ne téléchargeait un paquet ni une mise à jour.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use common::*;
use rmm_agent::tls::PinnedConnector;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

/// Places de téléchargement de la passerelle (`MAX_HTTP_CONNECTIONS`).
const DOWNLOAD_SLOTS: usize = 512;
/// Délai de fermeture attendu après une réponse : bien en deçà des 30 s du délai des en-têtes,
/// qui suffisaient avant le correctif à garder la connexion.
const CLOSE_LIMIT: Duration = Duration::from_secs(5);
/// Connexions refusées ouvertes en parallèle pendant le remplissage des places.
const BATCH: usize = 64;

const REFUSED: &[u8] = b"GET /packages/refuse HTTP/1.1\r\nhost: rmm\r\n\r\n";
const ACCEPTED: &[u8] = b"GET /packages/ok HTTP/1.1\r\nhost: rmm\r\n\r\n";

/// Dépôt de test : `/packages/ok` répond `200`, tout le reste `403` (comme un jeton refusé).
fn packages() -> Router {
    Router::new()
        .route("/packages/ok", get(|| async { "paquet" }))
        .fallback(|| async { (StatusCode::FORBIDDEN, "téléchargement refusé") })
}

async fn open(gateway: &TestGateway) -> TlsStream<TcpStream> {
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (tls, _) = connector
        .connect_tls("127.0.0.1", gateway.addr.port())
        .await
        .expect("connexion TLS");
    tls
}

/// Envoie `request`, puis lit jusqu'à la fermeture par le serveur, sans jamais fermer côté client.
/// Rend ce qui a été reçu ; échoue si le serveur garde la connexion au-delà de [`CLOSE_LIMIT`].
async fn exchange(tls: &mut TlsStream<TcpStream>, request: &[u8]) -> String {
    tls.write_all(request).await.expect("envoi de la requête");
    tls.flush().await.expect("envoi de la requête");
    let mut received = Vec::new();
    let read = tokio::time::timeout(CLOSE_LIMIT, async {
        let mut buf = [0u8; 4096];
        loop {
            match tls.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => received.extend_from_slice(&buf[..n]),
            }
        }
    })
    .await;
    let received = String::from_utf8_lossy(&received).into_owned();
    assert!(
        read.is_ok(),
        "connexion gardée ouverte par le serveur après sa réponse : {received:?}"
    );
    received
}

fn status_line(response: &str) -> &str {
    response.lines().next().unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_refus_ferme_la_connexion_meme_si_le_pair_la_garde() {
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start_serving_packages(dir.path(), packages()).await;

    let mut tls = open(&gateway).await;
    let response = exchange(&mut tls, REFUSED).await;
    assert_eq!(status_line(&response), "HTTP/1.1 403 Forbidden");
    assert!(
        response.to_ascii_lowercase().contains("connection: close"),
        "{response:?}"
    );

    // Deux requêtes d'un coup sur la même connexion : seule la première est servie.
    let mut tls = open(&gateway).await;
    let mut pipelined = REFUSED.to_vec();
    pipelined.extend_from_slice(ACCEPTED);
    let response = exchange(&mut tls, &pipelined).await;
    assert_eq!(response.matches("HTTP/1.1 ").count(), 1, "{response:?}");
    assert_eq!(status_line(&response), "HTTP/1.1 403 Forbidden");

    // Un téléchargement accepté se ferme aussi après sa réponse (l'agent ouvre une connexion par
    // téléchargement).
    let mut tls = open(&gateway).await;
    let response = exchange(&mut tls, ACCEPTED).await;
    assert_eq!(status_line(&response), "HTTP/1.1 200 OK");
    assert!(response.ends_with("paquet"), "{response:?}");

    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_refus_avec_un_corps_annonce_jamais_envoye_ferme_la_connexion() {
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start_serving_packages(dir.path(), packages()).await;

    let mut tls = open(&gateway).await;
    let response = exchange(
        &mut tls,
        b"POST /packages/refuse HTTP/1.1\r\nhost: rmm\r\ncontent-length: 1000000\r\n\r\n",
    )
    .await;
    assert_eq!(status_line(&response), "HTTP/1.1 403 Forbidden");

    gateway.stop().await;
}

/// Le scénario de #115 : 512 connexions qui présentent une requête refusée et que le pair garde
/// ouvertes, puis un téléchargement légitime. Avant, il était abandonné sans réponse (toutes les
/// places prises pendant 30 s après la dernière requête de chaque connexion).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn des_refus_gardes_ouverts_ne_tiennent_pas_les_places_de_telechargement() {
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start_serving_packages(dir.path(), packages()).await;

    // Le client garde toutes ses connexions ; le serveur, lui, a fermé la sienne après le `403`.
    let mut held = Vec::with_capacity(DOWNLOAD_SLOTS);
    for _ in 0..DOWNLOAD_SLOTS / BATCH {
        let batch = (0..BATCH).map(|_| async {
            let mut tls = open(&gateway).await;
            let response = exchange(&mut tls, REFUSED).await;
            assert_eq!(status_line(&response), "HTTP/1.1 403 Forbidden");
            tls
        });
        held.extend(futures_util::future::join_all(batch).await);
    }
    assert_eq!(held.len(), DOWNLOAD_SLOTS);

    // La place d'une connexion est rendue juste après sa fermeture : quelques essais rapprochés
    // absorbent cet écart, bien en deçà des 30 s qui suffisaient avant à bloquer le dépôt.
    let mut served = String::new();
    for _ in 0..20 {
        let mut tls = open(&gateway).await;
        served = exchange(&mut tls, ACCEPTED).await;
        if !served.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(status_line(&served), "HTTP/1.1 200 OK", "{served:?}");

    drop(held);
    gateway.stop().await;
}
