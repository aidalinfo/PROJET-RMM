//! Entrées des spectateurs → événements CoreGraphics à poster, sans appel au système (testé sous
//! Linux) : touches par position ([`super::keymap`]), modificateurs suivis et posés sur **chaque**
//! événement (sans quoi Commande+C ou Maj+clic ne seraient pas vus comme tels), glisser (un
//! déplacement bouton enfoncé est un `…MouseDragged`), double clic (nombre de clics porté par
//! l'événement, `kCGMouseEventClickState`), molette en lignes, et tout relâcher quand le navigateur
//! perd le focus ou que la session se termine.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use rmm_desktop::geometry::CaptureArea;
use rmm_protocol::desktop::{DesktopControl, MouseButton};

use super::geometry::to_point;
use super::keymap::{is_modifier, mac_keycode, modifier_flag};

/// Unités de molette par cran (convention Windows, reprise par le protocole).
pub const WHEEL_NOTCH: i32 = 120;
/// Crans injectés au plus pour un seul contrôle de molette.
const MAX_NOTCHES: i32 = 10;
/// Deux appuis plus proches que ce délai (et que [`DOUBLE_CLICK_DISTANCE`]) forment un double clic
/// (valeur par défaut de macOS).
pub const DOUBLE_CLICK_INTERVAL: Duration = Duration::from_millis(500);
/// Distance maximale, en points, entre deux appuis d'un double clic.
pub const DOUBLE_CLICK_DISTANCE: f64 = 4.0;

/// Types d'événements CoreGraphics (`CGEventType`).
pub mod event_type {
    pub const LEFT_MOUSE_DOWN: u32 = 1;
    pub const LEFT_MOUSE_UP: u32 = 2;
    pub const RIGHT_MOUSE_DOWN: u32 = 3;
    pub const RIGHT_MOUSE_UP: u32 = 4;
    pub const MOUSE_MOVED: u32 = 5;
    pub const LEFT_MOUSE_DRAGGED: u32 = 6;
    pub const RIGHT_MOUSE_DRAGGED: u32 = 7;
    pub const KEY_DOWN: u32 = 10;
    pub const KEY_UP: u32 = 11;
    pub const FLAGS_CHANGED: u32 = 12;
    pub const OTHER_MOUSE_DOWN: u32 = 25;
    pub const OTHER_MOUSE_UP: u32 = 26;
    pub const OTHER_MOUSE_DRAGGED: u32 = 27;
}

/// Bouton CoreGraphics (`CGMouseButton` : 0 gauche, 1 droit, 2 milieu, 3 et 4 précédent/suivant).
pub fn cg_button(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
        MouseButton::Back => 3,
        MouseButton::Forward => 4,
    }
}

/// Type d'événement d'un appui ou d'un relâchement du bouton `button`.
pub fn button_event(button: u32, down: bool) -> u32 {
    match (button, down) {
        (0, true) => event_type::LEFT_MOUSE_DOWN,
        (0, false) => event_type::LEFT_MOUSE_UP,
        (1, true) => event_type::RIGHT_MOUSE_DOWN,
        (1, false) => event_type::RIGHT_MOUSE_UP,
        (_, true) => event_type::OTHER_MOUSE_DOWN,
        (_, false) => event_type::OTHER_MOUSE_UP,
    }
}

/// Type d'un déplacement, selon le bouton tenu (le premier enfoncé) : `…MouseDragged` sinon les
/// applications ne voient pas de glisser.
pub fn move_event(held: Option<u32>) -> u32 {
    match held {
        None => event_type::MOUSE_MOVED,
        Some(0) => event_type::LEFT_MOUSE_DRAGGED,
        Some(1) => event_type::RIGHT_MOUSE_DRAGGED,
        Some(_) => event_type::OTHER_MOUSE_DRAGGED,
    }
}

/// Un événement à poster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MacEvent {
    /// Touche ; `event` : `KEY_DOWN`, `KEY_UP` ou `FLAGS_CHANGED` (modificateur).
    Key {
        keycode: u16,
        down: bool,
        event: u32,
        flags: u64,
    },
    /// Souris ; `event` : type CoreGraphics, `button` : bouton concerné (ignoré pour un simple
    /// déplacement), `clicks` : nombre de clics de l'appui (1, 2 pour un double clic…).
    Mouse {
        event: u32,
        x: f64,
        y: f64,
        button: u32,
        clicks: i64,
        flags: u64,
    },
    /// Molette, en lignes : `vertical` positif vers le haut, `horizontal` positif vers la gauche
    /// (convention de `CGEventCreateScrollWheelEvent2`).
    Scroll {
        vertical: i32,
        horizontal: i32,
        flags: u64,
    },
}

