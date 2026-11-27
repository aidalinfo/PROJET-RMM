//! Journal de la mise à jour : un petit fichier JSON dans le répertoire d'état de l'agent, écrit
//! atomiquement **avant** chaque étape qui change quelque chose sur le disque.
//!
//! Deux phases suffisent :
//! - [`Journal::Staged`] : le nouveau binaire est téléchargé et vérifié, l'ancien agent le fait
//!   tourner en période d'essai. Rien n'a encore changé dans le chemin de démarrage.
//! - [`Journal::Committed`] : écrit juste avant la bascule. Au démarrage suivant, l'agent qui lit
//!   ce journal sait qui il est (sa propre version) : le nouveau confirme à sa première poignée de
//!   main, l'ancien constate que la bascule n'a pas abouti (ou a été défaite) et le rapporte.
//!
//! Absence de journal : aucune mise à jour en cours.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::ops::FsOps;
use super::switch::CommitRecord;

/// Nom du journal dans le répertoire d'état.
pub const JOURNAL_FILE: &str = "update.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum Journal {
    /// Candidat téléchargé, vérifié, en période d'essai sous la surveillance de l'ancien agent.
    Staged {
        version: String,
        from_version: String,
        staged: PathBuf,
    },
    /// Bascule faite (ou en cours) : `record` dit comment la défaire.
    Committed {
        version: String,
        from_version: String,
        record: CommitRecord,
        /// Délai accordé au nouvel agent, démarré par le gestionnaire de services, pour réussir
        /// sa première poignée de main.
        rollback_after_secs: u32,
        /// Démarrages du nouvel agent sans confirmation : au-delà d'un plafond, retour arrière.
        boots: u32,
    },
}

impl Journal {
    pub fn version(&self) -> &str {
        match self {
            Self::Staged { version, .. } | Self::Committed { version, .. } => version,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("journal de mise à jour ({path}) : {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("journal de mise à jour illisible ({path}) : {source}")]
    Corrupt {
        path: PathBuf,
        source: serde_json::Error,
    },
}

/// Lecture et écriture du journal.
#[derive(Clone)]
pub struct JournalStore {
    path: PathBuf,
    ops: Arc<dyn FsOps>,
}

impl std::fmt::Debug for JournalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JournalStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl JournalStore {
    pub fn new(state_dir: &Path, ops: Arc<dyn FsOps>) -> Self {
        Self {
            path: state_dir.join(JOURNAL_FILE),
            ops,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<Option<Journal>, JournalError> {
        let bytes = match std::fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(JournalError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|source| JournalError::Corrupt {
                path: self.path.clone(),
                source,
            })
    }

    pub fn save(&self, journal: &Journal) -> Result<(), JournalError> {
        let bytes = serde_json::to_vec_pretty(journal).map_err(|source| JournalError::Corrupt {
            path: self.path.clone(),
            source,
        })?;
        self.ops
            .write_atomic(&self.path, &bytes)
            .map_err(|source| JournalError::Io {
                path: self.path.clone(),
                source,
            })
    }

    pub fn clear(&self) -> Result<(), JournalError> {
        self.ops
            .remove_file(&self.path)
            .map_err(|source| JournalError::Io {
                path: self.path.clone(),
                source,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::super::ops::RealFs;
    use super::*;

    fn committed() -> Journal {
        Journal::Committed {
            version: "0.3.0".into(),
            from_version: "0.2.0".into(),
            record: CommitRecord {
                current: PathBuf::from("/usr/bin/rmm-agent"),
                previous: PathBuf::from("/usr/bin/rmm-agent.previous"),
            },
            rollback_after_secs: 120,
            boots: 1,
        }
    }

    #[test]
    fn le_journal_fait_l_aller_retour_et_dit_sa_phase() {
        let dir = tempfile::tempdir().expect("répertoire");
        let store = JournalStore::new(dir.path(), Arc::new(RealFs));
        assert_eq!(store.load().expect("lecture"), None);

        let staged = Journal::Staged {
            version: "0.3.0".into(),
            from_version: "0.2.0".into(),
            staged: dir.path().join("rmm-agent.new"),
        };
        store.save(&staged).expect("écriture");
        assert_eq!(store.load().expect("lecture"), Some(staged));

        store.save(&committed()).expect("réécriture");
        let text = std::fs::read_to_string(store.path()).expect("texte");
        assert!(text.contains("\"phase\": \"committed\""), "{text}");
        assert_eq!(store.load().expect("lecture"), Some(committed()));
        assert_eq!(committed().version(), "0.3.0");

        store.clear().expect("effacement");
        store.clear().expect("effacement idempotent");
        assert_eq!(store.load().expect("lecture"), None);
    }

    #[test]
    fn un_journal_illisible_est_signale() {
        let dir = tempfile::tempdir().expect("répertoire");
        let store = JournalStore::new(dir.path(), Arc::new(RealFs));
        std::fs::write(store.path(), b"{pas du json").expect("écriture");
        assert!(matches!(store.load(), Err(JournalError::Corrupt { .. })));
    }
}
