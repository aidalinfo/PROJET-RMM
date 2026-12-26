//! Traduction des actions d'un agent IA en entrées de bureau ([`DesktopControl`]), comme les
//! enverrait un navigateur (ADR 0022, dépannage visuel).
//!
//! - **Coordonnées** : l'agent IA clique dans la **capture** qu'il a reçue (réduite à 1 568 px de
//!   grand côté). Les entrées du protocole sont en pixels de l'**image reçue** (en-tête vidéo) ;
//!   l'agent du poste les rapporte lui-même à l'écran affiché, multi-écrans compris (image
//!   assemblée). Ici, seule la mise à l'échelle capture → image ([`Basis::to_frame`]).
//! - **Touches** : `KeyboardEvent.code` (position physique). Une combinaison (`ctrl+shift+esc`)
//!   enfonce les modificateurs dans l'ordre, la touche, puis relâche le tout en ordre inverse.
//! - **Texte** : suite de touches. L'agent du poste injecte des codes de balayage : la disposition du
//!   **poste** décide du caractère produit. La disposition est donc un paramètre ([`Layout`]) :
//!   `us` (QWERTY américain) ou `fr` (AZERTY français de Windows et de Linux). Un caractère que la
//!   disposition ne produit pas d'une touche (accent d'une touche morte, emoji…) est refusé avec un
//!   message clair, sans rien envoyer.
//!
//! - **Téléphone Android** (ADR 0020) : ni clavier physique ni disposition. Le texte part d'un bloc
//!   (`type_text`, inséré dans le champ actif) ; une touche est une action système (Échap = Retour,
//!   Accueil, Récents, Notifications) ou une touche d'édition que l'agent Android rejoue dans le
//!   champ actif ([`mobile_key`]). Le reste (combinaisons, touches de fonction) est refusé.
//!
//! Jamais émis pour un agent IA : `SecureAttention` (Ctrl+Alt+Suppr) et `Clipboard`.

use rmm_protocol::desktop::{DesktopControl, MAX_TYPED_TEXT_BYTES, MobileAction, MouseButton};

/// Texte tapé en une fois, en caractères.
pub const MAX_TYPE_CHARS: usize = 2_000;

/// Longueur au plus, en octets, d'une combinaison de touches (`ctrl+shift+esc`) : la chaîne est
/// recopiée dans l'audit `desktop.ai_input`, elle reste courte (#294).
pub const MAX_KEYS_BYTES: usize = 64;

/// Crans de molette au plus par axe et par appel (ADR 0022, #310).
pub const MAX_SCROLL_NOTCHES: i32 = 50;

/// Action d'agent IA refusée avant tout envoi.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    #[error("coordonnées ({x}, {y}) hors de la capture ({width}×{height})")]
    OutOfCapture {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    #[error("touche inconnue : « {0} »")]
    UnknownKey(String),
    #[error(
        "Ctrl+Alt+Suppr n'est pas permis à un agent IA : demandez à la personne de l'envoyer depuis la visionneuse"
    )]
    SecureAttention,
    #[error(
        "caractère « {0} » non tapable avec la disposition {1} : tapez-le autrement ou demandez à la personne"
    )]
    Untypable(char, &'static str),
    #[error("texte vide ou de plus de {MAX_TYPE_CHARS} caractères")]
    TextLength,
    #[error("combinaison de touches de plus de {MAX_KEYS_BYTES} octets")]
    KeysLength,
    #[error(
        "touche « {0} » sans équivalent sur Android : esc (ou back), home, recents, notifications, enter, backspace, delete, tab, up, down, left, right"
    )]
    MobileKey(String),
}

/// Capture sur laquelle l'agent IA s'est fondé : ses dimensions et celles de l'image d'origine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Basis {
    pub shot_width: u32,
    pub shot_height: u32,
    pub frame_width: u32,
    pub frame_height: u32,
}

impl Basis {
    /// Point de la capture → pixel de l'image reçue (centre du pixel de la capture).
    pub fn to_frame(&self, x: u32, y: u32) -> Result<(u16, u16), InputError> {
        if x >= self.shot_width || y >= self.shot_height {
            return Err(InputError::OutOfCapture {
                x,
                y,
                width: self.shot_width,
                height: self.shot_height,
            });
        }
        let map = |value: u32, shot: u32, frame: u32| {
            let scaled = (u64::from(value) * 2 + 1) * u64::from(frame) / (u64::from(shot) * 2);
            let clamped = scaled.min(u64::from(frame.saturating_sub(1)));
            u16::try_from(clamped).unwrap_or(u16::MAX)
        };
        Ok((
            map(x, self.shot_width, self.frame_width),
            map(y, self.shot_height, self.frame_height),
        ))
    }
}