/// Crans de molette (au moins un pour un mouvement non nul, au plus [`MAX_NOTCHES`]).
fn notches(delta: i16) -> i32 {
    let delta = i32::from(delta);
    if delta == 0 {
        return 0;
    }
    ((delta.abs() + WHEEL_NOTCH / 2) / WHEEL_NOTCH).clamp(1, MAX_NOTCHES) * delta.signum()
}

/// Dernier appui, pour reconnaître un double clic.
#[derive(Debug, Clone, Copy)]
struct LastPress {
    button: u32,
    at: Instant,
    x: f64,
    y: f64,
    clicks: i64,
}

/// Touches, boutons et modificateurs enfoncés par les spectateurs.
#[derive(Debug, Default)]
pub struct InputState {
    keys: BTreeSet<u16>,
    buttons: Vec<u32>,
    position: (f64, f64),
    last_press: Option<LastPress>,
    /// Numéro de la dernière entrée traduite (mesure de latence).
    pub last_seq: u32,
}

impl InputState {
    /// Modificateurs actuellement enfoncés (`CGEventFlags`).
    pub fn flags(&self) -> u64 {
        self.keys
            .iter()
            .filter_map(|key| modifier_flag(*key))
            .fold(0, |all, flag| all | flag)
    }

    fn mouse(&self, event: u32, button: u32, clicks: i64) -> MacEvent {
        MacEvent::Mouse {
            event,
            x: self.position.0,
            y: self.position.1,
            button,
            clicks,
            flags: self.flags(),
        }
    }

    fn move_to(&mut self, x: u16, y: u16, area: &CaptureArea) -> MacEvent {
        self.position = to_point(x, y, area);
        let held = self.buttons.first().copied();
        self.mouse(move_event(held), held.unwrap_or(0), 0)
    }

    /// Nombre de clics de l'appui de `button` à la position courante, à l'instant `now`.
    fn clicks(&mut self, button: u32, now: Instant) -> i64 {
        let (x, y) = self.position;
        let clicks = match self.last_press {
            Some(last)
                if last.button == button
                    && now.saturating_duration_since(last.at) <= DOUBLE_CLICK_INTERVAL
                    && (last.x - x).abs() <= DOUBLE_CLICK_DISTANCE
                    && (last.y - y).abs() <= DOUBLE_CLICK_DISTANCE =>
            {
                last.clicks + 1
            }
            _ => 1,
        };
        self.last_press = Some(LastPress {
            button,
            at: now,
            x,
            y,
            clicks,
        });
        clicks
    }

    /// Traduit un contrôle d'entrée reçu à l'instant `now` ; les autres contrôles ne donnent rien.
    pub fn translate(
        &mut self,
        control: &DesktopControl,
        area: &CaptureArea,
        now: Instant,
    ) -> Vec<MacEvent> {
        match control {
            DesktopControl::Key {
                code,
                down,
                input_seq,
                ..
            } => {
                self.last_seq = *input_seq;
                let Some(keycode) = mac_keycode(code) else {
                    return Vec::new();
                };
                if *down {
                    self.keys.insert(keycode);
                } else if !self.keys.remove(&keycode) {
                    // Relâchement d'une touche jamais enfoncée ici : ignoré.
                    return Vec::new();
                }
                vec![self.key_event(keycode, *down)]
            }
            DesktopControl::PointerMove { x, y, input_seq } => {
                self.last_seq = *input_seq;
                vec![self.move_to(*x, *y, area)]
            }
            DesktopControl::PointerButton {
                button,
                down,
                x,
                y,
                input_seq,
            } => {
                self.last_seq = *input_seq;
                let button = cg_button(*button);
                let moved = self.move_to(*x, *y, area);
                let clicks = if *down {
                    if !self.buttons.contains(&button) {
                        self.buttons.push(button);
                    }
                    self.clicks(button, now)
                } else {
                    self.buttons.retain(|b| *b != button);
                    self.last_press
                        .filter(|last| last.button == button)
                        .map_or(1, |last| last.clicks)
                };
                vec![
                    moved,
                    self.mouse(button_event(button, *down), button, clicks),
                ]
            }
            DesktopControl::Wheel { dx, dy, input_seq } => {
                self.last_seq = *input_seq;
                let (vertical, horizontal) = (notches(*dy), -notches(*dx));
                if vertical == 0 && horizontal == 0 {
                    return Vec::new();
                }
                vec![MacEvent::Scroll {
                    vertical,
                    horizontal,
                    flags: self.flags(),
                }]
            }
            DesktopControl::ReleaseAll => self.release_all(),
            _ => Vec::new(),
        }
    }

