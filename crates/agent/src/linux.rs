//! Plateforme Linux : colle entre le cœur portable et la couche système `rmm-agent-linux`.
//!
//! - inventaire complet (lot 1) : `rmm_agent_linux::inventory` ;
//! - commandes `sh`/`bash` (lot 2) : moteur portable [`crate::exec::unix`], en root (`System`) ou
//!   sous le compte de l'utilisateur de la console avec l'environnement de sa session
//!   (`LoggedOnUser` : `rmm_agent_linux::session`, changement d'identité par [`RunAs`]) ;
//! - terminal interactif (PTY) : [`crate::pty`] et la jambe agent du relais, dans les deux
//!   contextes ;
//! - bureau distant des sessions X11 et Wayland (GNOME, KDE Plasma) : [`crate::linux_desktop`] ;
//! - paquets `.deb` et `.rpm` (lot 5) : `rmm_agent_linux::package`.
//!
//! Les tests de bout en bout du cœur, de la passerelle et du serveur utilisent cette plateforme
//! (`LinuxPlatform::new()`), avec de vraies données du système.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rmm_agent_linux::inventory;
use rmm_agent_linux::os_release::OsRelease;
use rmm_agent_linux::package::{
    ArtifactError, ArtifactFile, Installer, InstallerError, PackageKind, VerifiedPackage,
    run_installer,
};
use rmm_agent_linux::session::{self, SessionPaths, UserContext};
use rmm_protocol::command::{CommandFinished, CommandStatus, ExecContext, RunCommand, Shell};
use rmm_protocol::files::{FileTransfer, FileTransferResult, FilesRequest, FilesResponse};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::ids::DeploymentId;
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentErrorCode, AgentMessage, ChannelRefusal, PackageStage};
use rmm_protocol::package::{
    Artifact, CANCELLED_BEFORE_LAUNCH, InstallStatus, PackageInstall, PackageResult, PackageSource,
};
use rmm_protocol::relay::{ChannelParams, RelayOpen};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;

use crate::dispatch::Outbox;
use crate::download::{DownloadError, Downloader};
use crate::exec::{
    self,
    unix::{Launcher, RunAs},
};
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
    sessions: SessionPaths,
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
            sessions: SessionPaths::system(),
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
    /// `cancel` l'arrête jusqu'au lancement de l'installeur ; ensuite l'installation se termine, et
    /// `outbox` reçoit [`PackageStage::StopTooLate`].
    pub async fn deploy(
        &self,
        order: PackageInstall,
        outbox: Outbox,
        cancel: CancellationToken,
    ) -> Result<PackageResult, PlatformError> {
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
            Cancellation { cancel, outbox },
        )
        .await)
    }

    /// Compte les trames envoyées par les jambes du relais (tests de multiplexage).
    pub fn with_relay_stats(mut self, stats: Arc<RelayStats>) -> Self {
        self.relay_stats = Some(stats);
        self
    }

    /// Où lire les sessions de logind et les processus (défaut : `/run/systemd`, `/proc`,
    /// `/run/user`).
    pub fn with_session_paths(mut self, paths: SessionPaths) -> Self {
        self.sessions = paths;
        self
    }

    /// Utilisateur connecté à la console et son contexte ; l'erreur est le motif lisible du refus.
    async fn logged_on_user(&self) -> Result<UserContext, String> {
        let paths = self.sessions.clone();
        let user = tokio::task::spawn_blocking(move || session::logged_on_user(&paths))
            .await
            .map_err(|error| format!("lecture des sessions interrompue : {error}"))?
            .map_err(|error| error.to_string())?;
        user.ok_or_else(|| NO_CONSOLE_USER.to_owned())
    }
}

/// Motif du refus quand personne n'a de session sur la console du poste.
pub const NO_CONSOLE_USER: &str = "aucun utilisateur connecté à la console du poste (session \
     locale active de systemd-logind) : choisir le contexte SYSTEM";

