//! Mise à jour de l'application par la console (ADR 0020, décision du commanditaire).
//!
//! La passerelle propose une version (`UpdateAgent`, release `binary` du système `android` : l'APK).
//! Comme pour les autres agents, l'APK est téléchargé sur l'écouteur agents avec le **certificat
//! épinglé**, et sa **taille et son SHA-256** sont vérifiés avant tout usage
//! ([`rmm_agent::update::fetch::download_verified`]). Il n'y a pas ici de bascule de binaire ni de
//! période d'essai : c'est Android qui installe, par `PackageInstaller`, **avec la confirmation de
//! l'utilisateur**.
//!
//! États rapportés : `downloading`, `verified`, puis `awaiting_user` quand l'installation est
//! demandée. Si l'utilisateur refuse, ou si Android refuse le paquet (autre signataire, version plus
//! ancienne), `rejected` avec le motif. Si l'installation réussit, Android remplace l'application et
//! arrête son processus : la reconnexion avec la nouvelle version clôt la mise à jour côté serveur
//! (`ACTION_MY_PACKAGE_REPLACED` relance le service).
//!
//! Avant d'installer, Java vérifie aussi le paquet lui-même (nom, signataire identique à celui de
//! l'application installée, version supérieure) : un APK de débogage ou d'un autre signataire est
//! refusé avant que l'utilisateur ne voie un dialogue voué à l'échec.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rmm_agent::update::validate_version;
use rmm_protocol::update::AgentUpdate;
use tokio::sync::oneshot;

/// Taille maximale d'un APK accepté.
pub const MAX_APK_SIZE: u64 = 256 * 1024 * 1024;
/// Attente maximale de la réponse de l'utilisateur au dialogue d'installation. Au-delà, l'agent
/// cesse d'attendre (la mise à jour reste « en attente de l'utilisateur » côté serveur jusqu'à son
/// propre délai) et accepte une nouvelle proposition.
pub const INSTALL_WAIT: Duration = Duration::from_secs(3600);
/// Sous-répertoire du cache de l'application où l'APK est téléchargé.
pub const UPDATE_DIR: &str = "updates";

/// Vérifie la proposition avant tout téléchargement ; `Err` : motif du refus (`rejected`).
pub fn check_order(order: &AgentUpdate, current_version: &str) -> Result<(), String> {
    validate_version(&order.version)?;
    if order.version == current_version {
        return Err(format!("version {} déjà installée", order.version));
    }
    let size = order.artifact.size;
    if size == 0 || size > MAX_APK_SIZE {
        return Err(format!(
            "taille annoncée {size} octets hors des bornes (1 à {MAX_APK_SIZE})"
        ));
    }
    Ok(())
}

/// Chemin de l'APK téléchargé (la version est déjà validée : sûre dans un nom de fichier).
pub fn apk_path(cache_dir: &Path, version: &str) -> PathBuf {
    cache_dir
        .join(UPDATE_DIR)
        .join(format!("rmm-agent-{version}.apk"))
}

/// Résultat de l'installation rapporté par Java (la réussite n'en a pas : le processus est
/// remplacé).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    /// L'utilisateur a refusé (ou fermé) le dialogue du système.
    Refused,
    /// Android ou la vérification de Java a refusé le paquet : motif lisible.
    Failed(String),
}

impl InstallOutcome {
    /// Code du pont Java : 1 refus de l'utilisateur, 2 échec ; 0 (réussite) ne rend rien.
    pub fn from_code(code: i32, message: &str) -> Option<Self> {
        match code {
            1 => Some(Self::Refused),
            2 => Some(Self::Failed(clean(message))),
            _ => None,
        }
    }

    /// Motif du `rejected` rapporté au serveur.
    pub fn reason(&self) -> String {
        match self {
            Self::Refused => "installation refusée par l'utilisateur du téléphone".to_owned(),
            Self::Failed(message) if message.is_empty() => {
                "installation refusée par Android".to_owned()
            }
            Self::Failed(message) => format!("installation refusée par Android : {message}"),
        }
    }
}

