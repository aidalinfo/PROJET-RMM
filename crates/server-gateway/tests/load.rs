//! Charge (P1, P6) : 100 agents simulés connectés en même temps, puis reconnexion de masse après
//! une coupure brutale de la passerelle. Les agents simulés jouent la vraie connexion épinglée et
//! la vraie poignée de main de l'agent, puis répondent aux `Ping`.
//!
//! Les seuils sont larges (runners partagés) ; les durées mesurées sont affichées.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]

mod common;

use std::time::{Duration, Instant};

use common::*;
use rmm_server_core::repo::machines::{MachineFilter, MachineStatus};
use rmm_server_core::{AgentHub, PageRequest};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const AGENTS: usize = 100;
/// Seuil de la connexion initiale (enrôlement compris) des 100 agents.
const FIRST_CONNECTION_LIMIT: Duration = Duration::from_secs(60);
/// Seuil de la reconnexion de masse ; P6 demande moins de 5 minutes.
const RECONNECTION_LIMIT: Duration = Duration::from_secs(120);

/// Fait vivre un agent simulé : connexion, réponse aux `Ping`, reconnexion après une coupure.
async fn simulated_agent(agent: SimAgent, gateway_url: String, pin: [u8; 32], token: String) {
    let mut token = Some(token);
    loop {
        match agent.connect(&gateway_url, pin, token.as_deref()).await {
            Ok((ws, _)) => {
                token = None;
                keep_alive(ws).await;
            }
            Err(error) => {
                assert!(
                    !matches!(error, rmm_agent::ConnectError::Rejected(_)),
                    "agent simulé refusé : {error}"
                );
            }
        }
        // Repli court avec gigue, comme le vrai agent (en plus court).
        let jitter = u64::from(agent.key.verifying_key().to_bytes()[0]) % 200;
        tokio::time::sleep(Duration::from_millis(100 + jitter)).await;
    }
}

async fn wait_all_online(hub: &rmm_server_gateway::Hub, limit: Duration) -> Duration {
    let started = Instant::now();
    while hub.online_count() < AGENTS {
        assert!(
            started.elapsed() < limit,
            "{} agents connectés sur {AGENTS} après {:?}",
            hub.online_count(),
            started.elapsed()
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    started.elapsed()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn p1_p6_cent_agents_connectes_puis_reconnexion_de_masse() {
    let db = database(10).await;
    let server_dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(server_dir.path(), None).await;
    let addr = gateway.addr;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 100, time::Duration::hours(1)).await;

    let stop = CancellationToken::new();
    let mut agents = JoinSet::new();
    let ids: Vec<_> = (0..AGENTS)
        .map(|n| {
            let agent = SimAgent::new(&format!("PC-CHARGE-{n:03}"));
            let id = agent.agent_id();
            let run = simulated_agent(agent, gateway.url(), gateway.fingerprint, secret.clone());
            let stop = stop.clone();
            agents.spawn(async move {
                tokio::select! {
                    () = stop.cancelled() => {}
                    () = run => {}
                }
            });
            id
        })
        .collect();

    let first = wait_all_online(&gateway.hub, FIRST_CONNECTION_LIMIT).await;
    eprintln!("P1 : {AGENTS} agents enrôlés et connectés en {first:?}");
    assert!(ids.iter().all(|id| gateway.hub.is_online(id)));
    let online = MachineFilter {
        status: Some(MachineStatus::Online),
        ..MachineFilter::default()
    };
    // La session s'inscrit au registre avant d'écrire « en ligne » en base (une session remplacée
    // ne peut pas écraser cet état) : la base suit le registre de peu.
    let (db_ref, scope_ref, online_ref) = (&db, &scope, &online);
    eventually("100 machines en ligne en base", move || async move {
        let machines = db_ref
            .list_machines(scope_ref, online_ref, PageRequest::first(200))
            .await
            .expect("machines");
        machines.items.len() == AGENTS
    })
    .await;

    // Sessions stables pendant plusieurs battements (Ping / Pong).
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(gateway.hub.online_count(), AGENTS);

    // Coupure brutale, puis redémarrage sur la même adresse : tout le parc revient.
    gateway.kill().await;
    let restarted = TestGateway::start(server_dir.path(), Some(addr)).await;
    let again = wait_all_online(&restarted.hub, RECONNECTION_LIMIT).await;
    eprintln!("P6 : {AGENTS} agents reconnectés en {again:?} après redémarrage");
    assert!(ids.iter().all(|id| restarted.hub.is_online(id)));
    let machines = db
        .list_machines(&scope, &MachineFilter::default(), PageRequest::first(200))
        .await
        .expect("machines");
    assert_eq!(machines.items.len(), AGENTS, "aucune machine en double");

    stop.cancel();
    while let Some(joined) = agents.join_next().await {
        joined.expect("agent simulé");
    }
    restarted.stop().await;
}
