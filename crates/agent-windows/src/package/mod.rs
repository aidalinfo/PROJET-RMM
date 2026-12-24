//! Installation de paquets (lot 5, CDC §6.2 ; §4.3 mécanisme 8 ; décision D5, ADR 0005).
//!
//! Déroulé d'un ordre `InstallPackage` :
//! 1. **MSI ou EXE** : le fichier est téléchargé ([`download`]) dans
//!    `C:\ProgramData\rmm\packages\<déploiement>\` (répertoire à l'ACL restreinte : `SYSTEM` et
//!    administrateurs, héritée par les fichiers qui y sont créés), avec reprise par `Range` ;
//!    sa **taille et son SHA-256 sont vérifiés avant toute exécution** — sinon `IntegrityError` et
//!    rien n'est lancé. Le fichier vérifié reste ouvert sans partage en écriture jusqu'à la fin de
//!    l'installation.
//! 2. L'installeur est lancé ([`command`]) : `msiexec /i … /qn /norestart /L*v <journal>`, ou l'EXE
//!    avec ses arguments ; **winget** ([`winget`]) est localisé avec ses dépendances de framework et
//!    lancé avec son `PATH` préparé (ADR 0005).
//! 3. Le processus tourne dans un **objet de travail** (`exec`) : délai dépassé, annulation du
//!    déploiement ou arrêt de l'agent terminent tout l'arbre, et lui seul. Limite : `msiexec` et
//!    winget confient une partie du travail à un service (Windows Installer, déploiement AppX) qui
//!    n'est pas dans l'objet de travail ; le résultat annulé le dit ([`CANCELLED_SYSTEM_SERVICE`]).
//! 4. Le code de retour est interprété avec les codes de succès de l'ordre (3010 : succès,
//!    redémarrage requis) ; la fin du journal d'installation (journal MSI, ou sortie console de l'EXE
//!    et de winget) est rendue dans `log_tail`, bornée à [`MAX_LOG_TAIL`] ([`log`]).
//! 5. Le répertoire de travail est supprimé. Seule exception : un téléchargement interrompu (réseau)
//!    laisse son fichier partiel, que le même déploiement relancé complète au lieu de tout
//!    retélécharger. Un agent tué en cours d'installation laisse le répertoire : il est supprimé au
//!    démarrage suivant ([`discard_work_dirs`]).
//!
//! Le déroulé est écrit contre le trait [`System`] (répertoire, lancement de processus, winget) et
//! le trait [`Transport`] (octets du serveur) : il se teste sous Linux. `WindowsSystem`
//! (Windows seulement) les branche sur le système.

pub mod command;
pub mod download;
pub mod log;
#[cfg(windows)]
mod native;
pub mod winget;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rmm_protocol::ids::DeploymentId;
use rmm_protocol::messages::{AgentErrorCode, PackageStage};
use rmm_protocol::package::{
    Artifact, CANCELLED_BEFORE_LAUNCH, CANCELLED_INSTALLER, CANCELLED_SYSTEM_SERVICE,
    InstallStatus, PackageInstall, PackageResult, PackageSource, REBOOT_REQUIRED_EXIT_CODE,
};
use time::OffsetDateTime;

pub use download::{Opened, Transport};
#[cfg(windows)]
pub use native::WindowsSystem;

use crate::exec::{CancelFlag, CommandLine, ProcessEnd, exit_code};
use download::{FetchError, VerifyError};
use log::TailBuffer;
use winget::WingetError;

/// Sous-répertoire de travail, sous `C:\ProgramData\rmm`.
pub const WORK_DIR: &str = "packages";
/// Durée maximale d'une installation, quoi que demande le serveur.
pub const MAX_TIMEOUT: Duration = Duration::from_secs(24 * 3600);
/// Taille maximale de `log_tail`.
pub const MAX_LOG_TAIL: usize = 32 * 1024;
/// Sortie console gardée (la fin seulement) avant nettoyage.
const MAX_CAPTURE: usize = 256 * 1024;
/// Journal MSI relu (la fin seulement).
const MAX_LOG_READ: u64 = 4 * 1024 * 1024;
/// Code Windows Installer « succès, redémarrage lancé » (ne se produit pas avec `/norestart`).
pub const REBOOT_INITIATED_EXIT_CODE: i32 = 1641;
/// Nom du journal Windows Installer dans le répertoire de travail.
const MSI_LOG: &str = "install.log";

