//! Autorisations TCC du processus : « Enregistrement de l'écran » (`CGPreflightScreenCaptureAccess`)
//! et « Accessibilité » (`AXIsProcessTrusted`), et leur demande à l'utilisateur
//! (`CGRequestScreenCaptureAccess`, `AXIsProcessTrustedWithOptions` avec l'invite).

use std::ffi::c_void;

use super::api::{Accessibility, CoreFoundation, CoreGraphics};
use super::{LoadError, Loader};
use crate::desktop::tcc::Permissions;

/// Accès aux autorisations.
#[derive(Debug, Clone, Copy)]
pub struct Tcc {
    cg: CoreGraphics,
    ax: Accessibility,
    cf: CoreFoundation,
}

impl Tcc {
    /// Résout toutes les fonctions avant le premier appel.
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        Ok(Self {
            cg: CoreGraphics::load(loader)?,
            ax: Accessibility::load(loader)?,
            cf: CoreFoundation::load(loader)?,
        })
    }

    /// État des deux autorisations, sans rien demander.
    pub fn check(&self) -> Permissions {
        // SAFETY: fonctions sans argument ni précondition.
        let (screen_recording, accessibility) = unsafe {
            (
                (self.cg.preflight_screen_capture_access)(),
                (self.ax.is_process_trusted)() != 0,
            )
        };
        Permissions {
            screen_recording,
            accessibility,
        }
    }

    /// Demande l'« Enregistrement de l'écran » (invite du système, ou ouverture des Réglages).
    pub fn request_screen_recording(&self) -> bool {
        // SAFETY: sans argument ni précondition.
        unsafe { (self.cg.request_screen_capture_access)() }
    }

    /// Demande l'« Accessibilité » : `AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt:
    /// true})`.
    pub fn request_accessibility(&self) -> bool {
        // SAFETY: les deux adresses sont celles des constantes `kAXTrustedCheckOptionPrompt`
        // (`CFStringRef`) et `kCFBooleanTrue` (`CFBooleanRef`), lues une fois ; le dictionnaire
        // est créé avec les rappels standard, passé puis libéré.
        unsafe {
            let key = *self.ax.prompt_option.cast::<*const c_void>();
            let value = *self.cf.boolean_true.cast::<*const c_void>();
            let keys = [key];
            let values = [value];
            let options = (self.cf.dictionary_create)(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                self.cf.key_callbacks,
                self.cf.value_callbacks,
            );
            let trusted = (self.ax.is_process_trusted_with_options)(options) != 0;
            if !options.is_null() {
                (self.cf.release)(options.cast_const());
            }
            trusted
        }
    }
}
