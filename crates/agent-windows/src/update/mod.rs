//! Auto-mise à jour sous Windows : ce qui est propre au système (CDC §4.3 mécanisme 7 ; décision
//! `docs/adr/0007-auto-mise-a-jour.md`). La logique commune (journal, période d'essai, retour
//! arrière) est dans `rmm-agent` ; `agent-windows-host` branche ce module sur ses traits.
//!
//! **Bascule par le chemin du binaire du service, jamais par renommage.** Le candidat est déposé
//! à côté du binaire en cours sous un nom versionné (`rmm-agent-0.3.0.exe`). La bascule change le
//! chemin enregistré dans le gestionnaire de services (`ChangeServiceConfigW`, une seule écriture
//! du registre) ; le retour arrière remet l'ancien chemin. À aucun moment le binaire désigné par le
//! service n'est absent, et aucun binaire en cours d'exécution n'est renommé ni supprimé (Windows
//! verrouille l'image d'un processus). L'ancien binaire n'est supprimé qu'après confirmation du
//! nouvel agent, quand il ne tourne plus.
//!
//! Le candidat en période d'essai est lancé dans un **objet de travail** à fermeture fatale : son
//! arrêt emporte ses descendants (assistant de bureau compris).

#[cfg(windows)]
mod native;

use std::io;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub use native::{JobChild, ScmImage, spawn_in_job};

/// Préfixe des binaires de l'agent dans le répertoire d'installation.
const BINARY_STEM: &str = "rmm-agent";

/// Nom du binaire d'une version : `rmm-agent-<version>.exe`.
pub fn versioned_name(version: &str) -> String {
    format!("{BINARY_STEM}-{version}.exe")
}

/// Vrai si `name` est un binaire de l'agent : `rmm-agent.exe` (installation) ou
/// `rmm-agent-<version>.exe` (mise à jour), sans tenir compte de la casse.
pub fn is_agent_binary(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(stem) = lower.strip_suffix(".exe") else {
        return false;
    };
    if stem == BINARY_STEM {
        return true;
    }
    stem.strip_prefix("rmm-agent-").is_some_and(|version| {
        !version.is_empty()
            && !version.starts_with('.')
            && version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
    })
}

/// Chemin enregistré dans le gestionnaire de services.
pub trait ImageStore: Send + Sync {
    /// Fait démarrer le service sur `executable` (prend effet au prochain démarrage).
    fn set_image(&self, executable: &Path) -> io::Result<()>;
}

/// Ancien et nouveau binaire d'une bascule (miroir de `rmm_agent::update::CommitRecord`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap {
    pub current: PathBuf,
    pub previous: PathBuf,
}

/// Bascule par le chemin du binaire du service.
#[derive(Debug, Clone)]
pub struct ImageSwitch<S> {
    /// Binaire en cours d'exécution (jamais supprimé).
    running: PathBuf,
    store: S,
}

impl<S: ImageStore> ImageSwitch<S> {
    /// `running` : binaire du processus en cours (`current_exe`), lancé par le service.
    pub fn new(running: impl Into<PathBuf>, store: S) -> Self {
        Self {
            running: running.into(),
            store,
        }
    }

    fn dir(&self) -> &Path {
        self.running.parent().unwrap_or_else(|| Path::new("."))
    }

    fn is_running(&self, path: &Path) -> bool {
        same_path(path, &self.running)
    }

    pub fn staging_path(&self, version: &str) -> PathBuf {
        self.dir().join(versioned_name(version))
    }

    pub fn plan(&self, staged: &Path) -> Swap {
        Swap {
            current: staged.to_owned(),
            previous: self.running.clone(),
        }
    }

