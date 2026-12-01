//! Bureau distant des sessions **Wayland** GNOME et KDE Plasma (ADR 0025, remplace l'ADR 0009 ;
//! note `docs/reference/wayland-gnome-kde.md`).
//!
//! Sous Wayland, ni la capture ni l'injection ne sont ouvertes à un client quelconque : elles passent
//! par les interfaces privilégiées du compositeur, sans dialogue à l'utilisateur :
//!
//! - **GNOME** ([`super::mutter`]) : sessions D-Bus `org.gnome.Mutter.RemoteDesktop` et
//!   `org.gnome.Mutter.ScreenCast` du bus de session (celles de gnome-remote-desktop) ;
//! - **KDE Plasma** ([`super::kwin`]) : protocoles Wayland de KWin `zkde_screencast_unstable_v1`
//!   (écrans) et `org_kde_kwin_fake_input` (entrées), autorisés pour `/usr/bin/rmm-agent` par le
//!   fichier `.desktop` livré par les paquets (Plasma 5.27 à 6.7 ; 6.8 ne restreint plus que les
//!   applications Flatpak et Snap).
//!
//! Dans les deux cas, l'image de chaque écran arrive par un flux PipeWire ([`super::pipewire`]) ;
//! [`WaylandSource`] assemble les écrans pour la chaîne de capture commune (`rmm-desktop`), et
//! [`WaylandInjector`] rejoue les entrées traduites par [`super::input`] (codes X11 → `evdev`,
//! positions du bureau → position dans un écran).

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rmm_desktop::DesktopError;
use rmm_desktop::geometry::{CaptureArea, Rect, Screen, number_screens};
use rmm_desktop::helper::report_failure;
use rmm_desktop::pipeline::{Captured, ScreenSource};
use rmm_desktop::pixels::Frame;
use rmm_protocol::desktop::DesktopKind;
use rmm_protocol::messages::DisplayFailure;

use super::input::InputAction;
use super::keymap::X_KEYCODE_OFFSET;
use super::pipewire::{Stream, StreamError};

/// Attente de la première image de tous les écrans (flux connectés ensemble).
const FIRST_IMAGE: Duration = Duration::from_secs(6);
/// Attente de l'ouverture de la session du compositeur. Avec [`FIRST_IMAGE`], sous le délai de
/// démarrage de l'assistant fixé par le service (20 s).
const COMPOSITOR_START: Duration = Duration::from_secs(8);

/// Compositeur Wayland pris en charge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compositor {
    /// GNOME Shell (Mutter).
    Gnome,
    /// KDE Plasma (KWin).
    Kde,
}

impl Compositor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gnome => "gnome",
            Self::Kde => "kde",
        }
    }
}

/// Compositeur d'une session, d'après son environnement : **premier** nom de `XDG_CURRENT_DESKTOP`
/// (`GNOME`, `ubuntu:GNOME`, `KDE`…), sinon `XDG_SESSION_DESKTOP` ou `DESKTOP_SESSION` (`gnome`,
/// `plasma`…). Les noms suivants de la liste ne comptent pas : un bureau qui ajoute `GNOME` par
/// compatibilité (`Budgie:GNOME`) n'a pas Mutter. `None` : autre compositeur (wlroots, Hyprland,
/// Budgie…), non pris en charge.
pub fn compositor(env: impl Fn(&str) -> Option<String>) -> Option<Compositor> {
    let named = |name: &str| -> Option<Compositor> {
        let name = name.trim().to_ascii_lowercase();
        if name == "gnome"
            || name.starts_with("gnome-")
            || name == "ubuntu"
            || name.starts_with("ubuntu-")
        {
            Some(Compositor::Gnome)
        } else if name == "kde" || name.starts_with("plasma") {
            Some(Compositor::Kde)
        } else {
            None
        }
    };
    if let Some(current) = env("XDG_CURRENT_DESKTOP").filter(|v| !v.trim().is_empty()) {
        return current.split(':').next().and_then(named);
    }
    ["XDG_SESSION_DESKTOP", "DESKTOP_SESSION"]
        .into_iter()
        .filter_map(&env)
        .find_map(|value| named(&value))
}

