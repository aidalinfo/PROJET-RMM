//! Installations de paquets en cours : registre en mémoire (annulation) et témoins sur disque.
//!
//! **Registre.** L'annulation d'un déploiement ne touche que le jeton inscrit sous son identifiant :
//! l'agent ne cherche jamais un processus par nom, chemin ou PID.
//!
//! **Témoins.** Un petit fichier est posé avant l'installation, reçoit son issue dès qu'elle est
//! connue, et n'est retiré que quand le serveur en accuse réception ; d'ici là, l'issue est renvoyée à
//! chaque connexion. Un témoin sans issue trouvé au démarrage est donc une installation dont l'agent
//! n'a plus trace (arrêt, plantage, redémarrage du poste) : il la rapporte en échec, et le serveur
//! n'attend plus l'échéance. Le serveur ne le déduit pas seul : il réserve une machine **avant**
//! d'envoyer l'ordre, et prendrait un ordre en route pour une installation perdue.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rmm_protocol::ids::DeploymentId;
use rmm_protocol::package::{INTERRUPTED_BY_RESTART, InstallStatus, PackageResult};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

use crate::fsutil;

/// Annulations retenues pour un ordre pas encore reçu, au plus.
const MAX_EARLY_CANCELS: usize = 256;

/// Pourquoi une installation n'est pas admise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Ce déploiement est déjà en cours d'installation ici.
    AlreadyRunning,
    /// L'annulation est arrivée avant l'ordre.
    AlreadyCancelled,
}

/// Installations en cours, et déploiements annulés avant que leur ordre n'arrive.
#[derive(Debug, Default)]
pub(crate) struct Installs {
    active: HashMap<DeploymentId, CancellationToken>,
    cancelled: VecDeque<DeploymentId>,
}

impl Installs {
    pub fn admit(&mut self, id: DeploymentId, cancel: &CancellationToken) -> Result<(), Refusal> {
        if self.cancelled.contains(&id) {
            return Err(Refusal::AlreadyCancelled);
        }
        if self.active.contains_key(&id) {
            return Err(Refusal::AlreadyRunning);
        }
        self.active.insert(id, cancel.clone());
        Ok(())
    }

    /// Annule l'installation de ce déploiement, et elle seule. Rend `false` si elle n'est pas en
    /// cours ; un ordre tardif sera alors refusé (le serveur réserve la machine avant l'envoi : une
    /// annulation peut doubler l'ordre).
    pub fn cancel(&mut self, id: DeploymentId) -> bool {
        if let Some(token) = self.active.get(&id) {
            token.cancel();
            return true;
        }
        if !self.cancelled.contains(&id) {
            if self.cancelled.len() >= MAX_EARLY_CANCELS {
                self.cancelled.pop_front();
            }
            self.cancelled.push_back(id);
        }
        false
    }

    #[cfg(test)]
    pub fn is_active(&self, id: DeploymentId) -> bool {
        self.active.contains_key(&id)
    }