/// Ordre irrecevable par cet agent : il donne `AgentMessage::Error`, pas un `PackageResult`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PackageError {
    #[error("paquet {0} : non pris en charge par l'agent Windows")]
    UnsupportedSource(&'static str),
    #[error("délai d'installation nul")]
    ZeroTimeout,
    #[error("arguments d'installeur refusés : {0}")]
    InvalidArgument(String),
    #[error("identifiant ou version winget refusé : {0:?}")]
    InvalidWingetToken(String),
    #[error("chemin inutilisable dans une ligne de commande : {0:?}")]
    UnsafePath(String),
}

impl PackageError {
    pub fn code(&self) -> AgentErrorCode {
        match self {
            Self::UnsupportedSource(_) => AgentErrorCode::Unsupported,
            Self::ZeroTimeout | Self::InvalidArgument(_) | Self::InvalidWingetToken(_) => {
                AgentErrorCode::InvalidRequest
            }
            Self::UnsafePath(_) => AgentErrorCode::Internal,
        }
    }
}

/// Ce dont l'installation a besoin du système.
pub trait System {
    /// Crée (ou reprend) le répertoire de travail `name`, à l'ACL restreinte, et rend son chemin.
    fn work_dir(&self, name: &str) -> Result<PathBuf, String>;
    /// Répertoire système (`C:\Windows\System32`).
    fn system_dir(&self) -> Result<String, String>;
    fn locate_winget(&self) -> Result<winget::WingetInstall, WingetError>;
    /// Variables d'environnement du service, base de celles de winget.
    fn environment(&self) -> Vec<(String, String)>;
    /// Lance `line` dans un objet de travail jusqu'à sa fin, `deadline` ou l'annulation.
    fn run(
        &self,
        line: &CommandLine,
        environment: Option<&[u16]>,
        deadline: Instant,
        cancel: &CancelFlag,
        output: &mut dyn FnMut(&[u8]),
    ) -> ProcessEnd;
}

/// Vérifie qu'un ordre est recevable, avant tout effet.
pub fn validate(order: &PackageInstall) -> Result<(), PackageError> {
    if order.timeout_secs == 0 {
        return Err(PackageError::ZeroTimeout);
    }
    command::validate_args(&order.args)?;
    match &order.source {
        PackageSource::Msi { .. } | PackageSource::Exe { .. } => Ok(()),
        PackageSource::Winget {
            id,
            version,
            source,
        } => {
            winget::validate_token(id)?;
            version.as_deref().map_or(Ok(()), winget::validate_token)?;
            source.as_deref().map_or(Ok(()), winget::validate_token)
        }
        PackageSource::Deb { .. } => Err(PackageError::UnsupportedSource("deb")),
        PackageSource::Rpm { .. } => Err(PackageError::UnsupportedSource("rpm")),
        PackageSource::Pkg { .. } => Err(PackageError::UnsupportedSource("pkg")),
    }
}

/// Exécute un ordre d'installation. Bloquant : à lancer sur un fil dédié. `progress` reçoit les
/// étapes (`Downloading`, `Verifying`, `Installing`). Un ordre irrecevable rend une erreur ; tout
/// le reste (téléchargement impossible, intégrité, échec de l'installeur, délai) est un
/// `PackageResult`.
pub fn install(
    order: &PackageInstall,
    system: &dyn System,
    transport: &mut dyn Transport,
    cancel: &CancelFlag,
    progress: &mut dyn FnMut(PackageStage),
) -> Result<PackageResult, PackageError> {
    validate(order)?;
    let started_at = OffsetDateTime::now_utc();
    let start = Instant::now();
    let timeout = Duration::from_secs(u64::from(order.timeout_secs)).min(MAX_TIMEOUT);
    let installation = Installation {
        order,
        system,
        deadline: start + timeout,
        cancel,
    };
    let outcome = match &order.source {
        PackageSource::Msi { artifact } => {
            installation.install_file(InstallerKind::Msi, artifact, transport, progress)
        }
        PackageSource::Exe { artifact } => {
            installation.install_file(InstallerKind::Exe, artifact, transport, progress)
        }
        PackageSource::Winget {
            id,
            version,
            source,
        } => installation.install_winget(id, version.as_deref(), source.as_deref(), progress),
        PackageSource::Deb { .. } | PackageSource::Rpm { .. } | PackageSource::Pkg { .. } => {
            return Err(PackageError::UnsupportedSource("deb/rpm/pkg"));
        }
    };
    Ok(PackageResult {
        deployment_id: order.deployment_id,
        status: outcome.status,
        exit_code: outcome.exit_code,
        started_at,
        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
        log_tail: outcome.log_tail,
        attempt: order.attempt,
    })
}

