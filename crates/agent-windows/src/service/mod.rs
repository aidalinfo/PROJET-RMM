//! Service Windows de l'agent (CDC lot 0) : compte `LocalSystem`, démarrage automatique,
//! **redémarrage automatique en cas d'échec**, arrêt propre.
//!
//! Le gestionnaire de services (SCM) ne relance un service que s'il voit un échec : un plantage,
//! ou — grâce à `set_failure_actions_on_non_crash_failures(true)` — un arrêt avec un code de sortie
//! non nul. L'agent sort donc en `ServiceSpecific(1)` sur erreur fatale, jamais en 0.
//!
//! Ce module décrit le service sans le système (nom, actions de récupération, signal d'arrêt) ;
//! `native` (Windows seulement) dialogue avec le SCM.

#[cfg(windows)]
mod native;

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[cfg(windows)]
pub use native::{
    ServiceError, install, is_installed, run_dispatcher, set_executable, start, uninstall,
};

/// Nom du service (clé du registre, `sc query rmm-agent`).
pub const SERVICE_NAME: &str = "rmm-agent";
/// Nom affiché dans la console des services.
pub const DISPLAY_NAME: &str = "Agent RMM";
/// Description affichée dans la console des services.
pub const DESCRIPTION: &str = "Agent d'administration à distance : connexion sortante vers le serveur RMM, inventaire, \
     exécution de commandes et lecture des journaux.";
/// Argument de ligne de commande qui fait entrer le binaire dans le mode service.
pub const SERVICE_ARGUMENT: &str = "service";

/// Délais avant chaque relance après un échec : 1er, 2e, puis tous les suivants.
pub const RESTART_DELAYS: [Duration; 3] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(60),
];
/// Le compteur d'échecs revient à zéro après une journée sans échec.
pub const FAILURE_RESET_PERIOD: Duration = Duration::from_secs(24 * 3600);
/// Code de sortie propre au service en cas d'erreur fatale.
pub const FATAL_EXIT_CODE: u32 = 1;
/// Délai annoncé au SCM pour l'arrêt (l'agent ferme sa connexion et ses exécutions).
pub const STOP_WAIT_HINT: Duration = Duration::from_secs(30);

/// Signal d'arrêt, déclenché par le SCM (`Stop`, `Shutdown`) et attendu par le corps du service.
#[derive(Debug, Clone, Default)]
pub struct StopSignal(Arc<(Mutex<bool>, Condvar)>);

impl StopSignal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Demande l'arrêt (idempotent).
    pub fn request(&self) {
        let (lock, condvar) = &*self.0;
        *lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        condvar.notify_all();
    }

    pub fn is_requested(&self) -> bool {
        *self
            .0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Bloque jusqu'à la demande d'arrêt.
    pub fn wait(&self) {
        let (lock, condvar) = &*self.0;
        let mut requested = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while !*requested {
            requested = condvar
                .wait(requested)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

/// Corps du service : reçoit le signal d'arrêt, rend `Err(message)` sur erreur fatale.
pub type ServiceBody = Box<dyn FnOnce(StopSignal) -> Result<(), String> + Send>;

/// Ligne de commande enregistrée dans le SCM : chemin du binaire entre guillemets, puis l'argument
/// du mode service (forme de `sc qc rmm-agent`, `BINARY_PATH_NAME`).
pub fn binary_path_name(executable: &str) -> String {
    format!("\"{executable}\" {SERVICE_ARGUMENT}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_signal_d_arret_reveille_l_attente() {
        let signal = StopSignal::new();
        let waiter = signal.clone();
        let handle = std::thread::spawn(move || {
            waiter.wait();
            waiter.is_requested()
        });
        assert!(!signal.is_requested());
        signal.request();
        signal.request();
        assert!(handle.join().expect("fil"));
    }

    #[test]
    fn la_relance_est_rapide_puis_espacee() {
        assert_eq!(RESTART_DELAYS[0], Duration::from_secs(5));
        assert!(RESTART_DELAYS.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(
            RESTART_DELAYS
                .iter()
                .all(|delay| *delay <= Duration::from_secs(60))
        );
        assert_ne!(
            FATAL_EXIT_CODE, 0,
            "un code nul ne déclencherait aucune relance"
        );
    }

    #[test]
    fn la_ligne_du_service_cite_le_chemin_entre_guillemets() {
        assert_eq!(
            binary_path_name(r"C:\Program Files\rmm\rmm-agent.exe"),
            "\"C:\\Program Files\\rmm\\rmm-agent.exe\" service"
        );
    }
}
