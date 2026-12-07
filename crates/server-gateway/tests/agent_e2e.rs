//! De bout en bout avec le **vrai** agent (`rmm_agent::Agent`, plateforme Linux) : enrôlement,
//! inventaire, exécution de commande enregistrée en base, requête corrélée, hors ligne, coupure
//! brutale de la passerelle puis retour de l'agent (lot 0, critères 3 et 7, côté serveur).

// Crate de test : les tests peuvent `expect` (lint `expect_used` du workspace).
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use common::*;
use rmm_agent::linux::LinuxPlatform;
use rmm_agent::{Agent, AgentConfig, AgentEvent, FileKeyStore};
use rmm_protocol::command::{ExecContext, RunCommand, Shell};
use rmm_protocol::help::{HelpOrigin, HelpRequest};
use rmm_protocol::ids::RequestId;
use rmm_protocol::messages::{AgentMessage, ServerMessage};
use rmm_server_core::repo::commands::{NewCommandJob, ResultStatus};
use rmm_server_core::repo::machines::MachineStatus;
use rmm_server_core::{AgentHub, DispatchError, MachineId};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// Écrit la configuration d'un agent neuf, comme le ferait son installeur.
fn agent_config(dir: &Path, url: &str, pin: [u8; 32], token: &str) -> PathBuf {
    let path = dir.join("agent.toml");
    let text = format!(
        "server_url = \"{url}\"\nserver_certificate_sha256 = \"{}\"\nstate_dir = \"{}\"\n\
         enrollment_token = \"{token}\"\n\n[connection]\nreconnect_initial_ms = 50\n\
         reconnect_max_ms = 200\nconnect_timeout_secs = 5\nhandshake_timeout_secs = 5\n\
         missed_heartbeats = 3\n",
        hex::encode(pin),
        dir.join("etat").display()
    );
    std::fs::write(&path, text).expect("configuration de l'agent");
    path
}

struct RunningAgent {
    agent_id: rmm_protocol::ids::AgentId,
    /// File d'envoi de l'agent : message spontané de l'hôte (demande d'aide).
    outbox: rmm_agent::Outbox,
    events: mpsc::UnboundedReceiver<AgentEvent>,
    shutdown: CancellationToken,
    handle: JoinHandle<()>,
}

impl RunningAgent {
    fn start(config_path: &Path, state_dir: &Path) -> Self {
        let config = AgentConfig::load(config_path).expect("configuration");
        let mut agent = Agent::new(
            config_path.to_owned(),
            config,
            Arc::new(FileKeyStore::new(state_dir)),
            Arc::new(LinuxPlatform::new().expect("plateforme Linux")),
        )
        .expect("agent");
        let events = agent.subscribe();
        let agent_id = agent.agent_id();
        let outbox = agent.outbox();
        let shutdown = CancellationToken::new();
        let handle = tokio::spawn(agent.run(shutdown.clone()));
        Self {
            agent_id,
            outbox,
            events,
            shutdown,
            handle,
        }
    }

    async fn wait_for(&mut self, what: &str, predicate: impl Fn(&AgentEvent) -> bool) {
        let found = tokio::time::timeout(STEP, async {
            loop {
                let event = self.events.recv().await.expect("agent arrêté");
                if let AgentEvent::ConnectFailed(error) = &event {
                    eprintln!("tentative de l'agent en échec : {error}");
                }
                if predicate(&event) {
                    return;
                }
            }
        })
        .await;
        assert!(found.is_ok(), "événement de l'agent attendu : {what}");
    }

    /// Aucun événement de déconnexion pendant `duration`.
    async fn stays_connected(&mut self, duration: Duration) {
        let deadline = tokio::time::sleep(duration);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                () = &mut deadline => return,
                event = self.events.recv() => match event.expect("agent arrêté") {
                    AgentEvent::Disconnected(end) => panic!("session perdue : {end:?}"),
                    _ => continue,
                },
            }
        }
    }

    async fn stop(self) {
        self.shutdown.cancel();
        tokio::time::timeout(STEP, self.handle)
            .await
            .expect("arrêt de l'agent trop long")
            .expect("tâche de l'agent");
    }
}

