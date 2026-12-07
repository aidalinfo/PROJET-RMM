//! Bornes d'une session d'agent authentifiée (#4, #5, #94), contre une vraie base (job
//! `rust-db`) : textes reçus bornés, inventaire espacé, audit d'origine agent borné, débit ralenti,
//! trames illisibles sanctionnées.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::{Duration, Instant};

use common::*;
use futures_util::SinkExt;
use rmm_agent::tls::WsStream;
use rmm_protocol::codec;
use rmm_protocol::handshake::{Arch, OsFamily};
use rmm_protocol::ids::SessionId;
use rmm_protocol::inventory::{InstalledSoftware, Inventory, OsInfo};
use rmm_protocol::messages::{
    AgentError, AgentErrorCode, AgentMessage, ChannelRefusal, Correlation,
};
use rmm_protocol::update::{UpdateState, UpdateStatus};
use rmm_server_core::{AgentEvent, AgentHub, Database, OrgScope, PageRequest};
use rmm_server_gateway::GatewayConfig;
use time::OffsetDateTime;
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;

/// Battement long : l'agent simulé ne répond pas aux `Ping` pendant ces tests.
fn quiet_config() -> GatewayConfig {
    GatewayConfig {
        heartbeat: Duration::from_secs(60),
        ..GatewayConfig::default()
    }
}

/// Passerelle, organisation, agent enrôlé et connecté.
struct Setup {
    db: Database,
    scope: OrgScope,
    gateway: TestGateway,
    agent: SimAgent,
    ws: WsStream,
    _dir: tempfile::TempDir,
}

async fn setup(hostname: &str) -> Setup {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start_with(dir.path(), None, quiet_config()).await;
    let scope = system(&random_org());
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;
    let agent = SimAgent::new(hostname);
    let (ws, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("enrôlement");
    Setup {
        db,
        scope,
        gateway,
        agent,
        ws,
        _dir: dir,
    }
}

async fn send(ws: &mut WsStream, message: &AgentMessage) {
    ws.send(Message::text(codec::encode(message).expect("encodage")))
        .await
        .expect("envoi");
}

/// Attend `count` messages de l'agent diffusés par le registre ; rend le dernier.
async fn received(events: &mut broadcast::Receiver<AgentEvent>, count: usize) -> AgentEvent {
    tokio::time::timeout(STEP * 2, async {
        let mut last = None;
        let mut seen = 0;
        while seen < count {
            last = Some(events.recv().await.expect("événement"));
            seen += 1;
        }
        last.expect("au moins un événement")
    })
    .await
    .expect("messages non diffusés")
}

fn inventory(hostname: String) -> Inventory {
    Inventory {
        collected_at: OffsetDateTime::now_utc(),
        hostname,
        domain: None,
        os: OsInfo {
            family: OsFamily::Linux,
            name: "Debian".into(),
            version: "12".into(),
            build: "6.1".into(),
            arch: Arch::X86_64,
        },
        hardware: None,
        disks: Vec::new(),
        network: Vec::new(),
        logged_on_users: Vec::new(),
        boot_time: None,
        software: vec![InstalledSoftware {
            name: "N".repeat(100_000),
            version: Some("1.0".into()),
            publisher: None,
            install_date: None,
        }],
        mobile: None,
    }
}

fn update_status(version: &str) -> AgentMessage {
    AgentMessage::UpdateStatus(UpdateStatus {
        version: version.into(),
        state: UpdateState::Downloading,
    })
}

async fn audit_count(db: &Database, scope: &OrgScope, action: &str) -> usize {
    db.list_audit(scope, PageRequest::first(200))
        .await
        .expect("journal d'audit")
        .items
        .iter()
        .filter(|entry| entry.action == action)
        .count()
}

/// #94 : un inventaire au nom d'hôte de 3 Mio est enregistré borné ; un second inventaire non
/// demandé, juste après, est écarté. Avant : la valeur entière était stockée, puis réécrite à
/// chaque message.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_inventaire_est_borne_et_espace() {
    let Setup {
        db,
        scope,
        gateway,
        agent,
        mut ws,
        _dir,
    } = setup("PC-INVENTAIRE").await;
    let machine = machine_of(&db, agent.agent_id()).await;
    let mut events = gateway.hub.subscribe();

    let first = AgentMessage::Inventory {
        request_id: None,
        inventory: Box::new(inventory("A".repeat(3 << 20))),
    };
    send(&mut ws, &first).await;
    let second = AgentMessage::Inventory {
        request_id: None,
        inventory: Box::new(inventory("PC-SECOND".into())),
    };
    send(&mut ws, &second).await;
    // Les messages sont traités dans l'ordre : une fois l'état de mise à jour diffusé, les deux
    // inventaires l'ont été aussi. L'inventaire, lui, n'est pas diffusé.
    send(&mut ws, &update_status("9.9.9")).await;
    let event = received(&mut events, 1).await;
    assert!(
        matches!(event.message, AgentMessage::UpdateStatus(_)),
        "inventaire diffusé : {:?}",
        std::mem::discriminant(&event.message)
    );

    let stored = db.get_machine(&scope, machine.id).await.expect("machine");
    assert_eq!(
        stored.hostname,
        "A".repeat(255),
        "premier inventaire, borné"
    );
    let snapshot = db
        .get_inventory(&scope, machine.id)
        .await
        .expect("inventaire");
    assert_eq!(snapshot.inventory.software[0].name.len(), 512);
    gateway.stop().await;
}