    fn key_event(&self, keycode: u16, down: bool) -> MacEvent {
        let event = if is_modifier(keycode) {
            event_type::FLAGS_CHANGED
        } else if down {
            event_type::KEY_DOWN
        } else {
            event_type::KEY_UP
        };
        MacEvent::Key {
            keycode,
            down,
            event,
            flags: self.flags(),
        }
    }

    /// Relâche tout ce qui est enfoncé (perte du focus, fin de session) : touches ordinaires puis
    /// modificateurs, puis boutons à la dernière position.
    pub fn release_all(&mut self) -> Vec<MacEvent> {
        let mut keys: Vec<u16> = self.keys.iter().copied().collect();
        keys.sort_by_key(|key| is_modifier(*key));
        let mut events = Vec::new();
        for keycode in keys {
            self.keys.remove(&keycode);
            events.push(self.key_event(keycode, false));
        }
        for button in std::mem::take(&mut self.buttons) {
            events.push(self.mouse(button_event(button, false), button, 1));
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use rmm_desktop::geometry::{Rect, Screen, capture_area, number_screens};

    use super::super::keymap::flags;
    use super::*;

    fn area() -> CaptureArea {
        let screens = number_screens(vec![Screen {
            index: 0,
            name: "display-1".into(),
            rect: Rect::new(0, 0, 1470, 956),
            primary: true,
        }]);
        capture_area(&screens, Some(0)).expect("zone")
    }

    fn key(code: &str, down: bool) -> DesktopControl {
        DesktopControl::Key {
            code: code.into(),
            down,
            input_seq: 1,
            num_lock: None,
        }
    }

    fn button(down: bool, x: u16) -> DesktopControl {
        DesktopControl::PointerButton {
            button: MouseButton::Left,
            down,
            x,
            y: 10,
            input_seq: 2,
        }
    }

    #[test]
    fn commande_c_porte_le_modificateur() {
        let mut state = InputState::default();
        let now = Instant::now();
        let cmd = state.translate(&key("MetaLeft", true), &area(), now);
        assert_eq!(
            cmd,
            vec![MacEvent::Key {
                keycode: 0x37,
                down: true,
                event: event_type::FLAGS_CHANGED,
                flags: flags::COMMAND,
            }]
        );
        let c = state.translate(&key("KeyC", true), &area(), now);
        assert_eq!(
            c,
            vec![MacEvent::Key {
                keycode: 0x08,
                down: true,
                event: event_type::KEY_DOWN,
                flags: flags::COMMAND,
            }]
        );
        state.translate(&key("KeyC", false), &area(), now);
        let up = state.translate(&key("MetaLeft", false), &area(), now);
        assert_eq!(
            up,
            vec![MacEvent::Key {
                keycode: 0x37,
                down: false,
                event: event_type::FLAGS_CHANGED,
                flags: 0,
            }]
        );
        assert_eq!(state.last_seq, 1);
    }

    #[test]
    fn un_relachement_sans_appui_et_une_touche_inconnue_sont_ignores() {
        let mut state = InputState::default();
        let now = Instant::now();
        assert!(
            state
                .translate(&key("KeyA", false), &area(), now)
                .is_empty()
        );
        assert!(
            state
                .translate(&key("BrowserBack", true), &area(), now)
                .is_empty()
        );
    }

    #[test]
    fn deux_appuis_rapproches_font_un_double_clic() {
        let mut state = InputState::default();
        let t0 = Instant::now();
        let down = state.translate(&button(true, 100), &area(), t0);
        assert!(matches!(
            down[1],
            MacEvent::Mouse {
                event: event_type::LEFT_MOUSE_DOWN,
                clicks: 1,
                ..
            }
        ));
        state.translate(&button(false, 100), &area(), t0);
        let second = state.translate(&button(true, 102), &area(), t0 + Duration::from_millis(200));
        assert!(
            matches!(second[1], MacEvent::Mouse { clicks: 2, .. }),
            "{second:?}"
        );
        let up = state.translate(&button(false, 102), &area(), t0);
        assert!(matches!(
            up[1],
            MacEvent::Mouse {
                event: event_type::LEFT_MOUSE_UP,
                clicks: 2,
                ..
            }
        ));
        // Trop tard, ou trop loin : un simple clic.
        let late = state.translate(&button(true, 102), &area(), t0 + Duration::from_secs(2));
        assert!(matches!(late[1], MacEvent::Mouse { clicks: 1, .. }));
        state.translate(&button(false, 102), &area(), t0);
        let far = state.translate(
            &button(true, 300),
            &area(),
            t0 + Duration::from_millis(2100),
        );
        assert!(matches!(far[1], MacEvent::Mouse { clicks: 1, .. }));
    }

    #[test]
    fn un_deplacement_bouton_enfonce_est_un_glisser() {
        let mut state = InputState::default();
        let now = Instant::now();
        let moved = DesktopControl::PointerMove {
            x: 50,
            y: 60,
            input_seq: 3,
        };
        let first = state.translate(&moved, &area(), now);
        let MacEvent::Mouse { event, x, y, .. } = first[0] else {
            panic!("déplacement attendu : {first:?}");
        };
        assert_eq!(event, event_type::MOUSE_MOVED);
        assert_eq!((x, y), (50.0, 60.0));
        state.translate(&button(true, 50), &area(), now);
        assert!(matches!(
            state.translate(&moved, &area(), now)[0],
            MacEvent::Mouse {
                event: event_type::LEFT_MOUSE_DRAGGED,
                ..
            }
        ));
        assert_eq!(move_event(Some(1)), event_type::RIGHT_MOUSE_DRAGGED);
        assert_eq!(move_event(Some(2)), event_type::OTHER_MOUSE_DRAGGED);
        assert_eq!(button_event(4, true), event_type::OTHER_MOUSE_DOWN);
        assert_eq!(cg_button(MouseButton::Middle), 2);
    }

    #[test]
    fn la_molette_avance_en_lignes_bornees() {
        let mut state = InputState::default();
        let now = Instant::now();
        let wheel = |dx: i16, dy: i16| DesktopControl::Wheel {
            dx,
            dy,
            input_seq: 4,
        };
        assert_eq!(
            state.translate(&wheel(0, 120), &area(), now),
            vec![MacEvent::Scroll {
                vertical: 1,
                horizontal: 0,
                flags: 0
            }]
        );
        assert_eq!(
            state.translate(&wheel(240, -30), &area(), now),
            vec![MacEvent::Scroll {
                vertical: -1,
                horizontal: -2,
                flags: 0
            }]
        );
        assert_eq!(
            state.translate(&wheel(0, i16::MAX), &area(), now),
            vec![MacEvent::Scroll {
                vertical: 10,
                horizontal: 0,
                flags: 0
            }]
        );
        assert!(state.translate(&wheel(0, 0), &area(), now).is_empty());
    }

    #[test]
    fn tout_est_relache_modificateurs_en_dernier() {
        let mut state = InputState::default();
        let now = Instant::now();
        state.translate(&key("ShiftLeft", true), &area(), now);
        state.translate(&key("KeyA", true), &area(), now);
        state.translate(&button(true, 10), &area(), now);
        let released = state.translate(&DesktopControl::ReleaseAll, &area(), now);
        assert_eq!(released.len(), 3, "{released:?}");
        assert!(matches!(
            released[0],
            MacEvent::Key {
                keycode: 0x00,
                down: false,
                flags: flags::SHIFT,
                ..
            }
        ));
        assert!(matches!(
            released[1],
            MacEvent::Key {
                keycode: 0x38,
                down: false,
                flags: 0,
                ..
            }
        ));
        assert!(matches!(
            released[2],
            MacEvent::Mouse {
                event: event_type::LEFT_MOUSE_UP,
                ..
            }
        ));
        assert!(state.release_all().is_empty());
        assert_eq!(state.flags(), 0);
    }
}