/// Motif borné, sans caractère de contrôle.
fn clean(message: &str) -> String {
    message
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Une mise à jour à la fois, et le résultat de l'installation en attente.
#[derive(Debug, Default)]
pub struct Installs {
    busy: AtomicBool,
    pending: Mutex<Option<(String, oneshot::Sender<InstallOutcome>)>>,
}

/// Mise à jour en cours ; libère la place à sa destruction.
#[derive(Debug)]
pub struct UpdateSlot<'a> {
    installs: &'a Installs,
}

impl Drop for UpdateSlot<'_> {
    fn drop(&mut self) {
        self.installs.lock().take();
        self.installs.busy.store(false, Ordering::SeqCst);
    }
}

impl Installs {
    fn lock(&self) -> MutexGuard<'_, Option<(String, oneshot::Sender<InstallOutcome>)>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Prend la place ; `None` si une mise à jour est déjà en cours.
    pub fn begin(&self) -> Option<UpdateSlot<'_>> {
        self.busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| UpdateSlot { installs: self })
    }

    /// Attend le résultat de l'installation de `version` (à appeler avant de la demander à Java).
    pub fn expect(&self, version: &str) -> oneshot::Receiver<InstallOutcome> {
        let (tx, rx) = oneshot::channel();
        *self.lock() = Some((version.to_owned(), tx));
        rx
    }

    /// Résultat remis par Java ; ignoré s'il ne concerne pas l'installation attendue.
    pub fn resolve(&self, version: &str, outcome: InstallOutcome) -> bool {
        let mut pending = self.lock();
        match pending.take() {
            Some((expected, tx)) if expected == version => tx.send(outcome).is_ok(),
            other => {
                *pending = other;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::package::Artifact;

    use super::*;

    fn order(version: &str, size: u64) -> AgentUpdate {
        AgentUpdate {
            version: version.into(),
            artifact: Artifact {
                url: "/agents/android/rmm-agent.apk".into(),
                size,
                sha256: [0; 32],
            },
            signature: None,
            rollback_after_secs: 600,
        }
    }

    #[test]
    fn la_proposition_est_verifiee_avant_le_telechargement() {
        assert_eq!(check_order(&order("0.4.0", 10_000_000), "0.3.3"), Ok(()));
        assert!(
            check_order(&order("0.3.3", 10), "0.3.3").is_err(),
            "même version"
        );
        assert!(
            check_order(&order("../x", 10), "0.3.3").is_err(),
            "version non sûre"
        );
        assert!(check_order(&order("0.4.0", 0), "0.3.3").is_err());
        assert!(check_order(&order("0.4.0", MAX_APK_SIZE + 1), "0.3.3").is_err());
    }

    #[test]
    fn l_apk_est_range_dans_le_cache() {
        assert_eq!(
            apk_path(Path::new("/data/user/0/x/cache"), "0.4.0"),
            PathBuf::from("/data/user/0/x/cache/updates/rmm-agent-0.4.0.apk")
        );
    }

    #[test]
    fn les_codes_de_java_donnent_le_motif_du_refus() {
        assert_eq!(InstallOutcome::from_code(0, ""), None);
        assert_eq!(
            InstallOutcome::from_code(1, "x"),
            Some(InstallOutcome::Refused)
        );
        let failed = InstallOutcome::from_code(2, "signataire différent\n").expect("échec");
        assert_eq!(
            failed.reason(),
            "installation refusée par Android : signataire différent"
        );
        assert_eq!(
            InstallOutcome::Failed(String::new()).reason(),
            "installation refusée par Android"
        );
        assert!(InstallOutcome::Refused.reason().contains("utilisateur"));
    }

    #[test]
    fn une_seule_mise_a_jour_a_la_fois_et_le_bon_resultat() {
        let installs = Installs::default();
        let slot = installs.begin().expect("place libre");
        assert!(installs.begin().is_none(), "déjà en cours");
        let mut rx = installs.expect("0.4.0");
        assert!(
            !installs.resolve("0.3.9", InstallOutcome::Refused),
            "autre version"
        );
        assert!(installs.resolve("0.4.0", InstallOutcome::Refused));
        assert_eq!(rx.try_recv(), Ok(InstallOutcome::Refused));
        assert!(
            !installs.resolve("0.4.0", InstallOutcome::Refused),
            "déjà rendu"
        );
        drop(slot);
        assert!(installs.begin().is_some(), "place libérée");
    }
}
