//! Presse-papiers texte du Mac pour la boucle commune (relais automatique dans les deux sens, comme
//! sous Windows) : `NSPasteboard` ([`Pasteboard`]).

use rmm_desktop::DesktopError;
use rmm_desktop::helper::Clipboard;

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
}
