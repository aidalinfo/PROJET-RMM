//! Bureau d'entrée : celui qui reçoit le clavier et la souris, et qu'affiche l'écran. Il change à
//! l'invite UAC, au verrouillage et à l'écran de connexion (bureau sécurisé `Winlogon`). Un fil qui
//! capture ou injecte doit s'y rattacher (`SetThreadDesktop`) ; seul `SYSTEM` peut ouvrir
//! `Winlogon`. Le fil ne doit posséder aucune fenêtre ni aucun crochet (sinon `SetThreadDesktop`
//! échoue) : COM y est initialisé en multithread, sans fenêtre cachée.

use rmm_protocol::desktop::DesktopKind;
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, GetUserObjectInformationW, HDESK,
    OpenInputDesktop, SetThreadDesktop, UOI_NAME,
};

use crate::SystemError;
use crate::wide::from_wide;

/// Nature d'un bureau d'après son nom.
pub(crate) fn kind_of(name: &str) -> DesktopKind {
    if name.eq_ignore_ascii_case("default") {
        DesktopKind::Default
    } else if name.eq_ignore_ascii_case("winlogon") {
        DesktopKind::Secure
    } else {
        DesktopKind::Other
    }
}

/// Rattachement d'un fil au bureau d'entrée.
#[derive(Debug, Default)]
pub(crate) struct InputDesktop {
    current: Option<HDESK>,
    name: String,
}

// SAFETY : un HDESK est un handle du noyau, utilisable depuis n'importe quel fil ; il n'est fermé
// que par son propriétaire (cette structure, à sa destruction).
unsafe impl Send for InputDesktop {}

/// Nom d'un bureau ou d'une station de fenêtres.
pub(super) fn object_name(object: HANDLE) -> Result<String, SystemError> {
    let mut buffer = [0u16; 256];
    let mut needed = 0u32;
    // SAFETY : tampon local de la taille annoncée (en octets) ; sortie locale.
    unsafe {
        GetUserObjectInformationW(
            object,
            UOI_NAME,
            Some(buffer.as_mut_ptr().cast()),
            (buffer.len() * 2) as u32,
            Some(&mut needed),
        )
    }
    .map_err(|error| SystemError::from_windows("GetUserObjectInformationW", &error))?;
    Ok(from_wide(&buffer))
}

impl InputDesktop {
    /// Rattache le fil appelant au bureau d'entrée s'il a changé ; rend sa nature et `true` en cas
    /// de bascule.
    pub(crate) fn follow(&mut self) -> Result<(DesktopKind, bool), SystemError> {
        // SAFETY : aucun pointeur ; le handle rendu est fermé ici ou gardé dans `self`.
        let desktop = unsafe {
            OpenInputDesktop(
                DESKTOP_CONTROL_FLAGS(0),
                false,
                DESKTOP_ACCESS_FLAGS(GENERIC_ALL.0),
            )
        }
        .map_err(|error| SystemError::from_windows("OpenInputDesktop", &error))?;
        let name = match object_name(HANDLE(desktop.0)) {
            Ok(name) => name,
            Err(error) => {
                // SAFETY : handle ouvert ci-dessus, fermé une fois.
                if let Err(close) = unsafe { CloseDesktop(desktop) } {
                    tracing::debug!(%close, "fermeture d'un bureau impossible");
                }
                return Err(error);
            }
        };
        if self.current.is_some() && name == self.name {
            // SAFETY : handle ouvert ci-dessus, fermé une fois (le fil reste sur l'ancien handle).
            if let Err(close) = unsafe { CloseDesktop(desktop) } {
                tracing::debug!(%close, "fermeture d'un bureau impossible");
            }
            return Ok((kind_of(&name), false));
        }
        // SAFETY : handle valide ; le fil appelant ne possède ni fenêtre ni crochet.
        if let Err(error) = unsafe { SetThreadDesktop(desktop) } {
            // SAFETY : handle ouvert ci-dessus, fermé une fois.
            if let Err(close) = unsafe { CloseDesktop(desktop) } {
                tracing::debug!(%close, "fermeture d'un bureau impossible");
            }
            return Err(SystemError::from_windows("SetThreadDesktop", &error));
        }
        if let Some(previous) = self.current.replace(desktop) {
            // SAFETY : l'ancien bureau n'est plus celui du fil ; fermé une fois.
            if let Err(close) = unsafe { CloseDesktop(previous) } {
                tracing::debug!(%close, "fermeture de l'ancien bureau impossible");
            }
        }
        tracing::info!(desktop = %name, "bureau d'entrée suivi");
        self.name = name;
        Ok((kind_of(&self.name), true))
    }
}

impl Drop for InputDesktop {
    fn drop(&mut self) {
        if let Some(desktop) = self.current.take() {
            // SAFETY : handle possédé par cette structure, fermé une fois.
            if let Err(error) = unsafe { CloseDesktop(desktop) } {
                tracing::debug!(%error, "fermeture du bureau impossible");
            }
        }
    }
}
