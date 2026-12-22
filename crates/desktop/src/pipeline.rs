//! Chaîne de capture du processus assistant, indépendante du système : capture → (réduction) →
//! encodage → trame du relais. La capture et l'encodeur sont des traits ([`ScreenSource`],
//! [`FrameEncoder`]) : DXGI, GDI et Media Foundation sous Windows, des doublures dans les tests.
//!
//! **Un seul encodage par session**, quel que soit le nombre de spectateurs (CDC §4.3 mécanisme 5) :
//! cette chaîne produit un flux, le relais le diffuse. Elle réagit aux contrôles des spectateurs :
//!
//! - `request_keyframe` (envoyé par le relais à l'arrivée de chaque spectateur) : image clé, et
//!   description des écrans et de l'encodeur ;
//! - `select_screen` : autre zone capturée (un écran, ou tous assemblés), image clé ;
//! - `quality` : plafonds de débit et de cadence, sous lesquels le débit s'adapte au réseau
//!   ([`RateControl`]) : une image qui ne peut pas partir (file pleine) baisse le débit et force une
//!   image clé à la suivante, au lieu d'accumuler du retard.
//!
//! Le bureau Windows affiché est surveillé (bureau sécurisé : invite UAC, verrouillage, connexion) ;
//! une bascule est signalée (`desktop_changed`) et suivie d'une image clé. Un encodeur qui échoue
//! est remplacé par le suivant de la liste (H.264 matériel, logiciel, puis tuiles JPEG), annoncé.
//! Toutes les deux secondes : cadence, débit, images encodées et charge CPU du processus.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rmm_protocol::desktop::{
    DesktopControl, DesktopKind, VideoCodec, VideoFrame, VideoFrameHeader,
};
use rmm_protocol::relay::RelayFrame;

use crate::DesktopError;
use crate::geometry::{CaptureArea, Screen, capture_area};
use crate::pixels::Frame;
use crate::rate::{Pacer, RateControl};
use crate::watch::{BlackEpisode, FailureEpisode};

/// Période des mesures envoyées aux spectateurs.
pub const STATS_PERIOD: Duration = Duration::from_secs(2);
/// Période de la surveillance du bureau affiché.
pub const DESKTOP_CHECK_PERIOD: Duration = Duration::from_millis(250);
/// Échecs de capture consécutifs tolérés (bascule de bureau, changement de résolution…).
const MAX_CAPTURE_FAILURES: u32 = 100;

/// Encodeur en service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderInfo {
    pub codec: VideoCodec,
    pub hardware: bool,
    pub name: String,
}

/// Image encodée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

/// Encodeur vidéo. `E` : type d'erreur de la plateforme (qui sait reprendre un [`DesktopError`]).
pub trait FrameEncoder<E = DesktopError>: Send {
    fn info(&self) -> EncoderInfo;
    /// Encode `frame` ; `keyframe` force une image clé. `Ok(None)` : rien à envoyer.
    fn encode(
        &mut self,
        frame: &Frame,
        keyframe: bool,
        kbps: u32,
        fps: u8,
    ) -> Result<Option<Encoded>, E>;
}

/// Résultat d'une capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Captured {
    /// `frame` contient une nouvelle image.
    New,
    /// Rien n'a changé depuis la capture précédente.
    Unchanged,
}

/// Source des images.
pub trait ScreenSource<E = DesktopError>: Send {
    /// Écrans du poste, numérotés ([`crate::geometry::number_screens`]).
    fn screens(&mut self) -> Result<Vec<Screen>, E>;
    /// Capture `area` dans `frame`, déjà dimensionnée à `width × height` pixels du poste (le coin
    /// haut gauche de la zone, dimensions paires).
    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, E>;
    /// Bureau Windows affiché ; la source bascule dessus s'il a changé.
    fn desktop(&mut self) -> DesktopKind;
    /// Relevé technique d'une capture de `area` restée noire, pour le journal ; jamais de contenu
    /// d'écran. `None` : rien à ajouter.
    fn diagnose(&mut self, _area: &CaptureArea) -> Option<String> {
        None
    }
}

