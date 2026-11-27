//! Assistant de bureau X11 (`rmm-agent desktop-helper`), lancé par le service **sous le compte de
//! l'utilisateur de la console**, avec l'environnement de sa session.
//!
//! Il parle au service par ses entrée et sortie standard (tubes anonymes créés par le service, que
//! personne d'autre ne tient) : trames préfixées par leur longueur ([`rmm_desktop::framing`]),
//! chacune une trame du relais. Entrée : les contrôles des spectateurs, déjà vérifiés par le
//! service. Sortie : les images (tuiles JPEG) et les contrôles de l'assistant (écrans, encodeur,
//! mesures, `pong`). Le journal va sur la sortie d'erreur.
//!
//! Trois fils : lecture des contrôles, injection (sa propre connexion X), écriture vers le service ;
//! la capture et l'encodage tournent sur le fil principal ([`Pipeline`]).

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rmm_desktop::DesktopError;
use rmm_desktop::framing::{read_frame, write_frame};
use rmm_desktop::geometry::CaptureArea;
use rmm_desktop::jpeg::JpegTiles;
use rmm_desktop::pipeline::{FrameEncoder, Pipeline};
use rmm_protocol::desktop::DesktopControl;
use rmm_protocol::relay::{LegRole, RelayFrame};

use super::input::InputState;
use super::x11::{Display, X11Source};

/// Trames en attente vers le service ; au-delà, l'image est sautée (et le débit baisse).
const OUTGOING_QUEUE: usize = 32;

/// Où va un contrôle reçu du service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Clavier, souris, molette, relâchement : fil des entrées.
    Input,
    /// Image clé, choix d'écran, qualité, `ping` : chaîne de capture.
    Capture,
    /// Sans objet sous X11 (Ctrl+Alt+Suppr, presse-papiers) : ignoré.
    Ignored,
}

/// Aiguillage d'un contrôle.
pub fn route(control: &DesktopControl) -> Route {
    match control {
        DesktopControl::Key { .. }
        | DesktopControl::PointerMove { .. }
        | DesktopControl::PointerButton { .. }
        | DesktopControl::Wheel { .. }
        | DesktopControl::ReleaseAll => Route::Input,
        DesktopControl::SecureAttention | DesktopControl::Clipboard { .. } => Route::Ignored,
        _ => Route::Capture,
    }
}

/// Charge CPU du processus, en pour mille d'un cœur, entre deux appels (`/proc/self/stat`).
#[derive(Debug)]
struct CpuMeter {
    last: Option<(Instant, u64)>,
    ticks_per_second: u64,
}

impl CpuMeter {
    fn new() -> Self {
        // SAFETY : `sysconf` n'a pas de précondition.
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        Self {
            last: None,
            ticks_per_second: u64::try_from(ticks).ok().filter(|t| *t > 0).unwrap_or(100),
        }
    }

    fn permille(&mut self) -> u32 {
        let Some(ticks) = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .and_then(|stat| cpu_ticks(&stat))
        else {
            return 0;
        };
        let now = Instant::now();
        let Some((at, before)) = self.last.replace((now, ticks)) else {
            return 0;
        };
        let elapsed = now.duration_since(at).as_secs_f64();
        if elapsed <= 0.0 {
            return 0;
        }
        let used = ticks.saturating_sub(before) as f64 / self.ticks_per_second as f64;
        (used / elapsed * 1000.0)
            .round()
            .clamp(0.0, f64::from(u32::MAX)) as u32
    }
}

/// `utime + stime` d'une ligne `/proc/<pid>/stat` (champs 14 et 15, après le nom entre
/// parenthèses).
pub fn cpu_ticks(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace().skip(11);
    let user: u64 = fields.next()?.parse().ok()?;
    let system: u64 = fields.next()?.parse().ok()?;
    Some(user + system)
}

/// Envoie une trame au service sans jamais bloquer la capture : `false` si la file est pleine.
fn offer(outgoing: &SyncSender<Vec<u8>>, frame: &RelayFrame) -> bool {
    outgoing.try_send(frame.encode()).is_ok()
}

fn thread_error(error: std::io::Error) -> DesktopError {
    DesktopError::other("fil de l'assistant", error.to_string())
}

