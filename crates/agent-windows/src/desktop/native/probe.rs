//! Relevé de la capture GDI (issue #334), écrit dans le journal de l'assistant une fois par session
//! en GDI, puis à chaque épisode d'écran noir. Il compare plusieurs façons de lire l'écran par GDI
//! et donne le contexte Windows du fil de capture, pour départager les causes possibles. **Aucun
//! contenu d'écran** : seulement des nombres de pixels non noirs, des noms d'objets du système et
//! des codes d'erreur.

use std::fmt::Display;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{
    BITSPIXEL, CAPTUREBLT, CreateDCW, DeleteDC, GetDC, GetDeviceCaps, GetWindowDC, HDC, HORZRES,
    ROP_CODE, ReleaseDC, SRCCOPY, VERTRES,
};
use windows::Win32::System::RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId};
use windows::Win32::System::StationsAndDesktops::{GetProcessWindowStation, GetThreadDesktop};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
use windows::core::{PCWSTR, w};

use super::capture::Dib;
use super::input_desktop::object_name;
use crate::SystemError;
use crate::desktop::geometry::CaptureArea;
use crate::desktop::pixels::lit_pixels;

/// Valeur, ou l'erreur entre parenthèses.
fn shown<T: Display>(value: Result<T, SystemError>) -> String {
    value.map_or_else(|error| format!("({error})"), |value| value.to_string())
}

fn session() -> Result<u32, SystemError> {
    let mut session = 0u32;
    // SAFETY : sortie locale.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }
        .map_err(|error| SystemError::from_windows("ProcessIdToSessionId", &error))?;
    Ok(session)
}

fn station() -> Result<String, SystemError> {
    // SAFETY : aucun pointeur ; ce handle n'est pas à fermer.
    let station = unsafe { GetProcessWindowStation() }
        .map_err(|error| SystemError::from_windows("GetProcessWindowStation", &error))?;
    object_name(HANDLE(station.0))
}

fn thread_desktop() -> Result<String, SystemError> {
    // SAFETY : aucun pointeur ; ce handle n'est pas à fermer.
    let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) }
        .map_err(|error| SystemError::from_windows("GetThreadDesktop", &error))?;
    object_name(HANDLE(desktop.0))
}

/// Pixels non noirs lus depuis `source` (contexte valide).
fn lit(dib: &Dib, source: HDC, x: i32, y: i32, rop: ROP_CODE) -> Result<usize, SystemError> {
    dib.copy_from(source, x, y, rop)?;
    Ok(lit_pixels(dib.pixels()).count())
}

/// Relevé pour la zone `area`, sur le fil de capture.
pub(super) fn report(area: &CaptureArea) -> String {
    let (x, y) = (area.rect.x, area.rect.y);
    // SAFETY : fonction sans paramètre.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    let mut out = format!(
        "session={} console={console} station={} bureau={} zone={}x{}+{x}+{y}",
        shown(session()),
        shown(station()),
        shown(thread_desktop()),
        area.rect.width,
        area.rect.height,
    );
    // Une section neuve par essai : un essai sans effet ne relit pas les pixels du précédent.
    let attempt = |source: HDC, rop: ROP_CODE| {
        shown(
            Dib::new(area.rect.width, area.rect.height)
                .and_then(|dib| lit(&dib, source, x, y, rop)),
        )
    };

    // SAFETY : contexte de l'écran, rendu ci-dessous.
    let screen = unsafe { GetDC(None) };
    if screen.is_invalid() {
        out += &format!(" ecran=({})", SystemError::last("GetDC"));
    } else {
        // SAFETY : contexte valide.
        let [width, height, bits] =
            [HORZRES, VERTRES, BITSPIXEL].map(|cap| unsafe { GetDeviceCaps(Some(screen), cap) });
        out += &format!(
            " ecran={width}x{height}x{bits} non_noirs_captureblt={} non_noirs_srccopy={}",
            attempt(screen, SRCCOPY | CAPTUREBLT),
            attempt(screen, SRCCOPY),
        );
        // SAFETY : contexte obtenu ci-dessus, rendu une fois.
        unsafe { ReleaseDC(None, screen) };
    }

    // SAFETY : chaîne constante ; contexte détruit ci-dessous.
    let display = unsafe { CreateDCW(w!("DISPLAY"), PCWSTR::null(), PCWSTR::null(), None) };
    if display.is_invalid() {
        out += &format!(" non_noirs_display=({})", SystemError::last("CreateDCW"));
    } else {
        out += &format!(
            " non_noirs_display={}",
            attempt(display, SRCCOPY | CAPTUREBLT)
        );
        // SAFETY : contexte créé ci-dessus, détruit une fois.
        if !unsafe { DeleteDC(display) }.as_bool() {
            tracing::debug!("contexte DISPLAY non libéré");
        }
    }

    // SAFETY : aucun pointeur ; contexte rendu ci-dessous.
    let (window, root) = unsafe {
        let window = GetDesktopWindow();
        (window, GetWindowDC(Some(window)))
    };
    if root.is_invalid() {
        out += &format!(" non_noirs_racine=({})", SystemError::last("GetWindowDC"));
    } else {
        out += &format!(" non_noirs_racine={}", attempt(root, SRCCOPY | CAPTUREBLT));
        // SAFETY : contexte obtenu ci-dessus pour cette fenêtre, rendu une fois.
        unsafe { ReleaseDC(Some(window), root) };
    }
    out
}
