//! Lecture du registre (Windows) : clés de `HKLM` en lecture seule, dans une vue 64 ou 32 bits.

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ,
    REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{Owned, PCWSTR, PWSTR};

use crate::SystemError;
use crate::wide::{from_registry_bytes, from_wide, to_wide};

/// Vue du registre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum View {
    Bits64,
    Bits32,
}

impl View {
    fn flag(self) -> REG_SAM_FLAGS {
        match self {
            Self::Bits64 => KEY_WOW64_64KEY,
            Self::Bits32 => KEY_WOW64_32KEY,
        }
    }
}

/// Clé ouverte en lecture, fermée par `RegCloseKey`.
pub(crate) struct Key {
    handle: Owned<HKEY>,
    view: View,
}

/// Taille maximale d'un nom de clé (255 caractères) plus le zéro final.
const MAX_KEY_NAME: usize = 256;
/// Taille maximale lue pour une valeur (au-delà, la valeur est ignorée).
const MAX_VALUE_BYTES: u32 = 64 * 1024;

impl Key {
    /// Ouvre `HKLM\<path>` ; `None` si la clé n'existe pas.
    pub(crate) fn local_machine(path: &str, view: View) -> Result<Option<Self>, SystemError> {
        open(HKEY_LOCAL_MACHINE, path, view)
    }

    /// Ouvre une sous-clé ; `None` si elle n'existe pas.
    pub(crate) fn open(&self, name: &str) -> Result<Option<Self>, SystemError> {
        open(*self.handle, name, self.view)
    }

    /// Noms des sous-clés, et l'erreur qui a interrompu l'énumération, s'il y en a une (les noms déjà
    /// lus sont gardés).
    pub(crate) fn subkey_names(&self) -> (Vec<String>, Option<SystemError>) {
        let mut names = Vec::new();
        for index in 0u32.. {
            let mut buffer = [0u16; MAX_KEY_NAME];
            let mut len = MAX_KEY_NAME as u32;
            // SAFETY : tampon local de `len` caractères ; paramètres facultatifs absents.
            let status = unsafe {
                RegEnumKeyExW(
                    *self.handle,
                    index,
                    Some(PWSTR::from_raw(buffer.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status == ERROR_SUCCESS {
                names.push(from_wide(&buffer[..(len as usize).min(MAX_KEY_NAME)]));
            } else if status != ERROR_MORE_DATA {
                return (
                    names,
                    Some(SystemError::from_win32("RegEnumKeyExW", status.0)),
                );
            }
            // `ERROR_MORE_DATA` : nom trop long pour une clé valide, on passe à la suivante.
        }
        (names, None)
    }

    /// Valeur texte (`REG_SZ` ou `REG_EXPAND_SZ`, non développée).
    pub(crate) fn string(&self, name: &str) -> Option<String> {
        let (kind, bytes) = self.raw(name)?;
        if kind == REG_SZ || kind == REG_EXPAND_SZ {
            from_registry_bytes(&bytes)
        } else {
            None
        }
    }

    /// Valeur `REG_DWORD`.
    pub(crate) fn dword(&self, name: &str) -> Option<u32> {
        let (kind, bytes) = self.raw(name)?;
        if kind != REG_DWORD {
            return None;
        }
        Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
    }

    fn raw(&self, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let wide = to_wide(name);
        let mut kind = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        // SAFETY : nom terminé par un zéro ; premier appel pour la taille, sorties locales.
        let status = unsafe {
            RegQueryValueExW(
                *self.handle,
                PCWSTR::from_raw(wide.as_ptr()),
                None,
                Some(&mut kind),
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            let error = SystemError::from_win32("RegQueryValueExW", status.0);
            tracing::warn!(value = name, %error, "valeur du registre illisible");
        }
        if status != ERROR_SUCCESS || size > MAX_VALUE_BYTES {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        // SAFETY : tampon de `size` octets ; la valeur a pu changer entre les deux appels : le
        // système rend alors une erreur, et la valeur est ignorée.
        let status = unsafe {
            RegQueryValueExW(
                *self.handle,
                PCWSTR::from_raw(wide.as_ptr()),
                None,
                Some(&mut kind),
                Some(buffer.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        buffer.truncate(size as usize);
        Some((kind, buffer))
    }
}

fn open(parent: HKEY, path: &str, view: View) -> Result<Option<Key>, SystemError> {
    let wide = to_wide(path);
    let mut handle = HKEY::default();
    // SAFETY : chemin terminé par un zéro ; la clé rendue est aussitôt confiée à `Owned<HKEY>`.
    let status = unsafe {
        RegOpenKeyExW(
            parent,
            PCWSTR::from_raw(wide.as_ptr()),
            None,
            KEY_READ | view.flag(),
            &mut handle,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(SystemError::from_win32("RegOpenKeyExW", status.0));
    }
    Ok(Some(Key {
        // SAFETY : clé valide, possédée par nous seuls.
        handle: unsafe { Owned::new(handle) },
        view,
    }))
}
