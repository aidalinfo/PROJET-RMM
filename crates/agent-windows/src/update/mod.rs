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
//!
//! **Gardien du retour arrière.** La bascule désarme d'abord tout gardien resté d'une mise à jour
//! précédente (arrêt et disparition attendus, échec : bascule refusée), enregistre le service
//! `rmm-agent-recovery` (binaire : l'ancien agent, sous-commande `recover`, démarrage
//! automatique), puis change le chemin du service principal, puis démarre le gardien. Il remet l'ancien binaire si le nouveau ne
//! donne aucun signe de vie, y compris s'il ne démarre jamais sous le SCM (logique dans
//! `rmm_agent::update::guard`). Il est désenregistré à la confirmation, à l'abandon, et par
//! `uninstall`.

#[cfg(windows)]
mod native;

use std::io;
use std::path::{Path, PathBuf};

#[cfg(windows)]
pub use native::{JobChild, ScmImage, kill_processes_of, spawn_in_job};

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

/// Chemin enregistré dans le gestionnaire de services, et gardien du retour arrière.
pub trait ImageStore: Send + Sync {
    /// Fait démarrer le service sur `executable` (prend effet au prochain démarrage).
    fn set_image(&self, executable: &Path) -> io::Result<()>;
    /// Binaire actuellement désigné par le service principal.
    fn image(&self) -> io::Result<PathBuf>;
    /// Enregistre le gardien du retour arrière sur le binaire `fallback`, sans le démarrer :
    /// démarrage automatique, relance sur échec. Un gardien encore enregistré est une erreur
    /// (jamais reconfiguré : son processus continuerait de tourner sur l'ancienne configuration).
    fn arm_guard(&self, fallback: &Path) -> io::Result<()>;
    /// Démarre le gardien enregistré. **Déjà démarré : erreur** (le processus qui tourne n'est pas
    /// celui qui vient d'être enregistré).
    fn start_guard(&self) -> io::Result<()>;
    /// Arrête le gardien, attend son arrêt effectif puis sa disparition du gestionnaire de
    /// services, dans un délai borné (absent : sans effet). Délai dépassé : erreur.
    fn disarm_guard(&self) -> io::Result<()>;
}

