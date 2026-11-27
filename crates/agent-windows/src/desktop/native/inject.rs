//! Injection des entrées (`SendInput`) sur le bureau d'entrée du fil appelant. Le processus est
//! `SYSTEM` (niveau d'intégrité système) : l'isolation des privilèges de l'interface (UIPI) ne
//! bloque pas l'injection dans une fenêtre élevée, ni sur le bureau sécurisé.

use rmm_protocol::desktop::MouseButton;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};

use crate::SystemError;
use crate::desktop::input::InputAction;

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

fn to_input(action: &InputAction) -> INPUT {
    match *action {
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
    }
}

/// Injecte les actions, dans l'ordre.
pub(crate) fn apply(actions: &[InputAction]) -> Result<(), SystemError> {
    if actions.is_empty() {
        return Ok(());
    }
    let inputs: Vec<INPUT> = actions.iter().map(to_input).collect();
    // SAFETY : tableau local d'éléments de la taille annoncée.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(SystemError::last("SendInput"));
    }
    Ok(())
}