/// Installeur téléchargé depuis le dépôt du serveur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallerKind {
    Msi,
    Exe,
}

impl InstallerKind {
    /// Nom fixe du fichier téléchargé (jamais tiré de l'URL).
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Msi => "package.msi",
            Self::Exe => "package.exe",
        }
    }
}

/// Résultat d'une installation, avant mise en forme dans un `PackageResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    status: InstallStatus,
    exit_code: Option<i32>,
    log_tail: String,
}

impl Outcome {
    fn failed(reason: impl Into<String>) -> Self {
        Self {
            status: InstallStatus::Failed {
                reason: reason.into(),
            },
            exit_code: None,
            log_tail: String::new(),
        }
    }

    fn cancelled(detail: &str) -> Self {
        Self {
            status: InstallStatus::Cancelled {
                detail: detail.into(),
            },
            exit_code: None,
            log_tail: String::new(),
        }
    }

    fn integrity(detail: String) -> Self {
        Self {
            status: InstallStatus::IntegrityError,
            exit_code: None,
            log_tail: detail,
        }
    }
}

struct Installation<'a> {
    order: &'a PackageInstall,
    system: &'a dyn System,
    deadline: Instant,
    cancel: &'a CancelFlag,
}

impl Installation<'_> {
    fn install_file(
        &self,
        kind: InstallerKind,
        artifact: &Artifact,
        transport: &mut dyn Transport,
        progress: &mut dyn FnMut(PackageStage),
    ) -> Outcome {
        let name = work_dir_name(&self.order.deployment_id.to_string());
        let dir = match self.system.work_dir(&name) {
            Ok(dir) => dir,
            Err(error) => return Outcome::failed(format!("répertoire de travail : {error}")),
        };
        let (outcome, keep) = self.install_in(&dir, kind, artifact, transport, progress);
        if !keep {
            remove_dir(&dir);
        }
        outcome
    }

    /// Rend le résultat et s'il faut garder le répertoire (téléchargement à reprendre).
    fn install_in(
        &self,
        dir: &Path,
        kind: InstallerKind,
        artifact: &Artifact,
        transport: &mut dyn Transport,
        progress: &mut dyn FnMut(PackageStage),
    ) -> (Outcome, bool) {
        let file = dir.join(kind.file_name());
        progress(PackageStage::Downloading);
        match download::fetch(artifact, &file, transport, self.deadline, self.cancel) {
            Ok(()) => {}
            Err(FetchError::TooLarge { expected }) => {
                return (
                    Outcome::integrity(format!(
                        "le serveur envoie plus que la taille annoncée ({expected} octets) : \
                         rien n'a été exécuté"
                    )),
                    false,
                );
            }
            Err(FetchError::TimedOut) => {
                return (
                    Outcome {
                        status: InstallStatus::TimedOut,
                        exit_code: None,
                        log_tail: "délai dépassé pendant le téléchargement".into(),
                    },
                    true,
                );
            }
            Err(error @ FetchError::Transport(_)) => {
                return (Outcome::failed(error.to_string()), true);
            }
            Err(FetchError::Cancelled) => {
                return (Outcome::cancelled(CANCELLED_BEFORE_LAUNCH), false);
            }
            Err(error @ FetchError::Io(_)) => {
                return (Outcome::failed(error.to_string()), false);
            }
        }

        progress(PackageStage::Verifying);
        let verified = match download::verify(&file, artifact) {
            Ok(verified) => verified,
            Err(error @ (VerifyError::Size { .. } | VerifyError::Digest)) => {
                tracing::warn!(%error, "paquet non conforme : rien n'est exécuté");
                return (
                    Outcome::integrity(format!("{error} : rien n'a été exécuté")),
                    false,
                );
            }
            Err(error) => return (Outcome::failed(error.to_string()), false),
        };

        let log_path = dir.join(MSI_LOG);
        let line = match kind {
            InstallerKind::Msi => self
                .system
                .system_dir()
                .map_err(|error| format!("répertoire système : {error}"))
                .and_then(|system_dir| {
                    command::msi_command_line(
                        &system_dir,
                        verified.path(),
                        &log_path,
                        &self.order.args,
                    )
                    .map_err(|error| error.to_string())
                }),
            InstallerKind::Exe => command::exe_command_line(verified.path(), &self.order.args)
                .map_err(|error| error.to_string()),
        };
        let line = match line {
            Ok(line) => line,
            Err(reason) => return (Outcome::failed(reason), false),
        };

        if self.cancel.is_cancelled() {
            return (Outcome::cancelled(CANCELLED_BEFORE_LAUNCH), false);
        }
        progress(PackageStage::Installing);
        let mut capture = TailBuffer::new(MAX_CAPTURE);
        let end = self
            .system
            .run(&line, None, self.deadline, self.cancel, &mut |bytes| {
                capture.push(bytes)
            });
        drop(verified);
        let log_tail = match kind {
            InstallerKind::Msi => read_tail(&log_path)
                .map(|bytes| log::msi_log_tail(&bytes, MAX_LOG_TAIL))
                .unwrap_or_default(),
            InstallerKind::Exe => log::console_tail(capture.bytes(), MAX_LOG_TAIL),
        };
        let stopped = match kind {
            InstallerKind::Msi => CANCELLED_SYSTEM_SERVICE,
            InstallerKind::Exe => CANCELLED_INSTALLER,
        };
        (
            finish(end, &self.order.success_exit_codes, log_tail, stopped),
            false,
        )
    }

    fn install_winget(
        &self,
        id: &str,
        version: Option<&str>,
        source: Option<&str>,
        progress: &mut dyn FnMut(PackageStage),
    ) -> Outcome {
        progress(PackageStage::Installing);
        let winget = match self.system.locate_winget() {
            Ok(winget) => winget,
            Err(error) => {
                tracing::warn!(%error, "installation winget impossible");
                return Outcome::failed(error.to_string());
            }
        };
        tracing::info!(
            version = %winget.version,
            missing = ?winget.missing,
            "winget trouvé"
        );
        let line = match winget::command_line(&winget, id, version, source, &self.order.args) {
            Ok(line) => line,
            Err(error) => return Outcome::failed(error.to_string()),
        };
        if self.cancel.is_cancelled() {
            return Outcome::cancelled(CANCELLED_BEFORE_LAUNCH);
        }
        let environment = winget::environment_block(self.system.environment(), &winget.search_path);
        let mut capture = TailBuffer::new(MAX_CAPTURE);
        let end = self.system.run(
            &line,
            Some(&environment),
            self.deadline,
            self.cancel,
            &mut |bytes| capture.push(bytes),
        );
        let log_tail = log::console_tail(capture.bytes(), MAX_LOG_TAIL);
        if end == ProcessEnd::Exited(winget::STATUS_DLL_NOT_FOUND) {
            return Outcome {
                status: InstallStatus::Failed {
                    reason: winget::dll_not_found_reason(&winget),
                },
                exit_code: Some(exit_code(winget::STATUS_DLL_NOT_FOUND)),
                log_tail,
            };
        }
        finish(
            end,
            &self.order.success_exit_codes,
            log_tail,
            CANCELLED_SYSTEM_SERVICE,
        )
    }
}