fn is_connected(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::Connected { .. })
}

/// Attend que la passerelle ait inscrit la session de l'agent.
async fn online_in(gateway: &TestGateway, id: rmm_protocol::ids::AgentId) {
    let hub = gateway.hub.clone();
    eventually("session inscrite au registre", move || {
        let hub = hub.clone();
        async move { hub.is_online(&id) }
    })
    .await;
}

/// Verrou tenu sur la ligne d'une machine par une autre connexion à la base (`psql`) : toute
/// écriture de la passerelle sur cette machine attend sa levée. Simule une base lente.
struct MachineRowLock {
    psql: std::process::Child,
}

impl MachineRowLock {
    /// Prend le verrou pour `hold`, et ne rend la main qu'une fois le verrou tenu.
    async fn take(machine: MachineId, hold: Duration) -> Self {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        let app = format!("rmm-verrou-{}", uuid::Uuid::new_v4().simple());
        let sql = format!(
            "BEGIN; SELECT 1 FROM rmm.machines WHERE id = '{machine}' FOR UPDATE; \
             SELECT pg_sleep({}); COMMIT;",
            hold.as_secs_f64()
        );
        let psql = std::process::Command::new("psql")
            .args([
                url.as_str(),
                "-X",
                "-q",
                "-v",
                "ON_ERROR_STOP=1",
                "-c",
                &sql,
            ])
            .env("PGAPPNAME", &app)
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("psql requis pour simuler une base lente");
        // Verrou tenu : la connexion du verrou est dans son `pg_sleep`, après le `FOR UPDATE`.
        let probe = format!(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE application_name = '{app}' AND wait_event = 'PgSleep'"
        );
        eventually("verrou de la machine tenu", move || {
            let (url, probe) = (url.clone(), probe.clone());
            async move {
                let output = tokio::task::spawn_blocking(move || {
                    std::process::Command::new("psql")
                        .args([url.as_str(), "-X", "-t", "-A", "-c", &probe])
                        .output()
                })
                .await
                .expect("tâche")
                .expect("psql");
                assert!(
                    output.status.success(),
                    "requête de contrôle du verrou refusée"
                );
                String::from_utf8_lossy(&output.stdout).trim() == "1"
            }
        })
        .await;
        Self { psql }
    }

    /// Vrai tant que le verrou est tenu.
    fn held(&mut self) -> bool {
        self.psql.try_wait().expect("état de psql").is_none()
    }

