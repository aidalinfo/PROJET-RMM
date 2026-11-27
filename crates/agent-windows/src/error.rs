//! Erreur d'un appel au système, portable (aucun type du crate `windows` dans l'API publique).

/// Échec d'un appel Win32 : fonction appelée, HRESULT et message du système.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("échec de {call} : code {code:#010x} ({message})")]
pub struct SystemError {
    /// Fonction appelée.
    pub call: &'static str,
    /// HRESULT renvoyé (un code Win32 `n` y vaut `0x8007_0000 | n`).
    pub code: u32,
    /// Message du système, ou explication.
    pub message: String,
}

/// Préfixe des HRESULT qui portent un code Win32 (`FACILITY_WIN32`, gravité erreur).
const WIN32_FACILITY_MASK: u32 = 0xFFFF_0000;
const WIN32_FACILITY_PREFIX: u32 = 0x8007_0000;

impl SystemError {
    /// Erreur sans code système (donnée inattendue rendue par une API).
    pub fn other(call: &'static str, message: impl Into<String>) -> Self {
        Self {
            call,
            code: 0,
            message: message.into(),
        }
    }

    /// Code Win32 (`ERROR_…`) porté par le HRESULT, s'il en porte un.
    pub fn win32_code(&self) -> Option<u32> {
        (self.code & WIN32_FACILITY_MASK == WIN32_FACILITY_PREFIX)
            .then_some(self.code & 0xFFFF)
            .filter(|code| *code != 0)
    }
}

/// Échec de la chaîne de capture portable (`rmm-desktop`), rapporté comme les autres.
impl From<rmm_desktop::DesktopError> for SystemError {
    fn from(error: rmm_desktop::DesktopError) -> Self {
        Self::other(error.call, error.message)
    }
}

#[cfg(windows)]
impl SystemError {
    /// À partir d'une erreur du crate `windows`.
    pub(crate) fn from_windows(call: &'static str, error: &windows::core::Error) -> Self {
        Self {
            call,
            code: error.code().0 as u32,
            message: error.message(),
        }
    }

    /// À partir d'un code Win32 rendu directement par une fonction (`WIN32_ERROR`, `u32`).
    pub(crate) fn from_win32(call: &'static str, code: u32) -> Self {
        let hresult = windows::core::HRESULT::from_win32(code);
        Self {
            call,
            code: hresult.0 as u32,
            message: hresult.message(),
        }
    }

    /// À partir de `GetLastError`.
    pub(crate) fn last(call: &'static str) -> Self {
        Self::from_windows(call, &windows::core::Error::from_thread())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_code_win32_est_extrait_du_hresult() {
        let error = SystemError {
            call: "WTSQueryUserToken",
            code: 0x8007_03F0,
            message: String::new(),
        };
        assert_eq!(error.win32_code(), Some(1008));
        assert_eq!(SystemError::other("x", "y").win32_code(), None);
        let not_win32 = SystemError {
            call: "x",
            code: 0x8000_4005,
            message: String::new(),
        };
        assert_eq!(not_win32.win32_code(), None);
        assert!(error.to_string().contains("0x800703f0"));
    }
}