/// Mesures de la fenêtre en cours.
#[derive(Debug)]
struct Window {
    started: Instant,
    frames: u32,
    bytes: u64,
}

/// La chaîne de capture d'une session.
pub struct Pipeline<E = DesktopError> {
    source: Box<dyn ScreenSource<E>>,
    encoders: Vec<Box<dyn FrameEncoder<E>>>,
    cpu: Box<dyn FnMut() -> u32 + Send>,
    input_seq: Arc<AtomicU32>,
    screens: Vec<Screen>,
    selection: Option<u8>,
    area: Option<CaptureArea>,
    frame: Frame,
    rate: RateControl,
    pacer: Pacer,
    force_keyframe: bool,
    announce: bool,
    desktop: DesktopKind,
    desktop_checked: Option<Instant>,
    started: Instant,
    window: Window,
    frames_encoded: u64,
    capture_failures: u32,
    failure: FailureEpisode,
    black: BlackEpisode,
}

impl<E: From<DesktopError> + std::fmt::Display> Pipeline<E> {
    /// `encoders` : par ordre de préférence (au moins un) ; `cpu` : charge CPU du processus en pour
    /// mille ; `input_seq` : dernière entrée injectée (fil des entrées).
    pub fn new(
        mut source: Box<dyn ScreenSource<E>>,
        encoders: Vec<Box<dyn FrameEncoder<E>>>,
        cpu: Box<dyn FnMut() -> u32 + Send>,
        input_seq: Arc<AtomicU32>,
        now: Instant,
    ) -> Result<Self, E> {
        if encoders.is_empty() {
            return Err(DesktopError::other("bureau distant", "aucun encodeur").into());
        }
        let screens = source.screens()?;
        let selection = screens
            .iter()
            .find(|s| s.primary)
            .or(screens.first())
            .map(|s| s.index);
        let area = capture_area(&screens, selection);
        Ok(Self {
            source,
            encoders,
            cpu,
            input_seq,
            screens,
            selection,
            area,
            frame: Frame::default(),
            rate: RateControl::default(),
            pacer: Pacer::default(),
            force_keyframe: true,
            announce: true,
            desktop: DesktopKind::Default,
            desktop_checked: None,
            started: now,
            window: Window {
                started: now,
                frames: 0,
                bytes: 0,
            },
            frames_encoded: 0,
            capture_failures: 0,
            failure: FailureEpisode::default(),
            black: BlackEpisode::default(),
        })
    }

    /// Zone capturée (traduction des entrées).
    pub fn area(&self) -> Option<CaptureArea> {
        self.area
    }

    /// Écrans connus.
    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    pub fn encoder_info(&self) -> Option<EncoderInfo> {
        self.encoders.first().map(|encoder| encoder.info())
    }

    /// Temps à attendre avant la prochaine capture.
    pub fn wait(&self, now: Instant) -> Duration {
        self.pacer.wait(now)
    }

    /// Contrôle d'un spectateur qui concerne la capture (les entrées vont au fil des entrées).
    /// Rend la trame à renvoyer tout de suite, sans attendre d'image : `pong` à un `ping` (mesure
    /// du temps d'aller-retour par le navigateur).
    pub fn handle(&mut self, control: &DesktopControl) -> Option<RelayFrame> {
        match control {
            DesktopControl::Ping { seq } => {
                return self::control(&DesktopControl::Pong { seq: *seq });
            }
            DesktopControl::RequestKeyframe => {
                self.force_keyframe = true;
                self.announce = true;
            }
            DesktopControl::SelectScreen { screen } => {
                self.selection = *screen;
                self.area = capture_area(&self.screens, self.selection);
                self.selection = self.area.and_then(|area| area.screen).or(*screen);
                self.force_keyframe = true;
                self.announce = true;
            }
            DesktopControl::Quality { max_kbps, max_fps } => {
                self.rate.set_max(*max_kbps);
                self.pacer.set_fps(*max_fps);
            }
            _ => {}
        }
        None
    }

