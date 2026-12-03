//! Vie de l'agent dans l'application : un fil dédié porte un environnement tokio et
//! [`rmm_agent::Agent`], démarré par le service de premier plan (`AgentService` côté Java) et arrêté
//! avec lui.
//!
//! Identité de l'agent : [`rmm_agent::FileKeyStore`] dans le répertoire **privé** de l'application
//! (`files/state`). Android isole ce répertoire par l'identifiant Unix de l'application (aucune
//! autre application ne le lit, sans appareil rooté) et le chiffre au repos (chiffrement par fichier,
//! obligatoire depuis Android 10). L'Android Keystore n'apporterait rien de plus ici : il ne sait pas
//! garder une clé Ed25519 utilisable par le cœur (qui signe en mémoire avec `ed25519-dalek`), et
//! chiffrer la graine par une clé AES du Keystore ne protégerait que d'un attaquant qui lit déjà le
//! stockage privé de l'application, au prix d'une identité perdue quand le Keystore est réinitialisé
//! (changement de verrouillage sur certains constructeurs). Durcissement possible plus tard.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use rmm_agent::tls::PinnedConnector;
use rmm_agent::{AGENT_VERSION, Agent, AgentConfig, AgentEvent, FileKeyStore};
use tokio_util::sync::CancellationToken;

use crate::device::DeviceInfo;
use crate::enroll::Paths;
use crate::host::{Host, HostEvent, LinkState};
use crate::platform::{AndroidPlatform, Shared};

/// Attente maximale de l'arrêt de l'agent (trame de fermeture comprise).
const STOP_WAIT: Duration = Duration::from_secs(5);

/// L'agent ne peut pas démarrer.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("téléphone non enrôlé ({0})")]
    NotConfigured(String),
    #[error("configuration TLS : {0}")]
    Tls(String),
    #[error("démarrage impossible : {0}")]
    Thread(String),
}

/// État de la liaison correspondant à un événement de l'agent.
pub fn status_of(event: &AgentEvent) -> Option<HostEvent> {
    let (state, detail) = match event {
        AgentEvent::Connecting => (LinkState::Connecting, None),
        AgentEvent::ConnectFailed(detail) => (LinkState::Offline, Some(detail.clone())),
        AgentEvent::Enrolled(_) => (LinkState::Enrolled, None),
        AgentEvent::Connected { .. } => (LinkState::Online, None),
        AgentEvent::Disconnected(_) => (LinkState::Offline, None),
        AgentEvent::Stopped => (LinkState::Stopped, None),
        AgentEvent::RetryIn(_) | AgentEvent::RestartRequested => return None,
    };
    Some(HostEvent::Status { state, detail })
}

/// Agent en cours d'exécution.
pub struct Running {
    shared: Arc<Shared>,
    shutdown: CancellationToken,
    done: std::sync::mpsc::Receiver<()>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Running").finish_non_exhaustive()
    }
}

impl Running {
    /// Démarre l'agent avec la configuration de `files_dir`. `self_update` : faux dans la version
    /// Google Play (mises à jour par le Play Store, pas par la console).
    pub fn start(
        files_dir: &Path,
        cache_dir: &Path,
        host: Arc<dyn Host>,
        device: Arc<Mutex<DeviceInfo>>,
        self_update: bool,
    ) -> Result<Self, StartError> {
        let paths = Paths::new(files_dir);
        let config = AgentConfig::load(&paths.config)
            .map_err(|error| StartError::NotConfigured(error.to_string()))?;
        let connector = PinnedConnector::new(
            config.server_certificate_sha256,
            config.connection.connect_timeout(),
        )
        .map_err(|error| StartError::Tls(error.to_string()))?;
        let shared = Arc::new(Shared::new(Arc::clone(&host), device));
        let platform = AndroidPlatform::new(
            Arc::clone(&shared),
            connector,
            &config.server_url,
            cache_dir.to_path_buf(),
            AGENT_VERSION,
        );
        let platform = if self_update {
            platform
        } else {
            platform.without_self_update()
        };
        let shutdown = CancellationToken::new();
        let (done_tx, done) = std::sync::mpsc::channel();
        let token = shutdown.clone();
        let linked = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("rmm-agent".to_owned())
            .spawn(move || {
                run(paths.config, config, platform, host, &linked, token);
                if done_tx.send(()).is_err() {
                    tracing::debug!("arrêt de l'agent sans observateur");
                }
            })
            .map_err(|error| StartError::Thread(error.to_string()))?;
        Ok(Self {
            shared,
            shutdown,
            done,
            thread: Some(thread),
        })
    }

    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// Arrête l'agent et attend sa fin (au plus [`STOP_WAIT`]).
    pub fn stop(mut self) {
        self.shutdown.cancel();
        match self.done.recv_timeout(STOP_WAIT) {
            Ok(()) => {
                if let Some(thread) = self.thread.take()
                    && thread.join().is_err()
                {
                    tracing::warn!("fil de l'agent terminé en erreur");
                }
            }
            Err(_) => tracing::warn!("l'agent ne s'est pas arrêté à temps"),
        }
    }
}

