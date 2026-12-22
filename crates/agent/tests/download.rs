//! Téléchargement épinglé (lot 5) contre un faux serveur HTTPS : reprise par `Range` après une
//! coupure, refus d'un certificat non épinglé, statut HTTP d'erreur.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use common::{FakeServer, STEP};
use rmm_agent::download::{DownloadError, Downloader, unless_cancelled};
use rmm_agent::tls::PinnedConnector;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::server::TlsStream;
use tokio_util::sync::CancellationToken;

const FILE: &[u8] = b"0123456789abcdefghij";

fn downloader(server: &FakeServer, pin: [u8; 32]) -> Downloader {
    let connector = PinnedConnector::new(pin, STEP).expect("connecteur");
    Downloader::new(connector, server.url()).with_read_timeout(Duration::from_secs(5))
}

/// Lit l'en-tête d'une requête HTTP (jusqu'à la ligne vide), en minuscules.
async fn read_request(tls: &mut TlsStream<TcpStream>) -> String {
    let mut request = Vec::new();
    let mut buffer = [0u8; 1024];
    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = tokio::time::timeout(STEP, tls.read(&mut buffer))
            .await
            .expect("requête attendue")
            .expect("lecture de la requête");
        assert!(read > 0, "connexion fermée avant la fin de la requête");
        request.extend_from_slice(&buffer[..read]);
    }
    String::from_utf8(request)
        .expect("requête en ASCII")
        .to_lowercase()
}

async fn collect(download: &mut rmm_agent::download::Download) -> (Vec<u8>, bool) {
    let mut received = Vec::new();
    loop {
        match download.chunk().await {
            Ok(Some(bytes)) => received.extend_from_slice(&bytes),
            Ok(None) => return (received, true),
            Err(_) => return (received, false),
        }
    }
}

#[tokio::test]
async fn un_telechargement_coupe_reprend_par_range() {
    let server = FakeServer::start().await;
    let client = downloader(&server, server.tls().fingerprint());

    let serve = async {
        // Première requête : tout le fichier annoncé, coupé après 7 octets.
        let mut tls = server.accept_tls().await.expect("TLS");
        let request = read_request(&mut tls).await;
        assert!(
            request.starts_with("get /packages/p1?jeton=t http/1.1\r\n"),
            "{request}"
        );
        assert!(!request.contains("range:"), "{request}");
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", FILE.len());
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(&FILE[..7]).await.expect("écriture");
        tls.shutdown().await.expect("fermeture");
        drop(tls);

        // Seconde requête : la suite, à partir du 8e octet.
        let mut tls = server.accept_tls().await.expect("TLS");
        let request = read_request(&mut tls).await;
        assert!(request.contains("range: bytes=7-\r\n"), "{request}");
        let rest = &FILE[7..];
        let head = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 7-{}/{}\r\nContent-Length: {}\r\n\r\n",
            FILE.len() - 1,
            FILE.len(),
            rest.len()
        );
        tls.write_all(head.as_bytes()).await.expect("écriture");
        tls.write_all(rest).await.expect("écriture");
        tls.flush().await.expect("vidage");
        // Laisse au client le temps de lire avant la fermeture.
        tokio::time::sleep(Duration::from_millis(200)).await;
    };

    let fetch = async {
        let mut first = client
            .open("/packages/p1?jeton=t", 0)
            .await
            .expect("ouverture");
        assert_eq!(first.start(), 0);
        let (head, complete) = collect(&mut first).await;
        assert!(!complete, "la coupure doit être vue comme une erreur");
        assert_eq!(head, &FILE[..7]);

        let offset = head.len() as u64;
        let mut second = client
            .open("/packages/p1?jeton=t", offset)
            .await
            .expect("reprise");
        assert_eq!(second.start(), offset);
        let (tail, complete) = collect(&mut second).await;
        assert!(complete);
        [head, tail].concat()
    };

    let ((), received) = tokio::join!(serve, fetch);
    assert_eq!(received, FILE);
}

#[tokio::test]
async fn un_certificat_non_epingle_est_refuse_avant_tout_octet() {
    let server = FakeServer::start().await;
    let client = downloader(&server, [0u8; 32]);
    let (accepted, opened) = tokio::join!(server.accept_tls(), client.open("/packages/p1", 0));
    assert!(
        matches!(opened, Err(DownloadError::Connect(_))),
        "{opened:?}"
    );
    assert!(
        accepted.is_err(),
        "la poignée de main TLS ne doit pas aboutir"
    );
}

/// #339 : serveur qui se tait au milieu du fichier ; l'annulation n'attend pas le délai de lecture.
#[tokio::test]
async fn une_annulation_interrompt_un_telechargement_fige() {
    let server = FakeServer::start().await;
    let connector = PinnedConnector::new(server.tls().fingerprint(), STEP).expect("connecteur");
    let client = Downloader::new(connector, server.url());
    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\n0123")
            .await
            .expect("écriture");
        tls.flush().await.expect("vidage");
        tls
    };
    let (_tls, opened) = tokio::join!(serve, client.open("/packages/fige", 0));
    let mut download = opened.expect("ouverture");
    assert_eq!(
        download.chunk().await.expect("début").as_deref(),
        Some(&b"0123"[..])
    );
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        trigger.cancel();
    });
    let waited = tokio::time::timeout(
        Duration::from_secs(5),
        unless_cancelled(&cancel, download.chunk()),
    )
    .await
    .expect("sans attendre les 60 s du délai de lecture");
    assert!(waited.is_none());
}

#[tokio::test]
async fn un_statut_d_erreur_est_rendu_tel_quel() {
    let server = FakeServer::start().await;
    let client = downloader(&server, server.tls().fingerprint());
    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        tls.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
            .await
            .expect("écriture");
        tls.flush().await.expect("vidage");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let ((), opened) = tokio::join!(serve, client.open("/packages/absent", 0));
    assert!(
        matches!(opened, Err(DownloadError::Status(404))),
        "{opened:?}"
    );
}

#[tokio::test]
async fn une_plage_qui_ne_part_pas_du_decalage_demande_est_refusee() {
    let server = FakeServer::start().await;
    let client = downloader(&server, server.tls().fingerprint());
    let serve = async {
        let mut tls = server.accept_tls().await.expect("TLS");
        read_request(&mut tls).await;
        tls.write_all(
            b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 2-3/4\r\nContent-Length: 2\r\n\r\nab",
        )
        .await
        .expect("écriture");
        tls.flush().await.expect("vidage");
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    let ((), opened) = tokio::join!(serve, client.open("/packages/p1", 1));
    assert!(
        matches!(opened, Err(DownloadError::BadRange(_))),
        "{opened:?}"
    );
}
