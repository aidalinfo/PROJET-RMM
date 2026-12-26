//! Injection des entrées (`SendInput`) sur le bureau d'entrée du fil appelant. Le processus est
//! `SYSTEM` (niveau d'intégrité système) : l'isolation des privilèges de l'interface (UIPI) ne
//! bloque pas l'injection dans une fenêtre élevée, ni sur le bureau sécurisé.

use std::time::Duration;

use rmm_protocol::desktop::MouseButton;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_NUMLOCK,
};
use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW};

use crate::SystemError;
use crate::desktop::input::{InputAction, NumLockKeyboard};
use crate::desktop::keymap::scancode;

/// `XBUTTON1` et `XBUTTON2` (champ `mouseData`).
const XBUTTON1: u32 = 0x0001;
const XBUTTON2: u32 = 0x0002;

fn keyboard(scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(dx: i32, dy: i32, data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// `None` : action sans entrée `SendInput` propre (alignement, fait avant par l'appelant).
fn to_input(action: &InputAction) -> Option<INPUT> {
    let input = match *action {
        InputAction::NumLock { .. } => return None,
        InputAction::Key { scan, up } => {
            let mut flags = KEYEVENTF_SCANCODE;
            if scan.extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if up {
                flags |= KEYEVENTF_KEYUP;
            }
            keyboard(scan.code, flags)
        }
        InputAction::Move { x, y } => mouse(
            x,
            y,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        ),
        InputAction::Button { button, down } => {
            let (flags, data) = match (button, down) {
                (MouseButton::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (MouseButton::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                (MouseButton::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (MouseButton::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (MouseButton::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (MouseButton::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (MouseButton::Back, true) => (MOUSEEVENTF_XDOWN, XBUTTON1),
                (MouseButton::Back, false) => (MOUSEEVENTF_XUP, XBUTTON1),
                (MouseButton::Forward, true) => (MOUSEEVENTF_XDOWN, XBUTTON2),
                (MouseButton::Forward, false) => (MOUSEEVENTF_XUP, XBUTTON2),
            };
            mouse(0, 0, data, flags)
        }
        InputAction::Wheel { delta, horizontal } => {
            let flags = if horizontal {
                MOUSEEVENTF_HWHEEL
            } else {
                MOUSEEVENTF_WHEEL
            };
            // `mouseData` porte un entier signé dans un champ non signé (complément à deux).
            mouse(0, 0, delta as u32, flags)
        }
    };
    Some(input)
}

/// Injecte les actions, dans l'ordre.
pub(crate) fn apply(actions: &[InputAction]) -> Result<(), SystemError> {
    if actions.is_empty() {
        return Ok(());
    }
    let inputs: Vec<INPUT> = actions.iter().filter_map(to_input).collect();
    // SAFETY : tableau local d'éléments de la taille annoncée.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(SystemError::last("SendInput"));
    }
    Ok(())
}

/// Verr. num du poste, vu du fil des entrées.
pub(crate) struct SystemNumLock;

impl NumLockKeyboard for SystemNumLock {
    type Error = SystemError;

    fn is_on(&mut self) -> bool {
        let mut message = MSG::default();
        // `GetKeyState` rend l'état vu par la file de messages du fil : ce fil n'a pas de fenêtre,
        // on sollicite sa file avant de lire. Non vérifié sur un vrai Windows ; `NumLock::align`
        // abandonne si la lecture ne suit pas.
        // SAFETY : structure locale valide pour la durée de l'appel.
        let _pending = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) };
        // SAFETY : aucun pointeur.
        let state = unsafe { GetKeyState(i32::from(VK_NUMLOCK.0)) };
        state & 1 != 0
    }

    fn press(&mut self) -> Result<(), SystemError> {
        let Some(scan) = scancode("NumLock") else {
            return Ok(());
        };
        apply(&[
            InputAction::Key { scan, up: false },
            InputAction::Key { scan, up: true },
        ])
    }

    fn wait(&mut self, delay: Duration) {
        std::thread::sleep(delay);
    }
}