/// Identité et environnement de lancement pour l'utilisateur de `user`.
pub(crate) fn run_as(user: &UserContext) -> RunAs {
    RunAs {
        uid: user.account.uid,
        gid: user.account.gid,
        groups: user.groups.clone(),
        env: user
            .env
            .iter()
            .map(|(key, value)| (OsString::from(key), OsString::from(value)))
            .collect(),
        cwd: user.cwd.clone(),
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
            AgentCapability::CommandParameters,
            AgentCapability::Terminal,
            AgentCapability::Files,
            // Sessions X11 et Wayland GNOME / KDE Plasma ; une session Wayland d'un autre
            // compositeur est refusée à l'ouverture (`wayland_session`).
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
        if order.context == ExecContext::System {
            return Ok(exec::unix::run_script(&order, interpreter, context).await);
        }
        // Contexte `LoggedOnUser` : sous le compte de l'utilisateur de la console, avec
        // l'environnement de sa session ; personne → refus, jamais de repli sur root.
        let user = match self.logged_on_user().await {
            Ok(user) => user,
            Err(reason) => {
                return Ok(context.output.finish(
                    CommandStatus::Failed { reason },
                    order.context,
                    OffsetDateTime::now_utc(),
                    Duration::ZERO,
                ));
            }
        };
        tracing::info!(
            job_id = %order.job_id,
            user = %user.account.name,
            session = %user.session.id,
            "commande dans la session de l'utilisateur connecté"
        );
        let launcher = Launcher::as_user(interpreter, run_as(&user));
        Ok(exec::unix::run_script_with(&order, &launcher, context).await)
    }

    async fn install_package(
        &self,
        order: PackageInstall,
        outbox: Outbox,
        cancel: CancellationToken,
    ) -> Result<PackageResult, PlatformError> {
        self.deploy(order, outbox, cancel).await
    }

    async fn file_transfer(
        &self,
        order: FileTransfer,
        context: ChannelContext,
    ) -> Result<FileTransferResult, PlatformError> {
        Ok(crate::files::run_transfer(order, context, crate::files::open_sole).await)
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
                return crate::linux_desktop::open_desktop(
                    relay,
                    desktop,
                    context,
                    self.sessions.clone(),
                    crate::linux_desktop::current_binary(),
                    run_as,
                    self.relay_stats.as_deref(),
                )
                .await;
            }
            ChannelParams::Files => return Err(ChannelRefusal::Unsupported),
        };
        let shell = match terminal.shell {
            Shell::Sh => Path::new("/bin/sh"),
            Shell::Bash => Path::new("/bin/bash"),
            Shell::PowerShell | Shell::Cmd => return Err(ChannelRefusal::Unsupported),
        };
        let user = match terminal.context {
            ExecContext::System => None,
            ExecContext::LoggedOnUser => match self.logged_on_user().await {
                Ok(user) => Some(user),
                Err(reason) => {
                    tracing::info!(session_id = %relay.session_id, %reason, "terminal refusé");
                    return Err(ChannelRefusal::NoInteractiveSession);
                }
            },
        };
        let identity = user.as_ref().map(run_as);
        let process = crate::pty::spawn_as(shell, terminal.cols, terminal.rows, identity.as_ref())
            .map_err(|error| ChannelRefusal::Failed {
                detail: format!("lancement de {} impossible : {error}", shell.display()),
            })?;
        tracing::info!(
            session_id = %relay.session_id,
            shell = %shell.display(),
            context = ?terminal.context,
            user = user.as_ref().map_or("root", |user| user.account.name.as_str()),
            "terminal interactif lancé"
        );
        crate::relay::run_terminal(relay, context, process, self.relay_stats.as_deref()).await
    }
}

/// Échecs consécutifs de téléchargement sans progrès tolérés.
const DOWNLOAD_ATTEMPTS: u32 = 5;
/// Attente avant une nouvelle demande, multipliée par le rang de l'échec.
const DOWNLOAD_RETRY_DELAY: Duration = Duration::from_secs(2);

/// Annulation d'une installation : possible jusqu'au lancement de l'installeur (ADR 0039).
struct Cancellation {
    cancel: CancellationToken,
    outbox: Outbox,
}

