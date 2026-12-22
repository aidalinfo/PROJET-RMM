//! Presse-papiers texte du Mac pour la boucle commune (relais automatique dans les deux sens, comme
//! sous Windows) : `NSPasteboard` ([`Pasteboard`]).

use rmm_desktop::DesktopError;
use rmm_desktop::clipboard::Clipboard;

use super::ffi::pasteboard::Pasteboard;

/// Presse-papiers général de la session.
#[derive(Debug)]
pub struct MacClipboard {
    board: Pasteboard,
}

impl MacClipboard {
    pub fn new(board: Pasteboard) -> Self {
        Self { board }
    }
}

impl Clipboard for MacClipboard {
    fn sequence(&mut self) -> Option<i64> {
        self.board.change_count()
    }

    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        self.board
            .read_text()
            .map_err(|message| DesktopError::other("NSPasteboard", message))
    }

    fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
        self.board
            .write_text(text)
            .map_err(|message| DesktopError::other("NSPasteboard", message))
    }

    fn access(&mut self) -> Option<&'static str> {
        self.board.access_behavior().map(access_label)
    }
}

/// Règle d'accès (`NSPasteboardAccessBehavior`, macOS 15.4) en clair, pour le journal.
fn access_label(behavior: i64) -> &'static str {
    match behavior {
        0 => "règle par défaut du système",
        1 => "macOS demande à l'utilisateur",
        2 => "toujours autorisé",
        3 => "toujours refusé",
        _ => "règle inconnue",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_regle_d_acces_a_son_libelle() {
        let labels: std::collections::BTreeSet<_> = (0..5).map(access_label).collect();
        assert_eq!(labels.len(), 5);
        assert_eq!(access_label(3), "toujours refusé");
        assert_eq!(access_label(-1), access_label(4));
    }
}
