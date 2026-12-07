//! Plateforme Android de l'agent : ce que le cœur (`rmm-agent`) appelle, au-dessus de l'application
//! Java (`crate::host::Host`) et de l'état partagé avec le pont JNI ([`Shared`]).
//!
//! Capacités annoncées : inventaire réduit, bureau distant (prise en main accompagnée), mise à
//! jour de l'application et demande d'aide de l'utilisateur ([`crate::help`]). Ni commandes, ni
//! terminal, ni fichiers, ni paquets, ni journaux (ADR 0020) : ces ordres reçoivent « non pris en
//! charge » du cœur.
//!
//! Déroulé d'une prise en main ([`AndroidPlatform::desktop`]) :
//!
//! 1. la demande est affichée (écran 3c), **quel que soit le mode de consentement du groupe** ; sans
//!    réponse en [`ASK_TIMEOUT`], refus `consent_timeout` ; refus de l'utilisateur, `consent_denied` ;
//! 2. accordée, Java ouvre le dialogue système de capture (3d) ; refusé, `consent_denied` ; sans
//!    capture en [`CAPTURE_TIMEOUT`] (déverrouillage compris), `consent_timeout`. **Rien n'est
//!    capturé avant ces deux accords** ;
//! 3. la jambe du relais s'ouvre ([`rmm_agent::desktop::run_desktop`]) : images par la chaîne de
//!    `rmm-desktop` (tuiles JPEG) sur un fil dédié, entrées du technicien converties en gestes
//!    ([`crate::gesture`]) et refusées en vue seule ou pendant une pause de l'utilisateur ;
//! 4. fin par le technicien, par l'utilisateur (bulle, notification : motif « fermée par
//!    l'utilisateur du poste »), par Android (partage arrêté) ou **au verrouillage du téléphone**
//!    ([`Shared::screen_locked`], ADR 0020) : dès ce signal, plus aucun geste ni aucune image.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use rmm_agent::desktop::{CONTROL_QUEUE, DesktopStream, FRAME_QUEUE, run_desktop};
use rmm_agent::download::Downloader;
use rmm_agent::platform::current_arch;
use rmm_agent::tls::PinnedConnector;
use rmm_agent::update::fetch::download_verified;
use rmm_agent::{ChannelContext, CloseOrigin, Outbox, Platform, PlatformError, SystemDescription};
use rmm_desktop::DesktopError;
use rmm_desktop::jpeg::JpegTiles;
use rmm_desktop::pipeline::Pipeline;
use rmm_protocol::desktop::{DesktopControl, Numbered};
use rmm_protocol::handshake::{AgentCapability, Arch, OsFamily};
use rmm_protocol::inventory::Inventory;
use rmm_protocol::messages::{AgentErrorCode, AgentMessage, ChannelRefusal};
use rmm_protocol::relay::{ChannelParams, DesktopParams, RelayFrame, RelayOpen};
use rmm_protocol::update::{AgentUpdate, UpdateState, UpdateStatus};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::capture::{FrameSlot, SlotSource, cpu_meter};
use crate::device::DeviceInfo;
use crate::gesture::GestureBuilder;
use crate::help::HelpLink;
use crate::host::{EndReason, Host, HostEvent};
use crate::session::{Answer, Busy, Outcome, Phase, SessionMachine};
use crate::update::{INSTALL_WAIT, InstallOutcome, Installs, apk_path, check_order};

/// Délai de réponse à l'écran de demande (3c) : au-delà, refus automatique.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(30);
/// Délai entre l'accord et le début de la capture (déverrouillage, dialogue système).
pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(120);
/// Attente maximale de la chaîne de capture entre deux pas (réactivité aux contrôles).
const PIPELINE_IDLE: Duration = Duration::from_millis(20);
/// Nom affiché quand le serveur n'envoie pas le nom du technicien.
const DEFAULT_OPERATOR: &str = "Technicien";

/// Ce que Java signale pendant l'établissement d'une session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Answered(Outcome),
    CaptureStarted,
    CaptureRefused,
}

/// Session ouverte sur le relais.
#[derive(Debug)]
struct Live {
    request: u64,
    /// File des trames vers le relais (pour `control_paused`).
    frames: mpsc::Sender<RelayFrame>,
    /// Arrête la capture et la jambe du relais.
    stop: CancellationToken,
    /// Jeton du canal : l'annuler ferme la session comme un `CloseChannel`.
    cancel: CancellationToken,
    origin: CloseOrigin,
    /// Android a arrêté le partage d'écran.
    capture_lost: Arc<AtomicBool>,
    /// Le téléphone a été verrouillé.
    screen_locked: Arc<AtomicBool>,
}

impl Live {
    /// Coupe la session parce que le téléphone est verrouillé.
    fn end_locked(&self) {
        self.screen_locked.store(true, Ordering::SeqCst);
        self.stop.cancel();
    }
}

impl Live {
    /// Signale au navigateur si le contrôle est possible (`control_available`).
    fn announce_control(&self, available: bool) {
        match (DesktopControl::ControlAvailable { available }).to_json() {
            Ok(json) => {
                if self.frames.try_send(RelayFrame::Control(json)).is_err() {
                    tracing::warn!("file vers le relais pleine : état du contrôle non signalé");
                }
            }
            Err(error) => tracing::warn!(%error, "état du contrôle non encodé"),
        }
    }
}

#[derive(Debug, Default)]
struct Hub {
    machine: SessionMachine,
    signals: Option<(u64, mpsc::UnboundedSender<Signal>)>,
    live: Option<Live>,
}

impl Hub {
    fn signal(&self, signal: Signal) {
        if let Some((_, tx)) = &self.signals
            && tx.send(signal).is_err()
        {
            tracing::debug!("signal de session sans destinataire");
        }
    }
}

/// État partagé entre le cœur de l'agent et les appels JNI venus de Java.
pub struct Shared {
    pub frames: Arc<FrameSlot>,
    device: Arc<Mutex<DeviceInfo>>,
    hub: Mutex<Hub>,
    pub installs: Installs,
    /// File d'envoi et liaison de l'agent, pour la demande d'aide de l'utilisateur.
    pub help: HelpLink,
    /// Service d'accessibilité actif : sans lui, les entrées du technicien sont sans effet.
    control_available: AtomicBool,
    host: Arc<dyn Host>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn new(host: Arc<dyn Host>, device: Arc<Mutex<DeviceInfo>>) -> Self {
        Self {
            frames: Arc::new(FrameSlot::new()),
            device,
            hub: Mutex::new(Hub::default()),
            installs: Installs::default(),
            help: HelpLink::default(),
            control_available: AtomicBool::new(true),
            host,
        }
    }

