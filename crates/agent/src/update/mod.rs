//! Auto-mise à jour de l'agent avec retour arrière (CDC §4.3 mécanisme 7 ; §7.1 S6 ; annexe C.5 ;
//! décision : `docs/adr/0007-auto-mise-a-jour.md`).
//!
//! Déroulé, côté **ancien** agent (celui qui reçoit l'ordre) :
//! 1. contrôles avant tout téléchargement (version lisible, différente de la version courante,
//!    taille plausible, pas d'autre mise à jour en cours) ; sinon `Rejected` ;
//! 2. `Downloading`, téléchargement épinglé du binaire à côté du binaire de démarrage, taille et
//!    SHA-256 vérifiées ; écart : `Rejected`, candidat supprimé, rien d'autre n'a bougé ;
//! 3. journal [`Journal::Staged`], puis `Verified` ;
//! 4. l'agent ferme sa session et lance le candidat **en période d'essai, comme processus enfant**
//!    ([`probation`]) : le chemin de démarrage désigne toujours l'ancien binaire ;
//! 5. succès (le candidat a réussi sa poignée de main) : journal [`Journal::Committed`], bascule
//!    atomique ([`switch`]), puis redémarrage sur le nouveau binaire (l'hôte s'en charge :
//!    `exec` sous Unix, relance par le gestionnaire de services sous Windows) ;
//! 6. échec (arrêt du candidat, délai dépassé) : candidat supprimé, journal effacé, l'ancien agent
//!    se reconnecte et rapporte `RolledBack`.
//!
//! Côté **nouvel** agent, démarré par le gestionnaire de services après la bascule : il doit
//! réussir une poignée de main dans le délai et en moins de [`MAX_BOOTS`] démarrages, sinon il
//! remet l'ancien binaire et redemande un redémarrage ; l'ancien agent rapporte alors `RolledBack`.
//!
//! Au démarrage, **tout** agent relit le journal ([`Updater::reconcile`]) : c'est ce qui rend une
//! coupure de courant sans conséquence, à n'importe quelle étape.
//!
//! Sous Windows, le nouveau binaire peut échouer **avant** d'atteindre notre code (plantage avant
//! `StartServiceCtrlDispatcher`, ou appel jamais fait) : le SCM ne joue pas ses actions de
//! récupération pour un échec de démarrage. Le [`guard`] (service `rmm-agent-recovery`, binaire de
//! l'ancien agent, sous-commande `recover`) remet alors l'ancien binaire, sans dépendre du nouveau.
//!
//! Signature (lot 8, reporté) : [`SignaturePolicy::Disabled`] est la seule politique de cette
//! livraison ; une signature reçue est ignorée et journalisée. Le point d'accroche est
//! [`SignaturePolicy::check`].

pub mod fetch;
pub mod guard;
pub mod journal;
pub mod ops;
pub mod probation;
pub mod switch;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rmm_protocol::update::{AgentUpdate, UpdateState, UpdateStatus};
use tokio_util::sync::CancellationToken;

use crate::dispatch::Outbox;
use crate::download::Downloader;
pub use journal::{Journal, JournalError, JournalStore};
pub use ops::{FsOps, RealFs};
pub use probation::{ChildLauncher, ChildProcess};
pub use switch::{BinarySwitch, CommitRecord, file_sha256, restore_verified};

/// Variable d'environnement posée sur le candidat en période d'essai : chemin du fichier témoin
/// où il écrit sa version après sa première poignée de main réussie.
pub const PROBATION_MARKER_ENV: &str = "RMM_AGENT_PROBATION_MARKER";
/// Nom du témoin dans le répertoire d'état.
pub const MARKER_FILE: &str = "update-connected";
/// Délai minimal accordé à un nouvel agent (démarrage, connexion TLS, poignée de main).
pub const MIN_ROLLBACK_AFTER: Duration = Duration::from_secs(30);
/// Délai maximal : au-delà, une machine resterait trop longtemps hors ligne avant le retour.
pub const MAX_ROLLBACK_AFTER: Duration = Duration::from_secs(3600);
/// Taille maximale d'un binaire d'agent accepté.
pub const MAX_BINARY_SIZE: u64 = 512 * 1024 * 1024;
/// Démarrages du nouvel agent sans poignée de main réussie avant le retour arrière (boucle de
/// plantages après la bascule).
pub const MAX_BOOTS: u32 = 3;
/// Longueur maximale d'une version.
const MAX_VERSION_LEN: usize = 64;

