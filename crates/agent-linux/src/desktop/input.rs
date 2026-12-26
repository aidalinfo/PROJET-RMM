//! Entrées des spectateurs → actions d'injection X11 (extension XTEST), portable : codes de
//! touche, positions absolues dans la fenêtre racine, boutons, molette (boutons 4 à 7), et suivi
//! des touches enfoncées pour tout relâcher quand le navigateur perd le focus ou que la session se
//! termine.

use std::collections::BTreeSet;

use rmm_desktop::geometry::CaptureArea;
use rmm_protocol::desktop::{DesktopControl, MouseButton};

use super::keymap::x_keycode;

/// Unités de molette par cran (convention Windows, reprise par le protocole).
pub const WHEEL_NOTCH: i32 = 120;
/// Crans injectés au plus pour un seul contrôle de molette.
const MAX_NOTCHES: i32 = 10;

/// Une action d'injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputAction {
    Key {
        keycode: u8,
        down: bool,
    },
    /// Position absolue dans la fenêtre racine.
    Move {
        x: i16,
        y: i16,
    },
    /// Bouton X11 (1 gauche, 2 milieu, 3 droit, 4 à 7 molette, 8 précédent, 9 suivant).
    Button {
        button: u8,
        down: bool,
    },
}

/// Bouton X11 d'un bouton du navigateur.
pub fn x_button(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 3,
        MouseButton::Back => 8,
        MouseButton::Forward => 9,
    }
}

/// Position `(x, y)` de l'image reçue par le navigateur → coordonnées de la fenêtre racine.
pub fn to_root(x: u16, y: u16, area: &CaptureArea) -> (i16, i16) {
    let axis = |pos: u16, origin: i32, extent: u32| -> i16 {
        let max = i64::from(extent.max(1)) - 1;
        let local = (i64::from(pos) * i64::from(area.scale)).min(max);
        let absolute = i64::from(origin) + local;
        i16::try_from(absolute.clamp(i64::from(i16::MIN), i64::from(i16::MAX))).unwrap_or(0)
    };
    (
        axis(x, area.rect.x, area.rect.width),
        axis(y, area.rect.y, area.rect.height),
    )
}

/// Crans de molette (au moins un pour un mouvement non nul, au plus [`MAX_NOTCHES`]).
fn notches(delta: i32) -> i32 {
    ((delta.abs() + WHEEL_NOTCH / 2) / WHEEL_NOTCH).clamp(1, MAX_NOTCHES)
}

/// Touches et boutons enfoncés par les spectateurs.
#[derive(Debug, Default)]
pub struct InputState {
    keys: BTreeSet<u8>,
    buttons: Vec<u8>,
    /// Numéro de la dernière entrée traduite (mesure de latence).
    pub last_seq: u32,
}

impl InputState {
    /// Traduit un contrôle d'entrée ; les autres contrôles ne donnent rien.
    pub fn translate(&mut self, control: &DesktopControl, area: &CaptureArea) -> Vec<InputAction> {
        let moved = |x: u16, y: u16| {
            let (x, y) = to_root(x, y, area);
            InputAction::Move { x, y }
        };
        match control {
            DesktopControl::Key {
                code,
                down,
                input_seq,
                ..
            } => {
                self.last_seq = *input_seq;
                let Some(keycode) = x_keycode(code) else {
                    return Vec::new();
                };
                if *down {
                    self.keys.insert(keycode);
                } else if !self.keys.remove(&keycode) {
                    // Relâchement d'une touche jamais enfoncée ici : ignoré.
                    return Vec::new();
                }
                vec![InputAction::Key {
                    keycode,
                    down: *down,
                }]
            }
            DesktopControl::PointerMove { x, y, input_seq } => {
                self.last_seq = *input_seq;
                vec![moved(*x, *y)]
            }
            DesktopControl::PointerButton {
                button,
                down,
                x,
                y,
                input_seq,
            } => {
                self.last_seq = *input_seq;
                let button = x_button(*button);
                if *down {
                    if !self.buttons.contains(&button) {
                        self.buttons.push(button);
                    }
                } else {
                    self.buttons.retain(|b| *b != button);
                }
                vec![
                    moved(*x, *y),
                    InputAction::Button {
                        button,
                        down: *down,
                    },
                ]
            }
            DesktopControl::Wheel { dx, dy, input_seq } => {
                self.last_seq = *input_seq;
                let mut actions = Vec::new();
                // Convention Windows : positif = vers le haut (dy), vers la droite (dx).
                let mut clicks = |delta: i16, positive: u8, negative: u8| {
                    let delta = i32::from(delta);
                    if delta == 0 {
                        return;
                    }
                    let button = if delta > 0 { positive } else { negative };
                    for _ in 0..notches(delta) {
                        actions.push(InputAction::Button { button, down: true });
                        actions.push(InputAction::Button {
                            button,
                            down: false,
                        });
                    }
                };
                clicks(*dy, 4, 5);
                clicks(*dx, 7, 6);
                actions
            }
            DesktopControl::ReleaseAll => self.release_all(),
            _ => Vec::new(),
        }
    }

    /// Relâche tout ce qui est enfoncé (perte du focus, fin de session).
    pub fn release_all(&mut self) -> Vec<InputAction> {
        let mut actions: Vec<InputAction> = std::mem::take(&mut self.keys)
            .into_iter()
            .rev()
            .map(|keycode| InputAction::Key {
                keycode,
                down: false,
            })
            .collect();
        actions.extend(std::mem::take(&mut self.buttons).into_iter().map(|button| {
            InputAction::Button {
                button,
                down: false,
            }
        }));
        actions
    }
}

