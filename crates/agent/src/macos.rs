//! Plateforme macOS : colle entre le cœur portable et la couche système `rmm-agent-macos`.
//!
//! - inventaire complet (lot 1) : `rmm_agent_macos::inventory` ;
//! - commandes `sh`/`bash` (lot 2) : moteur portable [`crate::exec::unix`], en root (`System`) ou
//!   dans la session de l'utilisateur de la console (`LoggedOnUser` : `launchctl asuser` puis
//!   `sudo -u`, voir `rmm_agent_macos::session`) ;
//! - terminal interactif (PTY) : [`crate::pty`] et la jambe agent du relais (en root) ;
//! - paquets `.pkg` (lot 5) : `rmm_agent_macos::package`.
//!
//! - bureau distant (lot 10, phase 2) : [`crate::macos_desktop`] (assistant dans la session de
//!   l'utilisateur, ScreenCaptureKit et CoreGraphics chargés à l'exécution, ADR 0019).
//!
//! Ce module ne compile que pour macOS : il est vérifié par `cargo clippy` dans la
//! chaîne de construction (`build/agent-macos/`), pas par `seve test` ; la logique testable est dans
//! `rmm-agent-macos`, testé sous Linux.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rmm_agent_macos::inventory::{self, command::SystemTools};
use rmm_agent_macos::package::{
    ArtifactError, ArtifactFile, CancelFlag, EXTENSION, Installer, VerifiedPackage, run_installer,
};
use rmm_agent_macos::session::{self, UserLaunch};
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
use crate::exec::{self, unix::Launcher};
use crate::platform::{
    ChannelContext, CommandContext, Platform, PlatformError, SystemDescription, current_arch,
};
use crate::relay::RelayStats;

/// Plateforme macOS.
#[derive(Debug)]
pub struct MacosPlatform {
    arch: Arch,
    relay_stats: Option<Arc<RelayStats>>,
    downloader: Option<Downloader>,
    cache_dir: PathBuf,
    installer: Installer,
}

impl MacosPlatform {
    /// Échoue si l'architecture n'est pas connue du protocole.
    pub fn new() -> Result<Self, PlatformError> {
        let arch = current_arch().ok_or_else(|| {
            PlatformError::unsupported(&format!("architecture {}", std::env::consts::ARCH))
        })?;
        Ok(Self {
            arch,
            relay_stats: None,
            downloader: None,
            cache_dir: PathBuf::from(rmm_agent_macos::PACKAGE_CACHE_DIR),
            installer: Installer::default(),
        })
    }

    /// Téléchargements épinglés vers le serveur : active l'installation de paquets `.pkg`.
    pub fn with_downloader(mut self, downloader: Downloader) -> Self {
        self.downloader = Some(downloader);
        self
    }

    /// Compte les trames envoyées par les jambes du relais (tests de multiplexage).
    pub fn with_relay_stats(mut self, stats: Arc<RelayStats>) -> Self {
        self.relay_stats = Some(stats);
        self
    }

    /// Exécute un ordre d'installation de paquet (corps de [`Platform::install_package`]).
    pub async fn deploy(&self, order: PackageInstall) -> Result<PackageResult, PlatformError> {
        let artifact = match &order.source {
            PackageSource::Pkg { artifact } => artifact.clone(),
            PackageSource::Msi { .. }
            | PackageSource::Exe { .. }
            | PackageSource::Winget { .. }
            | PackageSource::Deb { .. }
            | PackageSource::Rpm { .. } => {
                return Err(PlatformError::unsupported(
                    "paquet Windows ou Linux sur l'agent macOS (seul .pkg est pris en charge)",
                ));
            }
        };
        let downloader = self
            .downloader
            .clone()
            .ok_or_else(|| PlatformError::unsupported("installation de paquets"))?;
        Ok(install_package(
            order,
            artifact,
            downloader,
            self.installer.clone(),
            &self.cache_dir,
        )
        .await)
    }
}

/// Interpréteur d'un ordre : `sh` et `bash` du système (zsh n'est pas dans le protocole).
fn interpreter(shell: Shell) -> Option<&'static Path> {
    match shell {
        Shell::Sh => Some(Path::new("/bin/sh")),
        Shell::Bash => Some(Path::new("/bin/bash")),
        Shell::PowerShell | Shell::Cmd => None,
    }
}

#[async_trait]
impl Platform for MacosPlatform {
    fn describe(&self) -> SystemDescription {
        SystemDescription {
            os: OsFamily::Macos,
            arch: self.arch,
            hostname: inventory::hostname(),
            os_version: inventory::os_description(&SystemTools),
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        let mut capabilities = vec![
            AgentCapability::Inventory,
            AgentCapability::Command,
            AgentCapability::CommandParameters,
            AgentCapability::Terminal,
            AgentCapability::Files,
            AgentCapability::Desktop,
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
        let Some(interpreter) = interpreter(order.shell) else {
            return Err(PlatformError::new(
                AgentErrorCode::Unsupported,
                format!("interpréteur {:?} absent de l'agent macOS", order.shell),
            ));
        };
        if order.context == ExecContext::System {
            return Ok(exec::unix::run_script(&order, interpreter, context).await);
        }
        let user = tokio::task::spawn_blocking(session::console_user)
            .await
            .ok()
            .flatten();
        let Some(user) = user else {
            return Ok(context.output.finish(
                CommandStatus::Failed {
                    reason: "aucun utilisateur connecté à la console du Mac".into(),
                },
                order.context,
                OffsetDateTime::now_utc(),
                Duration::ZERO,
            ));
        };
        tracing::info!(job_id = %order.job_id, user = %user.name, "commande dans la session de la console");
        // `sudo` repart d'un environnement neuf : les paramètres le traversent par leur nom.
        let names: Vec<&str> = order.parameters.iter().map(|p| p.name.as_str()).collect();
        let launch = UserLaunch::new(&user, interpreter).preserving_env(&names);
        let launcher = Launcher {
            program: launch.program,
            args: launch.args,
            script_owner: Some((user.uid, user.gid)),
            run_as: None,
        };
        Ok(exec::unix::run_script_with(&order, &launcher, context).await)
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
        let terminal = match params {
            ChannelParams::Terminal(terminal) => terminal,
            ChannelParams::Desktop(desktop) => {
                return crate::macos_desktop::open_desktop(
                    relay,
                    desktop,
                    context,
                    self.relay_stats.as_deref(),
                )
                .await;
            }
            ChannelParams::Files => return Err(ChannelRefusal::Unsupported),
        };
        let Some(shell) = interpreter(terminal.shell) else {
            return Err(ChannelRefusal::Unsupported);
        };
        if terminal.context == ExecContext::LoggedOnUser {
            // Phase 1 : le terminal tourne en root. Dans la session de l'utilisateur, il faudrait
            // lancer le PTY par `launchctl asuser` : phase suivante, refus explicite d'ici là.
            return Err(ChannelRefusal::Failed {
                detail: "terminal en tant qu'utilisateur connecté non pris en charge sous macOS"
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
    artifact: Artifact,
    downloader: Downloader,
    installer: Installer,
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

    let name = format!("{}.{EXTENSION}", order.deployment_id);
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