    pub fn host(&self) -> &Arc<dyn Host> {
        &self.host
    }

    pub fn device(&self) -> DeviceInfo {
        lock(&self.device).clone()
    }

    /// Étape de la session en cours.
    pub fn phase(&self) -> Phase {
        lock(&self.hub).machine.phase()
    }

    pub fn input_allowed(&self) -> bool {
        lock(&self.hub).machine.input_allowed()
    }

    fn begin(&self, view_only: bool, signals: mpsc::UnboundedSender<Signal>) -> Result<u64, Busy> {
        let mut hub = lock(&self.hub);
        let request = hub.machine.request(view_only)?;
        hub.signals = Some((request, signals));
        Ok(request)
    }

    fn go_live(&self, live: Live) {
        let mut hub = lock(&self.hub);
        // Contrôle demandé mais impossible : le navigateur le dit dès l'ouverture.
        if !hub.machine.view_only() && !self.control_available() {
            live.announce_control(false);
        }
        // Verrouillé entre le début de la capture et l'ouverture de la session.
        if hub.machine.locked() {
            live.end_locked();
        }
        hub.live = Some(live);
    }

    /// Service d'accessibilité actif (dernier état signalé par Java).
    pub fn control_available(&self) -> bool {
        self.control_available.load(Ordering::SeqCst)
    }

    /// Rappelle au navigateur que le contrôle est impossible (spectateur arrivé en cours de
    /// session) ; rien si le contrôle est possible ou la session en vue seule.
    fn remind_control_unavailable(&self) {
        let hub = lock(&self.hub);
        if let Some(live) = &hub.live
            && !hub.machine.view_only()
            && !self.control_available()
        {
            live.announce_control(false);
        }
    }

    /// Fin de la session `request`, quelle qu'en soit l'issue.
    fn finish(&self, request: u64) {
        let mut hub = lock(&self.hub);
        hub.machine.end(request);
        if hub.signals.as_ref().is_some_and(|(r, _)| *r == request) {
            hub.signals = None;
        }
        if hub
            .live
            .as_ref()
            .is_some_and(|live| live.request == request)
        {
            hub.live = None;
        }
    }

    // ------------------------------------------------------------ appels venus de Java

    /// Réponse de l'utilisateur à l'écran de demande.
    pub fn answer(&self, request: u64, answer: Answer) {
        let mut hub = lock(&self.hub);
        let outcome = hub.machine.answer(request, answer);
        if outcome != Outcome::Ignored {
            hub.signal(Signal::Answered(outcome));
        }
    }

    /// La capture a démarré (ou a changé de taille : rotation) à `width × height`.
    pub fn capture_started(&self, width: u32, height: u32) {
        self.frames.reset(width, height);
        let mut hub = lock(&self.hub);
        if hub.machine.capture_started() {
            hub.signal(Signal::CaptureStarted);
        }
    }

    /// L'utilisateur a refusé le dialogue système de capture.
    pub fn capture_refused(&self) {
        let hub = lock(&self.hub);
        if matches!(hub.machine.phase(), Phase::Starting { .. }) {
            hub.signal(Signal::CaptureRefused);
        }
    }

    /// Android a arrêté la capture (icône de diffusion, projection révoquée…).
    pub fn capture_stopped(&self) {
        let hub = lock(&self.hub);
        match (&hub.live, hub.machine.phase()) {
            (Some(live), _) => {
                live.capture_lost.store(true, Ordering::SeqCst);
                live.stop.cancel();
            }
            (None, Phase::Starting { .. }) => hub.signal(Signal::CaptureRefused),
            _ => {}
        }
    }

    /// Le téléphone vient d'être verrouillé (ou son écran éteint) : la session ouverte est coupée.
    /// Les entrées sont refusées dès cet appel ; la capture et la jambe du relais s'arrêtent.
    /// Avant la capture, rien ne change : l'écran 3c fait lui-même déverrouiller.
    pub fn screen_locked(&self) {
        let mut hub = lock(&self.hub);
        let Some(request) = hub.machine.lock_screen() else {
            return;
        };
        tracing::info!(request, "téléphone verrouillé : prise en main coupée");
        if let Some(live) = &hub.live {
            live.end_locked();
        }
    }

    /// Pause ou reprise du contrôle par l'utilisateur (bulle).
    pub fn set_paused(&self, paused: bool) {
        let mut hub = lock(&self.hub);
        let Some(paused) = hub.machine.set_paused(paused) else {
            return;
        };
        if let Some(live) = &hub.live {
            match (DesktopControl::ControlPaused { paused }).to_json() {
                Ok(json) => {
                    if live.frames.try_send(RelayFrame::Control(json)).is_err() {
                        tracing::warn!("file vers le relais pleine : pause non signalée");
                    }
                }
                Err(error) => tracing::warn!(%error, "pause non encodée"),
            }
        }
        drop(hub);
        self.host.send(HostEvent::Paused { paused });
    }

    /// L'utilisateur arrête la session (bulle, notification).
    pub fn end_by_user(&self) {
        let hub = lock(&self.hub);
        if let Some(live) = &hub.live {
            live.origin.set_by_user();
            live.cancel.cancel();
            live.stop.cancel();
        }
    }

    /// Le service d'accessibilité vient d'être activé ou désactivé : le navigateur d'une session
    /// avec la main en est prévenu (bandeau, boutons).
    pub fn set_control_available(&self, available: bool) {
        let before = self.control_available.swap(available, Ordering::SeqCst);
        if before == available {
            return;
        }
        tracing::info!(available, "service d'accessibilité");
        let hub = lock(&self.hub);
        if let Some(live) = &hub.live
            && !hub.machine.view_only()
        {
            live.announce_control(available);
        }
    }

    /// Nouvelle description du téléphone.
    pub fn set_device(&self, info: DeviceInfo) {
        *lock(&self.device) = info;
    }