/// Résultat d'un installeur terminé ; `stopped` : ce qu'une annulation a pu arrêter.
fn finish(end: ProcessEnd, success_codes: &[i32], log_tail: String, stopped: &str) -> Outcome {
    match end {
        ProcessEnd::Exited(raw) => {
            let code = exit_code(raw);
            Outcome {
                status: interpret_exit(code, success_codes),
                exit_code: Some(code),
                log_tail,
            }
        }
        ProcessEnd::TimedOut => Outcome {
            status: InstallStatus::TimedOut,
            exit_code: None,
            log_tail,
        },
        ProcessEnd::Cancelled => Outcome {
            log_tail,
            ..Outcome::cancelled(stopped)
        },
        ProcessEnd::Failed(reason) => Outcome {
            status: InstallStatus::Failed { reason },
            exit_code: None,
            log_tail,
        },
    }
}

/// Statut d'un code de retour. Un code de la liste de l'ordre est un succès, avec redémarrage
/// requis pour 3010 (et 1641, redémarrage déjà lancé, si l'ordre l'accepte). Liste vide : seul `0`.
pub fn interpret_exit(code: i32, success_codes: &[i32]) -> InstallStatus {
    let success = if success_codes.is_empty() {
        code == 0
    } else {
        success_codes.contains(&code)
    };
    if success {
        InstallStatus::Succeeded {
            reboot_required: code == REBOOT_REQUIRED_EXIT_CODE
                || code == REBOOT_INITIATED_EXIT_CODE,
        }
    } else {
        InstallStatus::Failed {
            reason: exit_reason(code),
        }
    }
}