    /// Bascule relue au journal (fichier du répertoire d'état, qui ne doit désigner aucun autre
    /// fichier que ceux de la mise à jour) : `current` est le candidat `staged` de cette version,
    /// `previous` un **autre** binaire de l'agent dans le répertoire d'installation. Vrai pour
    /// l'ancien agent, qui l'a écrite (`previous` est lui-même), comme pour le nouveau, démarré
    /// après la bascule (`current` est lui-même) : d'où une règle plutôt qu'une égalité avec
    /// [`plan`](Self::plan), qui dépend du binaire en cours.
    pub fn accepts(&self, staged: &Path, swap: &Swap) -> bool {
        let previous_is_agent = swap
            .previous
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_agent_binary);
        let previous_here = swap
            .previous
            .parent()
            .is_some_and(|parent| same_path(parent, self.dir()));
        same_path(&swap.current, staged)
            && staged
                .parent()
                .is_some_and(|parent| same_path(parent, self.dir()))
            && previous_is_agent
            && previous_here
            && !same_path(&swap.previous, &swap.current)
    }

    pub fn commit(&self, swap: &Swap) -> io::Result<()> {
        self.store.set_image(&swap.current)
    }

    pub fn restore(&self, swap: &Swap) -> io::Result<()> {
        if !swap.previous.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "ancien binaire absent : retour arrière impossible",
            ));
        }
        self.store.set_image(&swap.previous)
    }

    /// Nouvel agent confirmé : supprime les autres binaires de l'agent (l'ancien compris).
    pub fn finalize(&self) -> io::Result<()> {
        self.remove_others()
    }

    /// Ancien agent, après un échec : supprime le candidat, jamais le binaire en cours.
    pub fn discard(&self, staged: &Path) -> io::Result<()> {
        if self.is_running(staged) {
            return Ok(());
        }
        remove_file(staged)
    }

    /// Sans journal : supprime les candidats d'un téléchargement interrompu.
    pub fn discard_stale(&self) -> io::Result<()> {
        self.remove_others()
    }

    /// Supprime les binaires de l'agent du répertoire autres que celui en cours (le seul que
    /// désigne le service une fois la mise à jour confirmée ou abandonnée).
    fn remove_others(&self) -> io::Result<()> {
        let mut first_error = None;
        for entry in std::fs::read_dir(self.dir())? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !is_agent_binary(name) {
                continue;
            }
            let path = entry.path();
            if self.is_running(&path) {
                continue;
            }
            if let Err(error) = remove_file(&path) {
                tracing::warn!(path = %path.display(), %error, "ancien binaire de l'agent non supprimé");
                first_error.get_or_insert(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Deux chemins désignent-ils le même fichier (casse ignorée, comme NTFS) ?
fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Registre des services en mémoire.
    #[derive(Debug, Default)]
    struct FakeScm {
        image: Mutex<Option<PathBuf>>,
        fail: bool,
    }

    impl ImageStore for &FakeScm {
        fn set_image(&self, executable: &Path) -> io::Result<()> {
            if self.fail {
                return Err(io::Error::other("accès refusé"));
            }
            *self.image.lock().expect("verrou") = Some(executable.to_owned());
            Ok(())
        }
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("liste")
            .map(|entry| {
                entry
                    .expect("entrée")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn les_binaires_de_l_agent_sont_reconnus() {
        assert_eq!(versioned_name("0.3.0"), "rmm-agent-0.3.0.exe");
        for good in [
            "rmm-agent.exe",
            "RMM-AGENT.EXE",
            "rmm-agent-0.3.0.exe",
            "rmm-agent-1.0.0-rc.1.exe",
        ] {
            assert!(is_agent_binary(good), "{good}");
        }
        for bad in [
            "rmm-agent",
            "rmm-agent-.exe",
            "rmm-agent-..exe",
            "rmm-agentx.exe",
            "agent.toml",
            "rmm-agent-0.3 0.exe",
            "autre.exe",
        ] {
            assert!(!is_agent_binary(bad), "{bad}");
        }
    }

    #[test]
    fn la_bascule_et_le_retour_arriere_changent_le_chemin_du_service() {
        let dir = tempfile::tempdir().expect("répertoire");
        let running = dir.path().join("rmm-agent.exe");
        std::fs::write(&running, b"ancien").expect("écriture");
        let scm = FakeScm::default();
        let switch = ImageSwitch::new(&running, &scm);

        let staged = switch.staging_path("0.3.0");
        assert_eq!(staged, dir.path().join("rmm-agent-0.3.0.exe"));
        std::fs::write(&staged, b"nouveau").expect("écriture");
        let swap = switch.plan(&staged);
        assert_eq!(swap.previous, running);

        switch.commit(&swap).expect("bascule");
        assert_eq!(*scm.image.lock().expect("verrou"), Some(staged.clone()));
        assert_eq!(
            files(dir.path()),
            ["rmm-agent-0.3.0.exe", "rmm-agent.exe"],
            "aucun fichier renommé ni supprimé par la bascule"
        );

        switch.restore(&swap).expect("retour arrière");
        assert_eq!(*scm.image.lock().expect("verrou"), Some(running.clone()));
        switch.discard(&staged).expect("abandon");
        assert_eq!(files(dir.path()), ["rmm-agent.exe"]);
    }

    #[test]
    fn la_confirmation_supprime_l_ancien_binaire_mais_jamais_celui_qui_tourne() {
        let dir = tempfile::tempdir().expect("répertoire");
        let new = dir.path().join("rmm-agent-0.3.0.exe");
        for name in [
            "rmm-agent.exe",
            "rmm-agent-0.3.0.exe",
            "rmm-agent-0.1.0.exe",
            "agent.toml",
        ] {
            std::fs::write(dir.path().join(name), name).expect("écriture");
        }
        let scm = FakeScm::default();
        let switch = ImageSwitch::new(&new, &scm);
        switch.finalize().expect("confirmation");
        assert_eq!(files(dir.path()), ["agent.toml", "rmm-agent-0.3.0.exe"]);
        // Abandon d'un candidat qui serait le binaire en cours : refusé en silence.
        switch.discard(&new).expect("abandon");
        assert!(new.exists());
    }

    #[test]
    fn un_retour_arriere_sans_ancien_binaire_est_refuse() {
        let dir = tempfile::tempdir().expect("répertoire");
        let running = dir.path().join("rmm-agent-0.3.0.exe");
        std::fs::write(&running, b"nouveau").expect("écriture");
        let scm = FakeScm::default();
        let switch = ImageSwitch::new(&running, &scm);
        let swap = Swap {
            current: running.clone(),
            previous: dir.path().join("rmm-agent.exe"),
        };
        assert!(switch.restore(&swap).is_err());
        assert_eq!(
            *scm.image.lock().expect("verrou"),
            None,
            "le service n'est pas touché"
        );
    }

    #[test]
    fn la_bascule_relue_au_journal_est_acceptee_par_l_ancien_et_le_nouvel_agent() {
        let dir = tempfile::tempdir().expect("répertoire");
        let scm = FakeScm::default();
        let old = ImageSwitch::new(dir.path().join("rmm-agent.exe"), &scm);
        let staged = old.staging_path("0.3.0");
        let swap = old.plan(&staged);
        assert!(old.accepts(&staged, &swap));
        // Le nouvel agent tourne depuis le candidat : son `plan` diffère, la bascule reste valable.
        let new = ImageSwitch::new(&staged, &scm);
        assert_ne!(new.plan(&staged), swap);
        assert!(new.accepts(&new.staging_path("0.3.0"), &swap));
    }

    #[test]
    fn une_bascule_alteree_au_journal_est_refusee() {
        let dir = tempfile::tempdir().expect("répertoire");
        let scm = FakeScm::default();
        let switch = ImageSwitch::new(dir.path().join("rmm-agent.exe"), &scm);
        let staged = switch.staging_path("0.3.0");
        let good = switch.plan(&staged);
        let elsewhere = tempfile::tempdir().expect("répertoire");
        let altered = [
            // Ancien binaire hors du répertoire d'installation, ou qui n'est pas l'agent.
            Swap {
                previous: PathBuf::from(r"C:\Windows\System32\cmd.exe"),
                ..good.clone()
            },
            Swap {
                previous: elsewhere.path().join("rmm-agent.exe"),
                ..good.clone()
            },
            Swap {
                previous: dir.path().join("autre.exe"),
                ..good.clone()
            },
            // Candidat d'une autre version, ou ancien binaire confondu avec le candidat.
            Swap {
                current: switch.staging_path("0.4.0"),
                ..good.clone()
            },
            Swap {
                previous: staged.clone(),
                ..good.clone()
            },
        ];
        for swap in altered {
            assert!(!switch.accepts(&staged, &swap), "{swap:?}");
        }
        // Candidat attendu hors du répertoire d'installation.
        let foreign = elsewhere.path().join("rmm-agent-0.3.0.exe");
        let swap = Swap {
            current: foreign.clone(),
            ..good
        };
        assert!(!switch.accepts(&foreign, &swap));
    }

    #[test]
    fn un_echec_du_gestionnaire_de_services_laisse_l_ancien_chemin() {
        let dir = tempfile::tempdir().expect("répertoire");
        let running = dir.path().join("rmm-agent.exe");
        std::fs::write(&running, b"ancien").expect("écriture");
        let scm = FakeScm {
            fail: true,
            ..FakeScm::default()
        };
        let switch = ImageSwitch::new(&running, &scm);
        let staged = switch.staging_path("0.3.0");
        assert!(switch.commit(&switch.plan(&staged)).is_err());
        assert_eq!(*scm.image.lock().expect("verrou"), None);
    }
}
