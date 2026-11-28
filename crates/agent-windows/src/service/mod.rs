//! Service Windows de l'agent (CDC lot 0) : compte `LocalSystem`, démarrage automatique,
//! **redémarrage automatique en cas d'échec**, arrêt propre.
//!
//! Le gestionnaire de services (SCM) ne relance un service que s'il voit un échec : un plantage,
//! ou — grâce à `set_failure_actions_on_non_crash_failures(true)` — un arrêt avec un code de sortie
//! non nul. L'agent sort donc en `ServiceSpecific(1)` sur erreur fatale, jamais en 0.
//!
//! Ces actions de récupération sont (ré)écrites à chaque installation, réinstallation et
//! bascule de mise à jour (`ChangeServiceConfig2W` avec
//! `SERVICE_CONFIG_FAILURE_ACTIONS` et `SERVICE_CONFIG_FAILURE_ACTIONS_FLAG`). Elles restent des
//! **relances** (`SC_ACTION_RESTART`), jamais une commande : le compteur de démarrages du nouvel
//! agent (`MAX_BOOTS`) repose sur ces relances. Elles ne couvrent pas un **échec de démarrage**
//! (processus qui sort ou se fige avant `StartServiceCtrlDispatcher`) : c'est le rôle du gardien
//! du retour arrière, second service [`RECOVERY_SERVICE_NAME`] (ADR 0007).
//!
//! Ce module décrit les services sans le système (noms, actions de récupération, signal d'arrêt) ;
//! `native` (Windows seulement) dialogue avec le SCM.

#[cfg(windows)]
mod native;

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[cfg(windows)]
pub use native::{
    ServiceError, arm_recovery, clear_recovery, disarm_recovery, ensure_running, executable,
    forget_recovery, install, is_installed, restart, run_dispatcher, run_recovery_dispatcher,
    set_executable, start, start_recovery, uninstall,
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

/// Gardien du retour arrière après une mise à jour : service enregistré par l'ancien agent au
/// moment de la bascule, sur son propre binaire, et désenregistré à la confirmation.
pub const RECOVERY_SERVICE_NAME: &str = "rmm-agent-recovery";
/// Nom affiché du gardien.
pub const RECOVERY_DISPLAY_NAME: &str = "Agent RMM (retour arrière)";
/// Description du gardien.
pub const RECOVERY_DESCRIPTION: &str = "Remet la version précédente de l'agent RMM si la nouvelle ne démarre pas après une mise \
     à jour. Supprimé dès que la mise à jour est confirmée.";
/// Sous-commande du gardien (aucune option, aucun secret).
pub const RECOVERY_ARGUMENT: &str = "recover";
/// Attente maximale d'un arrêt ou d'un démarrage demandé par le gardien ou la bascule.
pub const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);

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

/// Binaire d'une ligne de commande enregistrée dans le SCM (`BINARY_PATH_NAME`) : chemin entre
/// guillemets, ou, sans guillemets, jusqu'à `.exe` inclus (forme historique sans espaces).
pub fn executable_from_command_line(line: &str) -> std::path::PathBuf {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        return std::path::PathBuf::from(&rest[..end]);
    }
    // `to_ascii_lowercase` garde les positions des octets.
    let lower = line.to_ascii_lowercase();
    let end = lower
        .find(".exe")
        .map(|position| position + ".exe".len())
        .or_else(|| line.find(char::is_whitespace))
        .unwrap_or(line.len());
    std::path::PathBuf::from(&line[..end])
}

/// Issue du désenregistrement du gardien par lui-même (`forget_recovery`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Forget {
    /// Service supprimé (effectif à la fin du processus), ou déjà marqué pour suppression.
    Deleted,
    /// Plus de service gardien enregistré.
    Absent,
    /// Le service gardien désigne un autre binaire : c'est le gardien d'une mise à jour plus
    /// récente, armé après ce processus. Il n'est pas touché.
    NotOwn(std::path::PathBuf),
}

