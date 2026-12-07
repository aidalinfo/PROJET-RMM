//! Adresse réelle des agents derrière un proxy en passage TCP (#33, ADR 0030) : en-tête PROXY v2 lu
//! seulement d'un proxy de confiance, exigé de lui, jamais lu d'un autre pair ; contre une vraie
//! base (job `rust-db`).
//!
//! Le proxy est simulé par un relais TCP local qui, comme Caddy (`proxy_protocol v2`), écrit
//! l'en-tête puis recopie les octets dans les deux sens. Il se connecte depuis 127.0.0.1 : la
//! passerelle le tient pour un proxy de confiance quand 127.0.0.1 est déclaré.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use common::*;
use rmm_server_core::ip::TrustedProxies;
use rmm_server_core::{AgentHub, AuditEntry, Database, OrgScope, Outcome, PageRequest, metrics};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
/// Adresse de l'agent annoncée par le proxy simulé (TEST-NET-3).
const AGENT_IP: [u8; 4] = [203, 0, 113, 7];

/// En-tête PROXY v2, commande PROXY, TCP sur IPv4, sans TLV.
fn proxy_v2_tcp4(source: [u8; 4]) -> Vec<u8> {
    let mut header = b"\r\n\r\n\0\r\nQUIT\n".to_vec();
    header.extend_from_slice(&[0x21, 0x11, 0x00, 12]);
    header.extend_from_slice(&source);
    header.extend_from_slice(&[127, 0, 0, 1]);
    header.extend_from_slice(&51_000u16.to_be_bytes());
    header.extend_from_slice(&8443u16.to_be_bytes());
    header
}

/// Relais TCP vers la passerelle, qui écrit `header` (s'il y en a un) avant les octets du client.
async fn tcp_proxy(gateway: SocketAddr, header: Option<Vec<u8>>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("écouteur du proxy");
    let addr = listener.local_addr().expect("adresse du proxy");
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let header = header.clone();
            tokio::spawn(async move {
                let mut upstream = TcpStream::connect(gateway).await.expect("passerelle");
                if let Some(header) = header {
                    upstream.write_all(&header).await.expect("en-tête PROXY");
                }
                if let Err(error) = tokio::io::copy_bidirectional(&mut client, &mut upstream).await
                {
                    eprintln!("relais de test interrompu : {error}");
                }
            });
        }
    });
    addr
}

fn trusting(list: &str) -> Option<TrustedProxies> {
    Some(TrustedProxies::parse(list).expect("liste de proxys"))
}

async fn enrollments(db: &Database, scope: &OrgScope) -> Vec<AuditEntry> {
    db.list_audit(scope, PageRequest::first(200))
        .await
        .expect("journal d'audit")
        .items
        .into_iter()
        .filter(|e| e.action == "machine.enroll" && e.outcome == Outcome::Success)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn proxy_de_confiance_avec_en_tete_l_audit_porte_l_ip_de_l_agent() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway =
        TestGateway::start_trusting(dir.path(), None, test_config(), trusting("127.0.0.1")).await;
    let proxy = tcp_proxy(gateway.addr, Some(proxy_v2_tcp4(AGENT_IP))).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    let agent = SimAgent::new("PC-DERRIERE-PROXY");
    let (_ws, accepted) = agent
        .connect(
            &format!("wss://{proxy}/agent"),
            gateway.fingerprint,
            Some(&secret),
        )
        .await
        .expect("enrôlement à travers le proxy");
    assert_eq!(accepted.agent_id, agent.agent_id());

    let enrolled = enrollments(&db, &scope).await;
    assert_eq!(enrolled.len(), 1, "{enrolled:?}");
    assert_eq!(enrolled[0].source_ip, Some(IpAddr::from(AGENT_IP)));
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn proxy_de_confiance_sans_en_tete_connexion_refusee() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway =
        TestGateway::start_trusting(dir.path(), None, test_config(), trusting("127.0.0.0/8")).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let before = metrics::AGENT_HANDSHAKES.get(&["failed", "proxy_protocol"]);

    // Connexion directe depuis une adresse de confiance : pas d'en-tête, le ClientHello arrive en
    // premier. La passerelle ne devine pas l'adresse de l'agent : refus.
    let agent = SimAgent::new("PC-SANS-EN-TETE");
    let result = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await;
    assert!(result.is_err(), "connexion acceptée sans en-tête PROXY");

    // Même refus pour un en-tête faux (version 1, en texte) venant du proxy.
    let proxy = tcp_proxy(
        gateway.addr,
        Some(b"PROXY TCP4 203.0.113.7 127.0.0.1 51000 8443\r\n".to_vec()),
    )
    .await;
    let result = agent
        .connect(
            &format!("wss://{proxy}/agent"),
            gateway.fingerprint,
            Some(&secret),
        )
        .await;
    assert!(
        result.is_err(),
        "connexion acceptée avec un en-tête PROXY v1"
    );

    assert!(!gateway.hub.is_online(&agent.agent_id()));
    assert!(enrollments(&db, &scope).await.is_empty());
    let after = metrics::AGENT_HANDSHAKES.get(&["failed", "proxy_protocol"]);
    assert!(
        after >= before + 2,
        "refus non comptés : {before} -> {after}"
    );
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn pair_hors_confiance_son_adresse_vaut_et_son_en_tete_n_est_pas_lu() {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    // Seul 192.0.2.1 est de confiance : 127.0.0.1 est un agent comme un autre.
    let gateway =
        TestGateway::start_trusting(dir.path(), None, test_config(), trusting("192.0.2.1")).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 2, time::Duration::hours(1)).await;

    // Un en-tête envoyé par un pair hors confiance n'est pas interprété : il précède le ClientHello
    // et fait échouer le TLS. Aucune adresse forgée ne peut entrer dans l'audit.
    let forging = tcp_proxy(gateway.addr, Some(proxy_v2_tcp4(AGENT_IP))).await;
    let agent = SimAgent::new("PC-FORGE");
    let result = agent
        .connect(
            &format!("wss://{forging}/agent"),
            gateway.fingerprint,
            Some(&secret),
        )
        .await;
    assert!(result.is_err(), "en-tête PROXY lu d'un pair hors confiance");
    assert!(enrollments(&db, &scope).await.is_empty());

    // Sans en-tête : l'adresse du pair TCP est celle de l'agent.
    let (_ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("enrôlement direct");
    let enrolled = enrollments(&db, &scope).await;
    assert_eq!(enrolled.len(), 1, "{enrolled:?}");
    assert_eq!(enrolled[0].source_ip, Some(LOCALHOST));
    gateway.stop().await;
}