#[cfg(test)]
mod tests {
    use rmm_desktop::geometry::{Rect, Screen, capture_area, number_screens};

    use super::*;

    fn area(selection: Option<u8>) -> CaptureArea {
        let screens = number_screens(vec![
            Screen {
                index: 0,
                name: "HDMI-1".into(),
                rect: Rect::new(0, 0, 1920, 1080),
                primary: true,
            },
            Screen {
                index: 0,
                name: "DP-1".into(),
                rect: Rect::new(1920, 0, 1280, 1024),
                primary: false,
            },
        ]);
        capture_area(&screens, selection).expect("zone")
    }

    #[test]
    fn la_position_suit_l_ecran_choisi_et_reste_dans_ses_bords() {
        assert_eq!(to_root(10, 20, &area(Some(0))), (10, 20));
        assert_eq!(to_root(10, 20, &area(Some(1))), (1930, 20));
        assert_eq!(to_root(5000, 5000, &area(Some(1))), (3199, 1023));
        // Tous les écrans : 3200 × 1080, pas de réduction.
        assert_eq!(to_root(3199, 0, &area(None)), (3199, 0));
        // Zone réduite de moitié : la position est remise à l'échelle.
        let half = CaptureArea {
            screen: None,
            rect: Rect::new(-100, 0, 8000, 2000),
            scale: 2,
        };
        assert_eq!(to_root(100, 50, &half), (100, 100));
    }

    #[test]
    fn une_touche_est_enfoncee_puis_relachee_et_le_relachement_orphelin_ignore() {
        let mut state = InputState::default();
        let zone = area(Some(0));
        let key = |code: &str, down: bool, seq: u32| DesktopControl::Key {
            code: code.into(),
            down,
            input_seq: seq,
            num_lock: None,
        };
        assert_eq!(
            state.translate(&key("KeyA", true, 1), &zone),
            vec![InputAction::Key {
                keycode: 38,
                down: true
            }]
        );
        assert_eq!(state.last_seq, 1);
        assert_eq!(
            state.translate(&key("KeyA", false, 2), &zone),
            vec![InputAction::Key {
                keycode: 38,
                down: false
            }]
        );
        assert!(state.translate(&key("KeyB", false, 3), &zone).is_empty());
        assert!(state.translate(&key("Inconnue", true, 4), &zone).is_empty());
        assert_eq!(state.last_seq, 4);
    }

    #[test]
    fn un_clic_place_le_pointeur_puis_presse_le_bouton() {
        let mut state = InputState::default();
        let actions = state.translate(
            &DesktopControl::PointerButton {
                button: MouseButton::Right,
                down: true,
                x: 3,
                y: 4,
                input_seq: 9,
            },
            &area(Some(1)),
        );
        assert_eq!(
            actions,
            vec![
                InputAction::Move { x: 1923, y: 4 },
                InputAction::Button {
                    button: 3,
                    down: true
                }
            ]
        );
    }

    #[test]
    fn la_molette_donne_des_clics_des_boutons_4_a_7() {
        let mut state = InputState::default();
        let zone = area(Some(0));
        let wheel = |dx: i16, dy: i16| DesktopControl::Wheel {
            dx,
            dy,
            input_seq: 1,
        };
        let buttons = |actions: Vec<InputAction>| -> Vec<(u8, bool)> {
            actions
                .into_iter()
                .filter_map(|action| match action {
                    InputAction::Button { button, down } => Some((button, down)),
                    _ => None,
                })
                .collect()
        };
        // Un cran vers le haut : bouton 4 pressé puis relâché.
        assert_eq!(
            buttons(state.translate(&wheel(0, 120), &zone)),
            vec![(4, true), (4, false)]
        );
        // Deux crans vers le bas.
        assert_eq!(
            buttons(state.translate(&wheel(0, -240), &zone)),
            vec![(5, true), (5, false), (5, true), (5, false)]
        );
        // Mouvement fin (pavé tactile) : au moins un cran ; horizontal vers la gauche : bouton 6.
        assert_eq!(
            buttons(state.translate(&wheel(-10, 0), &zone)),
            vec![(6, true), (6, false)]
        );
        // Borné.
        assert_eq!(state.translate(&wheel(0, i16::MAX), &zone).len(), 20);
        assert!(state.translate(&wheel(0, 0), &zone).is_empty());
    }

    #[test]
    fn tout_relacher_libere_touches_et_boutons() {
        let mut state = InputState::default();
        let zone = area(Some(0));
        state.translate(
            &DesktopControl::Key {
                code: "ControlLeft".into(),
                down: true,
                input_seq: 1,
                num_lock: None,
            },
            &zone,
        );
        state.translate(
            &DesktopControl::PointerButton {
                button: MouseButton::Left,
                down: true,
                x: 0,
                y: 0,
                input_seq: 2,
            },
            &zone,
        );
        let released = state.translate(&DesktopControl::ReleaseAll, &zone);
        assert_eq!(
            released,
            vec![
                InputAction::Key {
                    keycode: 37,
                    down: false
                },
                InputAction::Button {
                    button: 1,
                    down: false
                }
            ]
        );
        assert!(state.release_all().is_empty());
    }
}
