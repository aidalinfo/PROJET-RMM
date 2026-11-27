//! `rmm_agent::Platform` pour Windows : inventaire, exécution, journaux d'événements, terminal
//! interactif (pseudo-console ConPTY sur la jambe agent du relais), bureau distant (processus
//! assistant dans la session de la console, lot 4), paquets (MSI, EXE, winget) et correctifs
//! Windows (lot 5). Les transferts répondent « non pris en charge » pour l'instant ; la mise à jour
//! de l'agent est branchée sur l'agent lui-même (`rmm_agent::update`, voir `update.rs`).

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use rmm_agent::desktop::{CONTROL_QUEUE, DesktopStream, FRAME_QUEUE};
use rmm_agent::download::Downloader;
use rmm_agent::exec::OutputSink;
use rmm_agent::relay::{TerminalInput, TerminalProcess};
use rmm_agent::{
    ChannelContext, CommandContext, Outbox, Platform, PlatformError, SystemDescription,
};
use rmm_agent_windows::conpty::{self, PseudoTerminal};
use rmm_agent_windows::eventlog::{self, PageLimits};
use rmm_agent_windows::exec::{self, CancelFlag, ExecRequest, Interpreter};
use rmm_agent_windows::package::{self, WindowsSystem};
use rmm_agent_windows::{inventory, protocol, windows_update};
use rmm_protocol::command::{CommandFinished, RunCommand};
use rmm_protocol::desktop::DesktopControl;
use rmm_protocol::eventlog::{EventLogPage, EventLogQuery};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentErrorCode, AgentMessage, ChannelRefusal};
use rmm_protocol::package::{
    InstallUpdates, InstallUpdatesResult, PackageInstall, PackageResult, WindowsUpdate,
};
use rmm_protocol::relay::{ChannelParams, DesktopParams, RelayFrame, RelayOpen};
use time::OffsetDateTime;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// Pas de l'attente de la fin du shell (l'arrêt demandé est vu au plus tard après ce pas).
const TERMINAL_POLL: Duration = Duration::from_millis(100);
/// Taille des lectures de la pseudo-console.
const TERMINAL_CHUNK: usize = 8 * 1024;

/// Durée maximale d'une recherche de correctifs (elle interroge Windows Update ou WSUS).
const UPDATE_SEARCH_TIMEOUT: Duration = Duration::from_secs(15 * 60);

pub struct WindowsPlatform {
    arch: Arch,
    /// Téléchargements épinglés des paquets (même certificat que le canal de contrôle).
    downloader: Downloader,
}

impl WindowsPlatform {
    pub fn new(downloader: Downloader) -> Result<Self, PlatformError> {
        let arch = inventory::current_arch().ok_or_else(|| {
            PlatformError::unsupported(&format!("architecture {}", std::env::consts::ARCH))
        })?;
        Ok(Self { arch, downloader })
    }
}

fn internal(error: impl std::fmt::Display) -> PlatformError {
    PlatformError::internal(error.to_string())
}

/// Exécute une fonction bloquante sur le réservoir de fils de tokio.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, PlatformError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| PlatformError::internal(format!("tâche interrompue : {error}")))
}