impl Cancellation {
    /// L'installeur tourne déjà : dit au serveur que l'installation se termine.
    fn too_late(&self, deployment_id: DeploymentId) {
        tracing::info!(%deployment_id, "annulation trop tardive : l'installation se termine");
        let message = AgentMessage::PackageProgress {
            deployment_id,
            stage: PackageStage::StopTooLate,
        };
        if let Err(error) = self.outbox.send(message) {
            tracing::debug!(%error, "annulation tardive non signalée");
        }
    }
}

/// Télécharge, vérifie puis installe : le délai de l'ordre couvre les deux étapes.
async fn install_package(
    order: PackageInstall,
    kind: PackageKind,
    artifact: Artifact,
    downloader: Downloader,
    installer: Result<Installer, InstallerError>,
    cache_dir: &Path,
    cancellation: Cancellation,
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
    let fetched = tokio::select! {
        biased;
        () = cancellation.cancel.cancelled() => {
            return result(
                InstallStatus::Cancelled {
                    detail: CANCELLED_BEFORE_LAUNCH.into(),
                },
                None,
                String::new(),
            );
        }
        fetched = tokio::time::timeout(
            timeout,
            fetch(&downloader, &artifact, cache_dir, &name),
        ) => fetched,
    };
    let package = match fetched {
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
    let mut installation = tokio::task::spawn_blocking(move || {
        let outcome = run_installer(&installer, package.path(), &args, &success, remaining);
        // Le fichier téléchargé est supprimé ici, après l'installation.
        drop(package);
        outcome
    });
    let outcome = tokio::select! {
        outcome = &mut installation => outcome,
        () = cancellation.cancel.cancelled() => {
            cancellation.too_late(order.deployment_id);
            installation.await
        }
    };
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
    use rmm_agent_linux::session::SessionPaths;
    use rmm_protocol::command::{CommandStatus, ExecContext, RunCommand, Shell};
    use rmm_protocol::handshake::AgentCapability;
    use rmm_protocol::ids::JobId;
    use rmm_protocol::messages::{AgentMessage, ChannelRefusal};
    use tokio_util::sync::CancellationToken;

    use super::{LinuxPlatform, NO_CONSOLE_USER};
    use crate::config;
    use crate::exec::OutputSink;
    use crate::platform::{CommandContext, Platform};

    fn current_uid() -> u32 {
        // SAFETY : `getuid` n'a pas de précondition.
        unsafe { libc::getuid() }
    }

    /// État de logind factice : la session `2` (X11, `DISPLAY=:5`) du compte qui fait tourner les
    /// tests est active sur `seat0` ; un processus de la session porte `XAUTHORITY`.
    fn fake_logind(active: bool) -> (tempfile::TempDir, SessionPaths) {
        let dir = tempfile::tempdir().expect("répertoire");
        let root = dir.path();
        let uid = current_uid();
        let user = rmm_agent_linux::session::account(uid).expect("compte courant");
        for sub in ["systemd/seats", "systemd/sessions", "proc/77", "user"] {
            std::fs::create_dir_all(root.join(sub)).expect("arborescence");
        }
        let seat = if active { "ACTIVE=2\n" } else { "IS_SEAT0=1\n" };
        std::fs::write(root.join("systemd/seats/seat0"), seat).expect("siège");
        std::fs::write(
            root.join("systemd/sessions/2"),
            format!(
                "UID={uid}\nUSER={}\nSTATE=active\nREMOTE=0\nTYPE=x11\nCLASS=user\n\
                 SCOPE=session-2.scope\nDISPLAY=:5\n",
                user.name
            ),
        )
        .expect("session");
        std::fs::write(
            root.join("proc/77/cgroup"),
            "0::/user.slice/user-1000.slice/session-2.scope\n",
        )
        .expect("cgroup");
        std::fs::write(
            root.join("proc/77/environ"),
            b"DISPLAY=:5\0XAUTHORITY=/tmp/xauth-test\0LD_PRELOAD=/tmp/x.so\0",
        )
        .expect("environ");
        let paths = SessionPaths {
            logind: root.join("systemd"),
            proc: root.join("proc"),
            runtime: root.join("user"),
        };
        (dir, paths)
    }

    async fn run_as_logged_on_user(
        platform: &LinuxPlatform,
        script: &str,
    ) -> (CommandStatus, ExecContext, String) {
        let order = RunCommand {
            job_id: JobId::new_random(),
            shell: Shell::Sh,
            context: ExecContext::LoggedOnUser,
            script: script.into(),
            timeout_secs: 30,
            max_output_bytes: 64 * 1024,
            parameters: Vec::new(),
        };
        let (outbox, mut messages) = crate::Outbox::channel();
        let context = CommandContext {
            output: OutputSink::new(outbox, order.job_id, order.max_output_bytes),
            cancel: CancellationToken::new(),
        };
        let finished = platform
            .run_command(order, context)
            .await
            .expect("ordre recevable");
        let mut text = String::new();
        while let Ok(message) = messages.try_recv() {
            if let AgentMessage::CommandOutput(chunk) = message {
                text.push_str(&chunk.data);
            }
        }
        (finished.status, finished.context, text)
    }

    #[tokio::test]
    async fn une_commande_utilisateur_tourne_dans_la_session_de_la_console() {
        let (_dir, paths) = fake_logind(true);
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_session_paths(paths);
        let (status, context, text) = run_as_logged_on_user(
            &platform,
            "echo \"uid=$(id -u) type=$XDG_SESSION_TYPE display=$DISPLAY \
             xauth=$XAUTHORITY preload=${LD_PRELOAD-aucun} log=${RUST_LOG-aucun} \
             user=$USER home=$HOME pwd=$(pwd)\"",
        )
        .await;
        assert_eq!(status, CommandStatus::Completed { exit_code: 0 }, "{text}");
        assert_eq!(context, ExecContext::LoggedOnUser);
        let uid = current_uid();
        let account = rmm_agent_linux::session::account(uid).expect("compte");
        let cwd = rmm_agent_linux::session::working_dir(&account)
            .display()
            .to_string();
        assert_eq!(
            text.trim_end(),
            format!(
                "uid={uid} type=x11 display=:5 xauth=/tmp/xauth-test preload=aucun log=aucun \
                 user={} home={} pwd={cwd}",
                account.name,
                account.home.display()
            )
        );
    }

    #[tokio::test]
    async fn sans_utilisateur_a_la_console_la_commande_est_refusee() {
        let (_dir, paths) = fake_logind(false);
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_session_paths(paths);
        let (status, context, text) = run_as_logged_on_user(&platform, "echo jamais").await;
        assert_eq!(
            status,
            CommandStatus::Failed {
                reason: NO_CONSOLE_USER.into()
            }
        );
        assert_eq!(context, ExecContext::LoggedOnUser);
        assert!(text.is_empty(), "rien n'a tourné : {text}");
    }

    /// Ouvre un bureau sur la plateforme ; le refus arrive avant tout contact avec le relais.
    async fn open_desktop(platform: &LinuxPlatform) -> Result<(), ChannelRefusal> {
        use rmm_protocol::ids::SessionId;
        use rmm_protocol::relay::{
            ChannelKind, ChannelParams, ConsentMode, DesktopParams, RelayOpen,
        };
        let relay = RelayOpen {
            session_id: SessionId::new_random(),
            kind: ChannelKind::Desktop,
            url: "wss://relais.invalid/agent".into(),
            token: "jeton".into(),
        };
        let (outbox, _messages) = crate::Outbox::channel();
        let context = crate::platform::ChannelContext {
            connector: crate::tls::PinnedConnector::new([0; 32], std::time::Duration::from_secs(1))
                .expect("connecteur"),
            cancel: CancellationToken::new(),
            outbox,
            origin: crate::CloseOrigin::default(),
        };
        let params = ChannelParams::Desktop(DesktopParams {
            consent: ConsentMode::None,
            operator_name: "Alice".into(),
            view_only: false,
        });
        platform.open_channel(relay, params, context).await
    }

    #[tokio::test]
    async fn le_bureau_d_une_session_wayland_d_un_autre_compositeur_est_refuse_explicitement() {
        // Environnement factice sans `XDG_CURRENT_DESKTOP` : ni GNOME ni KDE Plasma.
        let (dir, paths) = fake_logind(true);
        let session = dir.path().join("systemd/sessions/2");
        let text = std::fs::read_to_string(&session).expect("session");
        std::fs::write(&session, text.replace("TYPE=x11", "TYPE=wayland")).expect("session");
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_session_paths(paths);
        assert!(platform.capabilities().contains(&AgentCapability::Desktop));
        assert!(
            platform
                .capabilities()
                .contains(&AgentCapability::CommandParameters)
        );
        assert_eq!(
            open_desktop(&platform).await,
            Err(ChannelRefusal::WaylandSession)
        );
    }

    #[tokio::test]
    async fn un_assistant_de_bureau_en_echec_donne_un_refus_type_avant_le_relais() {
        use rmm_protocol::ids::SessionId;
        use rmm_protocol::messages::DisplayFailure;
        use rmm_protocol::relay::{ChannelKind, ConsentMode, DesktopParams, RelayOpen};
        let (_dir, paths) = fake_logind(true);
        let relay = RelayOpen {
            session_id: SessionId::new_random(),
            kind: ChannelKind::Desktop,
            url: "wss://relais.invalid/agent".into(),
            token: "jeton".into(),
        };
        let (outbox, _messages) = crate::Outbox::channel();
        let context = crate::platform::ChannelContext {
            connector: crate::tls::PinnedConnector::new([0; 32], std::time::Duration::from_secs(1))
                .expect("connecteur"),
            cancel: CancellationToken::new(),
            outbox,
            origin: crate::CloseOrigin::default(),
        };
        let params = DesktopParams {
            consent: ConsentMode::None,
            operator_name: "Alice".into(),
            view_only: false,
        };
        // « /bin/cat desktop-helper » : fichier absent, sortie en erreur sans compte rendu, comme
        // un assistant qui meurt au démarrage. Le refus arrive sans contact avec le relais.
        let result = crate::linux_desktop::open_desktop(
            relay,
            params,
            context,
            paths,
            std::path::PathBuf::from("/bin/cat"),
            super::run_as,
            None,
        )
        .await;
        let Err(ChannelRefusal::DisplayUnavailable { cause, detail }) = result else {
            panic!("affichage indisponible attendu : {result:?}");
        };
        assert_eq!(cause, DisplayFailure::HelperExited);
        assert!(detail.contains("code de sortie 1"), "{detail}");
    }

    #[tokio::test]
    async fn sans_utilisateur_ou_en_console_texte_pas_de_bureau() {
        let (_dir, paths) = fake_logind(false);
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_session_paths(paths);
        assert_eq!(
            open_desktop(&platform).await,
            Err(ChannelRefusal::NoInteractiveSession)
        );

        let (dir, paths) = fake_logind(true);
        let session = dir.path().join("systemd/sessions/2");
        let text = std::fs::read_to_string(&session).expect("session");
        std::fs::write(&session, text.replace("TYPE=x11", "TYPE=tty")).expect("session");
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_session_paths(paths);
        assert_eq!(
            open_desktop(&platform).await,
            Err(ChannelRefusal::NoInteractiveSession)
        );
    }

    #[tokio::test]
    async fn sans_logind_la_commande_est_refusee_avec_la_raison() {
        let dir = tempfile::tempdir().expect("répertoire");
        let platform = LinuxPlatform::new()
            .expect("plateforme")
            .with_session_paths(SessionPaths {
                logind: dir.path().join("absent"),
                proc: dir.path().join("proc"),
                runtime: dir.path().join("user"),
            });
        let (status, _, _) = run_as_logged_on_user(&platform, "echo jamais").await;
        let CommandStatus::Failed { reason } = status else {
            panic!("refus attendu : {status:?}");
        };
        assert!(reason.contains("systemd-logind"), "{reason}");
    }

    #[test]
    fn les_emplacements_du_paquet_et_du_coeur_concordent() {
        assert_eq!(
            rmm_agent_linux::CONFIG_PATH,
            config::DEFAULT_CONFIG_PATH_UNIX
        );
        assert_eq!(rmm_agent_linux::STATE_DIR, config::DEFAULT_STATE_DIR_UNIX);
    }
}