/// Politique de signature des binaires (lot 8 reporté : agents non signés).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SignaturePolicy {
    /// Aucune vérification de signature : seules taille et empreinte sont vérifiées.
    #[default]
    Disabled,
}

impl SignaturePolicy {
    /// Point d'accroche du lot 8 : vérifie la signature détachée du binaire téléchargé.
    pub fn check(self, _binary: &Path, signature: Option<&str>) -> Result<(), String> {
        match self {
            Self::Disabled => {
                if signature.is_some() {
                    tracing::info!(
                        "signature du binaire reçue mais non vérifiée : politique de signature \
                         désactivée (lot 8)"
                    );
                }
                Ok(())
            }
        }
    }
}

/// Ce dont l'auto-mise à jour a besoin sur un système donné.
pub struct UpdaterConfig {
    /// Répertoire d'état de l'agent (journal, témoin).
    pub state_dir: PathBuf,
    /// Téléchargement épinglé (même certificat que le canal de contrôle).
    pub downloader: Downloader,
    pub switch: Arc<dyn BinarySwitch>,
    pub launcher: Arc<dyn ChildLauncher>,
    /// Arguments du candidat en période d'essai (`run --config <chemin>`).
    pub child_args: Vec<OsString>,
    /// Version de ce binaire ([`crate::AGENT_VERSION`] ; remplacée dans les tests).
    pub current_version: String,
    pub ops: Arc<dyn FsOps>,
    pub signature: SignaturePolicy,
}

/// Mise à jour prête pour la période d'essai.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub version: String,
    pub staged: PathBuf,
    pub rollback_after: Duration,
}

/// Échec de la préparation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrepareError {
    /// Refus avant toute bascule : rapporté par `UpdateStatus::Rejected`.
    Rejected(String),
    /// Une mise à jour est déjà en cours.
    Busy,
    /// Échec technique (réseau, disque) : rapporté comme erreur, l'ancien binaire reste.
    Failed(String),
}

/// Issue de la période d'essai.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbationEnd {
    /// Bascule faite : l'hôte doit redémarrer sur le nouveau binaire.
    Committed,
    /// Échec : statut à rapporter au serveur ; l'ancien agent continue.
    Failed(UpdateStatus),
    /// L'agent s'arrête : le journal reste, le prochain démarrage conclura.
    Interrupted,
}

/// Ce que le démarrage doit faire après lecture du journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconciled {
    Nothing,
    /// Une mise à jour a échoué pendant que l'agent était arrêté : à rapporter.
    Report(UpdateStatus),
    /// Ce binaire vient d'être basculé : il doit réussir sa poignée de main dans `within`.
    AwaitConfirm {
        record: CommitRecord,
        within: Duration,
    },
    /// Ce binaire a été remis à l'ancien : redémarrer tout de suite.
    RestartNow,
}

/// L'auto-mise à jour d'un agent.
pub struct Updater {
    config: UpdaterConfig,
    journal: JournalStore,
    busy: AtomicBool,
}

impl std::fmt::Debug for Updater {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updater")
            .field("journal", &self.journal)
            .field("current_version", &self.config.current_version)
            .finish_non_exhaustive()
    }
}

/// Vérifie qu'une version est un identifiant sûr (elle entre dans un nom de fichier).
pub fn validate_version(version: &str) -> Result<(), String> {
    if version.is_empty() || version.len() > MAX_VERSION_LEN {
        return Err(format!(
            "version invalide : 1 à {MAX_VERSION_LEN} caractères attendus"
        ));
    }
    if version.starts_with('.')
        || !version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
    {
        return Err("version invalide : lettres, chiffres, « . », « - », « + », « _ »".into());
    }
    Ok(())
}

/// Délai accordé au nouvel agent, borné.
pub fn clamp_rollback_after(secs: u32) -> Duration {
    Duration::from_secs(u64::from(secs)).clamp(MIN_ROLLBACK_AFTER, MAX_ROLLBACK_AFTER)
}

fn status(version: &str, state: UpdateState) -> UpdateStatus {
    UpdateStatus {
        version: version.to_owned(),
        state,
    }
}

fn rolled_back(version: &str, reason: String) -> UpdateStatus {
    status(
        version,
        UpdateState::RolledBack {
            failed_version: version.to_owned(),
            reason: Some(reason),
        },
    )
}