fn run(
    config_path: PathBuf,
    config: AgentConfig,
    platform: AndroidPlatform,
    host: Arc<dyn Host>,
    shared: &Shared,
    shutdown: CancellationToken,
) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("rmm-agent-rt")
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            host.send(failed(format!("environnement d'exécution : {error}")));
            return;
        }
    };
    runtime.block_on(async move {
        let key_store = Arc::new(FileKeyStore::new(config.state_dir()));
        let mut agent = match Agent::new(config_path, config, key_store, Arc::new(platform)) {
            Ok(agent) => agent,
            Err(error) => {
                tracing::error!(%error, "agent impossible à démarrer");
                host.send(failed(error.to_string()));
                return;
            }
        };
        // Demande d'aide : envoyée par la file de l'agent, seulement s'il est relié.
        shared.help.attach(agent.outbox(), agent.connection());
        let mut events = agent.subscribe();
        let forward = tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                if let Some(status) = status_of(&event) {
                    host.send(status);
                }
            }
        });
        agent.run(shutdown).await;
        if let Err(error) = forward.await {
            tracing::debug!(%error, "relais des états interrompu");
        }
    });
}

fn failed(detail: String) -> HostEvent {
    HostEvent::Status {
        state: LinkState::Failed,
        detail: Some(detail),
    }
}

#[cfg(test)]
mod tests {
    use rmm_agent::SessionEnd;

    use super::*;

    #[derive(Default)]
    struct FakeHost(Mutex<Vec<HostEvent>>);

    impl Host for FakeHost {
        fn send(&self, event: HostEvent) {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(event);
        }
    }

    #[test]
    fn les_evenements_de_l_agent_donnent_l_etat_de_la_liaison() {
        let state = |event: AgentEvent| match status_of(&event) {
            Some(HostEvent::Status { state, .. }) => Some(state),
            _ => None,
        };
        assert_eq!(state(AgentEvent::Connecting), Some(LinkState::Connecting));
        assert_eq!(
            state(AgentEvent::Disconnected(SessionEnd::HeartbeatTimeout)),
            Some(LinkState::Offline)
        );
        assert_eq!(state(AgentEvent::Stopped), Some(LinkState::Stopped));
        assert_eq!(state(AgentEvent::RetryIn(Duration::from_secs(1))), None);
        assert_eq!(
            status_of(&AgentEvent::ConnectFailed("refusé".into())),
            Some(HostEvent::Status {
                state: LinkState::Offline,
                detail: Some("refusé".into())
            })
        );
    }

    #[test]
    fn sans_enrolement_l_agent_ne_demarre_pas() {
        let dir = tempfile::tempdir().expect("répertoire");
        let error = Running::start(
            dir.path(),
            dir.path(),
            Arc::new(FakeHost::default()),
            Arc::new(Mutex::new(DeviceInfo::default())),
            true,
        )
        .expect_err("non enrôlé");
        assert!(matches!(error, StartError::NotConfigured(_)));
    }

    #[test]
    fn un_agent_enrole_demarre_puis_s_arrete() {
        let dir = tempfile::tempdir().expect("répertoire");
        let paths = Paths::new(dir.path());
        let fp = "ab".repeat(32);
        // Serveur injoignable (port fermé) : l'agent tente, échoue, puis s'arrête sur demande.
        let enrollment = crate::enroll::Enrollment::new("wss://127.0.0.1:9/agent", &fp, "jeton")
            .expect("enrôlement");
        paths.write(&enrollment).expect("écriture");
        let host = Arc::new(FakeHost::default());
        let running = Running::start(
            dir.path(),
            dir.path(),
            Arc::clone(&host) as Arc<dyn Host>,
            Arc::new(Mutex::new(DeviceInfo::default())),
            true,
        )
        .expect("démarrage");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            let seen = host
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .any(|event| {
                    matches!(
                        event,
                        HostEvent::Status {
                            state: LinkState::Offline,
                            ..
                        }
                    )
                });
            if seen {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        running.stop();
        let events = host
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        assert!(
            events.contains(&HostEvent::Status {
                state: LinkState::Connecting,
                detail: None
            }),
            "{events:?}"
        );
        assert!(
            events.contains(&HostEvent::Status {
                state: LinkState::Stopped,
                detail: None
            }),
            "{events:?}"
        );
        // L'identité a été créée dans le répertoire privé ; le jeton reste tant que l'enrôlement
        // n'a pas réussi.
        assert!(paths.state_dir.join("agent.key").exists());
        assert!(!paths.is_enrolled());
        let config = AgentConfig::load(&paths.config).expect("configuration");
        assert!(config.enrollment_token.is_some());
    }
}