/// Un écran du compositeur : son flux PipeWire et sa place dans la disposition logique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub name: String,
    pub primary: bool,
    /// Position et taille logiques (repère des entrées du compositeur).
    pub logical: Rect,
    pub node: u32,
}

/// Entrées d'un compositeur (codes `evdev`, positions dans un écran).
pub trait Seat: Send {
    fn key(&self, evdev: u32, down: bool) -> Result<(), DesktopError>;
    /// Pointeur en `(x, y)`, en **pixels de l'image** de l'écran `output` (indice de [`Output`]),
    /// image de `size` pixels : Mutter attend les coordonnées du flux, KWin les convertit dans la
    /// disposition logique.
    fn motion(&self, output: usize, x: f64, y: f64, size: (u32, u32)) -> Result<(), DesktopError>;
    /// Bouton `BTN_*`.
    fn button(&self, button: u32, down: bool) -> Result<(), DesktopError>;
    /// `steps` crans (positif : vers le bas, ou vers la droite).
    fn scroll(&self, vertical: bool, steps: i32) -> Result<(), DesktopError>;
}

/// Ce que devient un bouton X11 (1 à 9) de [`InputAction::Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Button(u32),
    Scroll { vertical: bool, steps: i32 },
}

/// `BTN_LEFT`, `BTN_RIGHT`, `BTN_MIDDLE`, `BTN_SIDE`, `BTN_EXTRA` (`linux/input-event-codes.h`).
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_EXTRA: u32 = 0x114;

/// Bouton X11 → bouton `evdev` ou cran de molette (4 haut, 5 bas, 6 gauche, 7 droite).
pub fn pointer_action(x_button: u8) -> Option<PointerAction> {
    Some(match x_button {
        1 => PointerAction::Button(BTN_LEFT),
        2 => PointerAction::Button(BTN_MIDDLE),
        3 => PointerAction::Button(BTN_RIGHT),
        8 => PointerAction::Button(BTN_SIDE),
        9 => PointerAction::Button(BTN_EXTRA),
        4 => PointerAction::Scroll {
            vertical: true,
            steps: -1,
        },
        5 => PointerAction::Scroll {
            vertical: true,
            steps: 1,
        },
        6 => PointerAction::Scroll {
            vertical: false,
            steps: -1,
        },
        7 => PointerAction::Scroll {
            vertical: false,
            steps: 1,
        },
        _ => return None,
    })
}

/// Place de chaque écran dans l'image du bureau : sa position logique multipliée par la plus grande
/// échelle des écrans (taille de l'image reçue / taille logique), et la taille de son image. À
/// l'échelle 1 partout, c'est la disposition logique ; avec des échelles différentes, aucun écran
/// n'en recouvre un autre (un écran d'échelle plus petite laisse une marge noire).
pub fn image_layout(outputs: &[(Rect, (u32, u32))]) -> Vec<Rect> {
    let scale = outputs
        .iter()
        .filter(|(logical, _)| logical.width > 0)
        .map(|(logical, (width, _))| f64::from(*width) / f64::from(logical.width))
        .fold(1.0_f64, f64::max);
    let place = |v: i32| -> i32 {
        let scaled = (f64::from(v) * scale).round();
        scaled.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
    };
    outputs
        .iter()
        .map(|(logical, (width, height))| {
            Rect::new(place(logical.x), place(logical.y), *width, *height)
        })
        .collect()
}

/// Écran qui contient `(x, y)` (repère de l'image) et position dans l'image de cet écran.
/// `screens[i]` : rectangle de l'écran dans l'image. Hors de tout écran : le plus proche, position
/// ramenée dans ses bords.
pub fn locate(screens: &[Rect], x: i32, y: i32) -> Option<(usize, f64, f64)> {
    let distance = |rect: &Rect| -> i64 {
        let dx = (i64::from(rect.x) - i64::from(x))
            .max(i64::from(x) - (rect.right() - 1))
            .max(0);
        let dy = (i64::from(rect.y) - i64::from(y))
            .max(i64::from(y) - (rect.bottom() - 1))
            .max(0);
        dx * dx + dy * dy
    };
    let (index, image) = screens
        .iter()
        .enumerate()
        .filter(|(_, image)| !image.is_empty())
        .min_by_key(|(_, image)| distance(image))?;
    let axis = |pos: i32, origin: i32, extent: u32| -> f64 {
        (i64::from(pos) - i64::from(origin)).clamp(0, i64::from(extent) - 1) as f64
    };
    Some((
        index,
        axis(x, image.x, image.width),
        axis(y, image.y, image.height),
    ))
}