    /// Résultat de l'installation d'une mise à jour.
    pub fn install_result(&self, version: &str, outcome: InstallOutcome) {
        if !self.installs.resolve(version, outcome) {
            tracing::debug!(%version, "résultat d'installation sans mise à jour en attente");
        }
    }
}

/// Libère la session à la sortie de [`AndroidPlatform::desktop`], quelle qu'elle soit.
struct SessionGuard<'a> {
    shared: &'a Shared,
    request: u64,
}

impl Drop for SessionGuard<'_> {
    fn drop(&mut self) {
        self.shared.finish(self.request);
    }
}

/// Issue d'une attente de signal.
#[derive(Debug, PartialEq, Eq)]
enum Waited {
    Signal(Signal),
    Timeout,
    /// Le serveur a fermé la session (ou l'agent s'arrête).
    Cancelled,
}

async fn wait_signal(
    signals: &mut mpsc::UnboundedReceiver<Signal>,
    within: Duration,
    cancel: &CancellationToken,
) -> Waited {
    tokio::select! {
        () = cancel.cancelled() => Waited::Cancelled,
        received = tokio::time::timeout(within, signals.recv()) => match received {
            Ok(Some(signal)) => Waited::Signal(signal),
            Ok(None) => Waited::Cancelled,
            Err(_) => Waited::Timeout,
        },
    }
}

/// Motif du refus d'une mise à jour poussée à la version Google Play.
pub const STORE_MANAGED: &str = "application mise à jour par Google Play, pas par la console";

/// La plateforme Android.
pub struct AndroidPlatform {
    shared: Arc<Shared>,
    downloader: Downloader,
    cache_dir: PathBuf,
    version: String,
    /// Mises à jour par la console (voie « serveur »). Faux dans la version Google Play : le Play
    /// Store met l'application à jour, l'agent n'annonce pas `SelfUpdate` et refuse `UpdateAgent`
    /// (ADR 0020, 03/12/2026).
    self_update: bool,
}

impl AndroidPlatform {
    /// `connector` : même certificat épinglé que le canal de contrôle (téléchargement de l'APK).
    /// Version Google Play : sans mise à jour par la console.
    #[must_use]
    pub fn without_self_update(mut self) -> Self {
        self.self_update = false;
        self
    }

    pub fn new(
        shared: Arc<Shared>,
        connector: PinnedConnector,
        server_url: &str,
        cache_dir: PathBuf,
        version: &str,
    ) -> Self {
        Self {
            shared,
            downloader: Downloader::new(connector, server_url),
            cache_dir,
            version: version.to_owned(),
            self_update: true,
        }
    }

    fn host(&self) -> &Arc<dyn Host> {
        self.shared.host()
    }

    /// Prise en main : demande, consentements, puis session sur le relais.
    async fn desktop(
        &self,
        relay: RelayOpen,
        params: DesktopParams,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        let (tx, mut signals) = mpsc::unbounded_channel();
        let request =
            self.shared
                .begin(params.view_only, tx)
                .map_err(|busy| ChannelRefusal::Failed {
                    detail: busy.to_string(),
                })?;
        let _guard = SessionGuard {
            shared: &self.shared,
            request,
        };
        let operator = match params.operator_name.trim() {
            "" => DEFAULT_OPERATOR.to_owned(),
            name => name.to_owned(),
        };
        tracing::info!(session_id = %relay.session_id, request, view_only = params.view_only, "prise en main demandée");
        self.host().send(HostEvent::SessionRequest {
            request,
            operator,
            view_only: params.view_only,
            timeout_secs: ASK_TIMEOUT.as_secs(),
        });

        let view_only = match wait_signal(&mut signals, ASK_TIMEOUT, &context.cancel).await {
            Waited::Signal(Signal::Answered(Outcome::Accepted { view_only })) => view_only,
            Waited::Signal(_) => {
                tracing::info!(request, "prise en main refusée par l'utilisateur");
                return Err(ChannelRefusal::ConsentDenied);
            }
            Waited::Timeout => {
                tracing::info!(request, "prise en main sans réponse : refus automatique");
                self.host().send(HostEvent::SessionCancelled { request });
                return Err(ChannelRefusal::ConsentTimeout);
            }
            Waited::Cancelled => {
                self.host().send(HostEvent::SessionCancelled { request });
                return Ok(());
            }
        };
        loop {
            match wait_signal(&mut signals, CAPTURE_TIMEOUT, &context.cancel).await {
                Waited::Signal(Signal::CaptureStarted) => break,
                Waited::Signal(Signal::CaptureRefused) => {
                    tracing::info!(request, "partage d'écran refusé par l'utilisateur");
                    return Err(ChannelRefusal::ConsentDenied);
                }
                Waited::Signal(Signal::Answered(_)) => {}
                Waited::Timeout => {
                    self.host().send(HostEvent::SessionCancelled { request });
                    return Err(ChannelRefusal::ConsentTimeout);
                }
                Waited::Cancelled => {
                    self.host().send(HostEvent::SessionCancelled { request });
                    return Ok(());
                }
            }
        }
        self.live(relay, request, view_only, context).await
    }