#[async_trait]
impl Platform for WindowsPlatform {
    fn describe(&self) -> SystemDescription {
        let (hostname, os_version) = match inventory::describe() {
            Ok((hostname, os)) => (
                hostname,
                format!("{} {} ({})", os.name, os.version, os.build),
            ),
            Err(error) => {
                tracing::warn!(%error, "description du poste incomplète");
                (
                    inventory::hostname().unwrap_or_else(|_| "inconnu".to_owned()),
                    "Windows".to_owned(),
                )
            }
        };
        SystemDescription {
            os: OsFamily::Windows,
            arch: self.arch,
            hostname,
            os_version,
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        vec![
            AgentCapability::Inventory,
            AgentCapability::Command,
            AgentCapability::EventLog,
            AgentCapability::Terminal,
            AgentCapability::Desktop,
            AgentCapability::Packages,
            AgentCapability::WindowsUpdate,
        ]
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        blocking(inventory::collect).await?.map_err(internal)
    }

    async fn run_command(
        &self,
        order: RunCommand,
        context: CommandContext,
    ) -> Result<CommandFinished, PlatformError> {
        Interpreter::for_shell(order.shell)
            .map_err(|error| PlatformError::new(AgentErrorCode::Unsupported, error.to_string()))?;
        let CommandContext { output, cancel } = context;

        // Pont entre le jeton d'annulation (asynchrone) et le drapeau lu par le moteur bloquant.
        let flag = CancelFlag::new();
        let bridge = {
            let flag = flag.clone();
            tokio::spawn(async move {
                cancel.cancelled().await;
                flag.cancel();
            })
        };
        let exec_context = order.context;
        let (output, outcome) = blocking(move || {
            let mut output: OutputSink = output;
            let label = order.job_id.to_string();
            let request = ExecRequest {
                shell: order.shell,
                context: order.context,
                script: &order.script,
                timeout: std::time::Duration::from_secs(u64::from(order.timeout_secs)),
                label: &label,
            };
            let outcome = exec::run(&request, &flag, &mut |stream, bytes| {
                output.push(stream, bytes)
            });
            (output, outcome)
        })
        .await?;
        bridge.abort();
        Ok(output.finish(
            outcome.status,
            exec_context,
            outcome.started_at,
            outcome.duration,
        ))
    }

    async fn event_log_page(
        &self,
        query: EventLogQuery,
        max_page_size: u32,
    ) -> Result<EventLogPage, PlatformError> {
        let request = protocol::page_request(&query)
            .map_err(|error| PlatformError::new(error.code(), error.to_string()))?;
        let page_size = query.effective_page_size(max_page_size);
        let limits = PageLimits {
            max_page_size: page_size,
        };
        let page = blocking(move || eventlog::read_page(&request, &limits))
            .await?
            .map_err(|error| {
                PlatformError::new(protocol::eventlog_error_code(&error), error.to_string())
            })?;
        protocol::event_page(page, page_size)
            .map_err(|error| PlatformError::new(error.code(), error.to_string()))
    }

    async fn install_package(
        &self,
        order: PackageInstall,
        outbox: Outbox,
    ) -> Result<PackageResult, PlatformError> {
        package::validate(&order)
            .map_err(|error| PlatformError::new(error.code(), error.to_string()))?;
        let deployment_id = order.deployment_id;
        tracing::info!(%deployment_id, timeout_secs = order.timeout_secs, "installation de paquet reçue");
        // Arrêt de l'agent : la tâche est abandonnée, le garde lève le drapeau et le moteur termine
        // l'installeur et ses descendants.
        let cancel = CancelFlag::new();
        let _guard = CancelOnDrop(cancel.clone());
        let system = WindowsSystem::new(self.arch);
        let mut transport = PinnedTransport {
            runtime: tokio::runtime::Handle::current(),
            downloader: self.downloader.clone(),
        };
        let result = blocking(move || {
            package::install(&order, &system, &mut transport, &cancel, &mut |stage| {
                tracing::info!(%deployment_id, ?stage, "étape du déploiement");
                if let Err(error) = outbox.send(AgentMessage::PackageProgress {
                    deployment_id,
                    stage,
                }) {
                    tracing::debug!(%error, "avancement non transmis");
                }
            })
        })
        .await?
        .map_err(|error| PlatformError::new(error.code(), error.to_string()))?;
        tracing::info!(
            %deployment_id,
            status = ?result.status,
            exit_code = ?result.exit_code,
            "installation de paquet terminée"
        );
        Ok(result)
    }

    async fn list_windows_updates(&self) -> Result<Vec<WindowsUpdate>, PlatformError> {
        let updates = on_thread("wua-recherche", UPDATE_SEARCH_TIMEOUT, windows_update::list)
            .await
            .map_err(|failure| match failure {
                ThreadFailure::TimedOut => {
                    PlatformError::internal("recherche des correctifs : délai dépassé")
                }
                ThreadFailure::Lost(message) => PlatformError::internal(message),
            })?
            .map_err(internal)?;
        tracing::info!(count = updates.len(), "correctifs en attente listés");
        Ok(updates)
    }

    async fn install_windows_updates(
        &self,
        order: InstallUpdates,
        _outbox: Outbox,
    ) -> Result<InstallUpdatesResult, PlatformError> {
        if order.timeout_secs == 0 {
            return Err(PlatformError::new(
                AgentErrorCode::InvalidRequest,
                "délai d'installation nul",
            ));
        }
        let started_at = OffsetDateTime::now_utc();
        let start = std::time::Instant::now();
        let timeout = Duration::from_secs(u64::from(order.timeout_secs)).min(package::MAX_TIMEOUT);
        tracing::info!(
            deployment_id = %order.deployment_id,
            count = order.update_ids.len(),
            "installation de correctifs reçue"
        );
        let ids = order.update_ids.clone();
        let (results, reboot_required) = match on_thread("wua-installation", timeout, move || {
            windows_update::install(&ids)
        })
        .await
        {
            Ok(Ok(outcome)) => (outcome.results, outcome.reboot_required),
            Ok(Err(error)) => return Err(internal(error)),
            Err(ThreadFailure::TimedOut) => {
                tracing::warn!(
                    deployment_id = %order.deployment_id,
                    "délai dépassé : le service Windows Update poursuit l'installation en cours"
                );
                (windows_update::timed_out(&order.update_ids), false)
            }
            Err(ThreadFailure::Lost(message)) => return Err(PlatformError::internal(message)),
        };
        Ok(InstallUpdatesResult {
            deployment_id: order.deployment_id,
            results,
            reboot_required,
            started_at,
            duration_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
            attempt: order.attempt,
        })
    }

    async fn open_channel(
        &self,
        relay: RelayOpen,
        params: ChannelParams,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        let terminal = match params {
            ChannelParams::Terminal(terminal) => terminal,
            ChannelParams::Desktop(desktop) => return open_desktop(relay, desktop, context).await,
            ChannelParams::Files => return Err(ChannelRefusal::Unsupported),
        };
        if conpty::command(terminal.shell, r"C:\Windows\System32").is_err() {
            return Err(ChannelRefusal::Unsupported);
        }
        let (shell, exec_context) = (terminal.shell, terminal.context);
        let (cols, rows) = (terminal.cols, terminal.rows);
        let spawned = blocking(move || PseudoTerminal::spawn(shell, exec_context, cols, rows))
            .await
            .map_err(|error| ChannelRefusal::Failed {
                detail: error.to_string(),
            })?;
        let pty = spawned.map_err(|error| {
            if error.call == "WTSQueryUserToken" {
                ChannelRefusal::NoInteractiveSession
            } else {
                ChannelRefusal::Failed {
                    detail: error.to_string(),
                }
            }
        })?;
        tracing::info!(
            session_id = %relay.session_id,
            ?shell,
            context = ?exec_context,
            "terminal interactif lancé (ConPTY)"
        );
        let process = terminal_process(pty).map_err(|detail| ChannelRefusal::Failed { detail })?;
        rmm_agent::relay::run_terminal(relay, context, process, None).await
    }
}

/// Bureau distant : consentement et lancement de l'assistant (bloquants, sur un fil), puis relais des
/// trames entre ses tubes et la jambe agent. Ctrl+Alt+Suppr est envoyé par le service lui-même.
async fn open_desktop(
    relay: RelayOpen,
    params: DesktopParams,
    context: ChannelContext,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let host = blocking(move || rmm_agent_windows::desktop::open_host(session_id, &params))
        .await
        .map_err(|error| ChannelRefusal::Failed {
            detail: error.to_string(),
        })??;
    let host = Arc::new(host);
    let (frames_tx, frames) = mpsc::channel::<RelayFrame>(FRAME_QUEUE);
    let (controls, mut controls_rx) = mpsc::channel::<DesktopControl>(CONTROL_QUEUE);
    let stop = CancellationToken::new();

    let mut images = host
        .images
        .try_clone()
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("tube des images : {error}"),
        })?;
    std::thread::Builder::new()
        .name("bureau-images".into())
        .spawn(move || {
            loop {
                match rmm_agent_windows::desktop::pipe::read_frame(&mut images) {
                    Ok(Some(bytes)) => match RelayFrame::decode(&bytes) {
                        Ok(frame) => {
                            if frames_tx.blocking_send(frame).is_err() {
                                break;
                            }
                        }
                        Err(error) => tracing::debug!(%error, "trame de l'assistant illisible"),
                    },
                    Ok(None) => break,
                    Err(error) => {
                        tracing::info!(%error, "tube des images fermé");
                        break;
                    }
                }
            }
        })
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("fil des images : {error}"),
        })?;

    let mut pipe = host
        .controls
        .try_clone()
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("tube des contrôles : {error}"),
        })?;
    let sas = Arc::clone(&host);
    std::thread::Builder::new()
        .name("bureau-controles".into())
        .spawn(move || {
            while let Some(control) = controls_rx.blocking_recv() {
                if control == DesktopControl::SecureAttention {
                    sas.secure_attention();
                    continue;
                }
                let frame = RelayFrame::Control(control.to_json()).encode();
                if let Err(error) = rmm_agent_windows::desktop::pipe::write_frame(&mut pipe, &frame)
                {
                    tracing::info!(%error, "tube des contrôles fermé");
                    break;
                }
            }
        })
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("fil des contrôles : {error}"),
        })?;

    // Fin de session, quelle qu'en soit la cause : l'assistant est arrêté, ses tubes se ferment.
    let watcher = {
        let stop = stop.clone();
        let host = Arc::clone(&host);
        tokio::spawn(async move {
            stop.cancelled().await;
            host.stop();
        })
    };
    tracing::info!(%session_id, "bureau distant ouvert");
    let stream = DesktopStream {
        frames,
        controls,
        stop: stop.clone(),
    };
    let result = rmm_agent::desktop::run_desktop(relay, context, stream, None).await;
    stop.cancel();
    if let Err(error) = watcher.await {
        tracing::debug!(%error, "surveillance de la fin du bureau");
    }
    result
}

