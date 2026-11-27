//! Plateforme Linux : colle entre le cœur portable et la couche système `rmm-agent-linux`.
//!
//! - inventaire complet (lot 1) : `rmm_agent_linux::inventory` ;
//! - commandes `sh`/`bash` (lot 2) : moteur portable [`crate::exec::unix`] ;
//! - terminal interactif (PTY) : [`crate::pty`] et la jambe agent du relais ;
//! - paquets `.deb` et `.rpm` (lot 5) : `rmm_agent_linux::package`.
//!
//! Les tests de bout en bout du cœur, de la passerelle et du serveur utilisent cette plateforme
//! (`LinuxPlatform::new()`), avec de vraies données du système.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rmm_agent_linux::inventory;
use rmm_agent_linux::os_release::OsRelease;
use rmm_agent_linux::package::{
    ArtifactError, ArtifactFile, CancelFlag, Installer, InstallerError, PackageKind,
    VerifiedPackage, run_installer,
};
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, RunCommand, Shell};
use rmm_protocol::files::{FileTransfer, FileTransferResult, FilesRequest, FilesResponse};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentErrorCode, ChannelRefusal};
use rmm_protocol::package::{
    Artifact, InstallStatus, PackageInstall, PackageResult, PackageSource,
};
use rmm_protocol::relay::{ChannelParams, RelayOpen};
use time::OffsetDateTime;

use crate::dispatch::Outbox;
use crate::download::{DownloadError, Downloader};
use crate::exec;
use crate::platform::{
    ChannelContext, CommandContext, Platform, PlatformError, SystemDescription, current_arch,
};
use crate::relay::RelayStats;

/// Plateforme Linux.
#[derive(Debug)]
pub struct LinuxPlatform {
    arch: Arch,
    relay_stats: Option<Arc<RelayStats>>,
    downloader: Option<Downloader>,
    packages: PackageSettings,
}

/// Où télécharger les paquets et quel programme les installe (remplacés dans les tests, qui ne
/// tournent pas en root).
#[derive(Debug, Clone)]
struct PackageSettings {
    cache_dir: PathBuf,
    deb_program: Option<PathBuf>,
    rpm_program: Option<PathBuf>,
}

impl Default for PackageSettings {
    fn default() -> Self {
        Self {
            cache_dir: PathBuf::from(rmm_agent_linux::PACKAGE_CACHE_DIR),
            deb_program: None,
            rpm_program: None,
        }
    }
}

impl PackageSettings {
    fn installer(&self, kind: PackageKind) -> Result<Installer, InstallerError> {
        let program = match kind {
            PackageKind::Deb => &self.deb_program,
            PackageKind::Rpm => &self.rpm_program,
        };
        match program {
            Some(program) => Ok(Installer::with_program(kind, program)),
            None => Installer::detect(kind),
        }
    }
}

impl LinuxPlatform {
    /// Échoue si l'architecture n'est pas connue du protocole.
    pub fn new() -> Result<Self, PlatformError> {
        let arch = current_arch().ok_or_else(|| {
            PlatformError::unsupported(&format!("architecture {}", std::env::consts::ARCH))
        })?;
        Ok(Self {
            arch,
            relay_stats: None,
            downloader: None,
            packages: PackageSettings::default(),
        })
    }

    /// Téléchargements épinglés vers le serveur : active l'installation de paquets `.deb`/`.rpm`.
    pub fn with_downloader(mut self, downloader: Downloader) -> Self {
        self.downloader = Some(downloader);
        self
    }

    /// Répertoire des paquets téléchargés (défaut : `/var/cache/rmm-agent/packages`).
    pub fn with_package_cache_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.packages.cache_dir = dir.into();
        self
    }

    /// Programme d'installation d'un format (défaut : `apt-get` ou `dnf` du système).
    pub fn with_installer_program(
        mut self,
        kind: PackageKind,
        program: impl Into<PathBuf>,
    ) -> Self {
        match kind {
            PackageKind::Deb => self.packages.deb_program = Some(program.into()),
            PackageKind::Rpm => self.packages.rpm_program = Some(program.into()),
        }
        self
    }

    /// Exécute un ordre d'installation de paquet (corps de [`Platform::install_package`]).
    pub async fn deploy(&self, order: PackageInstall) -> Result<PackageResult, PlatformError> {
        let (kind, artifact) = match &order.source {
            PackageSource::Deb { artifact } => (PackageKind::Deb, artifact.clone()),
            PackageSource::Rpm { artifact } => (PackageKind::Rpm, artifact.clone()),
            PackageSource::Msi { .. }
            | PackageSource::Exe { .. }
            | PackageSource::Winget { .. } => {
                return Err(PlatformError::unsupported(
                    "paquet Windows (MSI, EXE, winget) sur l'agent Linux",
                ));
            }
            PackageSource::Pkg { .. } => {
                return Err(PlatformError::unsupported(
                    "paquet macOS (.pkg) sur l'agent Linux",
                ));
            }
        };
        let downloader = self
            .downloader
            .clone()
            .ok_or_else(|| PlatformError::unsupported("installation de paquets"))?;
        let installer = self.packages.installer(kind);
        Ok(install_package(
            order,
            kind,
            artifact,
            downloader,
            installer,
            &self.packages.cache_dir,
        )
        .await)
    }

    /// Compte les trames envoyées par les jambes du relais (tests de multiplexage).
    pub fn with_relay_stats(mut self, stats: Arc<RelayStats>) -> Self {
        self.relay_stats = Some(stats);
        self
    }
}

