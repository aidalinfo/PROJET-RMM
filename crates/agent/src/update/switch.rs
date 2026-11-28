//! Bascule du binaire de démarrage : ce que le gestionnaire de services lancera au prochain
//! démarrage.
//!
//! Invariant : **à chaque instant, le chemin de démarrage désigne un binaire complet** — l'ancien
//! ou le nouveau, jamais un fichier absent ou tronqué. Chaque étape est une seule opération
//! atomique du système (renommage, lien, ou écriture d'une valeur du registre sous Windows).
//!
//! - Unix ([`UnixSwitch`]) : le candidat est déposé à côté du binaire (même volume). Bascule :
//!   lien `rmm-agent.previous` vers l'ancien binaire, puis `rename(rmm-agent.new, rmm-agent)`,
//!   qui remplace atomiquement l'entrée du répertoire (le processus en cours garde son image).
//!   Retour arrière : `rename(rmm-agent.previous, rmm-agent)`.
//! - Windows (`agent-windows-host`) : le candidat est déposé sous un nom versionné, et la bascule
//!   change le chemin du binaire du service (une écriture du registre par le gestionnaire de
//!   services). Aucun binaire en cours d'exécution n'est renommé ni supprimé.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Ce qu'il faut pour défaire une bascule, enregistré dans le journal **avant** la bascule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecord {
    /// Binaire de démarrage après la bascule.
    pub current: PathBuf,
    /// Ancien binaire, à remettre en cas de retour arrière.
    pub previous: PathBuf,
}

/// Bascule propre à un système.
pub trait BinarySwitch: Send + Sync {
    /// Où déposer le candidat d'une version (même volume que le binaire de démarrage).
    fn staging_path(&self, version: &str) -> PathBuf;
    /// Ce que la bascule de `staged` fera, sans rien toucher (pour l'écrire au journal).
    fn plan(&self, staged: &Path) -> CommitRecord;
    /// La bascule `record`, relue au journal, est-elle bien celle de `staged` sur ce système ? Le
    /// journal est un fichier : altéré, il ne doit désigner aucun autre fichier à supprimer, à
    /// renommer ou à faire démarrer. Par défaut, `record` doit être exactement ce que
    /// [`plan`](Self::plan) écrirait (vrai sous Unix, où la bascule ne dépend pas du binaire en
    /// cours) ; Windows le redéfinit.
    fn accepts(&self, staged: &Path, record: &CommitRecord) -> bool {
        *record == self.plan(staged)
    }
    /// Fait du candidat le binaire de démarrage.
    fn commit(&self, record: &CommitRecord, staged: &Path) -> io::Result<()>;
    /// Remet l'ancien binaire comme binaire de démarrage.
    fn restore(&self, record: &CommitRecord) -> io::Result<()>;
    /// Après confirmation du nouvel agent : supprime ce qui ne sert plus (ancien binaire).
    fn finalize(&self, record: &CommitRecord) -> io::Result<()>;
    /// Côté ancien agent, après un échec : supprime le candidat et les restes d'une bascule
    /// interrompue. Ne touche jamais au binaire en cours d'exécution.
    fn discard(&self, staged: &Path, record: Option<&CommitRecord>) -> io::Result<()>;
    /// Sans journal : supprime les restes d'un téléchargement interrompu.
    fn discard_stale(&self) -> io::Result<()>;
}

#[cfg(unix)]
pub use unix::UnixSwitch;

#[cfg(unix)]
mod unix {
    use std::ffi::OsString;
    use std::sync::Arc;

    use super::super::ops::FsOps;
    use super::*;

    /// Bascule Unix (Linux, macOS) par renommage atomique dans le répertoire du binaire.
    #[derive(Clone)]
    pub struct UnixSwitch {
        boot: PathBuf,
        ops: Arc<dyn FsOps>,
    }

