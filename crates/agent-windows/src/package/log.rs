//! Journaux d'installation : décodage, nettoyage et fin bornée rendue dans `log_tail`.
//!
//! - Journal Windows Installer (`/L*v`) : UTF-16 petit-boutiste (avec ou sans BOM) ou texte 8 bits
//!   selon la version de Windows Installer ; les deux sont lus. Le passage le plus utile d'un journal
//!   MSI en échec est la **première** action qui rend `Return value 3` : il est extrait en tête,
//!   avant la fin du journal.
//! - Sortie console (EXE, winget) : séquences d'échappement VT, barres de progression réécrites par
//!   `\r` et lignes de toupie retirées.

/// Lignes reprises avant la première action en échec d'un journal MSI.
const MSI_CONTEXT_LINES: usize = 12;
/// Marqueur d'une action MSI en échec.
const MSI_FAILED_ACTION: &str = "Return value 3";
/// Séparateur entre l'extrait et la fin du journal.
const ELISION: &str = "\n[…]\n";

/// Garde les derniers octets d'une sortie, sans croître au-delà du double de sa borne.
#[derive(Debug, Clone)]
pub struct TailBuffer {
    max: usize,
    data: Vec<u8>,
}

impl TailBuffer {
    pub fn new(max: usize) -> Self {
        Self {
            max,
            data: Vec::new(),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
        if self.data.len() > self.max.saturating_mul(2) {
            let excess = self.data.len() - self.max;
            self.data.drain(..excess);
        }
    }

    /// Les `max` derniers octets reçus.
    pub fn bytes(&self) -> &[u8] {
        &self.data[self.data.len().saturating_sub(self.max)..]
    }
}

/// Décode un journal : BOM UTF-16 ou UTF-8, UTF-16 petit-boutiste sans BOM (reconnu à ses octets
/// nuls), sinon UTF-8 avec remplacement des séquences invalides.
pub fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16le(rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if looks_utf16le(bytes) {
        return utf16le(bytes);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn utf16le(bytes: &[u8]) -> String {
    let (pairs, _odd) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16_lossy(&units)
}

/// Texte UTF-16 petit-boutiste sans BOM : la plupart des octets de poids fort sont nuls.
fn looks_utf16le(bytes: &[u8]) -> bool {
    let (pairs, _odd) = bytes[..bytes.len().min(512)].as_chunks::<2>();
    if pairs.len() < 2 {
        return false;
    }
    let high_zero = pairs
        .iter()
        .filter(|[low, high]| *high == 0 && *low != 0)
        .count();
    high_zero * 4 >= pairs.len() * 3
}

/// Fin de `text` d'au plus `max` octets, coupée sur une frontière de caractère.
pub fn tail(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// Début de `text` d'au plus `max` octets, coupé sur une frontière de caractère.
fn head(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `log_tail` d'une installation MSI : la première action en échec avec son contexte (s'il y en a
/// une), puis la fin du journal ; au plus `max` octets.
pub fn msi_log_tail(bytes: &[u8], max: usize) -> String {
    let text = decode(bytes);
    let text = text.trim_end_matches(['\0', '\r', '\n', ' ']);
    let excerpt = first_failed_action(text);
    match excerpt {
        Some(excerpt) if text.len() > max => {
            let excerpt = head(&excerpt, max / 2).to_owned();
            let budget = max.saturating_sub(excerpt.len() + ELISION.len());
            format!("{excerpt}{ELISION}{}", tail(text, budget))
        }
        _ => tail(text, max).to_owned(),
    }
}

/// Lignes qui précèdent la première action en échec (`Return value 3`), elle comprise.
fn first_failed_action(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let failed = lines
        .iter()
        .position(|line| line.contains(MSI_FAILED_ACTION))?;
    let from = failed.saturating_sub(MSI_CONTEXT_LINES);
    Some(lines[from..=failed].join("\n"))
}

/// `log_tail` d'une installation qui écrit sur la console : sortie nettoyée, au plus `max` octets.
pub fn console_tail(bytes: &[u8], max: usize) -> String {
    let text = console_text(bytes);
    tail(&text, max).to_owned()
}

/// Sortie console lisible : sans séquences d'échappement, avec le dernier état de chaque ligne
/// réécrite par `\r`, sans lignes vides ni de toupie (`-\|/`) ou de barre seule.
pub fn console_text(bytes: &[u8]) -> String {
    let text = decode(bytes);
    let text = strip_escapes(&text);
    let mut lines = Vec::new();
    for raw in text.split('\n') {
        let line = raw
            .split('\r')
            .rfind(|segment| !segment.trim().is_empty())
            .unwrap_or("")
            .trim_end();
        let content = line.trim();
        if content.is_empty() || content.chars().all(is_progress_glyph) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n")
}

fn is_progress_glyph(c: char) -> bool {
    matches!(c, '-' | '\\' | '|' | '/' | '█' | '▒' | '░' | '▓' | ' ')
}

/// Retire les séquences d'échappement ANSI/VT (CSI, OSC, autres) et les caractères de contrôle
/// autres que tabulation, retour chariot et saut de ligne.
fn strip_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI : paramètres puis un octet final dans @..~.
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                // OSC : jusqu'à BEL ou ESC \.
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' {
                            break;
                        }
                        if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\t' | '\r' | '\n' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str, bom: bool) -> Vec<u8> {
        let mut bytes = if bom { vec![0xFF, 0xFE] } else { Vec::new() };
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    #[test]
    fn un_journal_est_decode_quel_que_soit_son_encodage() {
        let text = "=== Journal démarré ===\r\nProduit : 7-Zip";
        assert_eq!(decode(&utf16(text, true)), text);
        assert_eq!(decode(&utf16(text, false)), text);
        let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_bom.extend_from_slice(text.as_bytes());
        assert_eq!(decode(&utf8_bom), text);
        assert_eq!(decode(text.as_bytes()), text);
        assert_eq!(decode(b"a\xffb"), "a\u{fffd}b");
        assert_eq!(decode(b""), "");
    }

    #[test]
    fn la_fin_est_coupee_sur_une_frontiere_de_caractere() {
        assert_eq!(tail("abcé", 2), "é");
        assert_eq!(tail("abcé", 1), "");
        assert_eq!(tail("abc", 10), "abc");
        assert_eq!(head("éa", 1), "");
        assert_eq!(head("aé", 2), "a");
    }

    #[test]
    fn le_tampon_ne_garde_que_la_fin() {
        let mut buffer = TailBuffer::new(4);
        for chunk in [&b"abc"[..], b"def", b"ghijkl", b"m"] {
            buffer.push(chunk);
            assert!(buffer.data.len() <= 8);
        }
        assert_eq!(buffer.bytes(), b"jklm");
        assert_eq!(TailBuffer::new(4).bytes(), b"");
    }

    #[test]
    fn le_journal_msi_en_echec_commence_par_la_premiere_action_en_echec() {
        let mut log = String::from("=== Verbose logging started ===\r\n");
        for i in 0..200 {
            log.push_str(&format!("MSI (s) (A0:B4) ligne de remplissage {i}\r\n"));
        }
        log.push_str("CustomAction CA_Config returned actual error code 1603\r\n");
        log.push_str("Action ended 10:00:01: CA_Config. Return value 3.\r\n");
        for i in 0..200 {
            log.push_str(&format!("MSI (s) (A0:B4) suite {i}\r\n"));
        }
        log.push_str("Product: Démo -- Installation failed.\r\n");
        let max = 2048;
        let tail = msi_log_tail(&utf16(&log, true), max);
        assert!(tail.len() <= max, "{}", tail.len());
        let first = tail
            .find("Return value 3")
            .expect("action en échec reprise");
        assert!(tail[..first].contains("returned actual error code 1603"));
        assert!(tail.contains("[…]"));
        assert!(tail.ends_with("Product: Démo -- Installation failed."));
    }

    #[test]
    fn un_journal_msi_court_ou_sans_echec_est_rendu_tel_quel() {
        let log = "Action ended: INSTALL. Return value 1.\r\nProduct: Démo -- Installation completed successfully.\r\n\0";
        assert_eq!(
            msi_log_tail(log.as_bytes(), 4096),
            log.trim_end_matches(['\0', '\r', '\n'])
        );
        let long = "x".repeat(10_000);
        assert_eq!(msi_log_tail(long.as_bytes(), 100).len(), 100);
    }

    #[test]
    fn la_sortie_console_est_nettoyee() {
        let raw = "\u{1b}[2K   - \r   \\ \r\u{1b}[32mFound 7-Zip [7zip.7zip]\u{1b}[0m\r\n\
                   This application is licensed to you by its owner.\n\
                   \u{1b}]0;titre\u{7}  ██████▒▒▒▒  1.00 MB / 2.00 MB\r  ██████████  2.00 MB / 2.00 MB\r\n\
                   \r\n  |  \n\
                   Successfully installed\r\n";
        assert_eq!(
            console_text(raw.as_bytes()),
            "Found 7-Zip [7zip.7zip]\n\
             This application is licensed to you by its owner.\n  \
             ██████████  2.00 MB / 2.00 MB\n\
             Successfully installed"
        );
        assert_eq!(console_tail(raw.as_bytes(), 23), "\nSuccessfully installed");
    }
}
