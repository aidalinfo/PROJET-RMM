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
//! la capture et l'encodage tournent sur le fil principal ([`Pipeline`]). **Le fil de lecture
//! répond lui-même au `ping`** et les entrées ont leur fil : ni le `pong` ni une entrée n'attendent
//! la fin de l'image en cours, dont la capture (`GetImage`) et l'encodage JPEG prennent plus de
//! 100 ms par image sur un bureau X11 (défaut L1 de la recette du lot 9 : aller-retour mesuré à
//! 62 ms en réseau local, soit une demi-image d'attente).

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

use super::input::{InputAction, InputState};
use super::x11::{Display, X11Source};

/// Trames en attente vers le service ; au-delà, l'image est sautée (et le débit baisse).
const OUTGOING_QUEUE: usize = 32;
/// Période à laquelle le fil d'écriture regarde si la session est finie, faute de trame.
const WRITER_POLL: Duration = Duration::from_millis(100);

/// Où va un contrôle reçu du service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Clavier, souris, molette, relâchement : fil des entrées.
    Input,
    /// `ping` : `pong` renvoyé aussitôt par le fil de lecture, sans passer par la capture.
    Pong,
    /// Image clé, choix d'écran, qualité : chaîne de capture.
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
        DesktopControl::Ping { .. } => Route::Pong,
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

/// Trame `pong` qui répond au `ping` numéro `seq`.
fn pong(seq: u32) -> Option<RelayFrame> {
    match (DesktopControl::Pong { seq }).to_json() {
        Ok(json) => Some(RelayFrame::Control(json)),
        Err(error) => {
            tracing::debug!(%error, "pong non encodé");
            None
        }
    }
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
    controls: impl Read + Send + 'static,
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
    let pipeline = match pipeline {
        Ok(pipeline) => pipeline,
        Err(error) => {
            report_failure(&mut images, DisplayFailure::Other, &error.to_string());
            return Err(error);
        }
    };
    report(&mut images, &HelperStartup::Ready)?;

    let inject = move |actions: &[InputAction]| input_display.inject(actions);
    serve(pipeline, input_seq, controls, images, inject)
}