    impl std::fmt::Debug for UnixSwitch {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("UnixSwitch")
                .field("boot", &self.boot)
                .finish_non_exhaustive()
        }
    }

    impl UnixSwitch {
        /// `boot` : chemin du binaire lancé par le gestionnaire de services (`/usr/bin/rmm-agent`).
        pub fn new(boot: impl Into<PathBuf>, ops: Arc<dyn FsOps>) -> Self {
            Self {
                boot: boot.into(),
                ops,
            }
        }

        pub fn boot(&self) -> &Path {
            &self.boot
        }

        fn sibling(&self, suffix: &str) -> PathBuf {
            let mut name: OsString = self
                .boot
                .file_name()
                .map_or_else(|| OsString::from("rmm-agent"), ToOwned::to_owned);
            name.push(suffix);
            self.boot.with_file_name(name)
        }

        /// Candidat en attente : `rmm-agent.new`.
        pub fn new_path(&self) -> PathBuf {
            self.sibling(".new")
        }

        /// Ancien binaire gardé pour le retour arrière : `rmm-agent.previous`.
        pub fn previous_path(&self) -> PathBuf {
            self.sibling(".previous")
        }
    }

    impl BinarySwitch for UnixSwitch {
        fn staging_path(&self, _version: &str) -> PathBuf {
            self.new_path()
        }

        fn plan(&self, _staged: &Path) -> CommitRecord {
            CommitRecord {
                current: self.boot.clone(),
                previous: self.previous_path(),
            }
        }

        fn commit(&self, record: &CommitRecord, staged: &Path) -> io::Result<()> {
            // Un reste d'une bascule précédente empêcherait le lien.
            self.ops.remove_file(&record.previous)?;
            self.ops.hard_link(&record.current, &record.previous)?;
            self.ops.rename(staged, &record.current)
        }

        fn restore(&self, record: &CommitRecord) -> io::Result<()> {
            if !record.previous.exists() {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "ancien binaire absent : retour arrière impossible",
                ));
            }
            self.ops.rename(&record.previous, &record.current)
        }

        fn finalize(&self, record: &CommitRecord) -> io::Result<()> {
            self.ops.remove_file(&record.previous)
        }

        fn discard(&self, staged: &Path, record: Option<&CommitRecord>) -> io::Result<()> {
            if staged != self.boot {
                self.ops.remove_file(staged)?;
            }
            if let Some(record) = record
                && record.previous != self.boot
            {
                self.ops.remove_file(&record.previous)?;
            }
            Ok(())
        }

        fn discard_stale(&self) -> io::Result<()> {
            self.ops.remove_file(&self.new_path())?;
            self.ops.remove_file(&self.previous_path())
        }
    }
}

// `cfg(test)` seul : clippy y reconnaît un module de test (`allow-expect-in-tests`).
#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::sync::Arc;

    use super::super::ops::RealFs;
    use super::*;

    fn setup() -> (tempfile::TempDir, UnixSwitch) {
        let dir = tempfile::tempdir().expect("répertoire");
        let boot = dir.path().join("rmm-agent");
        std::fs::write(&boot, b"ancien").expect("écriture");
        (dir, UnixSwitch::new(boot, Arc::new(RealFs)))
    }

    #[test]
    fn la_bascule_puis_le_retour_arriere_remettent_l_ancien_binaire() {
        let (_dir, switch) = setup();
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"nouveau").expect("écriture");
        let record = switch.plan(&staged);
        assert_eq!(record.current, switch.boot());

        switch.commit(&record, &staged).expect("bascule");
        assert_eq!(std::fs::read(switch.boot()).expect("lecture"), b"nouveau");
        assert_eq!(std::fs::read(&record.previous).expect("lecture"), b"ancien");
        assert!(!staged.exists());

        switch.restore(&record).expect("retour arrière");
        assert_eq!(std::fs::read(switch.boot()).expect("lecture"), b"ancien");
        assert!(!record.previous.exists());
        assert!(
            switch.restore(&record).is_err(),
            "un second retour arrière n'a plus d'ancien binaire"
        );
    }

    #[test]
    fn la_confirmation_supprime_l_ancien_binaire() {
        let (_dir, switch) = setup();
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"nouveau").expect("écriture");
        let record = switch.plan(&staged);
        switch.commit(&record, &staged).expect("bascule");
        switch.finalize(&record).expect("confirmation");
        assert!(!record.previous.exists());
        assert_eq!(std::fs::read(switch.boot()).expect("lecture"), b"nouveau");
    }

    #[test]
    fn un_reste_de_bascule_n_empeche_pas_la_suivante() {
        let (_dir, switch) = setup();
        std::fs::write(switch.previous_path(), b"vieux reste").expect("écriture");
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"nouveau").expect("écriture");
        let record = switch.plan(&staged);
        switch.commit(&record, &staged).expect("bascule");
        assert_eq!(std::fs::read(&record.previous).expect("lecture"), b"ancien");
    }

    #[test]
    fn l_abandon_ne_supprime_jamais_le_binaire_de_demarrage() {
        let (_dir, switch) = setup();
        let staged = switch.staging_path("0.3.0");
        std::fs::write(&staged, b"nouveau").expect("écriture");
        std::fs::write(switch.previous_path(), b"lien").expect("écriture");
        let record = switch.plan(&staged);
        switch.discard(&staged, Some(&record)).expect("abandon");
        assert!(!staged.exists());
        assert!(!switch.previous_path().exists());
        assert_eq!(std::fs::read(switch.boot()).expect("lecture"), b"ancien");

        let boot = switch.boot().to_owned();
        let hostile = CommitRecord {
            current: boot.clone(),
            previous: boot.clone(),
        };
        switch.discard(&boot, Some(&hostile)).expect("abandon");
        assert!(boot.exists(), "le binaire de démarrage reste en place");

        std::fs::write(&staged, b"reste").expect("écriture");
        switch.discard_stale().expect("nettoyage");
        assert!(!staged.exists());
        assert!(boot.exists());
    }
}