/// Binaire désigné par le service principal par rapport à une bascule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageIs {
    /// Le nouveau binaire (`swap.current`).
    Current,
    /// L'ancien binaire (`swap.previous`).
    Previous,
    /// Un autre binaire.
    Other,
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

    /// Bascule : tout gardien resté d'une mise à jour précédente désarmé (arrêt effectif et
    /// disparition attendus), **puis** gardien enregistré sur l'ancien binaire, **puis** chemin du
    /// service changé, **puis** gardien démarré. Un gardien qui ne se laisse pas désarmer, ou qui
    /// tourne encore au démarrage du nouveau, fait renoncer à la bascule : jamais de bascule sans
    /// un gardien armé pour elle. Une coupure entre deux étapes est sans danger : le gardien
    /// enregistré démarre avec la machine et constate l'état (ancien binaire encore désigné : rien
    /// à faire). Chaque échec défait ce qui précède ; la bascule est alors refusée.
    pub fn commit(&self, swap: &Swap) -> io::Result<()> {
        // Le désarmement de la confirmation précédente est au mieux (`finalize`) : un gardien
        // périmé peut rester. Il ne doit ni passer pour le nouveau, ni le désenregistrer.
        self.store.disarm_guard()?;
        self.store.arm_guard(&swap.previous)?;
        if let Err(error) = self.store.set_image(&swap.current) {
            self.disarm_quietly();
            return Err(error);
        }
        if let Err(error) = self.store.start_guard() {
            match self.store.set_image(&swap.previous) {
                Ok(()) => self.disarm_quietly(),
                // L'ancien chemin n'a pas pu être remis : le gardien reste enregistré, il démarrera
                // avec la machine.
                Err(undo) => {
                    tracing::error!(%undo, "bascule non défaite : le gardien reste enregistré");
                }
            }
            return Err(error);
        }
        Ok(())
    }

    /// Binaire désigné par le service principal par rapport à `swap`.
    pub fn classify(&self, swap: &Swap) -> io::Result<ImageIs> {
        let image = self.store.image()?;
        Ok(if same_path(&image, &swap.current) {
            ImageIs::Current
        } else if same_path(&image, &swap.previous) {
            ImageIs::Previous
        } else {
            ImageIs::Other
        })
    }

    fn disarm_quietly(&self) {
        if let Err(error) = self.store.disarm_guard() {
            tracing::warn!(%error, "gardien du retour arrière non désenregistré");
        }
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

    /// Nouvel agent confirmé : désenregistre le gardien (qui tourne depuis l'ancien binaire et le
    /// verrouille), puis supprime les autres binaires de l'agent (l'ancien compris).
    pub fn finalize(&self) -> io::Result<()> {
        self.disarm_quietly();
        self.remove_others()
    }

    /// Ancien agent, après un échec : désenregistre le gardien et supprime le candidat, jamais le
    /// binaire en cours.
    pub fn discard(&self, staged: &Path) -> io::Result<()> {
        self.disarm_quietly();
        if self.is_running(staged) {
            return Ok(());
        }
        remove_file(staged)
    }

    /// Sans journal : désenregistre un gardien resté en place et supprime les candidats d'un
    /// téléchargement interrompu.
    pub fn discard_stale(&self) -> io::Result<()> {
        self.disarm_quietly();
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
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Registre des services en mémoire : binaire du service principal, gardien, appels reçus.
    #[derive(Debug, Default)]
    struct FakeScm {
        image: Mutex<Option<PathBuf>>,
        /// Binaire du gardien enregistré, et s'il tourne.
        guard: Mutex<Option<(PathBuf, bool)>>,
        calls: Mutex<Vec<String>>,
        fail: bool,
        fail_start_guard: bool,
        fail_arm: bool,
        /// Gardien qui ne s'arrête pas dans le délai (figé, ou désenregistrement refusé).
        fail_disarm: bool,
    }

    impl FakeScm {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("verrou").clone()
        }

        fn guard(&self) -> Option<(PathBuf, bool)> {
            self.guard.lock().expect("verrou").clone()
        }

        fn call(&self, what: &str) {
            self.calls.lock().expect("verrou").push(what.to_owned());
        }
    }

    impl ImageStore for &FakeScm {
        fn set_image(&self, executable: &Path) -> io::Result<()> {
            self.call("set_image");
            if self.fail {
                return Err(io::Error::other("accès refusé"));
            }
            *self.image.lock().expect("verrou") = Some(executable.to_owned());
            Ok(())
        }

        fn image(&self) -> io::Result<PathBuf> {
            self.image
                .lock()
                .expect("verrou")
                .clone()
                .ok_or_else(|| io::Error::other("service absent"))
        }

        fn arm_guard(&self, fallback: &Path) -> io::Result<()> {
            self.call("arm_guard");
            if self.fail_arm {
                return Err(io::Error::other("accès refusé"));
            }
            let mut guard = self.guard.lock().expect("verrou");
            if guard.is_some() {
                return Err(io::Error::other("gardien encore enregistré"));
            }
            *guard = Some((fallback.to_owned(), false));
            Ok(())
        }

        fn start_guard(&self) -> io::Result<()> {
            self.call("start_guard");
            if self.fail_start_guard {
                return Err(io::Error::other("démarrage refusé"));
            }
            match &mut *self.guard.lock().expect("verrou") {
                Some((_, true)) => Err(io::Error::other("gardien déjà démarré")),
                Some((_, running)) => {
                    *running = true;
                    Ok(())
                }
                None => Err(io::Error::other("gardien absent")),
            }
        }

        fn disarm_guard(&self) -> io::Result<()> {
            self.call("disarm_guard");
            if self.fail_disarm {
                return Err(io::Error::other(
                    "le gardien ne s'est pas arrêté dans le délai",
                ));
            }
            *self.guard.lock().expect("verrou") = None;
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

    #[test]
    fn la_bascule_arme_le_gardien_sur_l_ancien_binaire_avant_de_changer_le_service() {
        let dir = tempfile::tempdir().expect("répertoire");
        let running = dir.path().join("rmm-agent.exe");
        std::fs::write(&running, b"ancien").expect("écriture");
        let scm = FakeScm::default();
        let switch = ImageSwitch::new(&running, &scm);
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"nouveau").expect("écriture");
        let swap = switch.plan(&staged);
        *scm.image.lock().expect("verrou") = Some(running.clone());
        assert_eq!(switch.classify(&swap).expect("état"), ImageIs::Previous);

        switch.commit(&swap).expect("bascule");
        assert_eq!(
            scm.calls(),
            ["disarm_guard", "arm_guard", "set_image", "start_guard"]
        );
        assert_eq!(scm.guard(), Some((running.clone(), true)));
        assert_eq!(switch.classify(&swap).expect("état"), ImageIs::Current);
        *scm.image.lock().expect("verrou") = Some(dir.path().join("autre.exe"));
        assert_eq!(switch.classify(&swap).expect("état"), ImageIs::Other);

        // Le nouvel agent confirme : gardien désenregistré avant la suppression de l'ancien.
        let new = ImageSwitch::new(&staged, &scm);
        new.finalize().expect("confirmation");
        assert_eq!(scm.guard(), None);
        assert_eq!(files(dir.path()), ["rmm-agent-0.3.0.exe"]);
    }

    #[test]
    fn l_abandon_et_le_nettoyage_desenregistrent_le_gardien() {
        let dir = tempfile::tempdir().expect("répertoire");
        let running = dir.path().join("rmm-agent.exe");
        std::fs::write(&running, b"ancien").expect("écriture");
        let scm = FakeScm::default();
        let switch = ImageSwitch::new(&running, &scm);
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"nouveau").expect("écriture");
        switch.commit(&switch.plan(&staged)).expect("bascule");
        switch.discard(&staged).expect("abandon");
        assert_eq!(scm.guard(), None);
        assert_eq!(files(dir.path()), ["rmm-agent.exe"]);

        switch.commit(&switch.plan(&staged)).expect("bascule");
        switch.discard_stale().expect("nettoyage");
        assert_eq!(scm.guard(), None);
    }

    #[test]
    fn un_gardien_qui_ne_demarre_pas_annule_la_bascule() {
        let dir = tempfile::tempdir().expect("répertoire");
        let running = dir.path().join("rmm-agent.exe");
        std::fs::write(&running, b"ancien").expect("écriture");
        let scm = FakeScm {
            fail_start_guard: true,
            ..FakeScm::default()
        };
        let switch = ImageSwitch::new(&running, &scm);
        let staged = switch.staging_path("0.3.0");
        assert!(switch.commit(&switch.plan(&staged)).is_err());
        assert_eq!(*scm.image.lock().expect("verrou"), Some(running.clone()));
        assert_eq!(scm.guard(), None);
        assert_eq!(
            scm.calls(),
            [
                "disarm_guard",
                "arm_guard",
                "set_image",
                "start_guard",
                "set_image",
                "disarm_guard"
            ]
        );
    }

    #[test]
    fn sans_gardien_enregistre_le_service_n_est_pas_bascule() {
        let dir = tempfile::tempdir().expect("répertoire");
        let scm = FakeScm {
            fail_arm: true,
            ..FakeScm::default()
        };
        let switch = ImageSwitch::new(dir.path().join("rmm-agent.exe"), &scm);
        let staged = switch.staging_path("0.3.0");
        assert!(switch.commit(&switch.plan(&staged)).is_err());
        assert_eq!(scm.calls(), ["disarm_guard", "arm_guard"]);
        assert_eq!(*scm.image.lock().expect("verrou"), None);
    }

    /// Mise à jour N confirmée sans que son gardien ait pu être désarmé (`finalize` est au
    /// mieux) : à la mise à jour N+1, le gardien périmé est désarmé d'abord, et le gardien qui
    /// tourne ensuite est bien celui de N+1 (sur le binaire N), pas l'ancien processus.
    #[test]
    fn un_gardien_reste_d_une_mise_a_jour_precedente_est_desarme_avant_d_armer_le_nouveau() {
        let dir = tempfile::tempdir().expect("répertoire");
        let stale = dir.path().join("rmm-agent.exe");
        let running = dir.path().join("rmm-agent-0.2.0.exe");
        std::fs::write(&running, b"N").expect("écriture");
        let scm = FakeScm {
            guard: Mutex::new(Some((stale.clone(), true))),
            image: Mutex::new(Some(running.clone())),
            ..FakeScm::default()
        };
        let switch = ImageSwitch::new(&running, &scm);
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"N+1").expect("écriture");
        let swap = switch.plan(&staged);

        switch.commit(&swap).expect("bascule");
        assert_eq!(
            scm.calls(),
            ["disarm_guard", "arm_guard", "set_image", "start_guard"]
        );
        assert_ne!(scm.guard().map(|(binary, _)| binary), Some(stale));
        assert_eq!(scm.guard(), Some((running, true)));
        assert_eq!(switch.classify(&swap).expect("état"), ImageIs::Current);
    }

    #[test]
    fn un_gardien_perime_qui_ne_se_laisse_pas_desarmer_fait_renoncer_a_la_bascule() {
        let dir = tempfile::tempdir().expect("répertoire");
        let stale = dir.path().join("rmm-agent.exe");
        let running = dir.path().join("rmm-agent-0.2.0.exe");
        let scm = FakeScm {
            guard: Mutex::new(Some((stale.clone(), true))),
            image: Mutex::new(Some(running.clone())),
            fail_disarm: true,
            ..FakeScm::default()
        };
        let switch = ImageSwitch::new(&running, &scm);
        let staged = switch.staging_path("0.3.0");
        assert!(switch.commit(&switch.plan(&staged)).is_err());
        assert_eq!(scm.calls(), ["disarm_guard"], "rien d'autre n'est tenté");
        assert_eq!(*scm.image.lock().expect("verrou"), Some(running));
        assert_eq!(scm.guard(), Some((stale, true)), "rien n'est reconfiguré");
    }
}