/// Rejoue les actions de [`super::input`] sur un [`Seat`].
pub struct WaylandInjector<S> {
    seat: S,
    /// Rectangle de chaque écran dans l'image, dans l'ordre des [`Output`].
    screens: Vec<Rect>,
}

impl<S: Seat> WaylandInjector<S> {
    pub fn new(seat: S, screens: Vec<Rect>) -> Self {
        Self { seat, screens }
    }

    pub fn inject(&self, actions: &[InputAction]) -> Result<(), DesktopError> {
        for action in actions {
            match *action {
                InputAction::Key { keycode, down } => {
                    let Some(evdev) = keycode.checked_sub(X_KEYCODE_OFFSET) else {
                        continue;
                    };
                    self.seat.key(u32::from(evdev), down)?;
                }
                InputAction::Move { x, y } => {
                    if let Some((output, x, y)) = locate(&self.screens, i32::from(x), i32::from(y))
                    {
                        let rect = self.screens[output];
                        self.seat.motion(output, x, y, (rect.width, rect.height))?;
                    }
                }
                InputAction::Button { button, down } => match pointer_action(button) {
                    Some(PointerAction::Button(button)) => self.seat.button(button, down)?,
                    // Un cran est un clic (enfoncé puis relâché) : un seul pas, à l'enfoncement.
                    Some(PointerAction::Scroll { vertical, steps }) if down => {
                        self.seat.scroll(vertical, steps)?;
                    }
                    _ => {}
                },
            }
        }
        Ok(())
    }
}

/// Un écran capturé : son flux et sa place dans l'image du bureau.
struct CapturedOutput {
    screen: Screen,
    stream: Stream,
}

/// Source des images : un flux PipeWire par écran, assemblés à leur position.
pub struct WaylandSource {
    outputs: Vec<CapturedOutput>,
    /// Le compositeur a fermé le partage ([`Opened::closed`]).
    closed: Arc<AtomicBool>,
    /// Zone et taille de l'image de la dernière capture : tout est recopié quand elles changent.
    last: Option<(CaptureArea, (u32, u32))>,
}

impl WaylandSource {
    /// Écrans placés dans l'image par [`image_layout`] ; `closed` : fin du partage annoncée par le
    /// compositeur.
    pub fn new(outputs: Vec<(Output, Stream)>, closed: Arc<AtomicBool>) -> Self {
        let sizes: Vec<(Rect, (u32, u32))> = outputs
            .iter()
            .map(|(output, stream)| (output.logical, stream.size()))
            .collect();
        let outputs = outputs
            .into_iter()
            .zip(image_layout(&sizes))
            .map(|((output, stream), rect)| CapturedOutput {
                screen: Screen {
                    index: 0,
                    name: output.name,
                    rect,
                    primary: output.primary,
                },
                stream,
            })
            .collect();
        Self {
            outputs,
            closed,
            last: None,
        }
    }

    /// Rectangle de chaque écran dans l'image, dans l'ordre des [`Output`].
    pub fn image_rects(&self) -> Vec<Rect> {
        self.outputs.iter().map(|o| o.screen.rect).collect()
    }
}

