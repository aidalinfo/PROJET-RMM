//! Fonctions C des frameworks utilisées par le bureau distant, résolues d'un coup par groupe
//! (signatures de la documentation d'Apple ; `CGFloat` = `f64` sur les deux architectures 64 bits).
//!
//! Chaque groupe se charge entièrement avant le premier appel : un symbole absent arrête le
//! chargement avec son nom (version de macOS trop ancienne), sans rien appeler.

use std::ffi::c_void;

use super::{Library, LoadError, Loader, data, function};

/// `CGPoint`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

/// `CGSize`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CGSize {
    pub width: f64,
    pub height: f64,
}

/// `CGRect`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

/// Objet CoreFoundation (`CFTypeRef`, `CGEventRef`…).
pub type CFRef = *mut c_void;

/// CoreFoundation : libération, dictionnaires, booléens.
#[derive(Debug, Clone, Copy)]
pub struct CoreFoundation {
    pub release: unsafe extern "C" fn(*const c_void),
    pub dictionary_create: unsafe extern "C" fn(
        *const c_void,
        *const *const c_void,
        *const *const c_void,
        isize,
        *const c_void,
        *const c_void,
    ) -> CFRef,
    /// Adresse de la variable `kCFBooleanTrue` (un `CFBooleanRef`).
    pub boolean_true: *const c_void,
    /// Adresses des structures `kCFTypeDictionaryKeyCallBacks` et `…ValueCallBacks`.
    pub key_callbacks: *const c_void,
    pub value_callbacks: *const c_void,
}

// SAFETY: pointeurs de fonction et adresses de constantes du système, jamais modifiées : partagés
// sans risque entre fils.
unsafe impl Send for CoreFoundation {}
// SAFETY: idem.
unsafe impl Sync for CoreFoundation {}

impl CoreFoundation {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let lib = Library::CoreFoundation;
        // SAFETY: signatures de `CFBase.h` et `CFDictionary.h`.
        unsafe {
            Ok(Self {
                release: function(loader, lib, "CFRelease")?,
                dictionary_create: function(loader, lib, "CFDictionaryCreate")?,
                boolean_true: data(loader, lib, "kCFBooleanTrue")?,
                key_callbacks: data(loader, lib, "kCFTypeDictionaryKeyCallBacks")?,
                value_callbacks: data(loader, lib, "kCFTypeDictionaryValueCallBacks")?,
            })
        }
    }
}

/// CoreGraphics : écrans, autorisation d'enregistrement de l'écran, événements.
#[derive(Debug, Clone, Copy)]
pub struct CoreGraphics {
    pub get_active_display_list: unsafe extern "C" fn(u32, *mut u32, *mut u32) -> i32,
    pub main_display_id: unsafe extern "C" fn() -> u32,
    pub display_bounds: unsafe extern "C" fn(u32) -> CGRect,
    pub display_copy_display_mode: unsafe extern "C" fn(u32) -> CFRef,
    pub display_mode_get_width: unsafe extern "C" fn(CFRef) -> usize,
    pub display_mode_get_pixel_width: unsafe extern "C" fn(CFRef) -> usize,
    pub display_mode_release: unsafe extern "C" fn(CFRef),
    pub preflight_screen_capture_access: unsafe extern "C" fn() -> bool,
    pub request_screen_capture_access: unsafe extern "C" fn() -> bool,
    pub event_source_create: unsafe extern "C" fn(i32) -> CFRef,
    pub event_source_set_local_events_suppression_interval: unsafe extern "C" fn(CFRef, f64),
    pub event_create_keyboard_event: unsafe extern "C" fn(CFRef, u16, bool) -> CFRef,
    pub event_create_mouse_event: unsafe extern "C" fn(CFRef, u32, CGPoint, u32) -> CFRef,
    pub event_create_scroll_wheel_event2:
        unsafe extern "C" fn(CFRef, u32, u32, i32, i32, i32) -> CFRef,
    pub event_get_flags: unsafe extern "C" fn(CFRef) -> u64,
    pub event_set_flags: unsafe extern "C" fn(CFRef, u64),
    pub event_set_type: unsafe extern "C" fn(CFRef, u32),
    pub event_set_integer_value_field: unsafe extern "C" fn(CFRef, u32, i64),
    pub event_post: unsafe extern "C" fn(u32, CFRef),
}