    /// Session ouverte : capture, contrôles et jambe du relais.
    async fn live(
        &self,
        relay: RelayOpen,
        request: u64,
        view_only: bool,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        let (frames_tx, frames_rx) = mpsc::channel(FRAME_QUEUE);
        let (controls_tx, controls_rx) = mpsc::channel(CONTROL_QUEUE);
        let stop = CancellationToken::new();
        let capture_lost = Arc::new(AtomicBool::new(false));
        let screen_locked = Arc::new(AtomicBool::new(false));
        let origin = context.origin.clone();
        let input_seq = Arc::new(AtomicU32::new(0));
        let (pipe_tx, pipe_rx) = std::sync::mpsc::channel();

        spawn_pipeline(
            Arc::clone(&self.shared.frames),
            frames_tx.clone(),
            pipe_rx,
            stop.clone(),
            Arc::clone(&input_seq),
        )
        .map_err(|error| ChannelRefusal::Failed {
            detail: format!("fil de capture : {error}"),
        })?;
        self.shared.go_live(Live {
            request,
            frames: frames_tx,
            stop: stop.clone(),
            cancel: context.cancel.clone(),
            origin: origin.clone(),
            capture_lost: Arc::clone(&capture_lost),
            screen_locked: Arc::clone(&screen_locked),
        });
        tracing::info!(session_id = %relay.session_id, request, view_only, "prise en main ouverte");
        self.host()
            .send(HostEvent::SessionStarted { request, view_only });

        let controls = tokio::spawn(route_controls(
            controls_rx,
            pipe_tx,
            Arc::clone(&self.shared),
            input_seq,
            stop.clone(),
        ));
        let stream = DesktopStream {
            frames: frames_rx,
            controls: controls_tx,
            stop: stop.clone(),
        };
        let result = run_desktop(relay, context, stream, None).await;
        stop.cancel();
        if let Err(error) = controls.await {
            tracing::warn!(%error, "fil des contrôles interrompu");
        }
        let reason = if origin.by_user() {
            EndReason::User
        } else if screen_locked.load(Ordering::SeqCst) {
            EndReason::Locked
        } else if capture_lost.load(Ordering::SeqCst) {
            EndReason::Capture
        } else {
            EndReason::Technician
        };
        tracing::info!(request, ?reason, "prise en main terminée");
        self.host()
            .send(HostEvent::SessionEnded { request, reason });
        result
    }

    /// Mise à jour de l'application (voir [`crate::update`]).
    async fn install_update(
        &self,
        order: AgentUpdate,
        outbox: &Outbox,
    ) -> Result<(), PlatformError> {
        let version = order.version.clone();
        if let Err(reason) = check_order(&order, &self.version) {
            tracing::warn!(%version, %reason, "mise à jour refusée");
            report(outbox, &version, UpdateState::Rejected { reason });
            return Ok(());
        }
        report(outbox, &version, UpdateState::Downloading);
        let path = apk_path(&self.cache_dir, &version);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(|error| {
                PlatformError::internal(format!("cache de l'application : {error}"))
            })?;
        }
        if let Err(error) = download_verified(&self.downloader, &order.artifact, &path).await {
            remove_quietly(&path).await;
            if error.is_integrity() {
                tracing::warn!(%version, %error, "APK refusé");
                report(
                    outbox,
                    &version,
                    UpdateState::Rejected {
                        reason: error.to_string(),
                    },
                );
                return Ok(());
            }
            return Err(PlatformError::internal(error.to_string()));
        }
        tracing::info!(%version, "APK vérifié (taille et SHA-256)");
        report(outbox, &version, UpdateState::Verified);
        let outcome = self.shared.installs.expect(&version);
        self.host().send(HostEvent::Install {
            version: version.clone(),
            path: path.to_string_lossy().into_owned(),
        });
        report(outbox, &version, UpdateState::AwaitingUser);
        match tokio::time::timeout(INSTALL_WAIT, outcome).await {
            Ok(Ok(outcome)) => {
                tracing::info!(%version, ?outcome, "installation non faite");
                remove_quietly(&path).await;
                report(
                    outbox,
                    &version,
                    UpdateState::Rejected {
                        reason: outcome.reason(),
                    },
                );
            }
            Ok(Err(_)) => tracing::debug!(%version, "attente de l'installation abandonnée"),
            Err(_) => tracing::info!(%version, "pas de réponse de l'utilisateur à l'installation"),
        }
        Ok(())
    }
}

fn report(outbox: &Outbox, version: &str, state: UpdateState) {
    let status = UpdateStatus {
        version: version.to_owned(),
        state,
    };
    if outbox.send(AgentMessage::UpdateStatus(status)).is_err() {
        tracing::debug!("file d'envoi fermée : état de mise à jour perdu");
    }
}

async fn remove_quietly(path: &std::path::Path) {
    match tokio::fs::remove_file(path).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => tracing::warn!(%error, "APK non supprimé du cache"),
    }
}

fn arch() -> Arch {
    current_arch().unwrap_or(Arch::Aarch64)
}

#[async_trait]
impl Platform for AndroidPlatform {
    fn describe(&self) -> SystemDescription {
        let device = self.shared.device();
        SystemDescription {
            os: OsFamily::Android,
            arch: arch(),
            hostname: device.hostname(),
            os_version: device.os_version(),
        }
    }

    fn capabilities(&self) -> Vec<AgentCapability> {
        let mut capabilities = vec![AgentCapability::Inventory, AgentCapability::Desktop];
        if self.self_update {
            capabilities.push(AgentCapability::SelfUpdate);
        }
        capabilities.push(AgentCapability::HelpRequest);
        capabilities
    }

    async fn inventory(&self) -> Result<Inventory, PlatformError> {
        Ok(self.shared.device().inventory(arch()))
    }

    async fn open_channel(
        &self,
        relay: RelayOpen,
        params: ChannelParams,
        context: ChannelContext,
    ) -> Result<(), ChannelRefusal> {
        match params {
            ChannelParams::Desktop(params) => self.desktop(relay, params, context).await,
            ChannelParams::Terminal(_) | ChannelParams::Files => Err(ChannelRefusal::Unsupported),
        }
    }

    async fn update_agent(&self, order: AgentUpdate, outbox: Outbox) -> Result<(), PlatformError> {
        if !self.self_update {
            // Un serveur qui ignorerait l'absence de `SelfUpdate` : refus net, rien n'est téléchargé.
            tracing::warn!(version = %order.version, "mise à jour par la console refusée (Google Play)");
            report(
                &outbox,
                &order.version,
                UpdateState::Rejected {
                    reason: STORE_MANAGED.to_owned(),
                },
            );
            return Ok(());
        }
        let Some(_slot) = self.shared.installs.begin() else {
            return Err(PlatformError::new(
                AgentErrorCode::Busy,
                "une mise à jour de l'application est déjà en cours",
            ));
        };
        self.install_update(order, &outbox).await
    }
}

/// Numéro d'une entrée (`input_seq`), s'il y en a un.
fn input_seq_of(control: &DesktopControl) -> Option<u32> {
    let mut control = control.clone();
    match control.seq_mut() {
        Some((Numbered::Input, seq)) => Some(*seq),
        _ => None,
    }
}