impl ScreenSource for WaylandSource {
    fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
        Ok(number_screens(
            self.outputs.iter().map(|o| o.screen.clone()).collect(),
        ))
    }

    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, DesktopError> {
        // Session verrouillée (GNOME), partage arrêté par l'utilisateur, écran retiré : le flux ne
        // dit rien (il attend un nœud qui ne revient pas) ; la session se termine au lieu de
        // montrer une image figée.
        if self.closed.load(Ordering::Relaxed) {
            return Err(DesktopError::other(
                "bureau Wayland",
                "le compositeur a fermé le partage (session verrouillée ou partage arrêté)",
            ));
        }
        let current = (*area, (frame.width, frame.height));
        let force = self.last != Some(current);
        if force {
            frame.data.fill(0);
        }
        let mut changed = false;
        for output in &mut self.outputs {
            let rect = output.screen.rect;
            let (dx, dy) = (
                i64::from(rect.x) - i64::from(area.rect.x),
                i64::from(rect.y) - i64::from(area.rect.y),
            );
            let (Ok(dx), Ok(dy)) = (u32::try_from(dx), u32::try_from(dy)) else {
                continue;
            };
            if dx >= frame.width || dy >= frame.height {
                continue;
            }
            changed |= output.stream.copy_into(frame, dx, dy, force)?;
        }
        self.last = Some(current);
        Ok(if changed || force {
            Captured::New
        } else {
            Captured::Unchanged
        })
    }

    fn desktop(&mut self) -> DesktopKind {
        DesktopKind::Default
    }
}

/// Échec de démarrage, rapporté au service avant de quitter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartFailure {
    pub cause: DisplayFailure,
    pub detail: String,
}

impl From<StreamError> for StartFailure {
    fn from(error: StreamError) -> Self {
        let cause = match error {
            StreamError::Library(_) | StreamError::Connect(_) => {
                DisplayFailure::PipewireUnavailable
            }
            StreamError::NoImage(_) => DisplayFailure::Other,
        };
        Self {
            cause,
            detail: error.to_string(),
        }
    }
}

/// Session du compositeur ouverte : écrans et entrées.
pub struct Opened {
    pub outputs: Vec<Output>,
    pub seat: Box<dyn Seat>,
    /// Passe à `true` quand le compositeur ferme le partage (Mutter : signal `Closed` de la session ;
    /// KWin : événement `closed` d'un flux).
    pub closed: Arc<AtomicBool>,
}

impl Seat for Box<dyn Seat> {
    fn key(&self, evdev: u32, down: bool) -> Result<(), DesktopError> {
        (**self).key(evdev, down)
    }
    fn motion(&self, output: usize, x: f64, y: f64, size: (u32, u32)) -> Result<(), DesktopError> {
        (**self).motion(output, x, y, size)
    }
    fn button(&self, button: u32, down: bool) -> Result<(), DesktopError> {
        (**self).button(button, down)
    }
    fn scroll(&self, vertical: bool, steps: i32) -> Result<(), DesktopError> {
        (**self).scroll(vertical, steps)
    }
}

fn open(compositor: Compositor) -> Result<Opened, StartFailure> {
    match compositor {
        Compositor::Gnome => super::mutter::open_seat(COMPOSITOR_START),
        Compositor::Kde => super::kwin::open_seat(COMPOSITOR_START),
    }
}