    fn refresh_screens(&mut self) {
        match self.source.screens() {
            Ok(screens) => {
                self.screens = screens;
                self.area = capture_area(&self.screens, self.selection);
                self.announce = true;
            }
            Err(error) => tracing::debug!(%error, "écrans illisibles"),
        }
        self.force_keyframe = true;
    }

    /// Un pas de la boucle : surveillance du bureau, annonces, mesures, et une image si c'est
    /// l'heure. `sink` reçoit les trames ; il rend `false` si la file vers le relais est pleine.
    pub fn step(
        &mut self,
        now: Instant,
        sink: &mut dyn FnMut(RelayFrame) -> bool,
    ) -> Result<(), E> {
        if self
            .desktop_checked
            .is_none_or(|at| now.duration_since(at) >= DESKTOP_CHECK_PERIOD)
        {
            self.desktop_checked = Some(now);
            let desktop = self.source.desktop();
            if desktop != self.desktop {
                self.desktop = desktop;
                emit(sink, &DesktopControl::DesktopChanged { desktop });
                self.refresh_screens();
            }
        }
        if self.announce {
            self.announce = false;
            emit(
                sink,
                &DesktopControl::Screens {
                    screens: self.screens.iter().map(Screen::info).collect(),
                    selected: self.selection,
                },
            );
            if let Some(info) = self.encoder_info() {
                emit(
                    sink,
                    &DesktopControl::Encoder {
                        codec: info.codec,
                        hardware: info.hardware,
                        name: info.name,
                    },
                );
            }
        }
        if now.duration_since(self.window.started) >= STATS_PERIOD {
            self.send_stats(now, sink);
        }
        if !self.pacer.due(now) {
            return Ok(());
        }
        let Some(area) = self.area else {
            self.refresh_screens();
            return self.capture_failed(now, DesktopError::other("capture", "aucun écran").into());
        };
        let (width, height) = area.encoded_size();
        self.frame.resize(width * area.scale, height * area.scale);
        let new = match self.source.capture(&area, &mut self.frame) {
            Ok(captured) => captured == Captured::New,
            Err(error) => {
                self.refresh_screens();
                return self.capture_failed(now, error);
            }
        };
        self.capture_failures = 0;
        // Avant le retour « rien n'a changé » : un écran noir ne change pas.
        let frame = &self.frame;
        if self
            .black
            .captured(now, new, self.force_keyframe, || frame.is_black())
        {
            let details = self.source.diagnose(&area).unwrap_or_default();
            tracing::warn!(
                width = self.frame.width,
                height = self.frame.height,
                desktop = ?self.desktop,
                %details,
                "image clé entièrement noire : la capture réussit mais ne rend aucun pixel visible"
            );
        }
        if !new && !self.force_keyframe {
            return Ok(());
        }
        let half;
        let image = if area.scale > 1 {
            half = self.frame.half();
            &half
        } else {
            &self.frame
        };
        let encoded = loop {
            let Some(encoder) = self.encoders.first_mut() else {
                return Err(DesktopError::other("bureau distant", "aucun encodeur").into());
            };
            match encoder.encode(
                image,
                self.force_keyframe,
                self.rate.kbps(),
                self.pacer.fps(),
            ) {
                Ok(Some(encoded)) => break encoded,
                Ok(None) => return Ok(()),
                Err(error) if self.encoders.len() > 1 => {
                    tracing::warn!(%error, "encodeur en échec : passage au suivant");
                    self.encoders.remove(0);
                    self.force_keyframe = true;
                    self.announce = true;
                }
                Err(error) => return Err(error),
            }
        };
        let Some(info) = self.encoder_info() else {
            return Ok(());
        };
        let header = VideoFrameHeader {
            codec: info.codec,
            keyframe: encoded.keyframe,
            screen: area.screen_code(),
            width: u16::try_from(image.width).unwrap_or(u16::MAX),
            height: u16::try_from(image.height).unwrap_or(u16::MAX),
            timestamp_us: u64::try_from(now.duration_since(self.started).as_micros())
                .unwrap_or(u64::MAX),
            input_seq: self.input_seq.load(Ordering::SeqCst),
        };
        let bytes = encoded.data.len();
        let frame = VideoFrame {
            header,
            body: encoded.data,
        };
        self.frames_encoded += 1;
        if sink(RelayFrame::Data(frame.encode())) {
            self.rate.delivered(now);
            if encoded.keyframe {
                self.force_keyframe = false;
            }
            self.window.frames += 1;
            self.window.bytes += bytes as u64;
        } else {
            // Réseau plus lent que l'encodeur : image sautée, débit réduit, et la suivante est une
            // image clé (le décodeur n'a pas reçu celle-ci).
            self.rate.congested(now);
            self.force_keyframe = true;
        }
        Ok(())
    }