/// Une frappe : code de touche, enfoncée ou relâchée.
pub type Stroke = (&'static str, bool);

/// Numérote une suite d'entrées (le relais remplace ces numéros par des numéros de session).
#[derive(Debug, Default)]
pub struct InputCounter {
    next: u32,
}

impl InputCounter {
    pub fn next_seq(&mut self) -> u32 {
        self.next = self.next.wrapping_add(1);
        self.next
    }

    pub fn key(&mut self, (code, down): Stroke) -> DesktopControl {
        DesktopControl::Key {
            code: code.to_owned(),
            down,
            input_seq: self.next_seq(),
            num_lock: None,
        }
    }

    pub fn keys(&mut self, strokes: &[Stroke]) -> Vec<DesktopControl> {
        strokes.iter().map(|stroke| self.key(*stroke)).collect()
    }

    /// Touche d'un téléphone : action système, ou touche d'édition enfoncée puis relâchée.
    pub fn mobile_key(&mut self, key: MobileKey) -> Vec<DesktopControl> {
        match key {
            MobileKey::Action(action) => vec![DesktopControl::MobileAction {
                action,
                input_seq: self.next_seq(),
            }],
            MobileKey::Edit(code) => self.keys(&[(code, true), (code, false)]),
        }
    }

    /// Texte inséré tel quel dans le champ actif d'un téléphone ([`mobile_text`]).
    pub fn type_text(&mut self, chunks: Vec<String>) -> Vec<DesktopControl> {
        chunks
            .into_iter()
            .map(|text| DesktopControl::TypeText {
                text,
                input_seq: self.next_seq(),
            })
            .collect()
    }

    pub fn move_to(&mut self, (x, y): (u16, u16)) -> DesktopControl {
        DesktopControl::PointerMove {
            x,
            y,
            input_seq: self.next_seq(),
        }
    }

    /// Clic (déplacement, puis enfoncé et relâché ; deux fois pour un double clic).
    pub fn click(
        &mut self,
        (x, y): (u16, u16),
        button: MouseButton,
        double: bool,
    ) -> Vec<DesktopControl> {
        let mut out = vec![self.move_to((x, y))];
        for _ in 0..if double { 2 } else { 1 } {
            for down in [true, false] {
                out.push(DesktopControl::PointerButton {
                    button,
                    down,
                    x,
                    y,
                    input_seq: self.next_seq(),
                });
            }
        }
        out
    }

    /// Molette : `notches` crans (positif : vers le bas ou la droite), 120 unités par cran,
    /// découpés en messages de 10 crans au plus. Chaque axe est ramené à
    /// ±[`MAX_SCROLL_NOTCHES`] crans, quelle que soit la valeur de l'appelant (#310) : au plus
    /// 1 + 5 messages.
    pub fn scroll(&mut self, at: (u16, u16), dx: i32, dy: i32) -> Vec<DesktopControl> {
        let mut out = vec![self.move_to(at)];
        let (mut dx, mut dy) = (
            dx.clamp(-MAX_SCROLL_NOTCHES, MAX_SCROLL_NOTCHES),
            dy.clamp(-MAX_SCROLL_NOTCHES, MAX_SCROLL_NOTCHES),
        );
        while dx != 0 || dy != 0 {
            let step = |rest: &mut i32| {
                let take = (*rest).clamp(-10, 10);
                *rest -= take;
                // Molette du navigateur : positif = vers le bas ; unités Windows de 120 par cran.
                i16::try_from(take * 120).unwrap_or(0)
            };
            let (sx, sy) = (step(&mut dx), step(&mut dy));
            out.push(DesktopControl::Wheel {
                dx: sx,
                dy: sy,
                input_seq: self.next_seq(),
            });
        }
        out
    }
}

/// Code d'une touche nommée (insensible à la casse) : `enter`, `esc`, `f5`, `a`, `7`, `left`…
fn named_key(name: &str) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    let code = match name.as_str() {
        "ctrl" | "control" | "lctrl" => "ControlLeft",
        "rctrl" => "ControlRight",
        "shift" | "lshift" => "ShiftLeft",
        "rshift" => "ShiftRight",
        "alt" | "lalt" | "option" => "AltLeft",
        "altgr" | "ralt" => "AltRight",
        "win" | "windows" | "meta" | "cmd" | "command" | "super" => "MetaLeft",
        "enter" | "return" => "Enter",
        "esc" | "escape" => "Escape",
        "tab" => "Tab",
        "space" | "spacebar" => "Space",
        "backspace" => "Backspace",
        "delete" | "del" | "suppr" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        "capslock" => "CapsLock",
        "printscreen" | "prtsc" => "PrintScreen",
        "menu" | "contextmenu" | "apps" => "ContextMenu",
        "f1" => "F1",
        "f2" => "F2",
        "f3" => "F3",
        "f4" => "F4",
        "f5" => "F5",
        "f6" => "F6",
        "f7" => "F7",
        "f8" => "F8",
        "f9" => "F9",
        "f10" => "F10",
        "f11" => "F11",
        "f12" => "F12",
        "minus" => "Minus",
        "equal" => "Equal",
        "comma" => "Comma",
        "period" => "Period",
        "slash" => "Slash",
        "semicolon" => "Semicolon",
        "quote" => "Quote",
        "backquote" => "Backquote",
        "backslash" => "Backslash",
        "bracketleft" => "BracketLeft",
        "bracketright" => "BracketRight",
        other => return letter_or_digit(other),
    };
    Some(code)
}