fn send(outbox: &Outbox, update: UpdateStatus) {
    if let Err(error) = outbox.send(rmm_protocol::messages::AgentMessage::UpdateStatus(update)) {
        tracing::debug!(%error, "état de mise à jour non transmis");
    }
}

/// Libère le drapeau « mise à jour en cours » à la fin d'une préparation qui échoue.
struct BusyGuard<'a> {
    busy: &'a AtomicBool,
    armed: bool,
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.busy.store(false, Ordering::SeqCst);
        }
    }
}

impl Updater {
    pub fn new(config: UpdaterConfig) -> Self {
        let journal = JournalStore::new(&config.state_dir, Arc::clone(&config.ops));
        Self {
            config,
            journal,
            busy: AtomicBool::new(false),
        }
    }

    pub fn current_version(&self) -> &str {
        &self.config.current_version
    }

    pub fn journal(&self) -> &JournalStore {
        &self.journal
    }

    /// Étapes 1 à 3 : contrôles, téléchargement vérifié, journal. Rapporte `Downloading`,
    /// `Verified` (et rien d'autre : l'appelant rapporte les échecs).
    pub async fn prepare(
        &self,
        order: AgentUpdate,
        outbox: &Outbox,
    ) -> Result<Prepared, PrepareError> {
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(PrepareError::Busy);
        }
        let mut guard = BusyGuard {
            busy: &self.busy,
            armed: true,
        };
        let prepared = self.prepare_inner(order, outbox).await?;
        guard.armed = false;
        Ok(prepared)
    }

    async fn prepare_inner(
        &self,
        order: AgentUpdate,
        outbox: &Outbox,
    ) -> Result<Prepared, PrepareError> {
        let version = order.version.clone();
        validate_version(&version).map_err(PrepareError::Rejected)?;
        if version == self.config.current_version {
            return Err(PrepareError::Rejected(format!(
                "version {version} déjà installée"
            )));
        }
        let size = order.artifact.size;
        if size == 0 || size > MAX_BINARY_SIZE {
            return Err(PrepareError::Rejected(format!(
                "taille annoncée {size} octets hors des bornes (1 à {MAX_BINARY_SIZE})"
            )));
        }
        match self.journal.load_checked(self.config.switch.as_ref()) {
            Ok(None) => {}
            Ok(Some(_)) => return Err(PrepareError::Busy),
            Err(error) => return Err(PrepareError::Failed(error.to_string())),
        }
        tracing::info!(
            from = %self.config.current_version,
            to = %version,
            size,
            "mise à jour de l'agent : téléchargement"
        );
        send(outbox, status(&version, UpdateState::Downloading));

        let staged = self.config.switch.staging_path(&version);
        let fetched =
            fetch::download_verified(&self.config.downloader, &order.artifact, &staged).await;
        let checked = match fetched {
            Ok(()) => self
                .config
                .signature
                .check(&staged, order.signature.as_deref())
                .map_err(PrepareError::Rejected),
            Err(error) if error.is_integrity() => Err(PrepareError::Rejected(error.to_string())),
            Err(error) => Err(PrepareError::Failed(error.to_string())),
        };
        if let Err(failure) = checked {
            self.discard(&staged, None);
            return Err(failure);
        }

        let journal = Journal::Staged {
            version: version.clone(),
            from_version: self.config.current_version.clone(),
            staged: staged.clone(),
        };
        if let Err(error) = self.journal.save(&journal) {
            self.discard(&staged, None);
            return Err(PrepareError::Failed(error.to_string()));
        }
        tracing::info!(to = %version, "binaire vérifié (taille et SHA-256)");
        send(outbox, status(&version, UpdateState::Verified));
        Ok(Prepared {
            version,
            staged,
            rollback_after: clamp_rollback_after(order.rollback_after_secs),
        })
    }

    /// Étapes 4 à 6 : période d'essai, puis bascule ou abandon.
    pub async fn probation(
        &self,
        prepared: Prepared,
        shutdown: &CancellationToken,
    ) -> ProbationEnd {
        let marker = probation::marker_path(&self.config.state_dir);
        let outcome = probation::run(
            probation::Trial {
                launcher: self.config.launcher.as_ref(),
                program: &prepared.staged,
                args: &self.config.child_args,
                marker: &marker,
                expected_version: &prepared.version,
                deadline: prepared.rollback_after,
            },
            shutdown,
        )
        .await;
        let end = match outcome {
            probation::Outcome::Interrupted => {
                tracing::warn!("arrêt pendant la période d'essai : le prochain démarrage conclura");
                return ProbationEnd::Interrupted;
            }
            probation::Outcome::Failed(reason) => {
                tracing::warn!(version = %prepared.version, %reason, "période d'essai en échec : l'ancien agent reste");
                self.abandon(&prepared.staged, None);
                ProbationEnd::Failed(rolled_back(&prepared.version, reason))
            }
            probation::Outcome::Connected => self.commit(&prepared),
        };
        self.busy.store(false, Ordering::SeqCst);
        end
    }

    fn commit(&self, prepared: &Prepared) -> ProbationEnd {
        let switch = &self.config.switch;
        let mut record = switch.plan(&prepared.staged);
        // Empreinte de l'ancien binaire, revérifiée avant tout retour arrière (#16).
        let image = switch.rollback_image(&record);
        record.previous_sha256 = match file_sha256(&image) {
            Ok(digest) => Some(digest),
            Err(error) => {
                let reason = format!(
                    "empreinte de l'ancien binaire {} illisible : {error}",
                    image.display()
                );
                tracing::error!(%reason, "bascule refusée : l'ancien agent reste");
                self.abandon(&prepared.staged, None);
                return ProbationEnd::Failed(status(
                    &prepared.version,
                    UpdateState::Rejected { reason },
                ));
            }
        };
        let journal = Journal::Committed {
            version: prepared.version.clone(),
            from_version: self.config.current_version.clone(),
            record: record.clone(),
            rollback_after_secs: u32::try_from(prepared.rollback_after.as_secs())
                .unwrap_or(u32::MAX),
            boots: 0,
        };
        let committed = self
            .journal
            .save(&journal)
            .map_err(|error| error.to_string())
            .and_then(|()| {
                switch
                    .commit(&record, &prepared.staged)
                    .map_err(|error| format!("bascule impossible : {error}"))
            });
        match committed {
            Ok(()) => {
                tracing::info!(version = %prepared.version, "nouvel agent confirmé en période d'essai : bascule faite");
                ProbationEnd::Committed
            }
            Err(reason) => {
                tracing::error!(%reason, "bascule impossible : l'ancien agent reste");
                if let Err(error) = restore_verified(switch.as_ref(), &record) {
                    tracing::debug!(%error, "rien à défaire après la bascule manquée");
                }
                self.abandon(&prepared.staged, Some(&record));
                ProbationEnd::Failed(status(&prepared.version, UpdateState::Rejected { reason }))
            }
        }
    }

    /// Supprime le candidat et les restes d'une bascule ; journalise sans échouer.
    fn discard(&self, staged: &Path, record: Option<&CommitRecord>) {
        if let Err(error) = self.config.switch.discard(staged, record) {
            tracing::warn!(%error, "candidat de mise à jour non supprimé");
        }
    }

    /// Abandon complet côté ancien agent : candidat supprimé, journal effacé.
    fn abandon(&self, staged: &Path, record: Option<&CommitRecord>) {
        self.discard(staged, record);
        if let Err(error) = self.journal.clear() {
            tracing::error!(%error, "journal de mise à jour non effacé");
        }
    }

    /// Lecture du journal au démarrage : décide de ce que ce binaire doit faire.
    pub fn reconcile(&self) -> Reconciled {
        let me = self.config.current_version.as_str();
        let journal = match self.journal.load_checked(self.config.switch.as_ref()) {
            Ok(journal) => journal,
            Err(error) => {
                tracing::error!(%error, "journal de mise à jour illisible : effacé");
                if let Err(error) = self.journal.clear() {
                    tracing::error!(%error, "journal de mise à jour non effacé");
                }
                None
            }
        };
        match journal {
            None => {
                if let Err(error) = self.config.switch.discard_stale() {
                    tracing::warn!(%error, "restes de mise à jour non supprimés");
                }
                Reconciled::Nothing
            }
            Some(Journal::Staged {
                version, staged, ..
            }) => {
                // La période d'essai a été interrompue (arrêt, coupure) : rien n'a basculé.
                tracing::warn!(%version, "période d'essai interrompue : mise à jour abandonnée");
                self.abandon(&staged, None);
                Reconciled::Report(rolled_back(
                    &version,
                    "période d'essai interrompue par un arrêt de l'agent".into(),
                ))
            }
            Some(Journal::Committed {
                version,
                from_version,
                record,
                rollback_after_secs,
                boots,
            }) if version == me => {
                let boots = boots.saturating_add(1);
                if boots > MAX_BOOTS {
                    tracing::error!(%version, boots, "le nouvel agent redémarre sans se connecter : retour arrière");
                    return self.restore_now(&record);
                }
                let journal = Journal::Committed {
                    version,
                    from_version,
                    record: record.clone(),
                    rollback_after_secs,
                    boots,
                };
                if let Err(error) = self.journal.save(&journal) {
                    tracing::error!(%error, "journal de mise à jour non écrit");
                }
                Reconciled::AwaitConfirm {
                    record,
                    within: clamp_rollback_after(rollback_after_secs),
                }
            }
            Some(Journal::Committed {
                version, record, ..
            }) => {
                // Bascule défaite (retour arrière) ou jamais faite (coupure avant elle).
                tracing::warn!(%version, current = %me, "mise à jour non aboutie : ancien binaire en place");
                let staged = self.config.switch.staging_path(&version);
                self.abandon(&staged, Some(&record));
                Reconciled::Report(rolled_back(
                    &version,
                    "le nouvel agent n'a pas confirmé sa connexion après la bascule".into(),
                ))
            }
        }
    }

    /// Nouvel agent : première poignée de main réussie après la bascule.
    pub fn confirm(&self, record: &CommitRecord) {
        if let Err(error) = self.config.switch.finalize(record) {
            tracing::warn!(%error, "ancien binaire non supprimé");
        }
        match self.journal.clear() {
            Ok(()) => tracing::info!(
                version = %self.config.current_version,
                "mise à jour confirmée : nouvel agent connecté"
            ),
            Err(error) => tracing::error!(%error, "journal de mise à jour non effacé"),
        }
    }

    /// Nouvel agent : délai dépassé sans poignée de main. Remet l'ancien binaire.
    pub fn restore_now(&self, record: &CommitRecord) -> Reconciled {
        match restore_verified(self.config.switch.as_ref(), record) {
            Ok(()) => {
                tracing::error!("retour arrière : ancien binaire remis, redémarrage");
                Reconciled::RestartNow
            }
            Err(error) => {
                tracing::error!(%error, "retour arrière impossible : le nouvel agent continue");
                if let Err(error) = self.journal.clear() {
                    tracing::error!(%error, "journal de mise à jour non effacé");
                }
                Reconciled::Nothing
            }
        }
    }
}