    fn capture_failed(&mut self, now: Instant, error: E) -> Result<(), E> {
        self.capture_failures += 1;
        if self.failure.failed(now) {
            tracing::warn!(%error, "capture d'écran en échec (signalée une fois par épisode)");
        }
        if self.capture_failures >= MAX_CAPTURE_FAILURES {
            return Err(error);
        }
        tracing::debug!(%error, failures = self.capture_failures, "capture impossible pour l'instant");
        Ok(())
    }

    fn send_stats(&mut self, now: Instant, sink: &mut dyn FnMut(RelayFrame) -> bool) {
        let elapsed = now
            .duration_since(self.window.started)
            .as_secs_f64()
            .max(0.001);
        let fps = (f64::from(self.window.frames) / elapsed).round();
        let kbps = (self.window.bytes as f64 * 8.0 / 1000.0 / elapsed).round();
        emit(
            sink,
            &DesktopControl::Stats {
                fps: fps as u16,
                kbps: kbps as u32,
                frames_encoded: self.frames_encoded,
                cpu_permille: (self.cpu)(),
            },
        );
        self.window = Window {
            started: now,
            frames: 0,
            bytes: 0,
        };
    }
}

/// Trame d'un contrôle ; `None` (journalisé) si l'encodage échoue.
fn control(control: &DesktopControl) -> Option<RelayFrame> {
    match control.to_json() {
        Ok(json) => Some(RelayFrame::Control(json)),
        Err(error) => {
            tracing::warn!(%error, "contrôle de bureau non encodé : ignoré");
            None
        }
    }
}