/// Explication d'un code de retour d'échec (codes Windows Installer courants).
pub fn exit_reason(code: i32) -> String {
    let known = match code {
        1602 => Some("installation annulée"),
        1603 => Some("erreur fatale pendant l'installation (voir le journal)"),
        1618 => Some("une autre installation est déjà en cours"),
        1619 => Some("paquet introuvable ou illisible"),
        1620 => Some("paquet invalide"),
        1625 => Some("installation interdite par une stratégie"),
        1633 => Some("plateforme non prise en charge par ce paquet"),
        1638 => Some("une autre version de ce produit est déjà installée"),
        1641 => Some("installation réussie, redémarrage lancé"),
        3010 => Some("installation réussie, redémarrage requis"),
        _ => None,
    };
    let code_text = if code < 0 {
        format!("{code} ({:#010X})", u32::from_ne_bytes(code.to_ne_bytes()))
    } else {
        code.to_string()
    };
    match known {
        Some(text) => format!("code de retour {code_text} : {text}"),
        None => format!("code de retour {code_text}"),
    }
}

/// Nom du répertoire de travail d'un déploiement : caractères sûrs seulement.
fn work_dir_name(deployment: &str) -> String {
    let name: String = deployment
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(64)
        .collect();
    if name.is_empty() {
        "deploiement".to_owned()
    } else {
        name
    }
}

/// Fin d'un fichier (au plus [`MAX_LOG_READ`] octets).
fn read_tail(path: &Path) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            tracing::debug!(%error, "journal d'installation absent");
            return None;
        }
    };
    let len = file.metadata().ok()?.len();
    if len > MAX_LOG_READ {
        file.seek(SeekFrom::Start(len - MAX_LOG_READ)).ok()?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    // Un journal UTF-16 lu à partir d'un décalage impair perdrait son alignement.
    if len > MAX_LOG_READ && bytes.len() % 2 == 1 {
        bytes.remove(0);
    }
    Some(bytes)
}

/// Au démarrage de l'agent : supprime les répertoires de travail des déploiements interrompus
/// (agent tué avant d'avoir pu le faire), sous `data_dir\packages` seulement. Un lien ou une
/// jonction, à la place de `data_dir`, de `packages` ou du répertoire visé, n'est ni suivi ni
/// touché ; ceux que contient le répertoire sont retirés sans être suivis (`remove_dir_all`). Un
/// échec est journalisé, sans plus.
pub fn discard_work_dirs(data_dir: &Path, deployments: &[DeploymentId]) {
    let packages = data_dir.join(WORK_DIR);
    if !is_real_dir(data_dir) || !is_real_dir(&packages) {
        return;
    }
    for id in deployments {
        let dir = packages.join(work_dir_name(&id.to_string()));
        if is_real_dir(&dir) {
            tracing::info!(deployment_id = %id, "restes d'une installation interrompue à supprimer");
            remove_dir(&dir);
        }
    }
}

/// Vrai répertoire : ni fichier, ni lien symbolique, ni jonction.
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

fn remove_dir(dir: &Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(%error, dir = %dir.display(), "répertoire de travail non supprimé");
        }
    }
}

#[cfg(test)]
mod tests;