/// Fait vivre une session ouverte : `pipeline` capture et encode sur le fil appelant, `controls`
/// apporte les contrôles du service, `images` emporte les trames vers le service, `inject` joue les
/// entrées (connexion X du fil des entrées) et publie dans `input_seq` le numéro de la dernière
/// (le même compteur que `pipeline`). Rend la main à la fin de la session.
pub fn serve<I>(
    mut pipeline: Pipeline,
    input_seq: Arc<AtomicU32>,
    mut controls: impl Read + Send + 'static,
    mut images: impl Write + Send + 'static,
    mut inject: I,
) -> Result<(), DesktopError>
where
    I: FnMut(&[InputAction]) -> Result<(), DesktopError> + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    // Zone connue dès l'ouverture : les entrées n'attendent pas la première image.
    let area: Arc<Mutex<Option<CaptureArea>>> = Arc::new(Mutex::new(pipeline.area()));
    let (outgoing, outgoing_rx) = mpsc::sync_channel::<Vec<u8>>(OUTGOING_QUEUE);
    let (capture_tx, capture_rx) = mpsc::channel::<DesktopControl>();
    let (input_tx, input_rx) = mpsc::channel::<DesktopControl>();

    // Écriture vers le service. Le fil de lecture tient lui aussi un émetteur (pour le `pong`) et
    // peut rester bloqué sur l'entrée : la fin se lit donc aussi sur `stop`, pas seulement sur la
    // fermeture de la file.
    let writer = {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-ecriture".into())
            .spawn(move || {
                loop {
                    let bytes = match outgoing_rx.recv_timeout(WRITER_POLL) {
                        Ok(bytes) => bytes,
                        Err(RecvTimeoutError::Timeout) if stop.load(Ordering::SeqCst) => break,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    if let Err(error) = write_frame(&mut images, &bytes) {
                        tracing::info!(%error, "sortie vers le service fermée");
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(thread_error)?
    };

    // Lecture des contrôles du service ; le `ping` y reçoit sa réponse, sans attendre la capture.
    {
        let stop = Arc::clone(&stop);
        let outgoing = outgoing.clone();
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
                        Route::Pong => {
                            if let DesktopControl::Ping { seq } = control
                                && let Some(reply) = pong(seq)
                                && !offer(&outgoing, &reply)
                            {
                                tracing::debug!("pong non relayé (file pleine)");
                            }
                            true
                        }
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
                    if let Err(error) = inject(&actions) {
                        tracing::debug!(%error, "injection refusée");
                    }
                    input_seq.store(state.last_seq, Ordering::SeqCst);
                }
                // Fin de session : rien ne doit rester enfoncé sur le poste.
                if let Err(error) = inject(&state.release_all()) {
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
    use std::sync::mpsc::{Receiver, Sender};

    use rmm_desktop::geometry::{Rect, Screen};
    use rmm_desktop::pipeline::{Captured, Encoded, EncoderInfo, ScreenSource};
    use rmm_desktop::pixels::Frame;
    use rmm_protocol::desktop::{DesktopKind, MouseButton, VideoCodec};

    use super::*;

    /// Délai au-delà duquel une trame attendue est déclarée perdue (large : la preuve est l'ordre
    /// des événements, pas une durée).
    const PATIENCE: Duration = Duration::from_secs(5);

    /// Capture « lente » à la main : chaque capture signale son début puis attend que le test la
    /// libère (`gate`) ; le test garde ainsi la chaîne au milieu d'une image aussi longtemps qu'il
    /// veut. Une fois `gate` fermée, les captures rendent « rien de neuf » sans attendre.
    struct GatedSource {
        entered: Sender<()>,
        gate: Receiver<Captured>,
    }

    impl ScreenSource for GatedSource {
        fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
            Ok(vec![Screen {
                index: 0,
                name: "screen-0".into(),
                rect: Rect::new(0, 0, 64, 48),
                primary: true,
            }])
        }

        fn capture(&mut self, _: &CaptureArea, _: &mut Frame) -> Result<Captured, DesktopError> {
            if self.entered.send(()).is_err() {
                return Ok(Captured::Unchanged);
            }
            Ok(self.gate.recv().unwrap_or(Captured::Unchanged))
        }

        fn desktop(&mut self) -> DesktopKind {
            DesktopKind::Default
        }
    }

    /// Une trame minuscule par image.
    struct TinyEncoder;

    impl FrameEncoder for TinyEncoder {
        fn info(&self) -> EncoderInfo {
            EncoderInfo {
                codec: VideoCodec::JpegTiles,
                hardware: false,
                name: "doublure".into(),
            }
        }

        fn encode(
            &mut self,
            _: &Frame,
            keyframe: bool,
            _: u32,
            _: u8,
        ) -> Result<Option<Encoded>, DesktopError> {
            Ok(Some(Encoded {
                data: vec![1, 2, 3],
                keyframe,
            }))
        }
    }

    /// Ce que l'assistant envoie au service, décodé.
    #[derive(Debug)]
    enum Out {
        Image,
        Control(DesktopControl),
    }

    /// Une session servie par [`serve`] sur des tubes, avec la capture tenue par le test.
    struct Session {
        controls: Option<std::io::PipeWriter>,
        out: Receiver<Out>,
        entered: Receiver<()>,
        gate: Option<Sender<Captured>>,
        injected: Receiver<Vec<InputAction>>,
        served: std::thread::JoinHandle<Result<(), DesktopError>>,
    }

    impl Session {
        fn start() -> Self {
            let (entered_tx, entered) = mpsc::channel();
            let (gate, gate_rx) = mpsc::channel();
            let input_seq = Arc::new(AtomicU32::new(0));
            let encoders: Vec<Box<dyn FrameEncoder>> = vec![Box::new(TinyEncoder)];
            let pipeline = Pipeline::new(
                Box::new(GatedSource {
                    entered: entered_tx,
                    gate: gate_rx,
                }),
                encoders,
                Box::new(|| 0),
                Arc::clone(&input_seq),
                Instant::now(),
            )
            .expect("chaîne de capture");
            let (controls_rx, controls) = std::io::pipe().expect("tube des contrôles");
            let (mut images_rx, images) = std::io::pipe().expect("tube des images");
            let (injected_tx, injected) = mpsc::channel();
            // Le relâchement final peut survenir après la fin du test : relevé fermé, sans panique.
            let inject = move |actions: &[InputAction]| {
                if actions.is_empty() {
                    return Ok(());
                }
                injected_tx
                    .send(actions.to_vec())
                    .map_err(|_| DesktopError::other("doublure", "relevé des entrées fermé"))
            };
            let served =
                std::thread::spawn(move || serve(pipeline, input_seq, controls_rx, images, inject));
            let (out_tx, out) = mpsc::channel();
            std::thread::spawn(move || {
                while let Ok(Some(frame)) = read_frame(&mut images_rx) {
                    let decoded = match RelayFrame::decode(&frame).expect("trame") {
                        RelayFrame::Control(json) => Out::Control(
                            DesktopControl::parse_from(&json, LegRole::Agent).expect("contrôle"),
                        ),
                        RelayFrame::Data(_) => Out::Image,
                        RelayFrame::Close(_) => panic!("fermeture inattendue"),
                    };
                    if out_tx.send(decoded).is_err() {
                        break;
                    }
                }
            });
            Self {
                controls: Some(controls),
                out,
                entered,
                gate: Some(gate),
                injected,
                served,
            }
        }

        fn send(&mut self, control: &DesktopControl) {
            let json = control.to_json().expect("encodage");
            let writer = self.controls.as_mut().expect("tube ouvert");
            write_frame(writer, &RelayFrame::Control(json).encode()).expect("envoi");
        }

        /// Attend qu'une capture commence (et reste bloquée jusqu'à [`Session::release`]).
        fn wait_capture(&self) {
            self.entered
                .recv_timeout(PATIENCE)
                .expect("capture commencée");
        }

        fn release(&self, captured: Captured) {
            self.gate
                .as_ref()
                .expect("capture tenue")
                .send(captured)
                .expect("libération");
        }

        /// Prochaine trame qui satisfait `wanted`, les autres étant ignorées.
        fn next(&self, wanted: impl Fn(&Out) -> bool) -> Out {
            loop {
                let out = self.out.recv_timeout(PATIENCE).expect("trame attendue");
                if wanted(&out) {
                    return out;
                }
            }
        }

        /// Fin de session : capture libérée, entrée fermée par le service.
        fn finish(mut self) {
            self.gate = None;
            self.controls = None;
            let result = self.served.join().expect("fil de la session");
            assert!(result.is_ok(), "{result:?}");
        }
    }

    /// Défaut L1 de la recette du lot 9 : un `ping` reçu pendant une capture ne l'attend pas. La
    /// capture est tenue bloquée par le test pendant tout l'échange : le `pong` ne peut sortir que
    /// d'un fil qui ne dépend pas d'elle.
    #[test]
    fn le_pong_part_pendant_une_capture_en_cours() {
        let mut session = Session::start();
        session.wait_capture();
        session.send(&DesktopControl::Ping { seq: 0xDEAD_BEEF });
        let pong = session.next(|out| matches!(out, Out::Control(DesktopControl::Pong { .. })));
        assert!(
            matches!(
                pong,
                Out::Control(DesktopControl::Pong { seq: 0xDEAD_BEEF })
            ),
            "{pong:?}"
        );
        // La capture n'a pas bougé : aucune image n'est partie pendant l'échange.
        assert!(
            session.out.try_iter().all(|out| !matches!(out, Out::Image)),
            "image produite alors que la capture était tenue"
        );
        session.release(Captured::New);
        session.next(|out| matches!(out, Out::Image));
        session.finish();
    }

    /// Même chose pour les entrées : une touche reçue pendant une capture est injectée sans
    /// attendre la fin de l'image (zone connue dès l'ouverture, avant la première image).
    #[test]
    fn une_entree_est_injectee_pendant_une_capture_en_cours() {
        let mut session = Session::start();
        session.wait_capture();
        session.send(&DesktopControl::Key {
            code: "KeyA".into(),
            down: true,
            input_seq: 1,
        });
        let actions = session
            .injected
            .recv_timeout(PATIENCE)
            .expect("entrée injectée pendant la capture");
        assert!(
            matches!(actions.as_slice(), [InputAction::Key { down: true, .. }]),
            "{actions:?}"
        );
        session.release(Captured::New);
        session.finish();
    }

    /// Les contrôles qui changent la capture y arrivent toujours : une image clé demandée après la
    /// première image en produit une autre, précédée de la description des écrans.
    #[test]
    fn une_image_cle_demandee_atteint_toujours_la_capture() {
        let mut session = Session::start();
        session.wait_capture();
        session.release(Captured::New);
        session.next(|out| matches!(out, Out::Image));
        session.wait_capture();
        session.send(&DesktopControl::RequestKeyframe);
        // Le fil de lecture traite les contrôles dans l'ordre : ce `pong` prouve que la demande
        // d'image clé est déjà remise à la capture.
        session.send(&DesktopControl::Ping { seq: 1 });
        session.next(|out| matches!(out, Out::Control(DesktopControl::Pong { seq: 1 })));
        session.release(Captured::Unchanged);
        session.next(|out| matches!(out, Out::Control(DesktopControl::Screens { .. })));
        session.wait_capture();
        session.release(Captured::Unchanged);
        session.next(|out| matches!(out, Out::Image));
        session.finish();
    }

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
        assert_eq!(route(&DesktopControl::Ping { seq: 3 }), Route::Pong);
        assert_eq!(
            route(&DesktopControl::Quality {
                max_kbps: 1000,
                max_fps: 10
            }),
            Route::Capture
        );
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
