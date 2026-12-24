//! `rmm_agent::Platform` pour Windows : inventaire, exécution, journaux d'événements, terminal
//! interactif (pseudo-console ConPTY sur la jambe agent du relais), bureau distant (processus
//! assistant dans la session de la console, lot 4), paquets (MSI, EXE, winget) et correctifs
//! Windows (lot 5), fichiers (lot 6 : moteur portable `rmm_agent::files`, règles de chemins Windows
//! de `rmm_protocol::files::path`) ; la mise à jour de l'agent est branchée sur l'agent lui-même
//! (`rmm_agent::update`, voir `update.rs`).

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use rmm_agent::desktop::{CONTROL_QUEUE, DesktopStream, FRAME_QUEUE};
use rmm_agent::download::{Downloader, unless_cancelled};
use rmm_agent::exec::OutputSink;
use rmm_agent::relay::{TerminalInput, TerminalProcess};
use rmm_agent::{
    ChannelContext, CommandContext, Outbox, Platform, PlatformError, SystemDescription,
};
use rmm_agent_windows::conpty::{self, PseudoTerminal};
use rmm_agent_windows::desktop::DesktopHost;
use rmm_agent_windows::desktop::consent::{self, ConsentStep, Transition};
use rmm_agent_windows::eventlog::{self, PageLimits};
use rmm_agent_windows::exec::{self, CancelFlag, ExecRequest, Interpreter};
use rmm_agent_windows::package::{self, WindowsSystem};
use rmm_agent_windows::{inventory, protocol, windows_update};
use rmm_protocol::command::{CommandFinished, ExecContext, RunCommand};
use rmm_protocol::desktop::{ConsentState, DesktopControl};
use rmm_protocol::eventlog::{EventLogPage, EventLogQuery};
use rmm_protocol::files::{FileTransfer, FileTransferResult, FilesRequest, FilesResponse};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::ids::{DeploymentId, SessionId};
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
            AgentCapability::CommandParameters,
            AgentCapability::EventLog,
            AgentCapability::Terminal,
            AgentCapability::Desktop,
            AgentCapability::Packages,
            AgentCapability::WindowsUpdate,
            AgentCapability::Files,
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
                parameters: &order.parameters,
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
        cancelled: CancellationToken,
    ) -> Result<PackageResult, PlatformError> {
        package::validate(&order)
            .map_err(|error| PlatformError::new(error.code(), error.to_string()))?;
        let deployment_id = order.deployment_id;
        tracing::info!(%deployment_id, timeout_secs = order.timeout_secs, "installation de paquet reçue");
        // Annulation du déploiement ou arrêt de l'agent : le pont lève le drapeau lu par le moteur
        // bloquant, qui termine l'installeur et ses descendants. Le garde couvre une tâche
        // abandonnée.
        let cancel = CancelFlag::new();
        let _guard = CancelOnDrop(cancel.clone());
        let bridge = {
            let (flag, cancelled) = (cancel.clone(), cancelled.clone());
            tokio::spawn(async move {
                cancelled.cancelled().await;
                flag.cancel();
            })
        };
        let system = WindowsSystem::new(self.arch);
        let mut transport = PinnedTransport {
            runtime: tokio::runtime::Handle::current(),
            downloader: self.downloader.clone(),
            cancel: cancelled.clone(),
            flag: cancel.clone(),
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
        .await;
        bridge.abort();
        let result =
            result?.map_err(|error| PlatformError::new(error.code(), error.to_string()))?;
        tracing::info!(
            %deployment_id,
            status = ?result.status,
            exit_code = ?result.exit_code,
            "installation de paquet terminée"
        );
        Ok(result)
    }

    fn discard_interrupted_installs(&self, deployments: &[DeploymentId]) {
        package::discard_work_dirs(Path::new(rmm_agent_windows::DATA_DIR), deployments);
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

    async fn file_transfer(
        &self,
        order: FileTransfer,
        context: ChannelContext,
    ) -> Result<FileTransferResult, PlatformError> {
        let open_kept = rmm_agent_windows::files::open_sole;
        Ok(rmm_agent::files::run_transfer(order, context, open_kept).await)
    }

    async fn files_request(
        &self,
        context: ExecContext,
        request: FilesRequest,
    ) -> Result<FilesResponse, PlatformError> {
        Ok(rmm_agent::files::handle_request(context, request).await)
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

/// Pas de l'observation de la console pendant une session de bureau. Une interrogation courte
/// plutôt que la notification `SERVICE_CONTROL_SESSIONCHANGE` : le gestionnaire de contrôle du
/// service est loin des sessions de bureau (il faudrait la leur diffuser), la session 0 n'a pas de
/// fenêtre pour `WTSRegisterSessionNotification`, et deux appels WTS par pas et par session de
/// bureau ouverte ne coûtent rien. Au plus ce délai s'écoule entre l'ouverture de session d'un
/// utilisateur et la suspension des images et des entrées.
const CONSOLE_POLL: Duration = Duration::from_millis(250);

/// Bureau distant : consentement et lancement de l'assistant (bloquants, sur un fil), puis relais des
/// trames entre ses tubes et la jambe agent. Ctrl+Alt+Suppr est envoyé par le service lui-même. Un
/// fil surveille la console tant que la session dure (consentement redemandé, [`watch_console`]).
async fn open_desktop(
    relay: RelayOpen,
    params: DesktopParams,
    context: ChannelContext,
) -> Result<(), ChannelRefusal> {
    let session_id = relay.session_id;
    let watched = params.clone();
    let host = blocking(move || rmm_agent_windows::desktop::open_host(session_id, &params))
        .await
        .map_err(|error| ChannelRefusal::Failed {
            detail: error.to_string(),
        })??;
    let host = Arc::new(host);
    let (frames_tx, frames) = mpsc::channel::<RelayFrame>(FRAME_QUEUE);
    let (controls, mut controls_rx) = mpsc::channel::<DesktopControl>(CONTROL_QUEUE);
    let stop = CancellationToken::new();
    // Images et entrées suspendues pendant un consentement redemandé.
    let paused = Arc::new(AtomicBool::new(false));
    // Fin de session décidée par la surveillance de la console (refus de l'utilisateur…).
    let refusal: Arc<Mutex<Option<ChannelRefusal>>> = Arc::default();

    let mut images = host
        .images
        .try_clone()
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("tube des images : {error}"),
        })?;
    // La surveillance ne garde qu'une référence faible : la fin de l'assistant (tube des images
    // fermé) ferme toujours la file des trames, donc la session.
    let announcer = frames_tx.downgrade();
    // Réponse au technicien d'un Ctrl+Alt+Suppr impossible (fil des contrôles), en référence faible.
    let sas_announcer = frames_tx.downgrade();
    {
        let paused = Arc::clone(&paused);
        std::thread::Builder::new()
            .name("bureau-images".into())
            .spawn(move || {
                loop {
                    match rmm_agent_windows::desktop::pipe::read_frame(&mut images) {
                        // Suspendu : ni image, ni presse-papiers du poste ne partent.
                        Ok(Some(_)) if paused.load(Ordering::SeqCst) => {}
                        Ok(Some(bytes)) => match RelayFrame::decode(&bytes) {
                            Ok(frame) => {
                                if frames_tx.blocking_send(frame).is_err() {
                                    break;
                                }
                            }
                            Err(error) => {
                                tracing::debug!(%error, "trame de l'assistant illisible");
                            }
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
    }

    let pipe = host
        .controls
        .try_clone()
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("tube des contrôles : {error}"),
        })?;
    let pipe = Arc::new(Mutex::new(pipe));
    {
        let sas = Arc::clone(&host);
        let pipe = Arc::clone(&pipe);
        let paused = Arc::clone(&paused);
        std::thread::Builder::new()
            .name("bureau-controles".into())
            .spawn(move || {
                while let Some(control) = controls_rx.blocking_recv() {
                    let mut pipe = pipe.lock().unwrap_or_else(PoisonError::into_inner);
                    // Lu sous le verrou : la suspension prend ce verrou pour tout relâcher, aucune
                    // entrée acceptée avant elle ne peut passer après.
                    if paused.load(Ordering::SeqCst) {
                        continue;
                    }
                    if control == DesktopControl::SecureAttention {
                        if !sas.secure_attention() {
                            // `sas.dll` absente (Server Core) : le technicien le lit dans la console
                            // au lieu d'un bouton sans effet (issue #44).
                            announce_control(
                                &sas_announcer,
                                &DesktopControl::SecureAttentionUnavailable,
                            );
                        }
                        continue;
                    }
                    if let Err(error) = write_control(&mut pipe, &control) {
                        tracing::info!(%error, "tube des contrôles fermé");
                        break;
                    }
                }
            })
            .map_err(|error| ChannelRefusal::Failed {
                detail: format!("fil des contrôles : {error}"),
            })?;
    }

    {
        let watch = ConsoleWatch {
            session_id,
            params: watched,
            host: Arc::clone(&host),
            frames: announcer,
            pipe,
            paused,
            refusal: Arc::clone(&refusal),
            stop: stop.clone(),
        };
        std::thread::Builder::new()
            .name("bureau-console".into())
            .spawn(move || watch_console(&watch))
            .map_err(|error| ChannelRefusal::Failed {
                detail: format!("fil de surveillance de la console : {error}"),
            })?;
    }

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
    // Refus de l'utilisateur arrivé en cours de session : rapporté comme un refus de canal
    // (`ChannelRefused`, audité `channel.refused` par le serveur).
    let refused = refusal
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    match refused {
        Some(reason) => Err(reason),
        None => result,
    }
}

/// Envoie un contrôle au technicien par la file des trames (sans effet si la session est finie).
fn announce_control(frames: &mpsc::WeakSender<RelayFrame>, control: &DesktopControl) {
    let json = match control.to_json() {
        Ok(json) => json,
        Err(error) => {
            tracing::warn!(%error, "contrôle pour le technicien non encodé");
            return;
        }
    };
    let Some(frames) = frames.upgrade() else {
        return;
    };
    if frames.blocking_send(RelayFrame::Control(json)).is_err() {
        tracing::debug!("annonce au technicien non remise");
    }
}

/// Écrit un contrôle vers l'assistant.
fn write_control(pipe: &mut std::fs::File, control: &DesktopControl) -> std::io::Result<()> {
    let json = control.to_json().map_err(std::io::Error::other)?;
    let frame = RelayFrame::Control(json).encode();
    rmm_agent_windows::desktop::pipe::write_frame(pipe, &frame)
}

/// Ce que la surveillance de la console partage avec la session de bureau.
struct ConsoleWatch {
    session_id: SessionId,
    params: DesktopParams,
    host: Arc<DesktopHost>,
    /// Trames vers le relais (annonces au technicien), en référence faible.
    frames: mpsc::WeakSender<RelayFrame>,
    /// Tube des contrôles vers l'assistant, partagé avec le fil des contrôles.
    pipe: Arc<Mutex<std::fs::File>>,
    paused: Arc<AtomicBool>,
    refusal: Arc<Mutex<Option<ChannelRefusal>>>,
    stop: CancellationToken,
}

impl ConsoleWatch {
    /// Envoie une trame au relais (sans effet si la session est finie).
    fn announce(&self, frame: RelayFrame) {
        let Some(frames) = self.frames.upgrade() else {
            return;
        };
        if frames.blocking_send(frame).is_err() {
            tracing::debug!(session_id = %self.session_id, "annonce au technicien non remise");
        }
    }

    fn announce_consent(&self, state: ConsentState) {
        match (DesktopControl::Consent { state }).to_json() {
            Ok(json) => self.announce(RelayFrame::Control(json)),
            Err(error) => {
                tracing::warn!(session_id = %self.session_id, %error, "consentement non encodé");
            }
        }
    }

    /// Sous le verrou du tube : change la suspension, puis envoie `control` à l'assistant.
    fn set_paused(&self, paused: bool, control: &DesktopControl) {
        let mut pipe = self.pipe.lock().unwrap_or_else(PoisonError::into_inner);
        self.paused.store(paused, Ordering::SeqCst);
        if let Err(error) = write_control(&mut pipe, control) {
            tracing::debug!(%error, "contrôle de suspension non remis à l'assistant");
        }
    }

    /// Suspend images et entrées ; rien ne reste enfoncé sur le poste.
    fn suspend(&self) {
        self.set_paused(true, &DesktopControl::ReleaseAll);
    }

    /// Reprend, avec une image clé pour les spectateurs.
    fn resume(&self) {
        self.set_paused(false, &DesktopControl::RequestKeyframe);
    }

    /// Ferme la session : raison au technicien, refus rapporté au serveur, assistant arrêté.
    fn close(&self, reason: ChannelRefusal) {
        let text = match &reason {
            ChannelRefusal::ConsentDenied => "consentement refusé par l'utilisateur du poste",
            ChannelRefusal::ConsentTimeout => "pas de réponse de l'utilisateur du poste",
            ChannelRefusal::NoInteractiveSession => "la console du poste a changé de session",
            ChannelRefusal::WaylandSession
            | ChannelRefusal::Unsupported
            | ChannelRefusal::DisplayUnavailable { .. }
            | ChannelRefusal::Failed { .. } => {
                "consentement de l'utilisateur du poste impossible à obtenir"
            }
        };
        tracing::warn!(session_id = %self.session_id, ?reason, "bureau distant fermé : {text}");
        *self.refusal.lock().unwrap_or_else(PoisonError::into_inner) = Some(reason);
        self.paused.store(true, Ordering::SeqCst);
        self.announce(RelayFrame::Close(text.to_owned()));
        self.host.stop();
    }
}

/// Surveille la console tant que la session dure (consentement redemandé, S9) : un utilisateur qui
/// ouvre sa session pendant une prise en main commencée sans personne est consulté selon le mode du
/// groupe ([`consent::watch`]) ; refus, silence ou changement de session ferment le bureau.
fn watch_console(watch: &ConsoleWatch) {
    let (mode, operator) = (watch.params.consent, watch.params.operator_name.as_str());
    let mut baseline = watch.host.consented;
    loop {
        std::thread::sleep(CONSOLE_POLL);
        if watch.stop.is_cancelled() {
            return;
        }
        let now = rmm_agent_windows::desktop::console_now();
        match consent::watch(mode, operator, baseline, now) {
            Transition::Keep => {}
            Transition::Rebase => baseline = now,
            Transition::Close(reason) => return watch.close(reason),
            Transition::Reconsent(step) => {
                let Some(console) = now.session else {
                    continue;
                };
                tracing::info!(
                    session_id = %watch.session_id,
                    console,
                    "utilisateur connecté pendant la prise en main : consentement redemandé"
                );
                watch.suspend();
                let asking = matches!(step, ConsentStep::Ask { .. });
                if asking {
                    watch.announce_consent(ConsentState::Asking);
                }
                if let Err(reason) = rmm_agent_windows::desktop::apply_consent(console, &step) {
                    return watch.close(reason);
                }
                if watch.stop.is_cancelled() {
                    return;
                }
                baseline = now;
                watch.resume();
                watch.announce_consent(if asking {
                    ConsentState::Granted
                } else {
                    ConsentState::Notified
                });
            }
        }
    }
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
    cancel: CancellationToken,
    flag: CancelFlag,
}

/// Attend `future` ou l'annulation : un serveur muet ne retient pas l'arrêt jusqu'au délai de lecture.
/// Le téléchargement relit ensuite `flag`, levé ici, et s'arrête.
async fn until_cancelled<T, E: std::fmt::Display>(
    cancel: &CancellationToken,
    flag: &CancelFlag,
    future: impl Future<Output = Result<T, E>>,
) -> Result<T, String> {
    match unless_cancelled(cancel, future).await {
        Some(result) => result.map_err(|error| error.to_string()),
        None => {
            flag.cancel();
            Err("annulé".into())
        }
    }
}

impl package::Transport for PinnedTransport {
    fn open(&mut self, url: &str, offset: u64) -> Result<package::Opened, String> {
        let download = self.runtime.block_on(until_cancelled(
            &self.cancel,
            &self.flag,
            self.downloader.open(url, offset),
        ))?;
        Ok(package::Opened {
            start: download.start(),
            body: Box::new(BlockingBody {
                runtime: self.runtime.clone(),
                download,
                cancel: self.cancel.clone(),
                flag: self.flag.clone(),
                pending: bytes::Bytes::new(),
            }),
        })
    }
}

/// Corps d'une réponse lu de façon bloquante.
struct BlockingBody {
    runtime: tokio::runtime::Handle,
    download: rmm_agent::download::Download,
    cancel: CancellationToken,
    flag: CancelFlag,
    pending: bytes::Bytes,
}

impl Read for BlockingBody {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.pending.is_empty() {
            let chunk = until_cancelled(&self.cancel, &self.flag, self.download.chunk());
            match self.runtime.block_on(chunk) {
                Ok(Some(chunk)) => self.pending = chunk,
                Ok(None) => return Ok(0),
                Err(error) => return Err(std::io::Error::other(error)),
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
