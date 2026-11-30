//! Presse-papiers général (`NSPasteboard generalPasteboard`, AppKit chargé à l'exécution), texte
//! seulement (`public.utf8-plain-text`, valeur de `NSPasteboardTypeString`).

use std::ffi::CString;

use super::objc::{Id, NO, Objc};
use super::{LoadError, Loader, api};

/// Type « texte » du presse-papiers.
const TEXT_TYPE: &std::ffi::CStr = c"public.utf8-plain-text";

/// Accès au presse-papiers général.
#[derive(Debug, Clone, Copy)]
pub struct Pasteboard {
    objc: Objc,
    class: Id,
}

// SAFETY: `class` est la classe `NSPasteboard`, objet immortel ; chaque accès ouvre sa propre
// réserve d'objets et passe par `+generalPasteboard`, utilisable depuis n'importe quel fil.
unsafe impl Send for Pasteboard {}

impl Pasteboard {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let objc = Objc::load(loader)?;
        api::load_appkit(loader)?;
        let class = objc.class(c"NSPasteboard")?;
        objc.require_class_method(class, c"NSPasteboard", c"generalPasteboard")?;
        Ok(Self { objc, class })
    }

    fn general(&self) -> Id {
        // SAFETY: `+[NSPasteboard generalPasteboard]` rend le presse-papiers général (non NULL
        // dans une session graphique), autoreleased : appelé dans une réserve.
        unsafe {
            self.objc
                .send_id(self.class, self.objc.sel(c"generalPasteboard"))
        }
    }

    /// Compteur de modifications (`changeCount`).
    pub fn change_count(&self) -> Option<i64> {
        self.objc.pool(|| {
            let board = self.general();
            if board.is_null() {
                return None;
            }
            // SAFETY: `-[NSPasteboard changeCount]` rend un `NSInteger`.
            Some(unsafe { self.objc.send_isize(board, self.objc.sel(c"changeCount")) } as i64)
        })
    }

    /// Texte du presse-papiers (`None` : pas de texte).
    pub fn read_text(&self) -> Result<Option<String>, String> {
        let objc = self.objc;
        objc.pool(|| {
            let board = self.general();
            if board.is_null() {
                return Err("presse-papiers indisponible".to_owned());
            }
            let kind = objc.string(TEXT_TYPE).map_err(|error| error.to_string())?;
            // SAFETY: `-[NSPasteboard stringForType:]` rend une NSString autoreleased ou nil.
            let text = unsafe { objc.send_id_id(board, objc.sel(c"stringForType:"), kind) };
            Ok(objc.string_value(text))
        })
    }

    /// Remplace le contenu du presse-papiers par `text`.
    pub fn write_text(&self, text: &str) -> Result<(), String> {
        let text = CString::new(text).map_err(|_| "texte avec un caractère nul".to_owned())?;
        let objc = self.objc;
        objc.pool(|| {
            let board = self.general();
            if board.is_null() {
                return Err("presse-papiers indisponible".to_owned());
            }
            let kind = objc.string(TEXT_TYPE).map_err(|error| error.to_string())?;
            let value = objc.string(&text).map_err(|error| error.to_string())?;
            // SAFETY: `-clearContents` (NSInteger) puis `-setString:forType:` (BOOL) sur le
            // presse-papiers général, avec deux NSString vivantes.
            let written = unsafe {
                objc.send_isize(board, objc.sel(c"clearContents"));
                objc.send_bool_id_id(board, objc.sel(c"setString:forType:"), value, kind)
            };
            if written == NO {
                return Err("NSPasteboard a refusé le texte".to_owned());
            }
            Ok(())
        })
    }
}
