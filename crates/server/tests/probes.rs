//! Sondes de l'écouteur opérateur contre une vraie base (job `rust-db`).
//!
//! Marqué `#[ignore]` : exécuté par `cargo test -p rmm-server -- --ignored` dans le job à services
//! PostgreSQL ; sans `DATABASE_URL`, il échoue (jamais de réussite à vide).

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

use std::time::Duration;

use rmm_server::probes::Probes;
use rmm_server_core::{Database, DatabaseConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn database() -> Database {
    let url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL absent : ce test tourne dans le job rust-db (services: [postgres])");
    let config = DatabaseConfig::new(url, 2).expect("DATABASE_URL valide");
    Database::connect(&config)
        .await
        .expect("connexion et migrations")
}

/// Statut HTTP d'un `GET` brut (pas de client HTTP en dépendance pour si peu).
async fn status(addr: std::net::SocketAddr, path: &str) -> u16 {
    let mut stream = TcpStream::connect(addr).await.expect("connexion");
    let request = format!("GET {path} HTTP/1.1\r\nHost: sonde\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.expect("envoi");
    let mut response = String::new();
    tokio::time::timeout(
        Duration::from_secs(10),
        stream.read_to_string(&mut response),
    )
    .await
    .expect("délai de réponse")
    .expect("lecture");
    let line = response.lines().next().expect("ligne de statut");
    line.split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .expect("code de statut")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn e5_vivacite_et_disponibilite_sont_distinctes() {
    let probes = Probes::new(database().await);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("écouteur");
    let addr = listener.local_addr().expect("adresse");
    let server = tokio::spawn(axum::serve(listener, probes.router()).into_future());

    assert_eq!(status(addr, "/healthz").await, 200);
    assert_eq!(
        status(addr, "/readyz").await,
        503,
        "écouteur agents pas encore ouvert"
    );
    probes.set_agents_listening(true);
    assert_eq!(status(addr, "/readyz").await, 200);
    probes.set_agents_listening(false);
    assert_eq!(status(addr, "/readyz").await, 503, "arrêt engagé");
    assert_eq!(status(addr, "/healthz").await, 200);
    assert_eq!(
        status(addr, "/agent").await,
        404,
        "aucun point d'entrée agent"
    );

    server.abort();
}