/// Branche la pseudo-console sur les canaux attendus par la jambe du relais : un fil lit la sortie,
/// un fil écrit l'entrée et redimensionne, un fil attend la fin du shell (ou l'ordre d'arrêt).
fn terminal_process(mut pty: PseudoTerminal) -> Result<TerminalProcess, String> {
    let mut reader = pty
        .take_output()
        .ok_or("sortie de la pseudo-console absente")?;
    let mut writer = pty
        .take_input()
        .ok_or("entrée de la pseudo-console absente")?;
    let pty = Arc::new(pty);
    let (output_tx, output) = mpsc::channel::<Vec<u8>>(64);
    let (input, mut input_rx) = mpsc::channel::<TerminalInput>(64);
    let (exit_tx, exit) = oneshot::channel();
    let kill = CancellationToken::new();

    std::thread::Builder::new()
        .name("conpty-lecture".into())
        .spawn(move || {
            let mut buffer = vec![0u8; TERMINAL_CHUNK];
            loop {
                match reader.read(&mut buffer) {
                    // Tube cassé : pseudo-console fermée.
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if output_tx.blocking_send(buffer[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        })
        .map_err(|error| format!("fil de lecture : {error}"))?;

    let resizer = Arc::clone(&pty);
    std::thread::Builder::new()
        .name("conpty-ecriture".into())
        .spawn(move || {
            while let Some(message) = input_rx.blocking_recv() {
                match message {
                    TerminalInput::Data(bytes) => {
                        if let Err(error) = writer.write_all(&bytes) {
                            tracing::debug!(%error, "écriture dans la pseudo-console impossible");
                            break;
                        }
                    }
                    TerminalInput::Resize { cols, rows } => {
                        if let Err(error) = resizer.resize(cols, rows) {
                            tracing::debug!(%error, "redimensionnement impossible");
                        }
                    }
                }
            }
        })
        .map_err(|error| format!("fil d'écriture : {error}"))?;

    let token = kill.clone();
    std::thread::Builder::new()
        .name("conpty-fin".into())
        .spawn(move || {
            let code = loop {
                if token.is_cancelled() {
                    pty.kill();
                }
                match pty.wait(TERMINAL_POLL) {
                    Ok(Some(code)) => break Some(code),
                    Ok(None) => continue,
                    Err(error) => {
                        tracing::warn!(%error, "fin du shell illisible");
                        pty.kill();
                        break None;
                    }
                }
            };
            // Descendants restants (objet de travail), puis la pseudo-console : la lecture voit la
            // fin de la sortie.
            pty.kill();
            pty.close();
            // Code Windows sur 32 bits (ex. 0xC000013A) : même motif binaire en `i32`.
            let code = code.map(|code| i32::from_ne_bytes(code.to_ne_bytes()));
            if exit_tx.send(code).is_err() {
                tracing::debug!("fin du shell sans destinataire");
            }
        })
        .map_err(|error| format!("fil d'attente : {error}"))?;

    Ok(TerminalProcess {
        output,
        input,
        exit,
        kill,
    })
}

/// Lève le drapeau d'annulation quand la tâche asynchrone est abandonnée (arrêt de l'agent).
struct CancelOnDrop(CancelFlag);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// [`package::Transport`] au-dessus du téléchargement épinglé de `rmm-agent`, appelé depuis le fil
/// bloquant de l'installation.
struct PinnedTransport {
    runtime: tokio::runtime::Handle,
    downloader: Downloader,
}

impl package::Transport for PinnedTransport {
    fn open(&mut self, url: &str, offset: u64) -> Result<package::Opened, String> {
        let download = self
            .runtime
            .block_on(self.downloader.open(url, offset))
            .map_err(|error| error.to_string())?;
        Ok(package::Opened {
            start: download.start(),
            body: Box::new(BlockingBody {
                runtime: self.runtime.clone(),
                download,
                pending: bytes::Bytes::new(),
            }),
        })
    }
}

/// Corps d'une réponse lu de façon bloquante.
struct BlockingBody {
    runtime: tokio::runtime::Handle,
    download: rmm_agent::download::Download,
    pending: bytes::Bytes,
}

impl Read for BlockingBody {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.pending.is_empty() {
            match self.runtime.block_on(self.download.chunk()) {
                Ok(Some(chunk)) => self.pending = chunk,
                Ok(None) => return Ok(0),
                Err(error) => return Err(std::io::Error::other(error.to_string())),
            }
        }
        let count = buffer.len().min(self.pending.len());
        buffer[..count].copy_from_slice(&self.pending.split_to(count));
        Ok(count)
    }
}

/// Échec d'une opération confiée à un fil dédié.
enum ThreadFailure {
    TimedOut,
    Lost(String),
}

/// Lance `work` sur un fil dédié **détaché** et attend sa fin au plus `timeout`. Au-delà, le fil
/// continue seul (un appel COM synchrone de Windows Update ne s'interrompt pas) : son résultat est
/// abandonné, et il ne retient pas l'arrêt de l'agent, contrairement à `spawn_blocking`.
async fn on_thread<T: Send + 'static>(
    name: &str,
    timeout: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ThreadFailure> {
    let (sender, receiver) = oneshot::channel();
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            if sender.send(work()).is_err() {
                tracing::debug!("résultat d'un fil dédié abandonné (délai dépassé)");
            }
        })
        .map_err(|error| ThreadFailure::Lost(format!("fil {name} : {error}")))?;
    match tokio::time::timeout(timeout, receiver).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(_)) => Err(ThreadFailure::Lost(format!("fil {name} interrompu"))),
        Err(_) => Err(ThreadFailure::TimedOut),
    }
}
