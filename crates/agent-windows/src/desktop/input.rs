//! Entrées des spectateurs → actions d'injection (`SendInput`), portable : codes de balayage,
//! positions absolues sur le bureau virtuel, boutons, molette, et suivi des touches enfoncées pour
//! tout relâcher quand le navigateur perd le focus ou que la session se termine (une touche Ctrl
//! restée enfoncée sur le poste rendrait l'utilisateur fou).

use std::collections::BTreeSet;
use std::time::Duration;

use rmm_protocol::desktop::{DesktopControl, MouseButton};

use super::geometry::{CaptureArea, Rect, to_absolute};
use super::keymap::{ScanCode, scancode};

/// Une action d'injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputAction {
    /// Verr. num du poste à aligner sur celui du technicien avant la frappe qui suit
    /// ([`NumLock::align`]).
    NumLock {
        on: bool,
    },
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

/// Touches du pavé dont le sens dépend du Verr. num (chiffres et séparateur décimal).
fn depends_on_num_lock(code: &str) -> bool {
    code == "NumpadDecimal"
        || code
            .strip_prefix("Numpad")
            .is_some_and(|rest| rest.len() == 1 && rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Le Verr. num du poste, lu et basculé par le système (`native::inject`).
pub trait NumLockKeyboard {
    type Error;
    fn is_on(&mut self) -> bool;
    /// Appui puis relâchement de Verr. num.
    fn press(&mut self) -> Result<(), Self::Error>;
    /// Laisse au système le temps de prendre en compte l'appui avant une nouvelle lecture.
    fn wait(&mut self, delay: Duration);
}

/// `SendInput` est asynchrone : nombre de relectures après une bascule, et attente avant chacune
/// (50 ms au total).
const REREADS: u32 = 5;
const REREAD_DELAY: Duration = Duration::from_millis(10);

/// Résultat d'un alignement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// Rien n'a été injecté.
    Unchanged,
    Toggled,
    /// La bascule injectée ne se voit pas à la relecture : elle est annulée, et on n'aligne plus
    /// jusqu'au prochain changement de bureau.
    GivenUp,
}

/// Alignement du Verr. num sur le bureau d'entrée courant.
#[derive(Debug, Default)]
pub struct NumLock {
    given_up: bool,
}

impl NumLock {
    /// Après le suivi du bureau d'entrée : un abandon ne vaut que pour le bureau où la lecture a
    /// échoué (connexion, UAC), le suivant est réessayé.
    pub fn desktop_followed(&mut self, changed: bool) {
        if changed {
            *self = Self::default();
        }
    }

    /// Bascule le Verr. num du poste s'il diffère de `wanted`, puis relit. Si la lecture ne suit
    /// pas, un second appui rend au poste son état d'origine : un état lu de travers ne fait ni
    /// basculer à chaque frappe, ni empirer la situation.
    pub fn align<K: NumLockKeyboard>(
        &mut self,
        wanted: bool,
        keyboard: &mut K,
    ) -> Result<Alignment, K::Error> {
        if self.given_up || keyboard.is_on() == wanted {
            return Ok(Alignment::Unchanged);
        }
        keyboard.press()?;
        if Self::reads(wanted, keyboard) {
            return Ok(Alignment::Toggled);
        }
        // Avant l'annulation : l'abandon reste acquis même si le second appui échoue.
        self.given_up = true;
        keyboard.press()?;
        Ok(Alignment::GivenUp)
    }

    /// La lecture montre-t-elle `wanted`, tout de suite ou après quelques courtes attentes ?
    fn reads<K: NumLockKeyboard>(wanted: bool, keyboard: &mut K) -> bool {
        if keyboard.is_on() == wanted {
            return true;
        }
        (0..REREADS).any(|_| {
            keyboard.wait(REREAD_DELAY);
            keyboard.is_on() == wanted
        })
    }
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
                num_lock,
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
                let key = InputAction::Key { scan, up: !down };
                match num_lock {
                    Some(on) if *down && depends_on_num_lock(code) && self.may_press_num_lock() => {
                        vec![InputAction::NumLock { on: *on }, key]
                    }
                    _ => vec![key],
                }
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

    /// Un Verr. num injecté avec Ctrl enfoncé vaut Pause, avec Alt et Maj il propose les « touches
    /// souris » : dans ces cas, on n'aligne pas.
    fn may_press_num_lock(&self) -> bool {
        let held = |codes: [&str; 2]| {
            codes
                .into_iter()
                .filter_map(scancode)
                .any(|scan| self.keys.contains(&scan))
        };
        !held(["ControlLeft", "ControlRight"])
            && !(held(["AltLeft", "AltRight"]) && held(["ShiftLeft", "ShiftRight"]))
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
            num_lock: None,
        }
    }

    fn numpad(code: &str, down: bool, num_lock: Option<bool>) -> DesktopControl {
        DesktopControl::Key {
            code: code.into(),
            down,
            input_seq: 1,
            num_lock,
        }
    }

    fn press(code: &str, up: bool) -> InputAction {
        InputAction::Key {
            scan: scancode(code).expect("touche"),
            up,
        }
    }

    /// Verr. num simulé. La lecture ne montre une bascule qu'après `lag` attentes ; `frozen` : elle
    /// ne la montre jamais ; `failing_press` : numéro de l'appui qui échoue.
    #[derive(Default)]
    struct FakeKeyboard {
        on: bool,
        shown: bool,
        lag: u32,
        frozen: bool,
        failing_press: Option<u32>,
        presses: u32,
        waited: Duration,
        pending: u32,
    }

    impl NumLockKeyboard for FakeKeyboard {
        type Error = &'static str;

        fn is_on(&mut self) -> bool {
            if !self.frozen && self.pending == 0 {
                self.shown = self.on;
            }
            self.shown
        }

        fn press(&mut self) -> Result<(), Self::Error> {
            self.presses += 1;
            if self.failing_press == Some(self.presses) {
                return Err("appui refusé");
            }
            self.on = !self.on;
            self.pending = self.lag;
            Ok(())
        }

        fn wait(&mut self, delay: Duration) {
            self.waited += delay;
            self.pending = self.pending.saturating_sub(1);
        }
    }

    #[test]
    fn le_verr_num_n_est_bascule_que_s_il_differe() {
        let mut keyboard = FakeKeyboard::default();
        let mut num_lock = NumLock::default();
        assert_eq!(
            num_lock.align(false, &mut keyboard),
            Ok(Alignment::Unchanged)
        );
        assert_eq!(num_lock.align(true, &mut keyboard), Ok(Alignment::Toggled));
        assert_eq!(
            num_lock.align(true, &mut keyboard),
            Ok(Alignment::Unchanged)
        );
        assert_eq!(keyboard.presses, 1);
        // Lecture à jour : aucune attente.
        assert_eq!(keyboard.waited, Duration::ZERO);
        // L'utilisateur du poste l'éteint entre deux frappes : réaligné.
        keyboard.on = false;
        assert_eq!(num_lock.align(true, &mut keyboard), Ok(Alignment::Toggled));
        assert_eq!((keyboard.on, keyboard.presses), (true, 2));
    }

    #[test]
    fn une_lecture_en_retard_ne_fait_pas_abandonner() {
        for lag in [1, 2] {
            let mut keyboard = FakeKeyboard {
                lag,
                ..FakeKeyboard::default()
            };
            let mut num_lock = NumLock::default();
            assert_eq!(num_lock.align(true, &mut keyboard), Ok(Alignment::Toggled));
            assert_eq!((keyboard.on, keyboard.presses), (true, 1), "{lag}");
            assert_eq!(keyboard.waited, REREAD_DELAY * lag);
        }
    }

    #[test]
    fn une_lecture_figee_rend_au_poste_son_etat_d_origine() {
        // Poste allumé mais lu éteint : la bascule l'éteint, le second appui le rallume.
        let mut keyboard = FakeKeyboard {
            on: true,
            frozen: true,
            ..FakeKeyboard::default()
        };
        let mut num_lock = NumLock::default();
        assert_eq!(num_lock.align(true, &mut keyboard), Ok(Alignment::GivenUp));
        assert_eq!((keyboard.on, keyboard.presses), (true, 2));
        assert_eq!(keyboard.waited, Duration::from_millis(50));
        assert_eq!(
            num_lock.align(true, &mut keyboard),
            Ok(Alignment::Unchanged)
        );
        assert_eq!(keyboard.presses, 2);
    }

    #[test]
    fn un_abandon_est_oublie_au_changement_de_bureau() {
        let mut keyboard = FakeKeyboard {
            frozen: true,
            ..FakeKeyboard::default()
        };
        let mut num_lock = NumLock::default();
        assert_eq!(num_lock.align(true, &mut keyboard), Ok(Alignment::GivenUp));
        // Même bureau : l'abandon tient.
        num_lock.desktop_followed(false);
        assert_eq!(
            num_lock.align(true, &mut keyboard),
            Ok(Alignment::Unchanged)
        );
        assert_eq!(keyboard.presses, 2);
        // Retour sur un bureau où la lecture suit : on aligne de nouveau.
        keyboard.frozen = false;
        num_lock.desktop_followed(true);
        assert_eq!(num_lock.align(true, &mut keyboard), Ok(Alignment::Toggled));
        assert_eq!((keyboard.on, keyboard.presses), (true, 3));
    }

    #[test]
    fn un_second_appui_refuse_remonte_l_erreur_et_l_abandon_reste() {
        let mut keyboard = FakeKeyboard {
            frozen: true,
            failing_press: Some(2),
            ..FakeKeyboard::default()
        };
        let mut num_lock = NumLock::default();
        assert_eq!(num_lock.align(true, &mut keyboard), Err("appui refusé"));
        assert_eq!(
            num_lock.align(true, &mut keyboard),
            Ok(Alignment::Unchanged)
        );
        assert_eq!(keyboard.presses, 2);
    }

    #[test]
    fn seul_l_appui_d_un_chiffre_du_pave_demande_l_alignement() {
        let mut state = InputState::default();
        let map = mapping();
        for code in ["Numpad0", "Numpad7", "NumpadDecimal"] {
            assert_eq!(
                state.translate(&numpad(code, true, Some(true)), &map),
                vec![InputAction::NumLock { on: true }, press(code, false)],
                "{code}"
            );
            // Le relâchement n'aligne pas, et la touche n'est pas perdue.
            assert_eq!(
                state.translate(&numpad(code, false, Some(true)), &map),
                vec![press(code, true)],
                "{code}"
            );
        }
        // Information absente (console antérieure, Mac) : comportement inchangé.
        assert_eq!(
            state.translate(&numpad("Numpad1", true, None), &map),
            vec![press("Numpad1", false)]
        );
        // Ni les autres touches du pavé, ni le reste du clavier, ni Verr. num lui-même.
        for code in ["NumpadEnter", "NumpadAdd", "NumLock", "KeyA", "Home"] {
            assert_eq!(
                state.translate(&numpad(code, true, Some(false)), &map),
                vec![press(code, false)],
                "{code}"
            );
        }
    }

    #[test]
    fn pas_d_alignement_avec_un_modificateur_qui_change_le_sens_de_verr_num() {
        let map = mapping();
        for held in [&["ControlRight"][..], &["AltLeft", "ShiftLeft"]] {
            let mut state = InputState::default();
            for code in held {
                state.translate(&key(code, true, 1), &map);
            }
            assert_eq!(
                state.translate(&numpad("Numpad0", true, Some(true)), &map),
                vec![press("Numpad0", false)],
                "{held:?}"
            );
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