/// `a`…`z` → `KeyA`…, `0`…`9` → `Digit0`… (positions physiques, QWERTY).
fn letter_or_digit(name: &str) -> Option<&'static str> {
    const LETTERS: [&str; 26] = [
        "KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG", "KeyH", "KeyI", "KeyJ", "KeyK",
        "KeyL", "KeyM", "KeyN", "KeyO", "KeyP", "KeyQ", "KeyR", "KeyS", "KeyT", "KeyU", "KeyV",
        "KeyW", "KeyX", "KeyY", "KeyZ",
    ];
    const DIGITS: [&str; 10] = [
        "Digit0", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8",
        "Digit9",
    ];
    let mut chars = name.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    match c {
        'a'..='z' => LETTERS.get(usize::from(c as u8 - b'a')).copied(),
        '0'..='9' => DIGITS.get(usize::from(c as u8 - b'0')).copied(),
        _ => None,
    }
}

fn is_modifier(code: &str) -> bool {
    matches!(
        code,
        "ControlLeft"
            | "ControlRight"
            | "ShiftLeft"
            | "ShiftRight"
            | "AltLeft"
            | "AltRight"
            | "MetaLeft"
    )
}

/// Combinaison `ctrl+c`, `enter`, `win`, `ctrl+shift+esc`, `alt+f4` → frappes. Ctrl+Alt+Suppr est
/// refusé (séquence sécurisée, jamais permise à un agent IA).
pub fn key_combo(combo: &str) -> Result<Vec<Stroke>, InputError> {
    if combo.len() > MAX_KEYS_BYTES {
        return Err(InputError::KeysLength);
    }
    let names: Vec<&str> = combo
        .split('+')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() || names.len() > 5 {
        return Err(InputError::UnknownKey(combo.to_owned()));
    }
    let mut codes = Vec::with_capacity(names.len());
    for name in &names {
        let code = named_key(name).ok_or_else(|| InputError::UnknownKey((*name).to_owned()))?;
        if !codes.contains(&code) {
            codes.push(code);
        }
    }
    let has = |wanted: &[&str]| codes.iter().any(|code| wanted.contains(code));
    if has(&["ControlLeft", "ControlRight"]) && has(&["AltLeft", "AltRight"]) && has(&["Delete"]) {
        return Err(InputError::SecureAttention);
    }
    // Modificateurs d'abord, dans l'ordre donné ; puis les autres touches.
    let (modifiers, keys): (Vec<&'static str>, Vec<&'static str>) =
        codes.into_iter().partition(|code| is_modifier(code));
    let pressed: Vec<&'static str> = modifiers.into_iter().chain(keys).collect();
    let mut strokes: Vec<Stroke> = pressed.iter().map(|code| (*code, true)).collect();
    strokes.extend(pressed.iter().rev().map(|code| (*code, false)));
    Ok(strokes)
}