/// Témoin de période d'essai posé par l'ancien agent, s'il y en a un (voir
/// [`crate::Agent::with_probation_marker`]).
pub fn probation_marker_from_env() -> Option<PathBuf> {
    std::env::var_os(PROBATION_MARKER_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Arguments du candidat en période d'essai : `run --config <chemin>` (même configuration).
pub fn probation_args(config_path: &Path) -> Vec<OsString> {
    vec![
        OsString::from("run"),
        OsString::from("--config"),
        config_path.as_os_str().to_owned(),
    ]
}

/// Auto-mise à jour sous Linux et macOS : bascule par renommage à côté de `boot` (le binaire lancé
/// par systemd ou launchd), candidat lancé dans son propre groupe de processus.
#[cfg(unix)]
pub fn unix_updater(
    state_dir: PathBuf,
    config_path: &Path,
    downloader: Downloader,
    boot: PathBuf,
) -> Updater {
    let ops: Arc<dyn FsOps> = Arc::new(RealFs);
    Updater::new(UpdaterConfig {
        state_dir,
        downloader,
        switch: Arc::new(switch::UnixSwitch::new(boot, Arc::clone(&ops))),
        launcher: Arc::new(probation::UnixLauncher),
        child_args: probation_args(config_path),
        current_version: crate::AGENT_VERSION.to_owned(),
        ops,
        signature: SignaturePolicy::Disabled,
    })
}

/// Remplace le processus par le binaire de démarrage, avec les mêmes arguments (Unix : même PID,
/// systemd et launchd n'y voient qu'un processus qui continue). Ne rend la main qu'en cas d'échec.
#[cfg(unix)]
pub fn exec_boot(boot: &Path) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    tracing::info!(binary = %boot.display(), "redémarrage sur le binaire de démarrage");
    std::process::Command::new(boot)
        .args(std::env::args_os().skip(1))
        .env_remove(PROBATION_MARKER_ENV)
        .exec()
}

#[cfg(test)]
mod tests;
