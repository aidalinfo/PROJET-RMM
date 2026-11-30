//! Touches physiques du navigateur (`KeyboardEvent.code`) → codes de touche virtuels de macOS
//! (`kVK_*`, `HIToolbox/Events.h`), qui désignent une **position** sur le clavier : la disposition
//! du clavier du poste s'applique (AZERTY d'un Mac français…), pas celle du navigateur, comme sous
//! Windows (codes de balayage) et X11 (codes `evdev`).
//!
//! Correspondances particulières (mêmes choix que la table `dom_code` de Chromium, qui fait foi
//! pour ce que le navigateur d'un Mac envoie) : `IntlBackslash` → `kVK_ISO_Section`, `NumLock` →
//! `kVK_ANSI_KeypadClear`, `Insert` → `kVK_Help`, `Delete` → `kVK_ForwardDelete`, touches Windows
//! (`MetaLeft`/`OSLeft`) → Commande. Sans équivalent sur un Mac (voir [`UNMAPPED`]) : Pause, Arrêt
//! défil, Impr. écran, F21 à F24, touches multimédia et de navigateur (sur un Mac, ce sont des
//! événements « système », pas des touches).

/// Masques des modificateurs d'un `CGEventFlags`.
pub mod flags {
    pub const SHIFT: u64 = 0x0002_0000;
    pub const CONTROL: u64 = 0x0004_0000;
    pub const OPTION: u64 = 0x0008_0000;
    pub const COMMAND: u64 = 0x0010_0000;
}

/// Codes du navigateur connus de l'agent Windows qui n'ont pas de touche sur un Mac : ignorés.
pub const UNMAPPED: &[&str] = &[
    "Pause",
    "ScrollLock",
    "PrintScreen",
    "F21",
    "F22",
    "F23",
    "F24",
    "KanaMode",
    "LaunchApp1",
    "LaunchApp2",
    "LaunchMail",
    "MediaPlayPause",
    "MediaStop",
    "MediaTrackPrevious",
    "MediaTrackNext",
    "MediaSelect",
    "BrowserHome",
    "BrowserSearch",
    "BrowserFavorites",
    "BrowserRefresh",
    "BrowserStop",
    "BrowserForward",
    "BrowserBack",
    "Power",
    "Sleep",
    "WakeUp",
];

