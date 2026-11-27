//! Entrées des spectateurs → actions d'injection (`SendInput`), portable : codes de balayage,
//! positions absolues sur le bureau virtuel, boutons, molette, et suivi des touches enfoncées pour
//! tout relâcher quand le navigateur perd le focus ou que la session se termine (une touche Ctrl
//! restée enfoncée sur le poste rendrait l'utilisateur fou).

use std::collections::BTreeSet;

use rmm_protocol::desktop::{DesktopControl, MouseButton};

use super::geometry::{CaptureArea, Rect, to_absolute};
use super::keymap::{ScanCode, scancode};

/// Une action d'injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputAction {
    Key {
        scan: ScanCode,
        up: bool,
    },
    /// Position absolue normalisée (0 à 65535) sur le bureau virtuel.
    Move {
        x: i32,
        y: i32,
    },
    Button {
        button: MouseButton,
        down: bool,
    },
    /// Molette, en unités Windows (120 par cran).
    Wheel {
        delta: i32,
        horizontal: bool,
    },
}

/// Où se trouve l'image que voit le navigateur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapping {
    pub area: CaptureArea,
    pub desktop: Rect,
}

/// Touches et boutons enfoncés par les spectateurs.
#[derive(Debug, Default)]
pub struct InputState {
    keys: BTreeSet<ScanCode>,
    buttons: Vec<MouseButton>,
    /// Numéro de la dernière entrée traduite (mesure de latence).
    pub last_seq: u32,
}

impl InputState {
    /// Traduit un contrôle d'entrée ; les autres contrôles ne donnent rien.
    pub fn translate(&mut self, control: &DesktopControl, mapping: &Mapping) -> Vec<InputAction> {
        let moved = |x: u16, y: u16| {
            let (x, y) = to_absolute(x, y, &mapping.area, &mapping.desktop);
            InputAction::Move { x, y }
        };
        match control {
            DesktopControl::Key {
                code,
                down,
                input_seq,
            } => {
                self.last_seq = *input_seq;
                let Some(scan) = scancode(code) else {
                    return Vec::new();
                };
                if *down {
                    self.keys.insert(scan);
                } else if !self.keys.remove(&scan) {
                    // Relâchement d'une touche jamais enfoncée ici (focus pris touche enfoncée) :
                    // inutile, et cela évite d'injecter une touche orpheline.
                    return Vec::new();
                }
                vec![InputAction::Key { scan, up: !down }]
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
                if *down {
                    if !self.buttons.contains(button) {
                        self.buttons.push(*button);
                    }
                } else {
                    self.buttons.retain(|b| b != button);
                }
                vec![
                    moved(*x, *y),
                    InputAction::Button {
                        button: *button,
                        down: *down,
                    },
                ]
            }
            DesktopControl::Wheel { dx, dy, input_seq } => {
                self.last_seq = *input_seq;
                let mut actions = Vec::new();
                if *dy != 0 {
                    actions.push(InputAction::Wheel {
                        delta: i32::from(*dy),
                        horizontal: false,
                    });
                }
                if *dx != 0 {
                    actions.push(InputAction::Wheel {
                        delta: i32::from(*dx),
                        horizontal: true,
                    });
                }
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
            .map(|scan| InputAction::Key { scan, up: true })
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
    use super::*;
    use crate::desktop::geometry::{Rect, Screen, capture_area, virtual_desktop};

    fn mapping() -> Mapping {
        let screens = vec![Screen {
            index: 0,
            name: "DISPLAY1".into(),
            rect: Rect::new(0, 0, 1920, 1080),
            primary: true,
        }];
        Mapping {
            area: capture_area(&screens, Some(0)).expect("écran"),
            desktop: virtual_desktop(&screens),
        }
    }

    fn key(code: &str, down: bool, input_seq: u32) -> DesktopControl {
        DesktopControl::Key {
            code: code.into(),
            down,
            input_seq,
        }
    }

    #[test]
    fn touches_souris_et_molette_deviennent_des_actions() {
        let mut state = InputState::default();
        let map = mapping();
        let ctrl = scancode("ControlLeft").expect("ctrl");
        assert_eq!(
            state.translate(&key("ControlLeft", true, 1), &map),
            vec![InputAction::Key {
                scan: ctrl,
                up: false
            }]
        );
        let click = DesktopControl::PointerButton {
            button: MouseButton::Left,
            down: true,
            x: 1919,
            y: 0,
            input_seq: 2,
        };
        assert_eq!(
            state.translate(&click, &map),
            vec![
                InputAction::Move { x: 65535, y: 0 },
                InputAction::Button {
                    button: MouseButton::Left,
                    down: true
                },
            ]
        );
        let wheel = DesktopControl::Wheel {
            dx: 0,
            dy: -120,
            input_seq: 3,
        };
        assert_eq!(
            state.translate(&wheel, &map),
            vec![InputAction::Wheel {
                delta: -120,
                horizontal: false
            }]
        );
        assert_eq!(state.last_seq, 3);
        assert!(
            state
                .translate(&key("Unidentified", true, 4), &map)
                .is_empty()
        );
        assert_eq!(state.last_seq, 4);
    }

    #[test]
    fn tout_est_relache_a_la_perte_du_focus() {
        let mut state = InputState::default();
        let map = mapping();
        state.translate(&key("ShiftLeft", true, 1), &map);
        state.translate(&key("KeyA", true, 2), &map);
        let press = DesktopControl::PointerButton {
            button: MouseButton::Right,
            down: true,
            x: 0,
            y: 0,
            input_seq: 3,
        };
        state.translate(&press, &map);
        let released = state.translate(&DesktopControl::ReleaseAll, &map);
        assert_eq!(released.len(), 3);
        assert!(released.iter().all(|a| matches!(
            a,
            InputAction::Key { up: true, .. } | InputAction::Button { down: false, .. }
        )));
        assert!(state.release_all().is_empty());
        // Un relâchement orphelin n'est pas injecté.
        assert!(state.translate(&key("KeyB", false, 4), &map).is_empty());
    }
}
