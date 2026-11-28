//! Assistant de bureau X11 (`rmm-agent desktop-helper`), lancé par le service **sous le compte de
//! l'utilisateur de la console**, avec l'environnement de sa session.
//!
//! Il parle au service par ses entrée et sortie standard (tubes anonymes créés par le service, que
//! personne d'autre ne tient) : trames préfixées par leur longueur ([`rmm_desktop::framing`]),
//! chacune une trame du relais. Entrée : les contrôles des spectateurs, déjà vérifiés par le
//! service. Sortie : les images (tuiles JPEG) et les contrôles de l'assistant (écrans, encodeur,
//! mesures, `pong`). Le journal va sur la sortie d'erreur.
//!
//! **Première trame de la sortie : le compte rendu de démarrage** ([`HelperStartup`]) : `ready`
//! une fois l'affichage ouvert, ou `failed` avec sa cause (`DISPLAY` injoignable, cookie X refusé…)
//! juste avant de s'arrêter. Le service l'attend avant d'ouvrir la jambe du relais et en fait un
//! refus typé pour le technicien.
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
use rmm_protocol::desktop::{DesktopControl, HelperStartup};
use rmm_protocol::messages::DisplayFailure;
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

/// Écrit le compte rendu de démarrage, première trame de la sortie.
fn report(images: &mut impl Write, startup: &HelperStartup) -> Result<(), DesktopError> {
    let json = startup
        .to_json()
        .map_err(|error| DesktopError::other("compte rendu de démarrage", error.to_string()))?;
    write_frame(images, &json)
        .map_err(|error| DesktopError::other("compte rendu de démarrage", error.to_string()))
}

/// Rend compte d'un échec de démarrage au service (au mieux : il est peut-être déjà parti).
fn report_failure(images: &mut impl Write, cause: DisplayFailure, detail: &str) {
    if let Err(failure) = report(images, &HelperStartup::failed(cause, detail)) {
        tracing::info!(%failure, "compte rendu d'échec non remis au service");
    }
}

/// Point d'entrée de l'assistant : `controls` (entrée standard), `images` (sortie standard). Rend
/// la main à la fin de la session (entrée fermée par le service, ou sortie fermée).
pub fn run_helper(
    controls: impl Read + Send + 'static,
    images: impl Write + Send + 'static,
) -> Result<(), DesktopError> {
    run_helper_on(None, controls, images)
}

/// [`run_helper`] sur l'affichage `display` (`None` : celui de `DISPLAY`).
pub fn run_helper_on(
    display: Option<&str>,
    mut controls: impl Read + Send + 'static,
    mut images: impl Write + Send + 'static,
) -> Result<(), DesktopError> {
    let displays = Display::connect_to(display)
        .and_then(|capture| Ok((capture, Display::connect_to(display)?)));
    let (capture_display, input_display) = match displays {
        Ok(displays) => displays,
        Err(failure) => {
            tracing::error!(%failure, "affichage X11 indisponible");
            report_failure(&mut images, failure.cause, &failure.detail);
            return Err(failure.into());
        }
    };
    if !input_display.has_xtest() {
        tracing::warn!("extension XTEST absente : l'écran est visible, sans clavier ni souris");
    }
    tracing::info!("assistant de bureau X11 connecté au serveur X");

    let stop = Arc::new(AtomicBool::new(false));
    let input_seq = Arc::new(AtomicU32::new(0));

    // Capture et encodage (tuiles JPEG : pas d'encodeur H.264 en Rust pur).
    let encoders: Vec<Box<dyn FrameEncoder>> = vec![Box::new(JpegTiles::new())];
    let mut cpu = CpuMeter::new();
    let pipeline = Pipeline::new(
        Box::new(X11Source::new(capture_display)),
        encoders,
        Box::new(move || cpu.permille()),
        Arc::clone(&input_seq),
        Instant::now(),
    );
    let mut pipeline = match pipeline {
        Ok(pipeline) => pipeline,
        Err(error) => {
            report_failure(&mut images, DisplayFailure::Other, &error.to_string());
            return Err(error);
        }
    };
    report(&mut images, &HelperStartup::Ready)?;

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
    fn sans_serveur_x_l_assistant_rend_compte_de_l_echec_puis_s_arrete() {
        // Aucun serveur sur l'affichage 4243 : la première (et seule) trame est l'échec typé.
        let (mut reader, images) = std::io::pipe().expect("tube des images");
        let result = run_helper_on(Some(":4243"), std::io::empty(), images);
        let Err(error) = result else {
            panic!("assistant démarré sans serveur X");
        };
        assert!(error.to_string().contains("DISPLAY=:4243"), "{error}");
        let first = read_frame(&mut reader)
            .expect("lecture")
            .expect("compte rendu attendu");
        let Some(HelperStartup::Failed { cause, detail }) = HelperStartup::parse(&first) else {
            panic!("échec attendu : {}", String::from_utf8_lossy(&first));
        };
        assert_eq!(cause, DisplayFailure::DisplayUnreachable);
        assert!(detail.starts_with("DISPLAY=:4243 : "), "{detail}");
        assert_eq!(
            read_frame(&mut reader).expect("fin"),
            None,
            "rien après l'échec"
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