/// Contrôles des spectateurs : ceux de la capture vont à la chaîne, les entrées deviennent des
/// gestes (si la main est donnée et hors pause), les messages du technicien vont à la bulle, et la
/// demande d'activation de l'accessibilité à l'application.
async fn route_controls(
    mut controls: mpsc::Receiver<DesktopControl>,
    pipeline: std::sync::mpsc::Sender<DesktopControl>,
    shared: Arc<Shared>,
    input_seq: Arc<AtomicU32>,
    stop: CancellationToken,
) {
    let mut builder = GestureBuilder::new();
    loop {
        let control = tokio::select! {
            () = stop.cancelled() => break,
            control = controls.recv() => match control {
                Some(control) => control,
                None => break,
            },
        };
        match control {
            DesktopControl::RequestKeyframe => {
                // Spectateur qui arrive : il apprend aussi que le contrôle manque.
                shared.remind_control_unavailable();
                if pipeline.send(control).is_err() {
                    break;
                }
            }
            DesktopControl::Ping { .. }
            | DesktopControl::Quality { .. }
            | DesktopControl::SelectScreen { .. } => {
                if pipeline.send(control).is_err() {
                    break;
                }
            }
            DesktopControl::OperatorMessage { text } => {
                shared.host().send(HostEvent::OperatorMessage { text });
            }
            DesktopControl::RequestAccessibility => {
                shared.host().send(HostEvent::AccessibilityRequested);
            }
            other => {
                let (width, height) = shared.frames.size();
                let image = (width & !1, height & !1);
                if !shared.input_allowed() {
                    // Vue seule ou pause : rien n'est appliqué, et un trait commencé est abandonné.
                    builder.handle(&DesktopControl::ReleaseAll, image, Instant::now());
                    continue;
                }
                if let Some(action) = builder.handle(&other, image, Instant::now()) {
                    shared.host().send(HostEvent::from_action(action));
                }
                if let Some(seq) = input_seq_of(&other) {
                    input_seq.store(seq, Ordering::SeqCst);
                }
            }
        }
    }
}

/// Fil de capture : la chaîne de `rmm-desktop` sur l'écran du téléphone, jusqu'à `stop`.
fn spawn_pipeline(
    slot: Arc<FrameSlot>,
    frames: mpsc::Sender<RelayFrame>,
    controls: std::sync::mpsc::Receiver<DesktopControl>,
    stop: CancellationToken,
    input_seq: Arc<AtomicU32>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("rmm-capture".to_owned())
        .spawn(move || run_pipeline(slot, frames, controls, stop, input_seq))
        .map(|_| ())
}