/// Assistant de bureau d'une session Wayland `compositor` : même contrat que l'assistant X11
/// (compte rendu de démarrage, puis images et contrôles sur les tubes standard).
pub fn run_helper(
    compositor: Compositor,
    controls: impl Read + Send + 'static,
    mut images: impl Write + Send + 'static,
) -> Result<(), DesktopError> {
    let started = open(compositor).and_then(|opened| {
        // Tous les flux se connectent d'abord, puis la première image de chacun est attendue dans
        // un même délai : le démarrage reste sous celui du service (`HELPER_STARTUP`, 20 s) quel
        // que soit le nombre d'écrans.
        let mut streams = opened
            .outputs
            .iter()
            .map(|output| Stream::connect(output.node))
            .collect::<Result<Vec<_>, _>>()?;
        let deadline = Instant::now() + FIRST_IMAGE;
        for stream in &mut streams {
            stream.wait_first(deadline)?;
        }
        Ok((opened, streams))
    });
    let (opened, streams) = match started {
        Ok(started) => started,
        Err(failure) => {
            tracing::error!(compositor = compositor.as_str(), cause = ?failure.cause, detail = %failure.detail, "bureau Wayland indisponible");
            report_failure(&mut images, failure.cause, &failure.detail);
            return Err(DesktopError::other("bureau Wayland", failure.detail));
        }
    };
    let source = WaylandSource::new(
        opened.outputs.into_iter().zip(streams).collect(),
        opened.closed,
    );
    let screens = source.image_rects();
    tracing::info!(
        compositor = compositor.as_str(),
        ?screens,
        "bureau Wayland ouvert"
    );
    let injector = WaylandInjector::new(opened.seat, screens);
    super::helper::start(
        Box::new(source),
        controls,
        images,
        move |actions: &[InputAction]| injector.inject(actions),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn le_compositeur_se_lit_dans_l_environnement_de_la_session() {
        type Case<'a> = (&'a [(&'a str, &'a str)], Option<Compositor>);
        let cases: &[Case<'_>] = &[
            (&[("XDG_CURRENT_DESKTOP", "GNOME")], Some(Compositor::Gnome)),
            (
                &[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")],
                Some(Compositor::Gnome),
            ),
            (
                &[("XDG_CURRENT_DESKTOP", "GNOME-Classic:GNOME")],
                Some(Compositor::Gnome),
            ),
            (&[("XDG_CURRENT_DESKTOP", "KDE")], Some(Compositor::Kde)),
            (&[("XDG_CURRENT_DESKTOP", "sway")], None),
            (
                &[
                    ("XDG_CURRENT_DESKTOP", "Hyprland"),
                    ("DESKTOP_SESSION", "gnome"),
                ],
                None,
            ),
            // Budgie (labwc) se déclare compatible GNOME, sans Mutter.
            (&[("XDG_CURRENT_DESKTOP", "Budgie:GNOME")], None),
            (
                &[("XDG_CURRENT_DESKTOP", "ubuntu-wayland:GNOME")],
                Some(Compositor::Gnome),
            ),
            (&[("XDG_SESSION_DESKTOP", "plasma")], Some(Compositor::Kde)),
            (
                &[("XDG_CURRENT_DESKTOP", " "), ("DESKTOP_SESSION", "gnome")],
                Some(Compositor::Gnome),
            ),
            (&[], None),
        ];
        for (pairs, expected) in cases {
            assert_eq!(compositor(env(pairs)), *expected, "{pairs:?}");
        }
    }

    #[test]
    fn les_boutons_x11_deviennent_des_boutons_evdev_ou_des_crans() {
        assert_eq!(pointer_action(1), Some(PointerAction::Button(0x110)));
        assert_eq!(pointer_action(2), Some(PointerAction::Button(0x112)));
        assert_eq!(pointer_action(3), Some(PointerAction::Button(0x111)));
        assert_eq!(pointer_action(8), Some(PointerAction::Button(0x113)));
        assert_eq!(pointer_action(9), Some(PointerAction::Button(0x114)));
        assert_eq!(
            pointer_action(4),
            Some(PointerAction::Scroll {
                vertical: true,
                steps: -1
            })
        );
        assert_eq!(
            pointer_action(7),
            Some(PointerAction::Scroll {
                vertical: false,
                steps: 1
            })
        );
        assert_eq!(pointer_action(10), None);
    }

    #[test]
    fn les_ecrans_sont_places_sans_se_recouvrir_quelle_que_soit_leur_echelle() {
        // Échelle 1 partout : la disposition logique.
        assert_eq!(
            image_layout(&[
                (Rect::new(0, 0, 1280, 800), (1280, 800)),
                (Rect::new(1280, 0, 1024, 768), (1024, 768)),
            ]),
            vec![Rect::new(0, 0, 1280, 800), Rect::new(1280, 0, 1024, 768)]
        );
        // Portable à l'échelle 2 (1280×720 logiques, image 2560×1440) et écran externe à
        // l'échelle 1 à droite : l'écran externe commence après l'image du portable.
        let layout = image_layout(&[
            (Rect::new(0, 0, 1280, 720), (2560, 1440)),
            (Rect::new(1280, 0, 1920, 1080), (1920, 1080)),
        ]);
        assert_eq!(
            layout,
            vec![Rect::new(0, 0, 2560, 1440), Rect::new(2560, 0, 1920, 1080)]
        );
        assert!(layout[0].right() <= i64::from(layout[1].x));
        // Écran à gauche de l'origine : position négative conservée.
        assert_eq!(
            image_layout(&[(Rect::new(-1920, 0, 1920, 1080), (1920, 1080))]),
            vec![Rect::new(-1920, 0, 1920, 1080)]
        );
        assert_eq!(image_layout(&[]), Vec::<Rect>::new());
    }

    #[test]
    fn une_position_de_l_image_devient_une_position_dans_l_image_d_un_ecran() {
        let screens = vec![Rect::new(0, 0, 2560, 1440), Rect::new(2560, 0, 1920, 1080)];
        assert_eq!(locate(&screens, 100, 50), Some((0, 100.0, 50.0)));
        assert_eq!(locate(&screens, 2560 + 1000, 400), Some((1, 1000.0, 400.0)));
        // Hors des écrans (sous l'écran 1, plus court) : ramené dans le plus proche.
        assert_eq!(locate(&screens, 3000, 1300), Some((1, 440.0, 1079.0)));
        assert_eq!(locate(&[], 0, 0), None);
    }

    #[test]
    fn un_partage_ferme_par_le_compositeur_termine_la_capture() {
        let closed = Arc::new(AtomicBool::new(false));
        let mut source = WaylandSource::new(Vec::new(), Arc::clone(&closed));
        let area = CaptureArea {
            screen: None,
            rect: Rect::new(0, 0, 2, 2),
            scale: 1,
        };
        let mut frame = Frame::new(2, 2);
        assert!(source.capture(&area, &mut frame).is_ok());
        closed.store(true, Ordering::Relaxed);
        let Err(error) = source.capture(&area, &mut frame) else {
            panic!("capture poursuivie après la fermeture du partage");
        };
        assert!(error.to_string().contains("fermé le partage"), "{error}");
    }

    #[derive(Default)]
    struct Recorded(Mutex<Vec<String>>);

    impl Seat for Arc<Recorded> {
        fn key(&self, evdev: u32, down: bool) -> Result<(), DesktopError> {
            self.0
                .lock()
                .expect("relevé")
                .push(format!("key {evdev} {down}"));
            Ok(())
        }
        fn motion(
            &self,
            output: usize,
            x: f64,
            y: f64,
            size: (u32, u32),
        ) -> Result<(), DesktopError> {
            self.0
                .lock()
                .expect("relevé")
                .push(format!("motion {output} {x} {y} {}x{}", size.0, size.1));
            Ok(())
        }
        fn button(&self, button: u32, down: bool) -> Result<(), DesktopError> {
            self.0
                .lock()
                .expect("relevé")
                .push(format!("button {button:#x} {down}"));
            Ok(())
        }
        fn scroll(&self, vertical: bool, steps: i32) -> Result<(), DesktopError> {
            self.0
                .lock()
                .expect("relevé")
                .push(format!("scroll {vertical} {steps}"));
            Ok(())
        }
    }

    #[test]
    fn les_actions_x11_sont_rejouees_sur_le_compositeur() {
        let recorded = Arc::new(Recorded::default());
        let injector = WaylandInjector::new(Arc::clone(&recorded), vec![Rect::new(0, 0, 800, 600)]);
        injector
            .inject(&[
                InputAction::Key {
                    keycode: 38,
                    down: true,
                },
                InputAction::Move { x: 10, y: 20 },
                InputAction::Button {
                    button: 1,
                    down: true,
                },
                InputAction::Button {
                    button: 5,
                    down: true,
                },
                InputAction::Button {
                    button: 5,
                    down: false,
                },
                InputAction::Key {
                    keycode: 3,
                    down: true,
                },
            ])
            .expect("injection");
        assert_eq!(
            *recorded.0.lock().expect("relevé"),
            vec![
                "key 30 true",
                "motion 0 10 20 800x600",
                "button 0x110 true",
                "scroll true 1",
            ]
        );
    }
}