/// Code virtuel macOS de la touche `code`, si elle existe sur un Mac.
pub fn mac_keycode(code: &str) -> Option<u16> {
    let key = match code {
        "KeyA" => 0x00,
        "KeyS" => 0x01,
        "KeyD" => 0x02,
        "KeyF" => 0x03,
        "KeyH" => 0x04,
        "KeyG" => 0x05,
        "KeyZ" => 0x06,
        "KeyX" => 0x07,
        "KeyC" => 0x08,
        "KeyV" => 0x09,
        "IntlBackslash" => 0x0A,
        "KeyB" => 0x0B,
        "KeyQ" => 0x0C,
        "KeyW" => 0x0D,
        "KeyE" => 0x0E,
        "KeyR" => 0x0F,
        "KeyY" => 0x10,
        "KeyT" => 0x11,
        "Digit1" => 0x12,
        "Digit2" => 0x13,
        "Digit3" => 0x14,
        "Digit4" => 0x15,
        "Digit6" => 0x16,
        "Digit5" => 0x17,
        "Equal" => 0x18,
        "Digit9" => 0x19,
        "Digit7" => 0x1A,
        "Minus" => 0x1B,
        "Digit8" => 0x1C,
        "Digit0" => 0x1D,
        "BracketRight" => 0x1E,
        "KeyO" => 0x1F,
        "KeyU" => 0x20,
        "BracketLeft" => 0x21,
        "KeyI" => 0x22,
        "KeyP" => 0x23,
        "Enter" => 0x24,
        "KeyL" => 0x25,
        "KeyJ" => 0x26,
        "Quote" => 0x27,
        "KeyK" => 0x28,
        "Semicolon" => 0x29,
        "Backslash" => 0x2A,
        "Comma" => 0x2B,
        "Slash" => 0x2C,
        "KeyN" => 0x2D,
        "KeyM" => 0x2E,
        "Period" => 0x2F,
        "Tab" => 0x30,
        "Space" => 0x31,
        "Backquote" => 0x32,
        "Backspace" => 0x33,
        "Escape" => 0x35,
        "MetaRight" | "OSRight" => 0x36,
        "MetaLeft" | "OSLeft" => 0x37,
        "ShiftLeft" => 0x38,
        "CapsLock" => 0x39,
        "AltLeft" => 0x3A,
        "ControlLeft" => 0x3B,
        "ShiftRight" => 0x3C,
        "AltRight" => 0x3D,
        "ControlRight" => 0x3E,
        "F17" => 0x40,
        "NumpadDecimal" => 0x41,
        "NumpadMultiply" => 0x43,
        "NumpadAdd" => 0x45,
        "NumLock" => 0x47,
        "AudioVolumeUp" => 0x48,
        "AudioVolumeDown" => 0x49,
        "AudioVolumeMute" => 0x4A,
        "NumpadDivide" => 0x4B,
        "NumpadEnter" => 0x4C,
        "NumpadSubtract" => 0x4E,
        "F18" => 0x4F,
        "F19" => 0x50,
        "NumpadEqual" => 0x51,
        "Numpad0" => 0x52,
        "Numpad1" => 0x53,
        "Numpad2" => 0x54,
        "Numpad3" => 0x55,
        "Numpad4" => 0x56,
        "Numpad5" => 0x57,
        "Numpad6" => 0x58,
        "Numpad7" => 0x59,
        "F20" => 0x5A,
        "Numpad8" => 0x5B,
        "Numpad9" => 0x5C,
        "IntlYen" => 0x5D,
        "IntlRo" => 0x5E,
        "NumpadComma" => 0x5F,
        "F5" => 0x60,
        "F6" => 0x61,
        "F7" => 0x62,
        "F3" => 0x63,
        "F8" => 0x64,
        "F9" => 0x65,
        // Claviers japonais : Eisū à gauche de l'espace, Kana à droite (Muhenkan / Henkan d'un PC).
        "NonConvert" => 0x66,
        "F11" => 0x67,
        "Convert" => 0x68,
        "F13" => 0x69,
        "F16" => 0x6A,
        "F14" => 0x6B,
        "F10" => 0x6D,
        "ContextMenu" => 0x6E,
        "F12" => 0x6F,
        "F15" => 0x71,
        "Insert" => 0x72,
        "Home" => 0x73,
        "PageUp" => 0x74,
        "Delete" => 0x75,
        "F4" => 0x76,
        "End" => 0x77,
        "F2" => 0x78,
        "PageDown" => 0x79,
        "F1" => 0x7A,
        "ArrowLeft" => 0x7B,
        "ArrowRight" => 0x7C,
        "ArrowDown" => 0x7D,
        "ArrowUp" => 0x7E,
        _ => return None,
    };
    Some(key)
}

/// Masque de modificateur porté par la touche `keycode` (Maj, Contrôle, Option, Commande), s'il y
/// en a un. Verr. Maj n'en porte pas : son état est celui du poste.
pub fn modifier_flag(keycode: u16) -> Option<u64> {
    match keycode {
        0x38 | 0x3C => Some(flags::SHIFT),
        0x3B | 0x3E => Some(flags::CONTROL),
        0x3A | 0x3D => Some(flags::OPTION),
        0x36 | 0x37 => Some(flags::COMMAND),
        _ => None,
    }
}