impl CoreGraphics {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let lib = Library::CoreGraphics;
        // SAFETY: signatures de `CGDirectDisplay.h`, `CGDisplayConfiguration.h`, `CGEvent.h`,
        // `CGEventSource.h` (macOS 10.15+ pour l'accès à la capture d'écran, 10.13+ pour
        // `CGEventCreateScrollWheelEvent2`).
        unsafe {
            Ok(Self {
                get_active_display_list: function(loader, lib, "CGGetActiveDisplayList")?,
                main_display_id: function(loader, lib, "CGMainDisplayID")?,
                display_bounds: function(loader, lib, "CGDisplayBounds")?,
                display_copy_display_mode: function(loader, lib, "CGDisplayCopyDisplayMode")?,
                display_mode_get_width: function(loader, lib, "CGDisplayModeGetWidth")?,
                display_mode_get_pixel_width: function(loader, lib, "CGDisplayModeGetPixelWidth")?,
                display_mode_release: function(loader, lib, "CGDisplayModeRelease")?,
                preflight_screen_capture_access: function(
                    loader,
                    lib,
                    "CGPreflightScreenCaptureAccess",
                )?,
                request_screen_capture_access: function(
                    loader,
                    lib,
                    "CGRequestScreenCaptureAccess",
                )?,
                event_source_create: function(loader, lib, "CGEventSourceCreate")?,
                event_source_set_local_events_suppression_interval: function(
                    loader,
                    lib,
                    "CGEventSourceSetLocalEventsSuppressionInterval",
                )?,
                event_create_keyboard_event: function(loader, lib, "CGEventCreateKeyboardEvent")?,
                event_create_mouse_event: function(loader, lib, "CGEventCreateMouseEvent")?,
                event_create_scroll_wheel_event2: function(
                    loader,
                    lib,
                    "CGEventCreateScrollWheelEvent2",
                )?,
                event_get_flags: function(loader, lib, "CGEventGetFlags")?,
                event_set_flags: function(loader, lib, "CGEventSetFlags")?,
                event_set_type: function(loader, lib, "CGEventSetType")?,
                event_set_integer_value_field: function(
                    loader,
                    lib,
                    "CGEventSetIntegerValueField",
                )?,
                event_post: function(loader, lib, "CGEventPost")?,
            })
        }
    }
}

/// CoreMedia : image d'un échantillon.
#[derive(Debug, Clone, Copy)]
pub struct CoreMedia {
    pub sample_buffer_get_image_buffer: unsafe extern "C" fn(CFRef) -> CFRef,
}

impl CoreMedia {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        // SAFETY: signature de `CMSampleBuffer.h`.
        unsafe {
            Ok(Self {
                sample_buffer_get_image_buffer: function(
                    loader,
                    Library::CoreMedia,
                    "CMSampleBufferGetImageBuffer",
                )?,
            })
        }
    }
}

/// CoreVideo : pixels d'une image (`CVPixelBufferRef`).
#[derive(Debug, Clone, Copy)]
pub struct CoreVideo {
    pub lock_base_address: unsafe extern "C" fn(CFRef, u64) -> i32,
    pub unlock_base_address: unsafe extern "C" fn(CFRef, u64) -> i32,
    pub get_base_address: unsafe extern "C" fn(CFRef) -> *mut u8,
    pub get_bytes_per_row: unsafe extern "C" fn(CFRef) -> usize,
    pub get_width: unsafe extern "C" fn(CFRef) -> usize,
    pub get_height: unsafe extern "C" fn(CFRef) -> usize,
    pub get_pixel_format_type: unsafe extern "C" fn(CFRef) -> u32,
}

impl CoreVideo {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let lib = Library::CoreVideo;
        // SAFETY: signatures de `CVPixelBuffer.h`.
        unsafe {
            Ok(Self {
                lock_base_address: function(loader, lib, "CVPixelBufferLockBaseAddress")?,
                unlock_base_address: function(loader, lib, "CVPixelBufferUnlockBaseAddress")?,
                get_base_address: function(loader, lib, "CVPixelBufferGetBaseAddress")?,
                get_bytes_per_row: function(loader, lib, "CVPixelBufferGetBytesPerRow")?,
                get_width: function(loader, lib, "CVPixelBufferGetWidth")?,
                get_height: function(loader, lib, "CVPixelBufferGetHeight")?,
                get_pixel_format_type: function(loader, lib, "CVPixelBufferGetPixelFormatType")?,
            })
        }
    }
}