fn run_pipeline(
    slot: Arc<FrameSlot>,
    frames: mpsc::Sender<RelayFrame>,
    controls: std::sync::mpsc::Receiver<DesktopControl>,
    stop: CancellationToken,
    input_seq: Arc<AtomicU32>,
) {
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};

    let mut pipeline = match Pipeline::<DesktopError>::new(
        Box::new(SlotSource::new(slot)),
        vec![Box::new(JpegTiles::new())],
        cpu_meter(),
        input_seq,
        Instant::now(),
    ) {
        Ok(pipeline) => pipeline,
        Err(error) => {
            tracing::warn!(%error, "chaîne de capture impossible");
            stop.cancel();
            return;
        }
    };
    // Rien ne part après l'arrêt (verrouillage, fin de session), même au milieu d'un pas.
    let mut sink = |frame: RelayFrame| !stop.is_cancelled() && frames.try_send(frame).is_ok();
    while !stop.is_cancelled() {
        loop {
            match controls.try_recv() {
                Ok(control) => {
                    if let Some(frame) = pipeline.handle(&control) {
                        sink(frame);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if let Err(error) = pipeline.step(Instant::now(), &mut sink) {
            tracing::warn!(%error, "capture arrêtée");
            stop.cancel();
            return;
        }
        let wait = pipeline
            .wait(Instant::now())
            .clamp(Duration::from_millis(1), PIPELINE_IDLE);
        match controls.recv_timeout(wait) {
            Ok(control) => {
                if let Some(frame) = pipeline.handle(&control) {
                    sink(frame);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::desktop::{MobileAction, MouseButton};

    use super::*;

    #[derive(Default)]
    struct FakeHost {
        events: Mutex<Vec<HostEvent>>,
    }

    impl Host for FakeHost {
        fn send(&self, event: HostEvent) {
            lock(&self.events).push(event);
        }
    }

    impl FakeHost {
        fn take(&self) -> Vec<HostEvent> {
            std::mem::take(&mut *lock(&self.events))
        }
    }

    fn shared() -> (Arc<Shared>, Arc<FakeHost>) {
        let host = Arc::new(FakeHost::default());
        let shared = Arc::new(Shared::new(
            Arc::clone(&host) as Arc<dyn Host>,
            Arc::new(Mutex::new(DeviceInfo::default())),
        ));
        (shared, host)
    }

    /// Session ouverte (accordée, capture démarrée) ; rend le numéro de la demande.
    fn open(shared: &Shared, answer: Answer) -> u64 {
        let (tx, _rx) = mpsc::unbounded_channel();
        let request = shared.begin(false, tx).expect("demande");
        shared.answer(request, answer);
        shared.capture_started(540, 1200);
        request
    }

    #[tokio::test]
    async fn les_signaux_de_java_suivent_la_demande() {
        let (shared, _host) = shared();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let request = shared.begin(false, tx).expect("demande");
        let (busy_tx, _busy_rx) = mpsc::unbounded_channel();
        assert_eq!(shared.begin(false, busy_tx), Err(Busy));
        let cancel = CancellationToken::new();

        shared.answer(request + 1, Answer::Allow); // réponse périmée
        shared.capture_refused(); // rien n'attend de capture
        shared.answer(request, Answer::ViewOnly);
        assert_eq!(
            wait_signal(&mut rx, Duration::from_secs(1), &cancel).await,
            Waited::Signal(Signal::Answered(Outcome::Accepted { view_only: true }))
        );
        shared.capture_started(540, 1200);
        assert_eq!(
            wait_signal(&mut rx, Duration::from_secs(1), &cancel).await,
            Waited::Signal(Signal::CaptureStarted)
        );
        assert_eq!(shared.frames.size(), (540, 1200));
        assert!(!shared.input_allowed(), "vue seule");
        shared.finish(request);
        assert_eq!(shared.phase(), Phase::Idle);
    }

    #[tokio::test(start_paused = true)]
    async fn sans_reponse_l_attente_expire_et_l_annulation_l_interrompt() {
        let (shared, _host) = shared();
        let (tx, mut rx) = mpsc::unbounded_channel();
        shared.begin(false, tx).expect("demande");
        let cancel = CancellationToken::new();
        assert_eq!(
            wait_signal(&mut rx, ASK_TIMEOUT, &cancel).await,
            Waited::Timeout
        );
        cancel.cancel();
        assert_eq!(
            wait_signal(&mut rx, ASK_TIMEOUT, &cancel).await,
            Waited::Cancelled
        );
    }

    #[tokio::test]
    async fn un_dialogue_de_capture_refuse_ou_interrompu_est_signale() {
        let (shared, _host) = shared();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let request = shared.begin(false, tx).expect("demande");
        let cancel = CancellationToken::new();
        shared.answer(request, Answer::Allow);
        wait_signal(&mut rx, Duration::from_secs(1), &cancel).await;
        shared.capture_stopped(); // projection arrêtée avant la session
        assert_eq!(
            wait_signal(&mut rx, Duration::from_secs(1), &cancel).await,
            Waited::Signal(Signal::CaptureRefused)
        );
    }

    fn send_all(tx: &mpsc::Sender<DesktopControl>, controls: Vec<DesktopControl>) {
        for control in controls {
            tx.try_send(control).expect("file");
        }
    }

    fn tap(x: u16, y: u16, seq: u32) -> Vec<DesktopControl> {
        vec![
            DesktopControl::PointerButton {
                button: MouseButton::Left,
                down: true,
                x,
                y,
                input_seq: seq,
            },
            DesktopControl::PointerButton {
                button: MouseButton::Left,
                down: false,
                x,
                y,
                input_seq: seq + 1,
            },
        ]
    }

    async fn route(
        shared: &Arc<Shared>,
        controls: Vec<DesktopControl>,
    ) -> (Vec<DesktopControl>, u32) {
        let (tx, rx) = mpsc::channel(64);
        let (pipe_tx, pipe_rx) = std::sync::mpsc::channel();
        let input_seq = Arc::new(AtomicU32::new(0));
        send_all(&tx, controls);
        drop(tx);
        route_controls(
            rx,
            pipe_tx,
            Arc::clone(shared),
            Arc::clone(&input_seq),
            CancellationToken::new(),
        )
        .await;
        (
            pipe_rx.try_iter().collect(),
            input_seq.load(Ordering::SeqCst),
        )
    }

    #[tokio::test]
    async fn avec_la_main_les_entrees_deviennent_des_gestes() {
        let (shared, host) = shared();
        open(&shared, Answer::Allow);
        host.take();
        let mut controls = tap(270, 600, 7);
        controls.push(DesktopControl::MobileAction {
            action: MobileAction::Home,
            input_seq: 9,
        });
        controls.push(DesktopControl::RequestKeyframe);
        controls.push(DesktopControl::OperatorMessage {
            text: "Je regarde vos réglages".into(),
        });
        let (to_pipeline, seq) = route(&shared, controls).await;
        assert_eq!(to_pipeline, vec![DesktopControl::RequestKeyframe]);
        assert_eq!(seq, 9, "dernière entrée appliquée");
        let events = host.take();
        assert_eq!(events.len(), 3, "{events:?}");
        assert!(matches!(&events[0], HostEvent::Gesture { points, .. } if points.len() == 1));
        assert_eq!(
            events[1],
            HostEvent::Global {
                action: MobileAction::Home
            }
        );
        assert_eq!(
            events[2],
            HostEvent::OperatorMessage {
                text: "Je regarde vos réglages".into()
            }
        );
    }

    #[tokio::test]
    async fn en_vue_seule_aucune_entree_n_est_appliquee() {
        let (shared, host) = shared();
        open(&shared, Answer::ViewOnly);
        host.take();
        let mut controls = tap(10, 10, 1);
        controls.push(DesktopControl::TypeText {
            text: "secret".into(),
            input_seq: 3,
        });
        controls.push(DesktopControl::MobileAction {
            action: MobileAction::Back,
            input_seq: 4,
        });
        controls.push(DesktopControl::OperatorMessage {
            text: "Bonjour".into(),
        });
        let (_, seq) = route(&shared, controls).await;
        assert_eq!(seq, 0, "aucune entrée appliquée");
        assert_eq!(
            host.take(),
            vec![HostEvent::OperatorMessage {
                text: "Bonjour".into()
            }],
            "seul le message du technicien passe"
        );
    }

    #[tokio::test]
    async fn la_pause_bloque_les_entrees_et_le_signale() {
        let (shared, host) = shared();
        open(&shared, Answer::Allow);
        host.take();
        shared.set_paused(true);
        assert_eq!(host.take(), vec![HostEvent::Paused { paused: true }]);
        let (_, seq) = route(&shared, tap(10, 10, 1)).await;
        assert_eq!(seq, 0);
        assert!(host.take().is_empty());
        shared.set_paused(false);
        assert_eq!(host.take(), vec![HostEvent::Paused { paused: false }]);
        let (_, seq) = route(&shared, tap(10, 10, 5)).await;
        assert_eq!(seq, 6);
    }

    #[tokio::test]
    async fn la_pause_part_vers_le_relais_et_l_arret_par_l_utilisateur_ferme_le_canal() {
        let (shared, _host) = shared();
        let request = open(&shared, Answer::Allow);
        let (frames_tx, mut frames_rx) = mpsc::channel(4);
        let cancel = CancellationToken::new();
        let origin = CloseOrigin::default();
        let stop = CancellationToken::new();
        shared.go_live(Live {
            request,
            frames: frames_tx,
            stop: stop.clone(),
            cancel: cancel.clone(),
            origin: origin.clone(),
            capture_lost: Arc::new(AtomicBool::new(false)),
            screen_locked: Arc::new(AtomicBool::new(false)),
        });
        shared.set_paused(true);
        let Some(RelayFrame::Control(json)) = frames_rx.recv().await else {
            panic!("contrôle attendu");
        };
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&json).expect("json"),
            serde_json::json!({"type": "control_paused", "paused": true})
        );
        shared.end_by_user();
        assert!(cancel.is_cancelled() && stop.is_cancelled());
        assert!(origin.by_user());
        assert_eq!(origin.reason(), "fermée par l'utilisateur du poste");
    }

    #[tokio::test]
    async fn une_capture_perdue_arrete_la_session() {
        let (shared, _host) = shared();
        let request = open(&shared, Answer::Allow);
        let (frames_tx, _frames_rx) = mpsc::channel(4);
        let stop = CancellationToken::new();
        let lost = Arc::new(AtomicBool::new(false));
        shared.go_live(Live {
            request,
            frames: frames_tx,
            stop: stop.clone(),
            cancel: CancellationToken::new(),
            origin: CloseOrigin::default(),
            capture_lost: Arc::clone(&lost),
            screen_locked: Arc::new(AtomicBool::new(false)),
        });
        shared.capture_stopped();
        assert!(stop.is_cancelled());
        assert!(lost.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn le_verrouillage_coupe_la_session_et_refuse_les_gestes() {
        let (shared, host) = shared();
        let request = open(&shared, Answer::Allow);
        host.take();
        let (frames_tx, _frames_rx) = mpsc::channel(4);
        let stop = CancellationToken::new();
        let cancel = CancellationToken::new();
        let locked = Arc::new(AtomicBool::new(false));
        let lost = Arc::new(AtomicBool::new(false));
        shared.go_live(Live {
            request,
            frames: frames_tx,
            stop: stop.clone(),
            cancel: cancel.clone(),
            origin: CloseOrigin::default(),
            capture_lost: Arc::clone(&lost),
            screen_locked: Arc::clone(&locked),
        });
        assert!(shared.input_allowed());
        shared.screen_locked();
        assert!(stop.is_cancelled(), "capture et relais arrêtés");
        assert!(locked.load(Ordering::SeqCst), "motif : verrouillage");
        assert!(!lost.load(Ordering::SeqCst));
        assert!(!shared.input_allowed());
        // Un geste arrivé après le verrouillage n'est pas rejoué, même après une « reprise ».
        shared.set_paused(false);
        let (_, seq) = route(&shared, tap(10, 10, 1)).await;
        assert_eq!(seq, 0);
        assert!(host.take().is_empty(), "aucun geste envoyé à Java");
    }

    #[test]
    fn verrouille_avant_l_ouverture_la_session_est_coupee_des_le_depart() {
        let (shared, _host) = shared();
        let request = open(&shared, Answer::ViewOnly);
        shared.screen_locked(); // capture démarrée, session pas encore branchée
        let stop = CancellationToken::new();
        let locked = Arc::new(AtomicBool::new(false));
        let (frames_tx, _frames_rx) = mpsc::channel(4);
        shared.go_live(Live {
            request,
            frames: frames_tx,
            stop: stop.clone(),
            cancel: CancellationToken::new(),
            origin: CloseOrigin::default(),
            capture_lost: Arc::new(AtomicBool::new(false)),
            screen_locked: Arc::clone(&locked),
        });
        assert!(stop.is_cancelled());
        assert!(locked.load(Ordering::SeqCst));
    }

    #[test]
    fn le_verrouillage_avant_la_capture_ne_coupe_rien() {
        // L'écran 3c fait déverrouiller avant le dialogue de capture : ce n'est pas une fin.
        let (shared, _host) = shared();
        let (tx, _rx) = mpsc::unbounded_channel();
        let request = shared.begin(false, tx).expect("demande");
        shared.answer(request, Answer::Allow);
        shared.screen_locked();
        assert!(matches!(shared.phase(), Phase::Starting { .. }));
        shared.capture_started(540, 1200);
        assert!(shared.input_allowed());
    }

    /// Session ouverte et branchée sur une file vers le relais.
    fn live(shared: &Shared, answer: Answer) -> mpsc::Receiver<RelayFrame> {
        let request = open(shared, answer);
        let (frames_tx, frames_rx) = mpsc::channel(8);
        shared.go_live(Live {
            request,
            frames: frames_tx,
            stop: CancellationToken::new(),
            cancel: CancellationToken::new(),
            origin: CloseOrigin::default(),
            capture_lost: Arc::new(AtomicBool::new(false)),
            screen_locked: Arc::new(AtomicBool::new(false)),
        });
        frames_rx
    }

    fn control_available(frame: Option<RelayFrame>) -> serde_json::Value {
        let Some(RelayFrame::Control(json)) = frame else {
            panic!("contrôle attendu");
        };
        serde_json::from_slice(&json).expect("json")
    }

    #[tokio::test]
    async fn sans_accessibilite_le_navigateur_est_prevenu_puis_rassure() {
        let (shared, _host) = shared();
        shared.set_control_available(false);
        let mut frames = live(&shared, Answer::Allow);
        assert_eq!(
            control_available(frames.try_recv().ok()),
            serde_json::json!({"type": "control_available", "available": false}),
            "annoncé dès l'ouverture"
        );
        // Spectateur qui arrive : rappel.
        shared.remind_control_unavailable();
        assert_eq!(
            control_available(frames.try_recv().ok()),
            serde_json::json!({"type": "control_available", "available": false})
        );
        shared.set_control_available(false); // inchangé : rien
        assert!(frames.try_recv().is_err());
        // L'utilisateur active le service pendant la session.
        shared.set_control_available(true);
        assert_eq!(
            control_available(frames.try_recv().ok()),
            serde_json::json!({"type": "control_available", "available": true})
        );
        shared.remind_control_unavailable();
        assert!(frames.try_recv().is_err(), "plus rien à rappeler");
    }

    #[tokio::test]
    async fn avec_accessibilite_ou_en_vue_seule_rien_n_est_annonce() {
        let (with_control, _host) = shared();
        let mut frames = live(&with_control, Answer::Allow);
        assert!(frames.try_recv().is_err(), "contrôle possible : silence");

        let (view_only, _host) = shared();
        view_only.set_control_available(false);
        let mut frames = live(&view_only, Answer::ViewOnly);
        assert!(frames.try_recv().is_err(), "vue seule : sans objet");
        view_only.set_control_available(true);
        view_only.remind_control_unavailable();
        assert!(frames.try_recv().is_err());
    }

    #[tokio::test]
    async fn la_demande_d_activation_va_a_l_application() {
        let (shared, host) = shared();
        shared.set_control_available(false);
        open(&shared, Answer::Allow);
        host.take();
        let (to_pipeline, _) = route(
            &shared,
            vec![
                DesktopControl::RequestAccessibility,
                DesktopControl::RequestKeyframe,
            ],
        )
        .await;
        assert_eq!(to_pipeline, vec![DesktopControl::RequestKeyframe]);
        assert_eq!(host.take(), vec![HostEvent::AccessibilityRequested]);
    }

    #[test]
    fn la_chaine_de_capture_encode_l_ecran_du_telephone() {
        let slot = Arc::new(FrameSlot::new());
        slot.reset(64, 128);
        slot.push_rgba(&vec![120u8; 64 * 4 * 128], 64, 128, 64 * 4)
            .expect("image");
        let (frames_tx, mut frames_rx) = mpsc::channel(32);
        let (pipe_tx, pipe_rx) = std::sync::mpsc::channel();
        let stop = CancellationToken::new();
        spawn_pipeline(
            slot,
            frames_tx,
            pipe_rx,
            stop.clone(),
            Arc::new(AtomicU32::new(0)),
        )
        .expect("fil");
        pipe_tx.send(DesktopControl::Ping { seq: 4 }).expect("ping");
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut image, mut pong) = (false, false);
        while Instant::now() < deadline && !(image && pong) {
            match frames_rx.try_recv() {
                Ok(RelayFrame::Data(_)) => image = true,
                Ok(RelayFrame::Control(json)) => {
                    if DesktopControl::parse_from(&json, rmm_protocol::relay::LegRole::Agent)
                        == Ok(DesktopControl::Pong { seq: 4 })
                    {
                        pong = true;
                    }
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        stop.cancel();
        assert!(image, "aucune image encodée");
        assert!(pong, "pas de pong");
    }

    #[test]
    fn les_capacites_d_un_telephone() {
        let (shared, _host) = shared();
        shared.set_device(DeviceInfo {
            model: Some("Pixel 8".into()),
            release: Some("15".into()),
            ..DeviceInfo::default()
        });
        let platform = AndroidPlatform::new(
            Arc::clone(&shared),
            PinnedConnector::new([0; 32], Duration::from_secs(1)).expect("connecteur"),
            "wss://h/agent",
            PathBuf::from("/tmp"),
            "0.3.3",
        );
        let description = platform.describe();
        assert_eq!(description.os, OsFamily::Android);
        assert_eq!(description.hostname, "Pixel 8");
        assert_eq!(description.os_version, "15");
        let capabilities = platform.capabilities();
        assert!(capabilities.contains(&AgentCapability::Desktop));
        assert!(capabilities.contains(&AgentCapability::SelfUpdate));
        assert!(capabilities.contains(&AgentCapability::HelpRequest));
        assert!(!capabilities.contains(&AgentCapability::Command));
        assert!(!capabilities.contains(&AgentCapability::Terminal));
    }

    #[tokio::test]
    async fn une_mise_a_jour_invalide_est_refusee_sans_telechargement() {
        let (shared, _host) = shared();
        let platform = AndroidPlatform::new(
            Arc::clone(&shared),
            PinnedConnector::new([0; 32], Duration::from_secs(1)).expect("connecteur"),
            "wss://h/agent",
            PathBuf::from("/tmp"),
            "0.3.3",
        );
        let (outbox, mut rx) = Outbox::channel();
        let order = AgentUpdate {
            version: "0.3.3".into(),
            artifact: rmm_protocol::package::Artifact {
                url: "/a.apk".into(),
                size: 10,
                sha256: [0; 32],
            },
            signature: None,
            rollback_after_secs: 60,
        };
        platform
            .update_agent(order.clone(), outbox.clone())
            .await
            .expect("traité");
        let Some(AgentMessage::UpdateStatus(status)) = rx.recv().await else {
            panic!("état attendu");
        };
        assert!(matches!(status.state, UpdateState::Rejected { .. }));
        // La place est libérée : une autre proposition est traitée.
        platform.update_agent(order, outbox).await.expect("traité");
        assert!(rx.recv().await.is_some());
    }

    fn play_platform(shared: &Arc<Shared>) -> AndroidPlatform {
        AndroidPlatform::new(
            Arc::clone(shared),
            PinnedConnector::new([0; 32], Duration::from_secs(1)).expect("connecteur"),
            "wss://h/agent",
            PathBuf::from("/tmp"),
            "0.3.3",
        )
        .without_self_update()
    }

    #[test]
    fn la_version_google_play_n_annonce_pas_l_auto_mise_a_jour() {
        let (shared, _host) = shared();
        let capabilities = play_platform(&shared).capabilities();
        assert!(!capabilities.contains(&AgentCapability::SelfUpdate));
        // Le reste ne change pas.
        assert!(capabilities.contains(&AgentCapability::Inventory));
        assert!(capabilities.contains(&AgentCapability::Desktop));
        assert!(capabilities.contains(&AgentCapability::HelpRequest));
    }

    #[tokio::test]
    async fn la_version_google_play_refuse_une_mise_a_jour_valide() {
        let (shared, host) = shared();
        let platform = play_platform(&shared);
        let (outbox, mut rx) = Outbox::channel();
        // Ordre recevable par la voie serveur (version plus récente) : refusé quand même.
        let order = AgentUpdate {
            version: "0.4.0".into(),
            artifact: rmm_protocol::package::Artifact {
                url: "/a.apk".into(),
                size: 4096,
                sha256: [0; 32],
            },
            signature: None,
            rollback_after_secs: 60,
        };
        platform.update_agent(order, outbox).await.expect("traité");
        let Some(AgentMessage::UpdateStatus(status)) = rx.recv().await else {
            panic!("état attendu");
        };
        assert_eq!(status.version, "0.4.0");
        assert_eq!(
            status.state,
            UpdateState::Rejected {
                reason: STORE_MANAGED.to_owned()
            }
        );
        // Ni téléchargement annoncé, ni installation demandée à l'application.
        assert!(rx.try_recv().is_err());
        assert!(
            !host
                .take()
                .iter()
                .any(|event| matches!(event, HostEvent::Install { .. }))
        );
    }
}
