//! Admission des jambes agent du relais (#158), contre une vraie base (job `rust-db`) : des
//! connexions anonymes muettes sur `/relay` ne tiennent pas les places de jambe, et un premier
//! message démesuré est coupé avant d'être reçu en entier.

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]

mod common;

use std::time::Duration;

use common::*;
use futures_util::{SinkExt, StreamExt};
use rmm_agent::tls::PinnedConnector;
use rmm_protocol::command::{ExecContext, Shell};
use rmm_protocol::messages::ServerMessage;
use rmm_protocol::relay::{
    ChannelParams, LegRole, RELAY_PROTOCOL_VERSION, RelayFrame, RelayHello, TerminalParams,
};
use rmm_server_core::AgentHub;
use rmm_server_gateway::GatewayConfig;
use rmm_server_relay::RelayConfig;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

/// Délais longs : sans le correctif, une jambe muette garde sa place tout ce temps, et le test
/// échoue bien avant ; avec, elle ne prend jamais de place de jambe.
fn long_waits() -> (GatewayConfig, RelayConfig) {
    let gateway = GatewayConfig {
        preauth_timeout: Duration::from_secs(30),
        handshake_timeout: Duration::from_secs(30),
        ..test_config()
    };
    let relay = RelayConfig {
        // Une session : 1 + 64 places de jambe.
        max_sessions: 1,
        max_sessions_per_org: 1,
        hello_timeout: Duration::from_secs(60),
        agent_attach_timeout: Duration::from_secs(60),
        ..RelayConfig::default()
    };
    (gateway, relay)
}

/// Avant : une connexion `/relay` prenait une place de jambe dès l'ouverture WebSocket et la
/// gardait jusqu'à l'expiration de l'attente du `RelayHello`. Soixante-six connexions muettes
/// tenaient les 65 places : la jambe de l'agent, jeton valable, était refusée.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn des_jambes_relais_muettes_ne_privent_pas_une_jambe_legitime() {
    legitimate_leg(true, 48 * 1024, true).await;
}

/// Comme l'agent (`connect_leg` puis `pump`) : le hello part seul, puis une grande trame aussitôt,
/// sans attendre de réponse. Avant le réglage de la taille de lecture du WebSocket de `/relay`, le
/// flux TLS lisait cette trame d'avance sous le budget du hello, et l'erreur différée du budget
/// coupait la jambe juste après son appariement.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_trame_envoyee_aussitot_apres_le_hello_ne_coupe_pas_la_jambe() {
    legitimate_leg(false, 256 * 1024, false).await;
}