/// Disposition du clavier du **poste**, qui interprète les touches injectées.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// QWERTY américain.
    #[default]
    Us,
    /// AZERTY français (Windows, Linux).
    Fr,
}

impl Layout {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "us" | "qwerty" | "en-us" => Some(Self::Us),
            "fr" | "azerty" | "fr-fr" => Some(Self::Fr),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Us => "us (QWERTY)",
            Self::Fr => "fr (AZERTY)",
        }
    }
}

/// Modificateur d'un caractère.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mod {
    None,
    Shift,
    AltGr,
}

/// Touche et modificateur qui produisent `c` sur la disposition `layout`.
fn char_key(layout: Layout, c: char) -> Option<(&'static str, Mod)> {
    match c {
        ' ' => return Some(("Space", Mod::None)),
        '\n' => return Some(("Enter", Mod::None)),
        '\t' => return Some(("Tab", Mod::None)),
        _ => {}
    }
    match layout {
        Layout::Us => us_key(c),
        Layout::Fr => fr_key(c),
    }
}

fn us_key(c: char) -> Option<(&'static str, Mod)> {
    if c.is_ascii_lowercase() || c.is_ascii_digit() {
        return letter_or_digit(&c.to_string()).map(|code| (code, Mod::None));
    }
    if c.is_ascii_uppercase() {
        return letter_or_digit(&c.to_ascii_lowercase().to_string()).map(|code| (code, Mod::Shift));
    }
    let (code, shift) = match c {
        '`' => ("Backquote", false),
        '~' => ("Backquote", true),
        '!' => ("Digit1", true),
        '@' => ("Digit2", true),
        '#' => ("Digit3", true),
        '$' => ("Digit4", true),
        '%' => ("Digit5", true),
        '^' => ("Digit6", true),
        '&' => ("Digit7", true),
        '*' => ("Digit8", true),
        '(' => ("Digit9", true),
        ')' => ("Digit0", true),
        '-' => ("Minus", false),
        '_' => ("Minus", true),
        '=' => ("Equal", false),
        '+' => ("Equal", true),
        '[' => ("BracketLeft", false),
        '{' => ("BracketLeft", true),
        ']' => ("BracketRight", false),
        '}' => ("BracketRight", true),
        '\\' => ("Backslash", false),
        '|' => ("Backslash", true),
        ';' => ("Semicolon", false),
        ':' => ("Semicolon", true),
        '\'' => ("Quote", false),
        '"' => ("Quote", true),
        ',' => ("Comma", false),
        '<' => ("Comma", true),
        '.' => ("Period", false),
        '>' => ("Period", true),
        '/' => ("Slash", false),
        '?' => ("Slash", true),
        _ => return None,
    };
    Some((code, if shift { Mod::Shift } else { Mod::None }))
}

