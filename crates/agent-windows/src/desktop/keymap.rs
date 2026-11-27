//! Touches du navigateur (`KeyboardEvent.code`, position physique de la touche, indépendante de la
//! disposition du clavier) vers les codes de balayage PC/AT jeu 1 qu'attend `SendInput` avec
//! `KEYEVENTF_SCANCODE`. Injecter le code de balayage, plutôt qu'un code virtuel ou un caractère,
//! laisse la disposition du **poste** interpréter la touche : un technicien en AZERTY sur un poste en
//! QWERTY tape ce qu'un utilisateur assis devant le poste taperait sur la même touche. Portable.

/// Code de balayage et drapeau « touche étendue » (préfixe E0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScanCode {
    pub code: u16,
    pub extended: bool,
}

const fn plain(code: u16) -> ScanCode {
    ScanCode {
        code,
        extended: false,
    }
}

const fn ext(code: u16) -> ScanCode {
    ScanCode {
        code,
        extended: true,
    }
}

/// Code de balayage d'une touche, ou `None` si elle n'a pas d'équivalent.
pub fn scancode(code: &str) -> Option<ScanCode> {
    let scan = match code {
        "Escape" => plain(0x01),
        "Digit1" => plain(0x02),
        "Digit2" => plain(0x03),
        "Digit3" => plain(0x04),
        "Digit4" => plain(0x05),
        "Digit5" => plain(0x06),
        "Digit6" => plain(0x07),
        "Digit7" => plain(0x08),
        "Digit8" => plain(0x09),
        "Digit9" => plain(0x0A),
        "Digit0" => plain(0x0B),
        "Minus" => plain(0x0C),
        "Equal" => plain(0x0D),
        "Backspace" => plain(0x0E),
        "Tab" => plain(0x0F),
        "KeyQ" => plain(0x10),
        "KeyW" => plain(0x11),
        "KeyE" => plain(0x12),
        "KeyR" => plain(0x13),
        "KeyT" => plain(0x14),
        "KeyY" => plain(0x15),
        "KeyU" => plain(0x16),
        "KeyI" => plain(0x17),
        "KeyO" => plain(0x18),
        "KeyP" => plain(0x19),
        "BracketLeft" => plain(0x1A),
        "BracketRight" => plain(0x1B),
        "Enter" => plain(0x1C),
        "ControlLeft" => plain(0x1D),
        "KeyA" => plain(0x1E),
        "KeyS" => plain(0x1F),
        "KeyD" => plain(0x20),
        "KeyF" => plain(0x21),
        "KeyG" => plain(0x22),
        "KeyH" => plain(0x23),
        "KeyJ" => plain(0x24),
        "KeyK" => plain(0x25),
        "KeyL" => plain(0x26),
        "Semicolon" => plain(0x27),
        "Quote" => plain(0x28),
        "Backquote" => plain(0x29),
        "ShiftLeft" => plain(0x2A),
        "Backslash" => plain(0x2B),
        "KeyZ" => plain(0x2C),
        "KeyX" => plain(0x2D),
        "KeyC" => plain(0x2E),
        "KeyV" => plain(0x2F),
        "KeyB" => plain(0x30),
        "KeyN" => plain(0x31),
        "KeyM" => plain(0x32),
        "Comma" => plain(0x33),
        "Period" => plain(0x34),
        "Slash" => plain(0x35),
        "ShiftRight" => plain(0x36),
        "NumpadMultiply" => plain(0x37),
        "AltLeft" => plain(0x38),
        "Space" => plain(0x39),
        "CapsLock" => plain(0x3A),
        "F1" => plain(0x3B),
        "F2" => plain(0x3C),
        "F3" => plain(0x3D),
        "F4" => plain(0x3E),
        "F5" => plain(0x3F),
        "F6" => plain(0x40),
        "F7" => plain(0x41),
        "F8" => plain(0x42),
        "F9" => plain(0x43),
        "F10" => plain(0x44),
        // Verr. Num. : code 0x45 avec le drapeau étendu pour `SendInput` (Pause est 0x45 sans).
        "NumLock" => ext(0x45),
        "Pause" => plain(0x45),
        "ScrollLock" => plain(0x46),
        "Numpad7" => plain(0x47),
        "Numpad8" => plain(0x48),
        "Numpad9" => plain(0x49),
        "NumpadSubtract" => plain(0x4A),
        "Numpad4" => plain(0x4B),
        "Numpad5" => plain(0x4C),
        "Numpad6" => plain(0x4D),
        "NumpadAdd" => plain(0x4E),
        "Numpad1" => plain(0x4F),
        "Numpad2" => plain(0x50),
        "Numpad3" => plain(0x51),
        "Numpad0" => plain(0x52),
        "NumpadDecimal" => plain(0x53),
        "IntlBackslash" => plain(0x56),
        "F11" => plain(0x57),
        "F12" => plain(0x58),
        "NumpadEqual" => plain(0x59),
        "F13" => plain(0x64),
        "F14" => plain(0x65),
        "F15" => plain(0x66),
        "F16" => plain(0x67),
        "F17" => plain(0x68),
        "F18" => plain(0x69),
        "F19" => plain(0x6A),
        "F20" => plain(0x6B),
        "F21" => plain(0x6C),
        "F22" => plain(0x6D),
        "F23" => plain(0x6E),
        "KanaMode" => plain(0x70),
        "IntlRo" => plain(0x73),
        "F24" => plain(0x76),
        "Convert" => plain(0x79),
        "NonConvert" => plain(0x7B),
        "IntlYen" => plain(0x7D),
        "NumpadComma" => plain(0x7E),
        // Touches étendues (préfixe E0).
        "MediaTrackPrevious" => ext(0x10),
        "MediaTrackNext" => ext(0x19),
        "NumpadEnter" => ext(0x1C),
        "ControlRight" => ext(0x1D),
        "AudioVolumeMute" => ext(0x20),
        "LaunchApp2" => ext(0x21),
        "MediaPlayPause" => ext(0x22),
        "MediaStop" => ext(0x24),
        "AudioVolumeDown" => ext(0x2E),
        "AudioVolumeUp" => ext(0x30),
        "BrowserHome" => ext(0x32),
        "NumpadDivide" => ext(0x35),
        "PrintScreen" => ext(0x37),
        "AltRight" => ext(0x38),
        "Home" => ext(0x47),
        "ArrowUp" => ext(0x48),
        "PageUp" => ext(0x49),
        "ArrowLeft" => ext(0x4B),
        "ArrowRight" => ext(0x4D),
        "End" => ext(0x4F),
        "ArrowDown" => ext(0x50),
        "PageDown" => ext(0x51),
        "Insert" => ext(0x52),
        "Delete" => ext(0x53),
        // `OSLeft`/`OSRight` : anciens noms de Firefox pour les touches Windows.
        "MetaLeft" | "OSLeft" => ext(0x5B),
        "MetaRight" | "OSRight" => ext(0x5C),
        "ContextMenu" => ext(0x5D),
        "Power" => ext(0x5E),
        "Sleep" => ext(0x5F),
        "WakeUp" => ext(0x63),
        "BrowserSearch" => ext(0x65),
        "BrowserFavorites" => ext(0x66),
        "BrowserRefresh" => ext(0x67),
        "BrowserStop" => ext(0x68),
        "BrowserForward" => ext(0x69),
        "BrowserBack" => ext(0x6A),
        "LaunchApp1" => ext(0x6B),
        "LaunchMail" => ext(0x6C),
        "MediaSelect" => ext(0x6D),
        _ => return None,
    };
    Some(scan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_touches_courantes_ont_leur_code_de_balayage() {
        assert_eq!(scancode("KeyA"), Some(plain(0x1E)));
        assert_eq!(scancode("KeyQ"), Some(plain(0x10)));
        assert_eq!(scancode("Enter"), Some(plain(0x1C)));
        assert_eq!(scancode("NumpadEnter"), Some(ext(0x1C)));
        assert_eq!(scancode("ControlLeft"), Some(plain(0x1D)));
        assert_eq!(scancode("ControlRight"), Some(ext(0x1D)));
        assert_eq!(scancode("Delete"), Some(ext(0x53)));
        assert_eq!(scancode("NumpadDecimal"), Some(plain(0x53)));
        assert_eq!(scancode("MetaLeft"), scancode("OSLeft"));
        assert_eq!(scancode("F12"), Some(plain(0x58)));
        assert_eq!(scancode("Unidentified"), None);
        assert_eq!(scancode(""), None);
    }

    #[test]
    fn deux_touches_distinctes_n_ont_jamais_le_meme_code() {
        let codes = [
            "Escape",
            "Digit1",
            "Digit0",
            "Minus",
            "Equal",
            "Backspace",
            "Tab",
            "KeyQ",
            "KeyP",
            "BracketLeft",
            "BracketRight",
            "Enter",
            "ControlLeft",
            "KeyA",
            "KeyL",
            "Semicolon",
            "Quote",
            "Backquote",
            "ShiftLeft",
            "Backslash",
            "KeyZ",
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
            "F10",
            "NumLock",
            "Pause",
            "ScrollLock",
            "Numpad7",
            "Numpad0",
            "NumpadDecimal",
            "IntlBackslash",
            "F11",
            "F12",
            "NumpadEnter",
            "ControlRight",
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
            "MetaLeft",
            "MetaRight",
            "ContextMenu",
        ];
        let mut seen = std::collections::HashSet::new();
        for code in codes {
            let scan = scancode(code).unwrap_or_else(|| panic!("{code} sans code"));
            assert!(seen.insert(scan), "{code} : code déjà pris");
        }
    }
}