/// Passe un contrôle à `sink` (rien si l'encodage échoue, voir [`control`]). Comme avant, une file
/// pleine n'est pas une erreur : l'annonce sera refaite.
fn emit(sink: &mut dyn FnMut(RelayFrame) -> bool, message: &DesktopControl) {
    if let Some(frame) = control(message) {
        sink(frame);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use rmm_protocol::desktop::ALL_SCREENS;

    use super::*;
    use crate::geometry::{Rect, number_screens};

    /// Source programmable : chaque capture rend `next` (ou une erreur), sur le bureau `desktop`.
    struct FakeSource {
        state: Arc<Mutex<SourceState>>,
    }

    struct SourceState {
        next: Result<Captured, DesktopError>,
        desktop: DesktopKind,
        captured: Vec<(Option<u8>, u32, u32)>,
        diagnosed: u32,
    }

    impl ScreenSource for FakeSource {
        fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
            Ok(number_screens(vec![
                Screen {
                    index: 0,
                    name: "DISPLAY1".into(),
                    rect: Rect::new(0, 0, 1920, 1080),
                    primary: true,
                },
                Screen {
                    index: 0,
                    name: "DISPLAY2".into(),
                    rect: Rect::new(1920, 0, 1280, 1024),
                    primary: false,
                },
            ]))
        }

        fn capture(
            &mut self,
            area: &CaptureArea,
            frame: &mut Frame,
        ) -> Result<Captured, DesktopError> {
            let mut state = self.state.lock().expect("état");
            state
                .captured
                .push((area.screen, frame.width, frame.height));
            state.next.clone()
        }

        fn desktop(&mut self) -> DesktopKind {
            self.state.lock().expect("état").desktop
        }

        fn diagnose(&mut self, _area: &CaptureArea) -> Option<String> {
            self.state.lock().expect("état").diagnosed += 1;
            None
        }
    }

    /// Encodeur qui retient ce qu'on lui demande ; `fail` le fait échouer.
    struct FakeEncoder {
        name: &'static str,
        fail: Arc<Mutex<bool>>,
        calls: Arc<Mutex<Vec<(bool, u32)>>>,
    }

    impl FrameEncoder for FakeEncoder {
        fn info(&self) -> EncoderInfo {
            EncoderInfo {
                codec: VideoCodec::H264,
                hardware: self.name == "matériel",
                name: self.name.to_owned(),
            }
        }

        fn encode(
            &mut self,
            _frame: &Frame,
            keyframe: bool,
            kbps: u32,
            _fps: u8,
        ) -> Result<Option<Encoded>, DesktopError> {
            if *self.fail.lock().expect("drapeau") {
                return Err(DesktopError::other("encodeur", "panne"));
            }
            self.calls.lock().expect("appels").push((keyframe, kbps));
            Ok(Some(Encoded {
                data: vec![0, 0, 0, 1, if keyframe { 0x65 } else { 0x41 }],
                keyframe,
            }))
        }
    }

    struct Harness {
        pipeline: Pipeline,
        source: Arc<Mutex<SourceState>>,
        fail: Arc<Mutex<bool>>,
        calls: Arc<Mutex<Vec<(bool, u32)>>>,
        input: Arc<AtomicU32>,
        start: Instant,
    }

    fn harness() -> Harness {
        let source = Arc::new(Mutex::new(SourceState {
            next: Ok(Captured::New),
            desktop: DesktopKind::Default,
            captured: Vec::new(),
            diagnosed: 0,
        }));
        let fail = Arc::new(Mutex::new(false));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let input = Arc::new(AtomicU32::new(0));
        let start = Instant::now();
        let encoders: Vec<Box<dyn FrameEncoder>> = vec![
            Box::new(FakeEncoder {
                name: "matériel",
                fail: Arc::clone(&fail),
                calls: Arc::clone(&calls),
            }),
            Box::new(FakeEncoder {
                name: "logiciel",
                fail: Arc::new(Mutex::new(false)),
                calls: Arc::clone(&calls),
            }),
        ];
        let pipeline = Pipeline::new(
            Box::new(FakeSource {
                state: Arc::clone(&source),
            }),
            encoders,
            Box::new(|| 42),
            Arc::clone(&input),
            start,
        )
        .expect("chaîne");
        Harness {
            pipeline,
            source,
            fail,
            calls,
            input,
            start,
        }
    }

    /// Trames produites par un pas, à l'instant `start + at_ms`.
    fn step(h: &mut Harness, at_ms: u64, accept: bool) -> Vec<RelayFrame> {
        let mut out = Vec::new();
        h.pipeline
            .step(h.start + Duration::from_millis(at_ms), &mut |frame| {
                out.push(frame);
                accept
            })
            .expect("pas");
        out
    }

    fn controls(frames: &[RelayFrame]) -> Vec<DesktopControl> {
        frames
            .iter()
            .filter_map(|frame| match frame {
                RelayFrame::Control(json) => serde_json::from_slice(json).ok(),
                _ => None,
            })
            .collect()
    }

    fn videos(frames: &[RelayFrame]) -> Vec<VideoFrameHeader> {
        frames
            .iter()
            .filter_map(|frame| match frame {
                RelayFrame::Data(bytes) => VideoFrameHeader::decode(bytes).ok(),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn la_premiere_image_est_une_image_cle_precedee_des_ecrans_et_de_l_encodeur() {
        let mut h = harness();
        h.input.store(7, Ordering::SeqCst);
        let frames = step(&mut h, 0, true);
        let controls = controls(&frames);
        assert!(matches!(
            &controls[0],
            DesktopControl::Screens { screens, selected: Some(0) } if screens.len() == 2
        ));
        assert!(matches!(
            &controls[1],
            DesktopControl::Encoder { hardware: true, name, .. } if name == "matériel"
        ));
        let video = videos(&frames);
        assert_eq!(video.len(), 1);
        assert!(video[0].keyframe);
        assert_eq!(
            (video[0].screen, video[0].width, video[0].height),
            (0, 1920, 1080)
        );
        assert_eq!(video[0].input_seq, 7);

        // Écran inchangé : rien ; cadence plafonnée : pas de capture avant l'intervalle.
        h.source.lock().expect("état").next = Ok(Captured::Unchanged);
        assert!(step(&mut h, 40, true).is_empty());
        assert!(step(&mut h, 50, true).is_empty());
        assert_eq!(h.source.lock().expect("état").captured.len(), 2);
    }

    #[test]
    fn un_ping_recoit_son_pong_aussitot_sans_attendre_d_image() {
        let mut h = harness();
        step(&mut h, 0, true);
        let captured = h.source.lock().expect("état").captured.len();
        let json = match h
            .pipeline
            .handle(&DesktopControl::Ping { seq: 0xDEAD_BEEF })
        {
            Some(RelayFrame::Control(json)) => json,
            other => panic!("pong attendu, reçu {other:?}"),
        };
        assert_eq!(
            DesktopControl::parse_from(&json, rmm_protocol::relay::LegRole::Agent),
            Ok(DesktopControl::Pong { seq: 0xDEAD_BEEF })
        );
        assert_eq!(
            h.source.lock().expect("état").captured.len(),
            captured,
            "aucune capture pour répondre"
        );
        // Les autres contrôles ne renvoient rien d'eux-mêmes.
        assert!(
            h.pipeline
                .handle(&DesktopControl::RequestKeyframe)
                .is_none()
        );
    }

    #[test]
    fn une_demande_d_image_cle_la_produit_meme_si_rien_ne_change() {
        let mut h = harness();
        step(&mut h, 0, true);
        h.source.lock().expect("état").next = Ok(Captured::Unchanged);
        h.pipeline.handle(&DesktopControl::RequestKeyframe);
        let frames = step(&mut h, 40, true);
        assert_eq!(controls(&frames).len(), 2, "écrans et encodeur renvoyés");
        assert!(videos(&frames)[0].keyframe);
        h.source.lock().expect("état").next = Ok(Captured::New);
        assert!(!videos(&step(&mut h, 80, true))[0].keyframe);
    }

    #[test]
    fn choisir_tous_les_ecrans_change_la_zone_et_force_une_image_cle() {
        let mut h = harness();
        step(&mut h, 0, true);
        h.pipeline
            .handle(&DesktopControl::SelectScreen { screen: None });
        let frames = step(&mut h, 40, true);
        assert!(matches!(
            controls(&frames)[0],
            DesktopControl::Screens { selected: None, .. }
        ));
        let video = videos(&frames);
        assert!(video[0].keyframe);
        assert_eq!(
            (video[0].screen, video[0].width, video[0].height),
            (ALL_SCREENS, 3200, 1080)
        );
        h.pipeline
            .handle(&DesktopControl::SelectScreen { screen: Some(1) });
        let video = videos(&step(&mut h, 80, true));
        assert_eq!(
            (video[0].screen, video[0].width, video[0].height),
            (1, 1280, 1024)
        );
    }

    #[test]
    fn une_file_pleine_baisse_le_debit_et_force_une_image_cle() {
        let mut h = harness();
        step(&mut h, 0, true);
        step(&mut h, 40, false);
        step(&mut h, 80, true);
        let calls = h.calls.lock().expect("appels").clone();
        assert_eq!(calls[0], (true, 4000));
        assert_eq!(calls[1], (false, 4000));
        assert_eq!(calls[2], (true, 2800), "image clé, débit réduit");
        h.pipeline.handle(&DesktopControl::Quality {
            max_kbps: 1000,
            max_fps: 10,
        });
        step(&mut h, 200, true);
        assert_eq!(h.calls.lock().expect("appels").last(), Some(&(false, 1000)));
    }

    #[test]
    fn la_bascule_sur_le_bureau_securise_est_signalee_et_suivie_d_une_image_cle() {
        let mut h = harness();
        step(&mut h, 0, true);
        h.source.lock().expect("état").desktop = DesktopKind::Secure;
        let frames = step(&mut h, 300, true);
        assert_eq!(
            controls(&frames)[0],
            DesktopControl::DesktopChanged {
                desktop: DesktopKind::Secure
            }
        );
        assert!(videos(&frames)[0].keyframe);
    }

    #[test]
    fn un_encodeur_en_panne_est_remplace_par_le_suivant() {
        let mut h = harness();
        step(&mut h, 0, true);
        *h.fail.lock().expect("drapeau") = true;
        let frames = step(&mut h, 40, true);
        assert!(
            controls(&frames)
                .iter()
                .all(|c| !matches!(c, DesktopControl::Encoder { .. }))
        );
        assert!(
            videos(&frames)[0].keyframe,
            "le nouvel encodeur part d'une image clé"
        );
        let frames = step(&mut h, 80, true);
        assert!(controls(&frames).iter().any(
            |c| matches!(c, DesktopControl::Encoder { name, hardware: false, .. } if name == "logiciel")
        ));
    }

    #[test]
    fn les_mesures_partent_toutes_les_deux_secondes() {
        let mut h = harness();
        step(&mut h, 0, true);
        for i in 1..50 {
            step(&mut h, i * 40, true);
        }
        let frames = step(&mut h, 2000, true);
        let stats = controls(&frames)
            .into_iter()
            .find_map(|c| match c {
                DesktopControl::Stats {
                    fps,
                    frames_encoded,
                    cpu_permille,
                    ..
                } => Some((fps, frames_encoded, cpu_permille)),
                _ => None,
            })
            .expect("mesures");
        assert_eq!(stats, (25, 50, 42));
    }

    #[test]
    fn un_ecran_noir_immobile_est_diagnostique_une_seule_fois() {
        let mut h = harness();
        // Comme GDI dans l'issue #334 : tampon noir, donc « inchangé » dès la première capture.
        h.source.lock().expect("état").next = Ok(Captured::Unchanged);
        assert!(videos(&step(&mut h, 0, true))[0].keyframe);
        assert!(videos(&step(&mut h, 500, true)).is_empty());
        assert_eq!(h.source.lock().expect("état").diagnosed, 0);
        for i in 1..5 {
            h.pipeline.handle(&DesktopControl::RequestKeyframe);
            step(&mut h, i * 1000, true);
        }
        assert_eq!(h.source.lock().expect("état").diagnosed, 1);
    }

    #[test]
    fn des_echecs_isoles_sur_un_ecran_immobile_ne_coupent_pas_la_session() {
        let mut h = harness();
        for i in 0..u64::from(MAX_CAPTURE_FAILURES) + 10 {
            h.source.lock().expect("état").next = Err(DesktopError::other("capture", "refus"));
            step(&mut h, i * 80, true);
            h.source.lock().expect("état").next = Ok(Captured::Unchanged);
            step(&mut h, i * 80 + 40, true);
        }
    }

    #[test]
    fn une_capture_en_echec_est_retentee_sans_couper_la_session() {
        let mut h = harness();
        h.source.lock().expect("état").next = Err(DesktopError::other("capture", "accès perdu"));
        assert!(videos(&step(&mut h, 0, true)).is_empty());
        h.source.lock().expect("état").next = Ok(Captured::New);
        assert!(videos(&step(&mut h, 40, true))[0].keyframe);
    }
}