/// ApplicationServices (HIServices) : autorisation « Accessibilité ».
#[derive(Debug, Clone, Copy)]
pub struct Accessibility {
    /// `Boolean AXIsProcessTrusted(void)` (`Boolean` = `unsigned char`).
    pub is_process_trusted: unsafe extern "C" fn() -> u8,
    pub is_process_trusted_with_options: unsafe extern "C" fn(CFRef) -> u8,
    /// Adresse de la variable `kAXTrustedCheckOptionPrompt` (un `CFStringRef`).
    pub prompt_option: *const c_void,
}

// SAFETY: pointeurs de fonction et adresse d'une constante du système, jamais modifiée.
unsafe impl Send for Accessibility {}
// SAFETY: idem.
unsafe impl Sync for Accessibility {}

impl Accessibility {
    pub fn load(loader: &mut dyn Loader) -> Result<Self, LoadError> {
        let lib = Library::ApplicationServices;
        // SAFETY: signatures de `AXUIElement.h`.
        unsafe {
            Ok(Self {
                is_process_trusted: function(loader, lib, "AXIsProcessTrusted")?,
                is_process_trusted_with_options: function(
                    loader,
                    lib,
                    "AXIsProcessTrustedWithOptions",
                )?,
                prompt_option: data(loader, lib, "kAXTrustedCheckOptionPrompt")?,
            })
        }
    }
}

/// `isa` des blocs de pile (`_NSConcreteStackBlock`, dans `libSystem`).
pub fn stack_block_isa(loader: &mut dyn Loader) -> Result<*const c_void, LoadError> {
    data(loader, Library::System, "_NSConcreteStackBlock")
}

/// Charge les frameworks dont ScreenCaptureKit dépend (ScreenCaptureKit lui-même se charge par
/// son nom : ses classes deviennent visibles du runtime une fois l'image chargée).
pub fn load_screen_capture_kit(loader: &mut dyn Loader) -> Result<(), LoadError> {
    // Toute classe du framework fait l'affaire pour forcer son chargement : `dlopen` suffit, le
    // symbole demandé est l'image elle-même (classe `SCShareableContent`, exportée comme
    // `OBJC_CLASS_$_SCShareableContent`).
    loader
        .lookup(Library::ScreenCaptureKit, "OBJC_CLASS_$_SCShareableContent")
        .map(|_| ())
}

/// Charge AppKit (classe `NSPasteboard`).
pub fn load_appkit(loader: &mut dyn Loader) -> Result<(), LoadError> {
    loader
        .lookup(Library::AppKit, "OBJC_CLASS_$_NSPasteboard")
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::super::fake::FakeLoader;
    use super::*;

    #[test]
    fn chaque_groupe_se_charge_avec_le_chargeur_simule() {
        let mut loader = FakeLoader::default();
        assert!(CoreFoundation::load(&mut loader).is_ok());
        assert!(CoreGraphics::load(&mut loader).is_ok());
        assert!(CoreMedia::load(&mut loader).is_ok());
        assert!(CoreVideo::load(&mut loader).is_ok());
        assert!(Accessibility::load(&mut loader).is_ok());
        assert!(stack_block_isa(&mut loader).is_ok());
        assert!(load_screen_capture_kit(&mut loader).is_ok());
        assert!(load_appkit(&mut loader).is_ok());
        assert!(
            loader
                .looked_up
                .contains(&"CGEventCreateScrollWheelEvent2".to_owned())
        );
    }

    #[test]
    fn un_symbole_recent_absent_arrete_le_chargement_avec_son_nom() {
        let mut loader = FakeLoader::default();
        loader
            .missing_symbols
            .insert("CGRequestScreenCaptureAccess".into());
        let error = CoreGraphics::load(&mut loader).expect_err("absent");
        assert!(
            error.to_string().contains("CGRequestScreenCaptureAccess"),
            "{error}"
        );
        // Rien de ce qui suit n'a été résolu : le chargement s'arrête au premier absent.
        assert!(!loader.looked_up.contains(&"CGEventPost".to_owned()));

        let mut loader = FakeLoader::default();
        loader.missing_libraries.insert("ScreenCaptureKit");
        let error = load_screen_capture_kit(&mut loader).expect_err("framework absent");
        assert!(
            error
                .to_string()
                .starts_with("ScreenCaptureKit introuvable")
        );
    }

    #[test]
    fn les_structures_ont_la_disposition_c() {
        assert_eq!(size_of::<CGPoint>(), 16);
        assert_eq!(size_of::<CGRect>(), 32);
    }
}