/// #4 : l'audit d'origine agent est borné par session, et un refus de canal pour une session du
/// relais inconnue n'est pas audité. Avant : une entrée par message.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn l_audit_d_origine_agent_est_borne() {
    let Setup {
        db,
        scope,
        gateway,
        mut ws,
        _dir,
        ..
    } = setup("PC-AUDIT").await;
    let mut events = gateway.hub.subscribe();
    for _ in 0..20 {
        let refusal = AgentMessage::ChannelRefused {
            session_id: SessionId::new_random(),
            reason: ChannelRefusal::Failed {
                detail: "d".repeat(100_000),
            },
        };
        send(&mut ws, &refusal).await;
    }
    for i in 0..100 {
        send(&mut ws, &update_status(&format!("9.9.{i}"))).await;
    }
    received(&mut events, 120).await;

    assert_eq!(audit_count(&db, &scope, "channel.refused").await, 0);
    let audited = audit_count(&db, &scope, "agent.update_status").await;
    assert!(
        (30..=35).contains(&audited),
        "audit d'origine agent non borné : {audited} entrées pour 100 messages"
    );
    gateway.stop().await;
}

/// #5 : au-delà de sa rafale, un agent est lu au débit de son seau ; les textes diffusés sont
/// bornés. Avant : tout était lu, enregistré et diffusé au rythme de l'agent.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_agent_trop_bavard_est_ralenti() {
    let Setup {
        gateway,
        mut ws,
        _dir,
        ..
    } = setup("PC-BAVARD").await;
    let mut events = gateway.hub.subscribe();
    let error = AgentMessage::Error {
        correlation: Correlation::None,
        error: AgentError {
            code: AgentErrorCode::Internal,
            message: "e".repeat(10_000),
        },
    };
    let started = Instant::now();
    for _ in 0..450 {
        send(&mut ws, &error).await;
    }
    let last = received(&mut events, 450).await;
    let elapsed = started.elapsed();
    println!("450 messages diffusés en {elapsed:?}");
    // Rafale de 256, puis 64 par seconde : les 194 suivants demandent environ 3 s.
    assert!(
        elapsed >= Duration::from_secs(2),
        "débit de l'agent non borné : {elapsed:?}"
    );
    let AgentMessage::Error { error, .. } = last.message else {
        panic!("erreur attendue");
    };
    assert_eq!(error.message.len(), 1024);
    gateway.stop().await;
}

/// #4 : une session qui n'envoie que des trames illisibles est coupée. Avant : chacune était
/// ignorée (et journalisée), sans fin.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn des_trames_illisibles_en_rafale_coupent_la_session() {
    let Setup {
        gateway,
        agent,
        mut ws,
        _dir,
        ..
    } = setup("PC-ILLISIBLE").await;
    for _ in 0..40 {
        // La connexion peut être coupée avant la fin de l'envoi.
        if ws.send(Message::text("pas du JSON")).await.is_err() {
            break;
        }
    }
    let (hub, id) = (&gateway.hub, agent.agent_id());
    eventually("session coupée", move || async move { !hub.is_online(&id) }).await;
    gateway.stop().await;
}