impl Forget {
    /// Sortie du gardien après le désenregistrement. Un gardien périmé (service réarmé sur un
    /// autre binaire) sort **en erreur** : un arrêt propre ne déclencherait aucune relance et
    /// laisserait arrêté le gardien plus récent ; en erreur, le SCM relance le service, donc le
    /// binaire qu'il désigne désormais.
    pub fn exit(self) -> Result<(), String> {
        match self {
            Self::Deleted | Self::Absent => Ok(()),
            Self::NotOwn(binary) => {
                let reason = format!(
                    "gardien réarmé depuis sur {} : service non désenregistré, relance laissée au \
                     gestionnaire de services",
                    binary.display()
                );
                tracing::warn!(%reason, "gardien du retour arrière périmé");
                Err(reason)
            }
        }
    }
}

/// Le gardien enregistré avec la ligne `command_line` (`BINARY_PATH_NAME`) est-il celui du
/// binaire `me` (le processus qui veut se désenregistrer) ? Un gardien resté d'une mise à jour
/// précédente tourne sur un autre binaire que celui que désigne le gardien réarmé depuis.
pub fn recovery_is_own(command_line: &str, me: &std::path::Path) -> bool {
    crate::update::same_path(&executable_from_command_line(command_line), me)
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
    fn le_binaire_se_relit_dans_la_ligne_du_service() {
        let path = r"C:\Program Files\rmm\rmm-agent-0.3.0.exe";
        assert_eq!(
            executable_from_command_line(&binary_path_name(path)),
            std::path::Path::new(path)
        );
        for (line, expected) in [
            (
                r#""C:\Program Files\rmm\rmm-agent.exe" recover"#,
                r"C:\Program Files\rmm\rmm-agent.exe",
            ),
            (r"C:\rmm\RMM-AGENT.EXE service", r"C:\rmm\RMM-AGENT.EXE"),
            (r"C:\rmm\rmm-agent.exe", r"C:\rmm\rmm-agent.exe"),
            (r"  C:\rmm\agent service ", r"C:\rmm\agent"),
            (r#""C:\sans fin"#, r"C:\sans fin"),
            ("", ""),
        ] {
            assert_eq!(
                executable_from_command_line(line),
                std::path::Path::new(expected),
                "{line}"
            );
        }
    }

    #[test]
    fn le_gardien_est_un_service_distinct_sans_option() {
        assert_ne!(RECOVERY_SERVICE_NAME, SERVICE_NAME);
        assert_ne!(RECOVERY_ARGUMENT, SERVICE_ARGUMENT);
        assert!(!RECOVERY_ARGUMENT.contains(' '));
        assert!(CONTROL_TIMEOUT >= Duration::from_secs(30));
    }

    #[test]
    fn un_gardien_perime_ne_reconnait_pas_le_service_d_un_gardien_plus_recent() {
        let stale = std::path::Path::new(r"C:\Program Files\rmm\rmm-agent.exe");
        let newer = r#""C:\Program Files\rmm\rmm-agent-0.2.0.exe" recover"#;
        let own = r#""C:\Program Files\rmm\rmm-agent.exe" recover"#;
        assert!(!recovery_is_own(newer, stale));
        assert!(recovery_is_own(own, stale));
        // Casse ignorée, comme NTFS ; ligne historique sans guillemets.
        assert!(recovery_is_own(
            r"C:\PROGRAM FILES\RMM\RMM-AGENT.EXE recover",
            std::path::Path::new(r"c:\program files\rmm\rmm-agent.exe")
        ));
        assert!(!recovery_is_own("", stale));
    }

    #[test]
    fn un_gardien_perime_sort_en_erreur_pour_que_le_scm_relance_le_plus_recent() {
        assert_eq!(Forget::Deleted.exit(), Ok(()));
        assert_eq!(Forget::Absent.exit(), Ok(()));
        let newer = std::path::PathBuf::from(r"C:\rmm\rmm-agent-0.2.0.exe");
        assert!(
            Forget::NotOwn(newer)
                .exit()
                .is_err_and(|reason| reason.contains("rmm-agent-0.2.0.exe"))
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
