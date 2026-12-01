//! KDE Plasma sous Wayland : protocoles privilégiés de KWin (ADR 0025, note
//! `docs/reference/wayland-gnome-kde.md`).
//!
//! - `zkde_screencast_unstable_v1` : un flux PipeWire par écran (`stream_output`, pointeur incrusté),
//!   dont KWin annonce le nœud (`created`) ;
//! - `org_kde_kwin_fake_input` : pointeur en position absolue **dans la disposition logique**,
//!   boutons `BTN_*`, molette, touches `evdev` (version 4). `authenticate` n'affiche aucun dialogue.
//!
//! De Plasma 5.27 à 6.7, KWin n'annonce ces interfaces qu'aux exécutables autorisés par un fichier
//! `.desktop` (`X-KDE-Wayland-Interfaces`, exécutable comparé à `Exec=`) : les paquets de l'agent
//! livrent [`DESKTOP_FILE`]. Depuis 6.8, seules les applications Flatpak et Snap sont restreintes.
//! Une interface absente est donc rapportée comme un refus du compositeur, avec ce fichier en cause.
//!
//! La connexion Wayland est lue par un fil dédié tant que la session dure (événements des écrans et
//! des flux) ; les entrées partent du fil des entrées de l'assistant.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use rmm_desktop::DesktopError;
use rmm_desktop::geometry::Rect;
use rmm_protocol::messages::DisplayFailure;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;
use wayland_protocols_plasma::screencast::v1::client::{
    zkde_screencast_stream_unstable_v1::{self, ZkdeScreencastStreamUnstableV1},
    zkde_screencast_unstable_v1::{self, ZkdeScreencastUnstableV1},
};

use super::wayland::{Opened, Output, Seat, StartFailure};

/// Fichier `.desktop` des paquets qui autorise l'agent auprès de KWin (Plasma 5.27 à 6.7).
pub const DESKTOP_FILE: &str = "/usr/share/applications/rmm-agent-desktop.desktop";
/// `pointer` de `stream_output` : pointeur incrusté dans l'image.
const POINTER_EMBEDDED: u32 = 2;
/// Version de `org_kde_kwin_fake_input` qui injecte les touches (`keyboard_key`).
const FAKE_INPUT_KEYS: u32 = 4;
/// Molette : déplacement d'un cran (convention de libinput et de KWin).
const SCROLL_NOTCH: f64 = 15.0;

/// Un écran annoncé par KWin.
#[derive(Debug, Default)]
struct OutputState {
    output: Option<wl_output::WlOutput>,
    name: Option<String>,
    /// Disposition logique (`zxdg_output_v1`), sinon `wl_output` (position, mode courant).
    logical_position: Option<(i32, i32)>,
    logical_size: Option<(i32, i32)>,
    geometry: Option<(i32, i32)>,
    mode: Option<(i32, i32)>,
    scale: i32,
    /// Nœud PipeWire du flux de cet écran ; `Err` : flux refusé.
    node: Option<Result<u32, String>>,
}

impl OutputState {
    fn logical(&self) -> Option<Rect> {
        let (x, y) = self.logical_position.or(self.geometry).unwrap_or((0, 0));
        let (width, height) = self.logical_size.or_else(|| {
            let (w, h) = self.mode?;
            let scale = self.scale.max(1);
            Some((w / scale, h / scale))
        })?;
        Some(Rect::new(
            x,
            y,
            u32::try_from(width).ok()?,
            u32::try_from(height).ok()?,
        ))
    }
}

#[derive(Debug, Default)]
struct State {
    outputs: Vec<OutputState>,
}

/// État partagé avec le fil de lecture (attente des nœuds).
#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// Un flux a été fermé par KWin ([`Opened::closed`]).
    closed: Arc<AtomicBool>,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Destinataire des événements : l'état partagé.
struct Handler(Arc<Shared>);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Handler {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Écrans branchés ou retirés pendant la session : non suivis (écrans fixés à l'ouverture).
    }
}