/// Point d'entrée de l'assistant : `controls` (entrée standard), `images` (sortie standard). Rend
/// la main à la fin de la session (entrée fermée par le service, ou sortie fermée).
pub fn run_helper(
    mut controls: impl Read + Send + 'static,
    mut images: impl Write + Send + 'static,
) -> Result<(), DesktopError> {
    let capture_display = Display::connect()?;
    let input_display = Display::connect()?;
    if !input_display.has_xtest() {
        tracing::warn!("extension XTEST absente : l'écran est visible, sans clavier ni souris");
    }
    tracing::info!("assistant de bureau X11 connecté au serveur X");

    let stop = Arc::new(AtomicBool::new(false));
    let input_seq = Arc::new(AtomicU32::new(0));
    let area: Arc<Mutex<Option<CaptureArea>>> = Arc::new(Mutex::new(None));
    let (outgoing, outgoing_rx) = mpsc::sync_channel::<Vec<u8>>(OUTGOING_QUEUE);
    let (capture_tx, capture_rx) = mpsc::channel::<DesktopControl>();
    let (input_tx, input_rx) = mpsc::channel::<DesktopControl>();

    // Écriture vers le service.
    let writer = {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-ecriture".into())
            .spawn(move || {
                while let Ok(bytes) = outgoing_rx.recv() {
                    if let Err(error) = write_frame(&mut images, &bytes) {
                        tracing::info!(%error, "sortie vers le service fermée");
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(thread_error)?
    };

    // Lecture des contrôles du service.
    {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-lecture".into())
            .spawn(move || {
                loop {
                    let frame = match read_frame(&mut controls) {
                        Ok(Some(frame)) => frame,
                        Ok(None) => break,
                        Err(error) => {
                            tracing::info!(%error, "entrée du service fermée");
                            break;
                        }
                    };
                    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&frame) else {
                        continue;
                    };
                    // Revérifié ici aussi : l'injection n'accepte que des contrôles de spectateur.
                    let Ok(control) = DesktopControl::parse_from(&json, LegRole::Viewer) else {
                        continue;
                    };
                    let delivered = match route(&control) {
                        Route::Input => input_tx.send(control).is_ok(),
                        Route::Capture => capture_tx.send(control).is_ok(),
                        Route::Ignored => true,
                    };
                    if !delivered {
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(thread_error)?;
    }

    // Entrées.
    {
        let area = Arc::clone(&area);
        let input_seq = Arc::clone(&input_seq);
        std::thread::Builder::new()
            .name("bureau-entrees".into())
            .spawn(move || {
                let mut state = InputState::default();
                while let Ok(control) = input_rx.recv() {
                    let Some(zone) = *area.lock().unwrap_or_else(PoisonError::into_inner) else {
                        continue;
                    };
                    let actions = state.translate(&control, &zone);
                    if let Err(error) = input_display.inject(&actions) {
                        tracing::debug!(%error, "injection refusée");
                    }
                    input_seq.store(state.last_seq, Ordering::SeqCst);
                }
                // Fin de session : rien ne doit rester enfoncé sur le poste.
                if let Err(error) = input_display.inject(&state.release_all()) {
                    tracing::debug!(%error, "relâchement final des touches");
                }
            })
            .map_err(thread_error)?;
    }

    // Capture et encodage (tuiles JPEG : pas d'encodeur H.264 en Rust pur).
    let encoders: Vec<Box<dyn FrameEncoder>> = vec![Box::new(JpegTiles::new())];
    let mut cpu = CpuMeter::new();
    let mut pipeline = Pipeline::new(
        Box::new(X11Source::new(capture_display)),
        encoders,
        Box::new(move || cpu.permille()),
        Arc::clone(&input_seq),
        Instant::now(),
    )?;
    let result = loop {
        if stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        let now = Instant::now();
        match capture_rx.recv_timeout(pipeline.wait(now).min(Duration::from_millis(50))) {
            Ok(control) => {
                let replied = pipeline
                    .handle(&control)
                    .is_none_or(|reply| offer(&outgoing, &reply));
                if !replied {
                    tracing::debug!("réponse au spectateur non relayée (file pleine)");
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
        if let Err(error) = pipeline.step(Instant::now(), &mut |frame| offer(&outgoing, &frame)) {
            break Err(error);
        }
        *area.lock().unwrap_or_else(PoisonError::into_inner) = pipeline.area();
    };
    stop.store(true, Ordering::SeqCst);
    drop(outgoing);
    if writer.join().is_err() {
        tracing::debug!("fil d'écriture interrompu");
    }
    tracing::info!(ok = result.is_ok(), "assistant de bureau terminé");
    result
}

#[cfg(test)]
mod tests {
    use rmm_protocol::desktop::MouseButton;

    use super::*;

    #[test]
    fn les_controles_sont_aiguilles_vers_les_entrees_ou_la_capture() {
        assert_eq!(
            route(&DesktopControl::Key {
                code: "KeyA".into(),
                down: true,
                input_seq: 1
            }),
            Route::Input
        );
        assert_eq!(
            route(&DesktopControl::PointerButton {
                button: MouseButton::Left,
                down: true,
                x: 0,
                y: 0,
                input_seq: 1
            }),
            Route::Input
        );
        assert_eq!(route(&DesktopControl::ReleaseAll), Route::Input);
        assert_eq!(route(&DesktopControl::RequestKeyframe), Route::Capture);
        assert_eq!(route(&DesktopControl::Ping { seq: 3 }), Route::Capture);
        assert_eq!(route(&DesktopControl::SecureAttention), Route::Ignored);
        assert_eq!(
            route(&DesktopControl::Clipboard { text: "x".into() }),
            Route::Ignored
        );
    }

    #[test]
    fn la_charge_cpu_se_lit_dans_la_ligne_stat() {
        let stat = "4242 (rmm agent (x)) S 1 4242 4242 0 -1 4194560 100 0 0 0 250 30 0 0 20 0 \
                    4 0 100 1000 200";
        assert_eq!(cpu_ticks(stat), Some(280));
        assert_eq!(cpu_ticks("illisible"), None);
        let own = std::fs::read_to_string("/proc/self/stat").expect("stat");
        assert!(cpu_ticks(&own).is_some());
    }
}