    pub fn finish(&mut self, id: DeploymentId) {
        self.active.remove(&id);
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Witness {
    deployment_id: DeploymentId,
    #[serde(default)]
    attempt: Option<u32>,
    #[serde(with = "time::serde::rfc3339")]
    started_at: OffsetDateTime,
    /// Issue connue, dont le serveur n'a pas encore accusé réception.
    #[serde(default)]
    result: Option<PackageResult>,
}

/// Témoins des installations en cours, un fichier par tentative.
#[derive(Debug, Clone)]
pub(crate) struct InstallJournal {
    dir: PathBuf,
}

impl InstallJournal {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path(&self, id: DeploymentId, attempt: Option<u32>) -> PathBuf {
        self.dir.join(format!("{id}.{}.json", attempt.unwrap_or(0)))
    }

    /// Pose le témoin d'une installation. Un échec d'écriture n'empêche pas l'installation : elle
    /// perd seulement son rapport après un redémarrage.
    pub fn begin(&self, id: DeploymentId, attempt: Option<u32>) {
        self.write(&Witness {
            deployment_id: id,
            attempt,
            started_at: OffsetDateTime::now_utc(),
            result: None,
        });
    }

    /// Garde l'issue d'une installation jusqu'à l'accusé de réception du serveur.
    pub fn finish(&self, result: &PackageResult) {
        self.write(&Witness {
            deployment_id: result.deployment_id,
            attempt: result.attempt,
            started_at: result.started_at,
            result: Some(result.clone()),
        });
    }

    fn write(&self, witness: &Witness) {
        let write = || {
            fsutil::create_private_dir(&self.dir)?;
            let json = serde_json::to_vec(witness).map_err(io::Error::other)?;
            fsutil::write_atomic_private(&self.path(witness.deployment_id, witness.attempt), &json)
        };
        if let Err(error) = write() {
            tracing::warn!(deployment_id = %witness.deployment_id, %error, "témoin d'installation non écrit");
        }
    }

    /// Retire le témoin : le serveur a le résultat, ou rien n'a été lancé.
    pub fn end(&self, id: DeploymentId, attempt: Option<u32>) {
        remove(&self.path(id, attempt));
    }

    /// Au démarrage : une installation sans issue connue est perdue, son témoin devient un échec.
    /// Rend les déploiements ainsi clos.
    pub fn close_interrupted(&self) -> Vec<DeploymentId> {
        let mut closed = Vec::new();
        for witness in self.read().into_iter().filter(|w| w.result.is_none()) {
            closed.push(witness.deployment_id);
            tracing::warn!(
                deployment_id = %witness.deployment_id,
                attempt = ?witness.attempt,
                "installation interrompue par l'arrêt de l'agent : rapportée en échec"
            );
            self.finish(&PackageResult {
                deployment_id: witness.deployment_id,
                status: InstallStatus::Failed {
                    reason: INTERRUPTED_BY_RESTART.into(),
                },
                exit_code: None,
                started_at: witness.started_at,
                duration_ms: 0,
                log_tail: String::new(),
                attempt: witness.attempt,
            });
        }
        closed
    }

    /// Issues connues dont le serveur n'a pas accusé réception.
    pub fn results(&self) -> Vec<PackageResult> {
        self.read().into_iter().filter_map(|w| w.result).collect()
    }

    fn read(&self) -> Vec<Witness> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Vec::new(),
            Err(error) => {
                tracing::warn!(%error, "témoins d'installation illisibles");
                return Vec::new();
            }
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let witness = fs::read(&path).and_then(|bytes| {
                serde_json::from_slice::<Witness>(&bytes).map_err(io::Error::other)
            });
            match witness {
                Ok(witness) => found.push(witness),
                // Retiré entre-temps par un accusé de réception.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "témoin d'installation écarté");
                    remove(&path);
                }
            }
        }
        found
    }
}

fn remove(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "témoin d'installation non supprimé");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l_annulation_ne_vise_que_l_installation_nommee() {
        let mut installs = Installs::default();
        let (first, second) = (DeploymentId::new_random(), DeploymentId::new_random());
        let (a, b) = (CancellationToken::new(), CancellationToken::new());
        assert_eq!(installs.admit(first, &a), Ok(()));
        assert_eq!(installs.admit(second, &b), Ok(()));
        assert_eq!(installs.admit(first, &a), Err(Refusal::AlreadyRunning));

        assert!(installs.cancel(first));
        assert!(a.is_cancelled());
        assert!(!b.is_cancelled(), "l'autre installation continue");
        installs.finish(first);
        assert!(!installs.cancel(first));
        assert!(!b.is_cancelled());
    }

    #[test]
    fn une_annulation_arrivee_avant_l_ordre_le_fait_refuser() {
        let mut installs = Installs::default();
        let token = CancellationToken::new();
        let id = DeploymentId::new_random();
        assert!(!installs.cancel(id));
        assert_eq!(installs.admit(id, &token), Err(Refusal::AlreadyCancelled));
        assert_eq!(installs.admit(DeploymentId::new_random(), &token), Ok(()));
        for _ in 0..2 * MAX_EARLY_CANCELS {
            installs.cancel(DeploymentId::new_random());
        }
        assert_eq!(
            installs.cancelled.len(),
            MAX_EARLY_CANCELS,
            "mémoire bornée"
        );
    }

    #[test]
    fn un_temoin_reste_jusqu_a_l_accuse_de_reception() {
        let dir = tempfile::tempdir().expect("répertoire");
        let journal = InstallJournal::new(dir.path().join("installs"));
        assert!(journal.results().is_empty(), "répertoire absent");

        let (lost, done) = (DeploymentId::new_random(), DeploymentId::new_random());
        journal.begin(lost, Some(2));
        journal.begin(done, Some(1));
        journal.end(done, Some(1));
        // Le résultat d'une autre tentative ne retire pas ce témoin.
        journal.end(lost, Some(1));

        assert!(journal.results().is_empty(), "installation en cours");
        for _ in 0..2 {
            journal.close_interrupted();
            let found = journal.results();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].deployment_id, lost);
            assert_eq!(found[0].attempt, Some(2));
            assert_eq!(
                found[0].status,
                InstallStatus::Failed {
                    reason: INTERRUPTED_BY_RESTART.into()
                }
            );
        }
        journal.end(lost, Some(2));
        assert!(journal.results().is_empty());
    }

    #[test]
    fn un_temoin_illisible_est_ecarte() {
        let dir = tempfile::tempdir().expect("répertoire");
        fs::write(dir.path().join("casse.json"), b"{").expect("écriture");
        let journal = InstallJournal::new(dir.path().to_path_buf());
        assert!(journal.results().is_empty());
        assert!(!dir.path().join("casse.json").exists());
    }
}