impl Dispatch<wl_output::WlOutput, usize> for Handler {
    fn event(
        handler: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = handler.0.lock();
        let Some(output) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { x, y, .. } => output.geometry = Some((x, y)),
            wl_output::Event::Mode {
                flags: wayland_client::WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => output.mode = Some((width, height)),
            wl_output::Event::Scale { factor } => output.scale = factor,
            wl_output::Event::Name { name } => output.name = Some(name),
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for Handler {
    fn event(
        _: &mut Self,
        _: &zxdg_output_manager_v1::ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for Handler {
    fn event(
        handler: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = handler.0.lock();
        let Some(output) = state.outputs.get_mut(*index) else {
            return;
        };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                output.logical_position = Some((x, y));
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                output.logical_size = Some((width, height));
            }
            zxdg_output_v1::Event::Name { name } if output.name.is_none() => {
                output.name = Some(name);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZkdeScreencastUnstableV1, ()> for Handler {
    fn event(
        _: &mut Self,
        _: &ZkdeScreencastUnstableV1,
        _: zkde_screencast_unstable_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZkdeScreencastStreamUnstableV1, usize> for Handler {
    fn event(
        handler: &mut Self,
        _: &ZkdeScreencastStreamUnstableV1,
        event: zkde_screencast_stream_unstable_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let node = match event {
            zkde_screencast_stream_unstable_v1::Event::Created { node } => Ok(node),
            zkde_screencast_stream_unstable_v1::Event::Failed { error } => Err(error),
            zkde_screencast_stream_unstable_v1::Event::Closed => Err("flux fermé".to_owned()),
            _ => return,
        };
        tracing::info!(index, ?node, "flux d'écran de KWin");
        if node.is_err() {
            handler.0.closed.store(true, Ordering::Relaxed);
        }
        if let Some(output) = handler.0.lock().outputs.get_mut(*index) {
            output.node = Some(node);
        }
        handler.0.changed.notify_all();
    }
}

impl Dispatch<OrgKdeKwinFakeInput, ()> for Handler {
    fn event(
        _: &mut Self,
        _: &OrgKdeKwinFakeInput,
        _: <OrgKdeKwinFakeInput as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

fn refused(detail: impl Into<String>) -> StartFailure {
    StartFailure {
        cause: DisplayFailure::CompositorRefused,
        detail: detail.into(),
    }
}

/// Interface privilégiée absente : KWin n'autorise pas l'agent.
fn not_allowed(interface: &str) -> StartFailure {
    refused(format!(
        "KWin n'annonce pas {interface} à l'agent : fichier {DESKTOP_FILE} absent ou pas encore \
         pris en compte (sinon, rouvrir la session)"
    ))
}

/// Entrées de KDE Plasma : `org_kde_kwin_fake_input`.
struct KwinSeat {
    connection: Connection,
    input: OrgKdeKwinFakeInput,
    /// Disposition logique de chaque écran, dans l'ordre des [`Output`].
    logical: Vec<Rect>,
}

impl KwinSeat {
    fn flush(&self, call: &'static str) -> Result<(), DesktopError> {
        self.connection
            .flush()
            .map_err(|e| DesktopError::other(call, e.to_string()))
    }
}

impl Seat for KwinSeat {
    fn key(&self, evdev: u32, down: bool) -> Result<(), DesktopError> {
        self.input.keyboard_key(evdev, u32::from(down));
        self.flush("keyboard_key")
    }

    fn motion(&self, output: usize, x: f64, y: f64, size: (u32, u32)) -> Result<(), DesktopError> {
        let Some(rect) = self.logical.get(output) else {
            return Ok(());
        };
        let (x, y) = to_logical(rect, x, y, size);
        self.input.pointer_motion_absolute(x, y);
        self.flush("pointer_motion_absolute")
    }

    fn button(&self, button: u32, down: bool) -> Result<(), DesktopError> {
        self.input.button(button, u32::from(down));
        self.flush("button")
    }

    fn scroll(&self, vertical: bool, steps: i32) -> Result<(), DesktopError> {
        // Axes de `wl_pointer` : 0 vertical, 1 horizontal.
        self.input.axis(
            if vertical { 0 } else { 1 },
            f64::from(steps) * SCROLL_NOTCH,
        );
        self.flush("axis")
    }
}

/// Position `(x, y)` en pixels de l'image d'un écran (`size` pixels) → position dans la disposition
/// logique de KWin (`rect` : place logique de l'écran ; images plus grandes que leur place à une
/// échelle supérieure à 1).
pub fn to_logical(rect: &Rect, x: f64, y: f64, size: (u32, u32)) -> (f64, f64) {
    let axis = |pos: f64, origin: i32, logical: u32, pixels: u32| -> f64 {
        f64::from(origin) + pos * f64::from(logical) / f64::from(pixels.max(1))
    };
    (
        axis(x, rect.x, rect.width, size.0),
        axis(y, rect.y, rect.height, size.1),
    )
}

/// Ouvre la session KDE de l'assistant : un flux par écran, entrées par `fake_input`.
pub fn open_seat(patience: Duration) -> Result<Opened, StartFailure> {
    let connection = Connection::connect_to_env()
        .map_err(|e| refused(format!("connexion à KWin impossible : {e}")))?;
    let shared = Arc::new(Shared::default());
    let mut handler = Handler(Arc::clone(&shared));
    let (globals, mut queue) = registry_queue_init::<Handler>(&connection)
        .map_err(|e| refused(format!("registre Wayland illisible : {e}")))?;
    let qh = queue.handle();

    let screencast: ZkdeScreencastUnstableV1 = globals
        .bind(&qh, 1..=1, ())
        .map_err(|_| not_allowed("zkde_screencast_unstable_v1"))?;
    let input: OrgKdeKwinFakeInput = globals
        .bind(&qh, FAKE_INPUT_KEYS..=FAKE_INPUT_KEYS, ())
        .map_err(|_| not_allowed("org_kde_kwin_fake_input (version 4)"))?;
    input.authenticate(
        "rmm-agent".to_owned(),
        "Prise en main à distance par un technicien".to_owned(),
    );
    let xdg: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1> =
        globals.bind(&qh, 1..=3, ()).ok();

    let names: Vec<(u32, u32)> = globals.contents().with_list(|list| {
        list.iter()
            .filter(|global| global.interface == wl_output::WlOutput::interface().name)
            .map(|global| (global.name, global.version))
            .collect()
    });
    if names.is_empty() {
        return Err(refused("KWin n'annonce aucun écran"));
    }
    {
        let mut state = shared.lock();
        for (index, (name, version)) in names.iter().enumerate() {
            let output: wl_output::WlOutput =
                globals
                    .registry()
                    .bind(*name, (*version).min(4), &qh, index);
            if let Some(manager) = &xdg {
                manager.get_xdg_output(&output, &qh, index);
            }
            state.outputs.push(OutputState {
                output: Some(output),
                scale: 1,
                ..OutputState::default()
            });
        }
    }
    queue
        .roundtrip(&mut handler)
        .map_err(|e| refused(format!("KWin ne répond pas : {e}")))?;

    // Un flux par écran.
    let outputs: Vec<wl_output::WlOutput> = shared
        .lock()
        .outputs
        .iter()
        .filter_map(|o| o.output.clone())
        .collect();
    let streams: Vec<ZkdeScreencastStreamUnstableV1> = outputs
        .iter()
        .enumerate()
        .map(|(index, output)| screencast.stream_output(output, POINTER_EMBEDDED, &qh, index))
        .collect();
    queue
        .roundtrip(&mut handler)
        .map_err(|e| refused(format!("KWin ne répond pas : {e}")))?;

    // Lecture continue des événements : nœuds attendus ici, puis événements de la session.
    std::thread::Builder::new()
        .name("rmm-kwin".into())
        .spawn(move || {
            // Les flux et le gestionnaire vivent autant que la connexion.
            let _keep = (streams, screencast);
            loop {
                if let Err(error) = queue.blocking_dispatch(&mut handler) {
                    tracing::info!(%error, "connexion à KWin fermée");
                    break;
                }
            }
        })
        .map_err(|e| refused(format!("fil de KWin non lancé : {e}")))?;

    let deadline = Instant::now() + patience;
    let mut state = shared.lock();
    while state.outputs.iter().any(|o| o.node.is_none()) {
        let now = Instant::now();
        if now >= deadline {
            return Err(refused(format!(
                "KWin n'a pas ouvert le partage des écrans en {} s",
                patience.as_secs()
            )));
        }
        state = shared
            .changed
            .wait_timeout(state, deadline - now)
            .map(|(guard, _)| guard)
            .unwrap_or_else(|e| e.into_inner().0);
    }
    let mut result = Vec::new();
    for (index, output) in state.outputs.iter().enumerate() {
        let node = match &output.node {
            Some(Ok(node)) => *node,
            Some(Err(error)) => {
                return Err(refused(format!(
                    "KWin a refusé le partage de l'écran : {error}"
                )));
            }
            None => continue,
        };
        let logical = output
            .logical()
            .ok_or_else(|| refused(format!("taille de l'écran {index} inconnue")))?;
        result.push(Output {
            name: output
                .name
                .clone()
                .unwrap_or_else(|| format!("écran {index}")),
            primary: false,
            logical,
            node,
        });
    }
    drop(state);
    // Pas de notion d'écran principal dans les protocoles de base : celui à l'origine, sinon le
    // premier.
    let primary = result
        .iter()
        .position(|o| o.logical.x == 0 && o.logical.y == 0)
        .unwrap_or(0);
    if let Some(output) = result.get_mut(primary) {
        output.primary = true;
    }
    let logical = result.iter().map(|o| o.logical).collect();
    Ok(Opened {
        closed: Arc::clone(&shared.closed),
        outputs: result,
        seat: Box::new(KwinSeat {
            connection,
            input,
            logical,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_disposition_logique_prefere_xdg_output_puis_wl_output() {
        let mut output = OutputState {
            geometry: Some((1920, 0)),
            mode: Some((2560, 1440)),
            scale: 2,
            ..OutputState::default()
        };
        assert_eq!(output.logical(), Some(Rect::new(1920, 0, 1280, 720)));
        output.logical_position = Some((1920, 10));
        output.logical_size = Some((1706, 960));
        assert_eq!(output.logical(), Some(Rect::new(1920, 10, 1706, 960)));
        assert_eq!(OutputState::default().logical(), None);
    }

    #[test]
    fn une_position_de_l_image_devient_une_position_logique_de_kwin() {
        // Écran à l'échelle 2 placé à droite d'un autre : 2560×1440 pixels, 1280×720 logiques.
        let rect = Rect::new(1920, 0, 1280, 720);
        assert_eq!(
            to_logical(&rect, 1000.0, 400.0, (2560, 1440)),
            (2420.0, 200.0)
        );
        // Échelle 1 : simple décalage.
        let rect = Rect::new(0, 0, 800, 600);
        assert_eq!(to_logical(&rect, 10.0, 20.0, (800, 600)), (10.0, 20.0));
    }

    #[test]
    fn sans_compositeur_l_ouverture_est_refusee_proprement() {
        // Les runners n'ont pas de compositeur Wayland : refus typé, sans attente.
        let Err(failure) = open_seat(Duration::from_secs(2)) else {
            panic!("session KWin ouverte sans compositeur");
        };
        assert_eq!(failure.cause, DisplayFailure::CompositorRefused);
    }
}