/// Jambe légitime : `with_mutes` connexions muettes d'abord (une de plus que les places de jambe) ;
/// première trame de `first_frame` octets, dans le même envoi que le hello si `pipelined`, sinon
/// juste après lui.
async fn legitimate_leg(with_mutes: bool, first_frame: usize, pipelined: bool) {
    let db = database(5).await;
    let dir = tempfile::tempdir().expect("répertoire");
    let (config, relay_config) = long_waits();
    let legs = relay_config.max_sessions + 64;
    let gateway = TestGateway::start_with_relay(dir.path(), config, relay_config).await;
    let relay = gateway.relay.clone().expect("relais rattaché");
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    // Un agent en ligne, une session de terminal ouverte vers lui : il reçoit son jeton de jambe.
    let agent = SimAgent::new("PC-RELAIS");
    let (mut control, _) = agent
        .connect(&gateway.url(), gateway.fingerprint, Some(&secret))
        .await
        .expect("poignée de main");
    let hub = std::sync::Arc::clone(&gateway.hub);
    let agent_id = agent.agent_id();
    eventually("agent en ligne", || {
        let online = hub.is_online(&agent_id);
        async move { online }
    })
    .await;
    let machine = machine_of(&db, agent_id).await;
    let params = ChannelParams::Terminal(TerminalParams {
        shell: Shell::Sh,
        context: ExecContext::System,
        cols: 80,
        rows: 24,
        operator_name: String::new(),
    });
    let grant = relay
        .open_session(&scope, machine.id, agent_id, params)
        .await
        .expect("session ouverte");
    let open = match next_order(&mut control).await {
        ServerMessage::OpenChannel { relay, .. } => relay,
        other => panic!("ordre inattendu : {other:?}"),
    };
    assert_eq!(open.session_id, grant.session_id);
    let control = tokio::spawn(keep_alive(control));

    // Plus de connexions muettes, WebSocket ouvert, que de places de jambe.
    let mut mute = Vec::new();
    for _ in 0..if with_mutes { legs + 1 } else { 0 } {
        let connector =
            PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
        let (ws, _) = connector
            .connect(&gateway.relay_url())
            .await
            .expect("ouverture muette");
        mute.push(ws);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;

    // La jambe de l'agent envoie son hello et, dans la foulée, une première trame de 48 Kio (un
    // seul envoi) : elle doit s'apparier pendant que les muettes sont tenues.
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (mut leg, _) = connector
        .connect(&gateway.relay_url())
        .await
        .expect("ouverture de la jambe");
    let hello = RelayHello {
        relay_protocol_version: RELAY_PROTOCOL_VERSION,
        session_id: open.session_id,
        role: LegRole::Agent,
        token: open.token,
    };
    let hello = serde_json::to_string(&hello).expect("json");
    leg.feed(Message::text(hello)).await.expect("hello");
    if !pipelined {
        leg.flush().await.expect("envoi du hello");
    }
    let first = RelayFrame::Data(vec![b'x'; first_frame]).encode();
    leg.feed(Message::binary(first)).await.expect("trame");
    leg.flush().await.expect("envoi");

    // Appariée : la jambe reste ouverte et la session la voit. Refusée : le motif de fermeture
    // reçu est rendu dans le message d'échec.
    let session_id = open.session_id;
    let deadline = Instant::now() + STEP;
    let mut seen = Vec::new();
    let attached = loop {
        if relay
            .status(&org, session_id)
            .is_some_and(|status| status.agent_attached)
        {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        match tokio::time::timeout(Duration::from_millis(50), leg.next()).await {
            Err(_) => {}
            Ok(Some(Ok(message))) => seen.push(format!("{message:?}")),
            Ok(other) => {
                seen.push(format!("fin : {other:?}"));
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    };
    assert!(attached, "jambe légitime non appariée ; reçu : {seen:?}");
    // Et elle le reste : la suite de la première trame est lue sans erreur.
    let still = tokio::time::timeout(Duration::from_secs(1), leg.next()).await;
    assert!(
        still.is_err(),
        "jambe appariée puis fermée : {still:?} (déjà reçu : {seen:?})"
    );
    assert!(
        relay
            .status(&org, session_id)
            .is_some_and(|status| status.agent_attached),
        "session fermée après l'appariement"
    );

    drop(mute);
    drop(leg);
    control.abort();
    gateway.stop().await;
}

/// Avant : le budget de lecture était levé dès l'ouverture WebSocket de `/relay` ; un premier
/// message annoncé à 1 Mio était lu en entier (jusqu'à la limite WebSocket du protocole) avant que
/// la taille maximale d'un `RelayHello` ne soit comparée. Il est maintenant coupé à la lecture.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn un_premier_message_demesure_sur_relay_est_coupe_avant_sa_fin() {
    let dir = tempfile::tempdir().expect("répertoire");
    let (config, relay_config) = long_waits();
    let gateway = TestGateway::start_with_relay(dir.path(), config, relay_config).await;
    let connector =
        PinnedConnector::new(gateway.fingerprint, Duration::from_secs(10)).expect("connecteur");
    let (mut ws, _) = connector
        .connect(&gateway.relay_url())
        .await
        .expect("ouverture");
    let stream = ws.get_mut();

    // Trame texte masquée annoncée à 1 Mio, dont seuls 256 Kio partent : le serveur qui
    // l'accepterait attendrait la suite jusqu'au délai (30 s ici).
    let mut header = vec![0x81, 0x80 | 127];
    header.extend_from_slice(&(1u64 << 20).to_be_bytes());
    header.extend_from_slice(&[1, 2, 3, 4]);
    let sent = tokio::time::timeout(Duration::from_secs(3), async {
        stream.write_all(&header).await?;
        for _ in 0..16 {
            stream.write_all(&[0u8; 16 * 1024]).await?;
        }
        stream.flush().await
    })
    .await;
    println!("envoi du message démesuré : {sent:?}");

    // La connexion doit être fermée bien avant le délai.
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut buffer = [0u8; 1024];
    let closed = loop {
        match tokio::time::timeout_at(deadline, stream.read(&mut buffer)).await {
            Ok(Ok(0) | Err(_)) => break true,
            Ok(Ok(_)) => {}
            Err(_) => break false,
        }
    };
    assert!(
        closed,
        "premier message démesuré sur /relay lu au-delà de la taille d'un hello"
    );
    gateway.stop().await;
}