/// AZERTY français. Exclus : les caractères des touches mortes (`^` et `¨` de la touche
/// `BracketLeft`, `~` et `` ` `` d'AltGr), et les lettres accentuées qui en dépendent (`ê`, `ë`…).
fn fr_key(c: char) -> Option<(&'static str, Mod)> {
    // Lettres : positions AZERTY (a↔q, z↔w, m à la place du point-virgule).
    let letter = |lower: char| -> Option<&'static str> {
        match lower {
            'a' => Some("KeyQ"),
            'q' => Some("KeyA"),
            'z' => Some("KeyW"),
            'w' => Some("KeyZ"),
            'm' => Some("Semicolon"),
            'b'..='y' => letter_or_digit(&lower.to_string()),
            _ => None,
        }
    };
    if c.is_ascii_lowercase() {
        return letter(c).map(|code| (code, Mod::None));
    }
    if c.is_ascii_uppercase() {
        return letter(c.to_ascii_lowercase()).map(|code| (code, Mod::Shift));
    }
    let digit_codes = [
        "Digit0", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8",
        "Digit9",
    ];
    if let Some(value) = c.to_digit(10) {
        // Les chiffres de la rangée du haut se tapent avec Maj.
        return digit_codes
            .get(usize::try_from(value).ok()?)
            .map(|code| (*code, Mod::Shift));
    }
    let (code, modifier) = match c {
        '²' => ("Backquote", Mod::None),
        '&' => ("Digit1", Mod::None),
        'é' => ("Digit2", Mod::None),
        '"' => ("Digit3", Mod::None),
        '\'' => ("Digit4", Mod::None),
        '(' => ("Digit5", Mod::None),
        '-' => ("Digit6", Mod::None),
        'è' => ("Digit7", Mod::None),
        '_' => ("Digit8", Mod::None),
        'ç' => ("Digit9", Mod::None),
        'à' => ("Digit0", Mod::None),
        ')' => ("Minus", Mod::None),
        '°' => ("Minus", Mod::Shift),
        '=' => ("Equal", Mod::None),
        '+' => ("Equal", Mod::Shift),
        '$' => ("BracketRight", Mod::None),
        '£' => ("BracketRight", Mod::Shift),
        '¤' => ("BracketRight", Mod::AltGr),
        'ù' => ("Quote", Mod::None),
        '%' => ("Quote", Mod::Shift),
        '*' => ("Backslash", Mod::None),
        'µ' => ("Backslash", Mod::Shift),
        '<' => ("IntlBackslash", Mod::None),
        '>' => ("IntlBackslash", Mod::Shift),
        ',' => ("KeyM", Mod::None),
        '?' => ("KeyM", Mod::Shift),
        ';' => ("Comma", Mod::None),
        '.' => ("Comma", Mod::Shift),
        ':' => ("Period", Mod::None),
        '/' => ("Period", Mod::Shift),
        '!' => ("Slash", Mod::None),
        '§' => ("Slash", Mod::Shift),
        '#' => ("Digit3", Mod::AltGr),
        '{' => ("Digit4", Mod::AltGr),
        '[' => ("Digit5", Mod::AltGr),
        '|' => ("Digit6", Mod::AltGr),
        '\\' => ("Digit8", Mod::AltGr),
        '^' => ("Digit9", Mod::AltGr),
        '@' => ("Digit0", Mod::AltGr),
        ']' => ("Minus", Mod::AltGr),
        '}' => ("Equal", Mod::AltGr),
        '€' => ("KeyE", Mod::AltGr),
        _ => return None,
    };
    Some((code, modifier))
}

/// Texte → frappes, pour la disposition `layout` du poste. Tout ou rien : un seul caractère non
/// tapable refuse le texte entier.
pub fn type_text(text: &str, layout: Layout) -> Result<Vec<Stroke>, InputError> {
    let count = text.chars().count();
    if count == 0 || count > MAX_TYPE_CHARS {
        return Err(InputError::TextLength);
    }
    let mut strokes = Vec::with_capacity(count * 4);
    // `\r\n` : un seul Entrée.
    let text = text.replace("\r\n", "\n");
    for c in text.chars() {
        let (code, modifier) =
            char_key(layout, c).ok_or(InputError::Untypable(c, layout.name()))?;
        let held = match modifier {
            Mod::None => None,
            Mod::Shift => Some("ShiftLeft"),
            Mod::AltGr => Some("AltRight"),
        };
        if let Some(held) = held {
            strokes.push((held, true));
        }
        strokes.push((code, true));
        strokes.push((code, false));
        if let Some(held) = held {
            strokes.push((held, false));
        }
    }
    Ok(strokes)
}

/// Touche d'un téléphone Android.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobileKey {
    /// Action système (`performGlobalAction`).
    Action(MobileAction),
    /// Touche d'édition rejouée dans le champ actif : `Enter`, `Backspace`, `Delete`, `Tab`,
    /// flèches.
    Edit(&'static str),
}

/// Touche nommée → touche d'un téléphone Android : `esc` (ou `back`) = Retour, comme un clavier
/// physique branché au téléphone ; `home` (ou `win`) = Accueil ; `recents`, `notifications` ;
/// touches d'édition. Pas de combinaison.
pub fn mobile_key(name: &str) -> Result<MobileKey, InputError> {
    if name.len() > MAX_KEYS_BYTES {
        return Err(InputError::KeysLength);
    }
    let trimmed = name.trim();
    let action = match trimmed.to_ascii_lowercase().as_str() {
        "back" | "esc" | "escape" => Some(MobileAction::Back),
        "home" | "win" | "windows" | "meta" | "super" => Some(MobileAction::Home),
        "recents" | "recent" | "overview" | "apps" => Some(MobileAction::Recents),
        "notifications" | "notification" => Some(MobileAction::Notifications),
        _ => None,
    };
    if let Some(action) = action {
        return Ok(MobileKey::Action(action));
    }
    match named_key(trimmed) {
        Some(
            code @ ("Enter" | "Backspace" | "Delete" | "Tab" | "ArrowUp" | "ArrowDown"
            | "ArrowLeft" | "ArrowRight"),
        ) => Ok(MobileKey::Edit(code)),
        _ => Err(InputError::MobileKey(trimmed.to_owned())),
    }
}