    async fn released(mut self) {
        let status = tokio::task::spawn_blocking(move || self.psql.wait())
            .await
            .expect("tâche")
            .expect("psql");
        assert!(status.success(), "verrou de la machine en échec");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot0_agent_reel_enrole_inventorie_execute_puis_hors_ligne() {
    let db = database(5).await;
    let server_dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(server_dir.path(), None).await;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    let agent_dir = tempfile::tempdir().expect("répertoire");
    let config = agent_config(
        agent_dir.path(),
        &gateway.url(),
        gateway.fingerprint,
        &secret,
    );
    let mut agent = RunningAgent::start(&config, &agent_dir.path().join("etat"));
    agent
        .wait_for("enrôlement", |e| matches!(e, AgentEvent::Enrolled(_)))
        .await;
    agent.wait_for("connexion", is_connected).await;
    let id = agent.agent_id;
    // L'agent se dit connecté dès l'acceptation reçue ; le serveur inscrit la session juste après.
    online_in(&gateway, id).await;
    assert!(
        !std::fs::read_to_string(&config)
            .expect("configuration")
            .contains(&secret),
        "l'agent efface son jeton après l'enrôlement"
    );

    // Machine visible en base, en ligne, avec la version de l'agent.
    let machine = machine_of(&db, id).await;
    assert_eq!(machine.agent_version, rmm_agent::AGENT_VERSION);
    let (db_ref, scope_ref, machine_id) = (&db, &scope, machine.id);
    eventually("machine en ligne", move || async move {
        let machine = db_ref.get_machine(scope_ref, machine_id).await;
        machine.expect("machine").status == MachineStatus::Online
    })
    .await;

    // Inventaire spontané de début de session, enregistré.
    eventually("inventaire enregistré", move || async move {
        db_ref.get_inventory(scope_ref, machine_id).await.is_ok()
    })
    .await;
    let snapshot = db
        .get_inventory(&scope, machine.id)
        .await
        .expect("inventaire");
    assert!(!snapshot.inventory.hostname.is_empty());

    // Fonctions annoncées à la poignée de main, retenues sur la machine (la console n'offre le
    // bureau distant qu'à un agent qui l'annonce) ; résumé de l'inventaire (adresses des
    // interfaces, hors boucle locale).
    let machine = db.get_machine(&scope, machine.id).await.expect("machine");
    let capabilities = machine.capabilities.expect("fonctions annoncées retenues");
    assert!(
        capabilities.contains(&rmm_protocol::handshake::AgentCapability::Desktop),
        "{capabilities:?}"
    );
    assert!(capabilities.contains(&rmm_protocol::handshake::AgentCapability::Terminal));
    let expected_addresses: Vec<String> = snapshot
        .inventory
        .network
        .iter()
        .flat_map(|nic| &nic.addresses)
        .filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
        .map(ToString::to_string)
        .take(32)
        .collect();
    let mut seen = machine.ip_addresses.clone();
    seen.dedup();
    assert_eq!(seen.len(), machine.ip_addresses.len(), "sans doublon");
    assert!(
        machine
            .ip_addresses
            .iter()
            .all(|ip| expected_addresses.contains(ip)),
        "{:?} ⊄ {expected_addresses:?}",
        machine.ip_addresses
    );
    assert!(
        machine
            .ip_addresses
            .iter()
            .all(|ip| ip != "127.0.0.1" && ip != "::1")
    );

    // Le serveur envoie ses Ping : l'agent (3 battements manqués tolérés) garde sa session.
    agent.stays_connected(Duration::from_secs(4)).await;

    // Demande d'aide de l'utilisateur (lot 13) : enregistrée une seule fois tant qu'elle est
    // ouverte, la répétition est ignorée sans couper la session.
    for origin in [HelpOrigin::Home, HelpOrigin::SessionEnd] {
        let request = HelpRequest::new(
            origin,
            Some("Plus de réseau"),
            time::OffsetDateTime::now_utc(),
        )
        .expect("demande");
        agent
            .outbox
            .send(AgentMessage::HelpRequest(request))
            .expect("file de l'agent");
    }
    eventually("demande d'aide enregistrée", move || async move {
        !db_ref
            .open_help_requests(scope_ref, &[machine_id])
            .await
            .expect("demandes ouvertes")
            .is_empty()
    })
    .await;
    agent.stays_connected(Duration::from_millis(500)).await;
    let help = db
        .list_help_requests(&scope, machine.id)
        .await
        .expect("demandes");
    assert_eq!(help.len(), 1, "une seule demande ouverte à la fois");
    assert_eq!(help[0].origin, HelpOrigin::Home);
    assert_eq!(help[0].message.as_deref(), Some("Plus de réseau"));

    // RunCommand (sh) envoyé par AgentHub::send : sortie et code de retour enregistrés.
    let mut events = gateway.hub.subscribe();
    let created = db
        .create_command_job(
            &scope,
            NewCommandJob {
                shell: Shell::Sh,
                context: ExecContext::System,
                script: "echo bonjour; echo attention >&2; exit 3".into(),
                parameters: Vec::new(),
                script_id: None,
                timeout_secs: 30,
                max_output_bytes: 65_536,
                machines: vec![machine.id],
            },
        )
        .await
        .expect("ordre");
    assert_eq!(created.dispatch, vec![machine.id]);
    let job = created.job;
    gateway
        .hub
        .send(
            &id,
            ServerMessage::RunCommand(RunCommand {
                job_id: job.id,
                shell: job.shell,
                context: job.context,
                script: job.script.clone(),
                timeout_secs: job.timeout_secs,
                max_output_bytes: job.max_output_bytes,
                parameters: Vec::new(),
            }),
        )
        .expect("envoi");
    let job_id = job.id;
    eventually("résultat enregistré", move || async move {
        let result = db_ref
            .get_command_result(scope_ref, job_id, machine_id)
            .await;
        result.expect("résultat").status == ResultStatus::Completed
    })
    .await;
    let result = db
        .get_command_result(&scope, job.id, machine.id)
        .await
        .expect("résultat");
    assert_eq!(result.exit_code, Some(3));
    assert_eq!(result.stdout, "bonjour\n");
    assert_eq!(result.stderr, "attention\n");
    assert!(!result.output_truncated);
    assert!(result.duration_ms.is_some());

    // Le flux des abonnés a vu la fin de l'exécution, rattachée à la bonne machine.
    let finished = tokio::time::timeout(STEP, async {
        loop {
            let event = events.recv().await.expect("flux des agents");
            if let AgentMessage::CommandFinished(finished) = &event.message {
                return (event.org.clone(), event.machine, finished.job_id);
            }
        }
    })
    .await
    .expect("fin d'exécution diffusée");
    assert_eq!(finished, (org.clone(), machine.id, job.id));

    // InventoryRequest par AgentHub::request : réponse corrélée.
    let request_id = RequestId::new_random();
    let reply = gateway
        .hub
        .request(
            &id,
            ServerMessage::InventoryRequest { request_id },
            Duration::from_secs(30),
        )
        .await
        .expect("réponse de l'agent");
    match reply {
        AgentMessage::Inventory {
            request_id: Some(answered),
            inventory,
        } => {
            assert_eq!(answered, request_id);
            assert!(!inventory.hostname.is_empty());
        }
        other => panic!("inventaire attendu, obtenu {other:?}"),
    }

    // Arrêt de l'agent : hors ligne, et un ordre échoue tout de suite.
    agent.stop().await;
    let hub = gateway.hub.clone();
    eventually("agent hors ligne", move || {
        let hub = hub.clone();
        async move { !hub.is_online(&id) }
    })
    .await;
    eventually("machine hors ligne en base", move || async move {
        let machine = db_ref.get_machine(scope_ref, machine_id).await;
        machine.expect("machine").status == MachineStatus::Offline
    })
    .await;
    assert_eq!(
        gateway.hub.send(&id, ServerMessage::Ping { seq: 1 }),
        Err(DispatchError::Offline)
    );
    assert_eq!(
        gateway
            .hub
            .request(
                &id,
                ServerMessage::InventoryRequest {
                    request_id: RequestId::new_random()
                },
                Duration::from_secs(5)
            )
            .await,
        Err(DispatchError::Offline)
    );
    gateway.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn lot0_critere7_l_agent_revient_apres_une_coupure_brutale_de_la_passerelle() {
    let db = database(5).await;
    let server_dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(server_dir.path(), None).await;
    let addr = gateway.addr;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    let agent_dir = tempfile::tempdir().expect("répertoire");
    let config = agent_config(
        agent_dir.path(),
        &gateway.url(),
        gateway.fingerprint,
        &secret,
    );
    let mut agent = RunningAgent::start(&config, &agent_dir.path().join("etat"));
    agent.wait_for("connexion", is_connected).await;
    let machine = machine_of(&db, agent.agent_id).await;

    // Coupure brutale : aucune trame de fermeture, comme un processus tué.
    gateway.kill().await;
    agent
        .wait_for("déconnexion", |e| matches!(e, AgentEvent::Disconnected(_)))
        .await;

    // Redémarrage sur la même adresse, avec le même matériel cryptographique (épinglé par
    // l'agent) : l'agent revient seul, sur la même machine, sans jeton.
    let restarted = TestGateway::start(server_dir.path(), Some(addr)).await;
    agent.wait_for("reconnexion", is_connected).await;
    let id = agent.agent_id;
    online_in(&restarted, id).await;
    assert_eq!(machine_of(&db, id).await.id, machine.id);
    let reply = restarted
        .hub
        .request(
            &id,
            ServerMessage::InventoryRequest {
                request_id: RequestId::new_random(),
            },
            Duration::from_secs(30),
        )
        .await
        .expect("la session reprise répond");
    assert!(matches!(reply, AgentMessage::Inventory { .. }));

    agent.stop().await;
    restarted.stop().await;
}

/// Une base lente ne coupe pas les sessions : pendant qu'une écriture de la session attend (ici un
/// verrou sur la ligne de la machine, tenu deux fois plus longtemps que le délai de connexion
/// morte), les `Ping` continuent, l'agent garde sa session et la réponse arrive une fois la base
/// revenue. Avant correction, la boucle de la session attendait la base : plus de `Ping`, l'agent
/// tenait la connexion pour morte et la requête échouait en `Disconnected` (critère 7 instable).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "base PostgreSQL requise : job rust-db (cargo test -- --ignored)"]
async fn une_base_lente_ne_coupe_pas_la_session_reprise() {
    let db = database(5).await;
    let server_dir = tempfile::tempdir().expect("répertoire");
    let gateway = TestGateway::start(server_dir.path(), None).await;
    let addr = gateway.addr;
    let org = random_org();
    let scope = system(&org);
    let group = group(&db, &scope).await;
    let secret = token(&db, &scope, &group, 1, time::Duration::hours(1)).await;

    let agent_dir = tempfile::tempdir().expect("répertoire");
    let config = agent_config(
        agent_dir.path(),
        &gateway.url(),
        gateway.fingerprint,
        &secret,
    );
    let mut agent = RunningAgent::start(&config, &agent_dir.path().join("etat"));
    agent.wait_for("connexion", is_connected).await;
    let id = agent.agent_id;
    let machine = machine_of(&db, id).await;
    gateway.kill().await;
    agent
        .wait_for("déconnexion", |e| matches!(e, AgentEvent::Disconnected(_)))
        .await;

    // Base bloquée sur cette machine pendant la reprise : « en ligne », inventaire spontané et
    // réponse attendent tous la levée du verrou, tenu bien au-delà du délai de connexion morte.
    let settings = test_config();
    let hold = settings.heartbeat * settings.missed_heartbeats * 3;
    let mut lock = MachineRowLock::take(machine.id, hold).await;
    let restarted = TestGateway::start(server_dir.path(), Some(addr)).await;
    agent.wait_for("reconnexion", is_connected).await;
    online_in(&restarted, id).await;
    assert!(
        lock.held(),
        "la requête part pendant que la base est bloquée"
    );
    let request = ServerMessage::InventoryRequest {
        request_id: RequestId::new_random(),
    };
    // La session vit pendant toute l'attente de la base, réponse comprise.
    let reply = {
        let hub = &restarted.hub;
        let mut pending = hub.request(&id, request, Duration::from_secs(30));
        loop {
            tokio::select! {
                reply = &mut pending => break reply.expect("réponse malgré la base lente"),
                event = agent.events.recv() => {
                    if let AgentEvent::Disconnected(end) = event.expect("agent arrêté") {
                        panic!("session perdue pendant l'attente de la base : {end:?}");
                    }
                }
            }
        }
    };
    assert!(matches!(reply, AgentMessage::Inventory { .. }));
    lock.released().await;
    let (db_ref, scope_ref, machine_id) = (&db, &scope, machine.id);
    eventually("machine en ligne", move || async move {
        let machine = db_ref.get_machine(scope_ref, machine_id).await;
        machine.expect("machine").status == MachineStatus::Online
    })
    .await;
    assert!(restarted.hub.is_online(&id));

    agent.stop().await;
    restarted.stop().await;
}
