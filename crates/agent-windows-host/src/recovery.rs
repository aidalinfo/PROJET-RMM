//! Sous-commande `recover` : gardien du retour arrière (service `rmm-agent-recovery`, binaire de
//! l'ancien agent). Décision : `rmm_agent::update::guard` ; ADR 0007.
//!
//! Aucune option, aucun secret : le gardien lit `agent.toml` (répertoire d'état) et le journal de
//! mise à jour. Il ne peut que remettre le binaire précédent désigné par ce journal (vérifié par
//! `ImageSwitch::accepts`), terminer les processus du binaire remplacé et relancer le service.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rmm_agent::update::guard::{self, GuardEnd, GuardService, ServiceImage};
use rmm_agent::update::{CommitRecord, FsOps, JournalStore, RealFs};
use rmm_agent::{AgentConfig, config};
use rmm_agent_windows::keystore::ensure_private_dir;
use rmm_agent_windows::service::{self, CONTROL_TIMEOUT, StopSignal};
use rmm_agent_windows::update::{ImageIs, ImageSwitch, ScmImage, kill_processes_of};
use tokio_util::sync::CancellationToken;

use crate::update::{WindowsSwitch, swap};

/// Attente d'un service principal relancé par le SCM (délais de relance : 60 s au plus).
const START_WAIT: Duration = Duration::from_secs(90);

/// Service principal vu par le gardien.
struct ScmGuard(ImageSwitch<ScmImage>);

impl GuardService for ScmGuard {
    fn classify(&self, record: &CommitRecord) -> io::Result<ServiceImage> {
        Ok(match self.0.classify(&swap(record))? {
            ImageIs::Current => ServiceImage::Current,
            ImageIs::Previous => ServiceImage::Previous,
            ImageIs::Other => ServiceImage::Other,
        })
    }

    fn restart(&self, record: &CommitRecord) -> io::Result<()> {
        let killed = kill_processes_of(&record.current);
        if killed > 0 {
            tracing::warn!(killed, "processus du nouvel agent terminés");
        }
        service::restart(CONTROL_TIMEOUT).map_err(io::Error::other)
    }

    fn ensure_running(&self) -> io::Result<()> {
        service::ensure_running(START_WAIT).map_err(io::Error::other)
    }
}

/// Corps du service gardien. `Err` : restauration impossible, le SCM relance le gardien.
pub fn run(stop: StopSignal) -> Result<(), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("démarrage du moteur asynchrone impossible : {error}"))?;
    let (end, running) = runtime.block_on(async move {
        let config_path = config::default_config_path();
        if let Some(dir) = config_path.parent() {
            ensure_private_dir(dir).map_err(|error| error.to_string())?;
        }
        let config = AgentConfig::load(&config_path).map_err(|error| error.to_string())?;
        let running: PathBuf = std::env::current_exe()
            .map_err(|error| format!("chemin du binaire en cours illisible : {error}"))?;
        let ops: Arc<dyn FsOps> = Arc::new(RealFs);
        let store = JournalStore::new(&config.state_dir(), ops);
        let switch = WindowsSwitch::new(running.clone());
        let scm = ScmGuard(ImageSwitch::new(running.clone(), ScmImage));
        let shutdown = CancellationToken::new();
        let token = shutdown.clone();
        std::thread::spawn(move || {
            stop.wait();
            tracing::info!("arrêt du gardien demandé par le gestionnaire de services");
            token.cancel();
        });
        let end = guard::watch(&store, &switch, &scm, &shutdown).await;
        Ok::<_, String>((end, running))
    })?;
    tracing::info!(?end, "gardien du retour arrière : fin");
    if !end.is_final() {
        return match end {
            GuardEnd::Failed(reason) => Err(reason),
            _ => Ok(()),
        };
    }
    // Travail fini : le gardien se désenregistre (effectif à la fin du processus), sauf si le
    // service a été réarmé depuis pour une mise à jour plus récente.
    match service::forget_recovery(&running) {
        Ok(forget) => forget.exit(),
        Err(error) => {
            tracing::warn!(%error, "gardien du retour arrière non désenregistré");
            Ok(())
        }
    }
}