/// Texte pour un téléphone : inséré tel quel (aucune disposition), en morceaux d'au plus
/// [`MAX_TYPED_TEXT_BYTES`] octets coupés entre deux caractères.
pub fn mobile_text(text: &str) -> Result<Vec<String>, InputError> {
    let count = text.chars().count();
    if count == 0 || count > MAX_TYPE_CHARS {
        return Err(InputError::TextLength);
    }
    let text = text.replace("\r\n", "\n");
    let mut chunks = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        if current.len() + c.len_utf8() > MAX_TYPED_TEXT_BYTES {
            chunks.push(std::mem::take(&mut current));
        }
        current.push(c);
    }
    chunks.push(current);
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sur_android_echap_est_retour_et_les_touches_d_edition_passent() {
        assert_eq!(mobile_key("esc"), Ok(MobileKey::Action(MobileAction::Back)));
        assert_eq!(
            mobile_key("Escape"),
            Ok(MobileKey::Action(MobileAction::Back))
        );
        assert_eq!(
            mobile_key("back"),
            Ok(MobileKey::Action(MobileAction::Back))
        );
        assert_eq!(
            mobile_key("home"),
            Ok(MobileKey::Action(MobileAction::Home))
        );
        assert_eq!(mobile_key("win"), Ok(MobileKey::Action(MobileAction::Home)));
        assert_eq!(
            mobile_key("recents"),
            Ok(MobileKey::Action(MobileAction::Recents))
        );
        assert_eq!(
            mobile_key("notifications"),
            Ok(MobileKey::Action(MobileAction::Notifications))
        );
        for (name, code) in [
            ("enter", "Enter"),
            ("backspace", "Backspace"),
            ("del", "Delete"),
            ("tab", "Tab"),
            ("left", "ArrowLeft"),
            ("down", "ArrowDown"),
        ] {
            assert_eq!(mobile_key(name), Ok(MobileKey::Edit(code)), "{name}");
        }
        for refused in ["ctrl+c", "f5", "a", "alt+f4", "pageup", ""] {
            assert!(
                matches!(mobile_key(refused), Err(InputError::MobileKey(_))),
                "{refused}"
            );
        }
        let mut counter = InputCounter::default();
        let back = counter.mobile_key(MobileKey::Action(MobileAction::Back));
        assert!(matches!(
            back.as_slice(),
            [DesktopControl::MobileAction {
                action: MobileAction::Back,
                ..
            }]
        ));
        let enter = counter.mobile_key(MobileKey::Edit("Enter"));
        assert!(matches!(
            enter.as_slice(),
            [
                DesktopControl::Key { code: a, down: true, .. },
                DesktopControl::Key { code: b, down: false, .. },
            ] if a == "Enter" && b == "Enter"
        ));
    }

    #[test]
    fn sur_android_le_texte_part_tel_quel_sans_disposition() {
        assert_eq!(mobile_text("restreint"), Ok(vec!["restreint".to_owned()]));
        // Accents et emoji : pas de disposition à respecter, tout passe.
        assert_eq!(mobile_text("é€😀"), Ok(vec!["é€😀".to_owned()]));
        assert_eq!(mobile_text("a\r\nb"), Ok(vec!["a\nb".to_owned()]));
        assert_eq!(mobile_text(""), Err(InputError::TextLength));
        // 2 000 caractères de 3 octets : au-delà de la borne du protocole, découpés.
        let long = "€".repeat(MAX_TYPE_CHARS);
        let chunks = mobile_text(&long).expect("découpé");
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.len() <= MAX_TYPED_TEXT_BYTES));
        assert_eq!(chunks.concat(), long);
        let mut counter = InputCounter::default();
        let controls = counter.type_text(chunks);
        assert!(
            controls
                .iter()
                .all(|c| matches!(c, DesktopControl::TypeText { .. }) && c.validate().is_ok())
        );
    }

    #[test]
    fn un_clic_dans_la_capture_reduite_tombe_au_bon_pixel_de_l_image() {
        // Deux écrans 1920×1080 assemblés (3 840×1 080), capture réduite à 1 568×441.
        let basis = Basis {
            shot_width: 1568,
            shot_height: 441,
            frame_width: 3840,
            frame_height: 1080,
        };
        assert_eq!(basis.to_frame(0, 0), Ok((1, 1)));
        // Milieu de la capture → milieu de l'image (frontière des deux écrans).
        assert_eq!(basis.to_frame(784, 220), Ok((1921, 540)));
        // Centre du second écran (2 880, 540) : 1 176 dans la capture.
        assert_eq!(basis.to_frame(1176, 220), Ok((2881, 540)));
        // Dernier pixel : jamais hors de l'image.
        assert_eq!(basis.to_frame(1567, 440), Ok((3838, 1078)));
        assert_eq!(
            basis.to_frame(1568, 10),
            Err(InputError::OutOfCapture {
                x: 1568,
                y: 10,
                width: 1568,
                height: 441
            })
        );
        // Capture non réduite : identité.
        let same = Basis {
            shot_width: 1280,
            shot_height: 720,
            frame_width: 1280,
            frame_height: 720,
        };
        assert_eq!(same.to_frame(640, 360), Ok((640, 360)));
        assert_eq!(same.to_frame(1279, 719), Ok((1279, 719)));
    }

    #[test]
    fn les_combinaisons_enfoncent_les_modificateurs_puis_relachent_en_ordre_inverse() {
        assert_eq!(
            key_combo("ctrl+shift+esc"),
            Ok(vec![
                ("ControlLeft", true),
                ("ShiftLeft", true),
                ("Escape", true),
                ("Escape", false),
                ("ShiftLeft", false),
                ("ControlLeft", false),
            ])
        );
        assert_eq!(
            key_combo("Enter"),
            Ok(vec![("Enter", true), ("Enter", false)])
        );
        assert_eq!(
            key_combo("win"),
            Ok(vec![("MetaLeft", true), ("MetaLeft", false)])
        );
        // La touche avant les modificateurs dans la chaîne : les modificateurs partent d'abord.
        assert_eq!(
            key_combo("c+ctrl"),
            Ok(vec![
                ("ControlLeft", true),
                ("KeyC", true),
                ("KeyC", false),
                ("ControlLeft", false),
            ])
        );
        assert_eq!(
            key_combo("alt + F4"),
            Ok(vec![
                ("AltLeft", true),
                ("F4", true),
                ("F4", false),
                ("AltLeft", false),
            ])
        );
        assert_eq!(key_combo("ctrl+alt+del"), Err(InputError::SecureAttention));
        assert_eq!(
            key_combo("Control+Alt+Delete"),
            Err(InputError::SecureAttention)
        );
        assert_eq!(
            key_combo("ctrl+hyper"),
            Err(InputError::UnknownKey("hyper".into()))
        );
        assert!(key_combo("").is_err());
    }

    #[test]
    fn le_texte_devient_une_suite_de_touches_avec_maj_pour_les_majuscules() {
        assert_eq!(
            type_text("aB1", Layout::Us),
            Ok(vec![
                ("KeyA", true),
                ("KeyA", false),
                ("ShiftLeft", true),
                ("KeyB", true),
                ("KeyB", false),
                ("ShiftLeft", false),
                ("Digit1", true),
                ("Digit1", false),
            ])
        );
        assert_eq!(
            type_text("a\r\nb", Layout::Us).map(|s| s.len()),
            Ok(6),
            "\\r\\n : un seul Entrée"
        );
        // AZERTY : a et q échangés, chiffres avec Maj, @ avec AltGr.
        assert_eq!(
            type_text("a1@", Layout::Fr),
            Ok(vec![
                ("KeyQ", true),
                ("KeyQ", false),
                ("ShiftLeft", true),
                ("Digit1", true),
                ("Digit1", false),
                ("ShiftLeft", false),
                ("AltRight", true),
                ("Digit0", true),
                ("Digit0", false),
                ("AltRight", false),
            ])
        );
        assert_eq!(
            type_text("é", Layout::Fr),
            Ok(vec![("Digit2", true), ("Digit2", false)])
        );
    }

    #[test]
    fn un_caractere_non_tapable_refuse_tout_le_texte() {
        assert_eq!(
            type_text("ok é", Layout::Us),
            Err(InputError::Untypable('é', "us (QWERTY)"))
        );
        assert_eq!(
            type_text("ê", Layout::Fr),
            Err(InputError::Untypable('ê', "fr (AZERTY)"))
        );
        assert_eq!(
            type_text("x😀", Layout::Us),
            Err(InputError::Untypable('😀', "us (QWERTY)"))
        );
        assert_eq!(type_text("", Layout::Us), Err(InputError::TextLength));
        assert_eq!(
            type_text(&"a".repeat(MAX_TYPE_CHARS + 1), Layout::Us),
            Err(InputError::TextLength)
        );
        assert!(type_text(&"a".repeat(MAX_TYPE_CHARS), Layout::Us).is_ok());
    }

    #[test]
    fn chaque_code_emis_est_un_code_valide_du_protocole() {
        let mut counter = InputCounter::default();
        let printable: String = (' '..='~').collect();
        let mut controls = counter.keys(&type_text(&printable, Layout::Us).expect("us"));
        let fr: String = printable
            .chars()
            .filter(|c| !matches!(c, '~' | '`'))
            .chain("éèçàù²°£µ§€¤".chars())
            .collect();
        controls.extend(counter.keys(&type_text(&fr, Layout::Fr).expect("fr")));
        for combo in ["ctrl+c", "win+r", "alt+tab", "shift+f10", "ctrl+shift+esc"] {
            controls.extend(counter.keys(&key_combo(combo).expect("combinaison")));
        }
        for control in &controls {
            assert_eq!(control.validate(), Ok(()), "{control:?}");
            assert!(
                !matches!(
                    control,
                    DesktopControl::SecureAttention | DesktopControl::Clipboard { .. }
                ),
                "{control:?}"
            );
        }
    }

    #[test]
    fn clic_double_clic_et_molette() {
        let mut counter = InputCounter::default();
        let click = counter.click((10, 20), MouseButton::Left, true);
        assert_eq!(click.len(), 5, "déplacement puis deux fois enfoncé/relâché");
        assert!(matches!(
            click[0],
            DesktopControl::PointerMove { x: 10, y: 20, .. }
        ));
        assert!(matches!(
            click[4],
            DesktopControl::PointerButton {
                button: MouseButton::Left,
                down: false,
                ..
            }
        ));
        let wheel = counter.scroll((5, 5), 0, -25);
        let total: i32 = wheel
            .iter()
            .filter_map(|c| match c {
                DesktopControl::Wheel { dy, .. } => Some(i32::from(*dy)),
                _ => None,
            })
            .sum();
        assert_eq!(total, -25 * 120);
        assert_eq!(wheel.len(), 4, "déplacement puis 10 + 10 + 5 crans");
        // Numéros croissants.
        let seqs: Vec<u32> = wheel
            .iter()
            .filter_map(|c| match c {
                DesktopControl::PointerMove { input_seq, .. }
                | DesktopControl::Wheel { input_seq, .. } => Some(*input_seq),
                _ => None,
            })
            .collect();
        assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    }

    /// #294 : une combinaison remplie d'espaces ou de `+` ne passe plus, quelle que soit sa longueur.
    #[test]
    fn keys_are_bounded_in_length() {
        assert!(key_combo("ctrl+shift+esc").is_ok());
        let padded_plus = format!("enter{}", "+".repeat(10_000));
        let padded_space = format!("enter{}", " ".repeat(10_000));
        for keys in [&padded_plus, &padded_space] {
            assert!(matches!(key_combo(keys), Err(InputError::KeysLength)));
            assert!(matches!(mobile_key(keys), Err(InputError::KeysLength)));
        }
    }

    /// #310 : `i32::MIN` (dont `abs()` déborde) ne fait plus construire des millions d'entrées.
    #[test]
    fn scroll_bounds_extreme_values() {
        let mut counter = InputCounter::default();
        for (dx, dy) in [
            (0, i32::MIN),
            (i32::MIN, 0),
            (i32::MAX, i32::MAX),
            (i32::MIN, i32::MAX),
        ] {
            let wheel = counter.scroll((1, 1), dx, dy);
            assert!(wheel.len() <= 6, "{dx}, {dy} : {} entrées", wheel.len());
            let (tx, ty) = wheel.iter().fold((0i32, 0i32), |(x, y), c| match c {
                DesktopControl::Wheel { dx, dy, .. } => (x + i32::from(*dx), y + i32::from(*dy)),
                _ => (x, y),
            });
            assert!(tx.abs() <= MAX_SCROLL_NOTCHES * 120 && ty.abs() <= MAX_SCROLL_NOTCHES * 120);
        }
    }
}