#[async_trait]
impl Platform for LinuxPlatform {
    fn describe(&self) -> SystemDescription {
        let release = OsRelease::read();
        SystemDescription {
            os: OsFamily::Linux,
            arch: self.arch,
            hostname: inventory::hostname(),
            os_version: release.pretty_name(),
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        let mut capabilities = vec![
            AgentCapability::Inventory,
            AgentCapability::Command,
            AgentCapability::Terminal,
            AgentCapability::Files,
        ];
        if self.downloader.is_some() {
            capabilities.push(AgentCapability::Packages);
        }
        capabilities
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        let arch = self.arch;
        tokio::task::spawn_blocking(move || inventory::collect(arch))
            .await
            .map_err(|error| PlatformError::internal(format!("collecte interrompue : {error}")))?
            .map_err(|error| PlatformError::internal(error.to_string()))
    }

    async fn run_command(
        &self,
        order: RunCommand,
        context: CommandContext,
    ) -> Result<CommandFinished, PlatformError> {
        let interpreter = match order.shell {
            Shell::Sh => Path::new("/bin/sh"),
            Shell::Bash => Path::new("/bin/bash"),
            Shell::PowerShell | Shell::Cmd => {
                return Err(PlatformError::new(
                    AgentErrorCode::Unsupported,
                    format!("interpréteur {:?} absent de l'agent Linux", order.shell),
                ));
            }
        };
        if order.context == ExecContext::LoggedOnUser {
            // Lot 9 : l'exécution dans la session de l'utilisateur connecté viendra avec l'agent
            // Linux complet. Le contexte reste explicite dans la réponse.
            let started_at = OffsetDateTime::now_utc();
            return Ok(context.output.finish(
                CommandStatus::Failed {
                    reason:
                        "exécution en tant qu'utilisateur connecté non prise en charge sous Linux"
                            .into(),
                },
                order.context,
                started_at,
                std::time::Duration::ZERO,
            ));
        }
        Ok(exec::unix::run_script(&order, interpreter, context).await)
    }

    async fn install_package(
        &self,
        order: PackageInstall,
        _outbox: Outbox,
    ) -> Result<PackageResult, PlatformError> {
        self.deploy(order).await
    }

    async fn file_transfer(
        &self,
        order: FileTransfer,
        context: ChannelContext,
    ) -> Result<FileTransferResult, PlatformError> {
        Ok(crate::files::run_transfer(order, context).await)
    }

    async fn files_request(
        &self,
        context: ExecContext,
        request: FilesRequest,
    ) -> Result<FilesResponse, PlatformError> {
        Ok(crate::files::handle_request(context, request).await)
    }

    async fn open_channel(
        &self,
        relay: RelayOpen,
        params: ChannelParams,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        let ChannelParams::Terminal(terminal) = params else {
            return Err(ChannelRefusal::Unsupported);
        };
        let shell = match terminal.shell {
            Shell::Sh => Path::new("/bin/sh"),
            Shell::Bash => Path::new("/bin/bash"),
            Shell::PowerShell | Shell::Cmd => return Err(ChannelRefusal::Unsupported),
        };
        if terminal.context == ExecContext::LoggedOnUser {
            // Lot 9 : comme pour les commandes, pas de session d'utilisateur sous Linux pour
            // l'instant ; le refus est explicite.
            return Err(ChannelRefusal::Failed {
                detail: "terminal en tant qu'utilisateur connecté non pris en charge sous Linux"
                    .into(),
            });
        }
        let process = crate::pty::spawn(shell, terminal.cols, terminal.rows).map_err(|error| {
            ChannelRefusal::Failed {
                detail: format!("lancement de {} impossible : {error}", shell.display()),
            }
        })?;
        tracing::info!(
            session_id = %relay.session_id,
            shell = %shell.display(),
            context = ?terminal.context,
            "terminal interactif lancé"
        );
        crate::relay::run_terminal(relay, context, process, self.relay_stats.as_deref()).await
    }
}

/// Échecs consécutifs de téléchargement sans progrès tolérés.
const DOWNLOAD_ATTEMPTS: u32 = 5;
/// Attente avant une nouvelle demande, multipliée par le rang de l'échec.
const DOWNLOAD_RETRY_DELAY: Duration = Duration::from_secs(2);

/// Télécharge, vérifie puis installe : le délai de l'ordre couvre les deux étapes.
async fn install_package(
    order: PackageInstall,
    kind: PackageKind,
    artifact: Artifact,
    downloader: Downloader,
    installer: Result<Installer, InstallerError>,
    cache_dir: &Path,
) -> PackageResult {
    let started_at = OffsetDateTime::now_utc();
    let start = Instant::now();
    let timeout = Duration::from_secs(u64::from(order.timeout_secs.max(1)));
    let result = |status: InstallStatus, exit_code: Option<i32>, log_tail: String| PackageResult {
        deployment_id: order.deployment_id,
        status,
        exit_code,
        started_at,
        duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
        log_tail,
        attempt: order.attempt,
    };

    let installer = match installer {
        Ok(installer) => installer,
        Err(error) => {
            return result(
                InstallStatus::Failed {
                    reason: error.to_string(),
                },
                None,
                String::new(),
            );
        }
    };
    let name = format!("{}.{}", order.deployment_id, kind.extension());
    let package = match tokio::time::timeout(
        timeout,
        fetch(&downloader, &artifact, cache_dir, &name),
    )
    .await
    {
        Err(_) => return result(InstallStatus::TimedOut, None, String::new()),
        Ok(Err(FetchError::Integrity(error))) => {
            tracing::warn!(deployment_id = %order.deployment_id, %error, "paquet refusé");
            return result(InstallStatus::IntegrityError, None, error.to_string());
        }
        Ok(Err(error)) => {
            return result(
                InstallStatus::Failed {
                    reason: error.to_string(),
                },
                None,
                String::new(),
            );
        }
        Ok(Ok(package)) => package,
    };

    let remaining = timeout.saturating_sub(start.elapsed());
    let args = order.args.clone();
    let success = order.success_exit_codes.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        let outcome = run_installer(
            &installer,
            package.path(),
            &args,
            &success,
            remaining,
            &CancelFlag::new(),
        );
        // Le fichier téléchargé est supprimé ici, après l'installation.
        drop(package);
        outcome
    })
    .await;
    match outcome {
        Ok(outcome) => result(outcome.status, outcome.exit_code, outcome.log_tail),
        Err(error) => result(
            InstallStatus::Failed {
                reason: format!("installation interrompue : {error}"),
            },
            None,
            String::new(),
        ),
    }
}

