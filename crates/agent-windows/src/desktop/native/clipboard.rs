//! Presse-papiers texte (`CF_UNICODETEXT`) de la station `winsta0`, lu et écrit par l'assistant.
//! Le presse-papiers appartient à la station, pas au bureau : le fil n'a pas à suivre le bureau
//! d'entrée.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

use crate::SystemError;

/// Numéro de version du presse-papiers (change à chaque copie).
pub(crate) fn sequence() -> u32 {
    // SAFETY : fonction sans paramètre.
    unsafe { GetClipboardSequenceNumber() }
}

/// Presse-papiers ouvert, refermé à la destruction.
struct Open;

impl Open {
    fn new() -> Result<Self, SystemError> {
        // Une autre application peut le tenir un instant : quelques essais.
        let mut last = None;
        for _ in 0..5 {
            // SAFETY : aucun propriétaire (fenêtre) ; refermé par `Drop`.
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                Err(error) => last = Some(error),
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(last.map_or_else(
            || SystemError::other("OpenClipboard", "presse-papiers indisponible"),
            |error| SystemError::from_windows("OpenClipboard", &error),
        ))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY : ouvert par ce fil.
        if let Err(error) = unsafe { CloseClipboard() } {
            tracing::debug!(%error, "fermeture du presse-papiers impossible");
        }
    }
}

/// Texte du presse-papiers, s'il y en a.
pub(crate) fn read_text() -> Result<Option<String>, SystemError> {
    let format = u32::from(CF_UNICODETEXT.0);
    // SAFETY : aucun pointeur.
    if unsafe { IsClipboardFormatAvailable(format) }.is_err() {
        return Ok(None);
    }
    let _open = Open::new()?;
    // SAFETY : presse-papiers ouvert ; le handle rendu appartient au presse-papiers.
    let handle = unsafe { GetClipboardData(format) }
        .map_err(|error| SystemError::from_windows("GetClipboardData", &error))?;
    let memory = HGLOBAL(handle.0);
    // SAFETY : mémoire globale du presse-papiers, verrouillée puis déverrouillée ici.
    let pointer = unsafe { GlobalLock(memory) };
    if pointer.is_null() {
        return Err(SystemError::last("GlobalLock"));
    }
    // SAFETY : bloc verrouillé de `GlobalSize` octets, lu en unités UTF-16 jusqu'au premier zéro.
    let text = unsafe {
        let units = GlobalSize(memory) / 2;
        let slice = std::slice::from_raw_parts(pointer.cast::<u16>(), units);
        crate::wide::from_wide(slice)
    };
    // SAFETY : verrouillé ci-dessus. Le résultat signale seulement si d'autres verrous restent.
    if let Err(error) = unsafe { GlobalUnlock(memory) } {
        tracing::trace!(%error, "déverrouillage du presse-papiers");
    }
    Ok(Some(text))
}

/// Remplace le presse-papiers par `text`.
pub(crate) fn write_text(text: &str) -> Result<(), SystemError> {
    let wide = crate::wide::to_wide(text);
    let bytes = wide.len() * 2;
    let _open = Open::new()?;
    // SAFETY : presse-papiers ouvert par ce fil.
    unsafe { EmptyClipboard() }
        .map_err(|error| SystemError::from_windows("EmptyClipboard", &error))?;
    // SAFETY : allocation libérée ci-dessous en cas d'échec ; sinon confiée au presse-papiers.
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) }
        .map_err(|error| SystemError::from_windows("GlobalAlloc", &error))?;
    // SAFETY : bloc de `bytes` octets, verrouillé le temps de la copie.
    let pointer = unsafe { GlobalLock(memory) };
    if pointer.is_null() {
        // SAFETY : bloc alloué ci-dessus, libéré une fois.
        if let Err(error) = unsafe { GlobalFree(Some(memory)) } {
            tracing::debug!(%error, "libération du bloc impossible");
        }
        return Err(SystemError::last("GlobalLock"));
    }
    // SAFETY : `wide` fait `bytes` octets, le bloc aussi ; zones disjointes.
    unsafe {
        std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer.cast::<u16>(), wide.len());
        if let Err(error) = GlobalUnlock(memory) {
            tracing::trace!(%error, "déverrouillage du bloc");
        }
    }
    // SAFETY : bloc mobile valide ; en cas de succès, il appartient au presse-papiers.
    if let Err(error) =
        unsafe { SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))) }
    {
        // SAFETY : le presse-papiers ne l'a pas pris ; libéré une fois.
        if let Err(free) = unsafe { GlobalFree(Some(memory)) } {
            tracing::debug!(%free, "libération du bloc impossible");
        }
        return Err(SystemError::from_windows("SetClipboardData", &error));
    }
    Ok(())
}