/// Touche de modification (événement `kCGEventFlagsChanged`, pas `KeyDown`/`KeyUp`), Verr. Maj
/// compris.
pub fn is_modifier(keycode: u16) -> bool {
    modifier_flag(keycode).is_some() || keycode == 0x39
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Touches que l'agent Windows sait injecter (`crates/agent-windows/src/desktop/keymap.rs`,
    /// même liste que le test de l'agent Linux).
    const WINDOWS_CODES: &[&str] = &[
        "Escape",
        "Digit1",
        "Digit2",
        "Digit3",
        "Digit4",
        "Digit5",
        "Digit6",
        "Digit7",
        "Digit8",
        "Digit9",
        "Digit0",
        "Minus",
        "Equal",
        "Backspace",
        "Tab",
        "KeyQ",
        "KeyW",
        "KeyE",
        "KeyR",
        "KeyT",
        "KeyY",
        "KeyU",
        "KeyI",
        "KeyO",
        "KeyP",
        "BracketLeft",
        "BracketRight",
        "Enter",
        "ControlLeft",
        "KeyA",
        "KeyS",
        "KeyD",
        "KeyF",
        "KeyG",
        "KeyH",
        "KeyJ",
        "KeyK",
        "KeyL",
        "Semicolon",
        "Quote",
        "Backquote",
        "ShiftLeft",
        "Backslash",
        "KeyZ",
        "KeyX",
        "KeyC",
        "KeyV",
        "KeyB",
        "KeyN",
        "KeyM",
        "Comma",
        "Period",
        "Slash",
        "ShiftRight",
        "NumpadMultiply",
        "AltLeft",
        "Space",
        "CapsLock",
        "F1",
        "F2",
        "F3",
        "F4",
        "F5",
        "F6",
        "F7",
        "F8",
        "F9",
        "F10",
        "NumLock",
        "Pause",
        "ScrollLock",
        "Numpad7",
        "Numpad8",
        "Numpad9",
        "NumpadSubtract",
        "Numpad4",
        "Numpad5",
        "Numpad6",
        "NumpadAdd",
        "Numpad1",
        "Numpad2",
        "Numpad3",
        "Numpad0",
        "NumpadDecimal",
        "IntlBackslash",
        "F11",
        "F12",
        "NumpadEqual",
        "F13",
        "F14",
        "F15",
        "F16",
        "F17",
        "F18",
        "F19",
        "F20",
        "F21",
        "F22",
        "F23",
        "KanaMode",
        "IntlRo",
        "F24",
        "Convert",
        "NonConvert",
        "IntlYen",
        "NumpadComma",
        "MediaTrackPrevious",
        "MediaTrackNext",
        "NumpadEnter",
        "ControlRight",
        "AudioVolumeMute",
        "LaunchApp2",
        "MediaPlayPause",
        "MediaStop",
        "AudioVolumeDown",
        "AudioVolumeUp",
        "BrowserHome",
        "NumpadDivide",
        "PrintScreen",
        "AltRight",
        "Home",
        "ArrowUp",
        "PageUp",
        "ArrowLeft",
        "ArrowRight",
        "End",
        "ArrowDown",
        "PageDown",
        "Insert",
        "Delete",
        "OSLeft",
        "OSRight",
        "ContextMenu",
        "Power",
        "Sleep",
        "WakeUp",
        "BrowserSearch",
        "BrowserFavorites",
        "BrowserRefresh",
        "BrowserStop",
        "BrowserForward",
        "BrowserBack",
        "LaunchApp1",
        "LaunchMail",
        "MediaSelect",
    ];

    #[test]
    fn toutes_les_touches_windows_sont_connues_sauf_celles_qu_un_mac_n_a_pas() {
        let missing: Vec<&str> = WINDOWS_CODES
            .iter()
            .copied()
            .filter(|code| mac_keycode(code).is_none() && !UNMAPPED.contains(code))
            .collect();
        assert!(missing.is_empty(), "touches inconnues : {missing:?}");
        // La liste des absentes ne ment pas : aucune n'a de code.
        for code in UNMAPPED {
            assert_eq!(mac_keycode(code), None, "{code} a pourtant un code");
            assert!(
                WINDOWS_CODES.contains(code),
                "{code} n'est pas une touche Windows"
            );
        }
    }

    #[test]
    fn deux_touches_differentes_n_ont_jamais_le_meme_code() {
        let mut seen = BTreeSet::new();
        for code in WINDOWS_CODES {
            if let Some(key) = mac_keycode(code) {
                assert!(seen.insert(key), "code {key:#04x} en double ({code})");
            }
        }
    }

    #[test]
    fn valeurs_de_reference_de_events_h() {
        // kVK_ANSI_A, kVK_Return, kVK_Escape, kVK_Command, kVK_ANSI_Q (position, pas lettre : la
        // touche A d'un clavier AZERTY est KeyQ dans le navigateur d'un PC AZERTY).
        assert_eq!(mac_keycode("KeyA"), Some(0x00));
        assert_eq!(mac_keycode("Enter"), Some(0x24));
        assert_eq!(mac_keycode("Escape"), Some(0x35));
        assert_eq!(mac_keycode("MetaLeft"), Some(0x37));
        assert_eq!(mac_keycode("OSLeft"), mac_keycode("MetaLeft"));
        assert_eq!(mac_keycode("KeyQ"), Some(0x0C));
        assert_eq!(mac_keycode("Fn"), None);
        assert_eq!(mac_keycode(""), None);
    }

    #[test]
    fn les_modificateurs_portent_leur_masque() {
        assert_eq!(modifier_flag(0x37), Some(flags::COMMAND));
        assert_eq!(modifier_flag(0x36), Some(flags::COMMAND));
        assert_eq!(modifier_flag(0x38), Some(flags::SHIFT));
        assert_eq!(modifier_flag(0x3D), Some(flags::OPTION));
        assert_eq!(modifier_flag(0x3E), Some(flags::CONTROL));
        assert_eq!(modifier_flag(0x00), None);
        assert!(is_modifier(0x39), "Verr. Maj");
        assert!(!is_modifier(0x31));
    }
}