#[derive(Debug, thiserror::Error)]
enum FetchError {
    /// Taille ou empreinte différente de l'annonce : rien n'est exécuté.
    #[error(transparent)]
    Integrity(ArtifactError),
    #[error("paquet : {0}")]
    File(ArtifactError),
    #[error("téléchargement impossible : {0}")]
    Download(DownloadError),
}

fn artifact_error(error: ArtifactError) -> FetchError {
    if error.is_integrity() {
        FetchError::Integrity(error)
    } else {
        FetchError::File(error)
    }
}

/// Télécharge l'artefact dans le cache, avec reprise (`Range`) après une coupure, jusqu'à
/// [`DOWNLOAD_ATTEMPTS`] échecs consécutifs sans progrès ; puis vérifie taille et empreinte.
async fn fetch(
    downloader: &Downloader,
    artifact: &Artifact,
    cache_dir: &Path,
    name: &str,
) -> Result<VerifiedPackage, FetchError> {
    let mut file = ArtifactFile::create(cache_dir, name, artifact.size, artifact.sha256)
        .map_err(artifact_error)?;
    let mut failures = 0u32;
    loop {
        let before = file.written();
        let attempt = async {
            let mut download = downloader
                .open(&artifact.url, file.written())
                .await
                .map_err(FetchError::Download)?;
            if download.start() != file.written() {
                file.restart().map_err(artifact_error)?;
            }
            while let Some(chunk) = download.chunk().await.map_err(FetchError::Download)? {
                file.write(&chunk).map_err(artifact_error)?;
            }
            Ok::<(), FetchError>(())
        }
        .await;
        match attempt {
            Ok(()) => return file.finish().map_err(artifact_error),
            Err(FetchError::Download(error)) => {
                failures = if file.written() > before {
                    1
                } else {
                    failures + 1
                };
                if failures >= DOWNLOAD_ATTEMPTS {
                    return Err(FetchError::Download(error));
                }
                tracing::info!(%error, received = file.written(), "téléchargement coupé : reprise");
                tokio::time::sleep(DOWNLOAD_RETRY_DELAY * failures).await;
            }
            Err(other) => return Err(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config;

    #[test]
    fn les_emplacements_du_paquet_et_du_coeur_concordent() {
        assert_eq!(
            rmm_agent_linux::CONFIG_PATH,
            config::DEFAULT_CONFIG_PATH_UNIX
        );
        assert_eq!(rmm_agent_linux::STATE_DIR, config::DEFAULT_STATE_DIR_UNIX);
    }
}
