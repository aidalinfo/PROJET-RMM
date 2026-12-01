//! Journal de l'agent vers logcat (`adb logcat -s RmmAgent`), sans dépendance : une ligne par
//! événement `tracing`, écrite par `__android_log_write` de `liblog`. Hors Android (tests), la ligne
//! part sur la sortie d'erreur.
//!
//! Rien de sensible n'y est écrit : ni jeton d'enrôlement (type opaque), ni texte saisi par le
//! technicien (jamais journalisé), ni URL de téléchargement (règle du cœur).

use std::io::{self, Write};
use std::sync::Once;

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

/// Étiquette des lignes dans logcat.
pub const TAG: &std::ffi::CStr = c"RmmAgent";

#[cfg(target_os = "android")]
#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(
        priority: std::ffi::c_int,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> std::ffi::c_int;
}

/// Priorité `ANDROID_LOG_INFO`.
#[cfg(target_os = "android")]
const ANDROID_LOG_INFO: std::ffi::c_int = 4;

/// Fabrique des écrivains de lignes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Logcat;

/// Une ligne en cours ; écrite à sa destruction.
#[derive(Debug, Default)]
pub struct Line(Vec<u8>);

impl Write for Line {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        emit(&self.0);
    }
}

impl<'a> MakeWriter<'a> for Logcat {
    type Writer = Line;

    fn make_writer(&'a self) -> Self::Writer {
        Line::default()
    }
}

/// Texte d'une ligne prêt pour le C : sans octet nul ni fin de ligne.
pub fn c_line(bytes: &[u8]) -> Option<std::ffi::CString> {
    let mut text: Vec<u8> = bytes.iter().copied().filter(|b| *b != 0).collect();
    while text.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        text.pop();
    }
    if text.is_empty() {
        return None;
    }
    std::ffi::CString::new(text).ok()
}

#[cfg(target_os = "android")]
fn emit(bytes: &[u8]) {
    if let Some(line) = c_line(bytes) {
        // SAFETY : deux chaînes C valides et terminées, vivantes pendant l'appel.
        unsafe {
            __android_log_write(ANDROID_LOG_INFO, TAG.as_ptr(), line.as_ptr());
        }
    }
}

#[cfg(not(target_os = "android"))]
fn emit(bytes: &[u8]) {
    if let Some(line) = c_line(bytes) {
        eprintln!("{}: {}", TAG.to_string_lossy(), line.to_string_lossy());
    }
}

/// Branche le journal une fois pour toutes (appels suivants sans effet).
pub fn init() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let installed = tracing_subscriber::fmt()
            .with_env_filter(EnvFilter::new("info"))
            .with_ansi(false)
            .without_time()
            .with_target(false)
            .with_writer(Logcat)
            .try_init();
        if let Err(error) = installed {
            eprintln!("journal de l'agent non branché : {error}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_ligne_est_nettoyee_pour_le_c() {
        let line = c_line(b"agent\0 pr\xc3\xaat\n").expect("ligne");
        assert_eq!(line.to_bytes(), "agent prêt".as_bytes());
        assert!(c_line(b"\n").is_none());
        let mut writer = Logcat.make_writer();
        writer.write_all(b"essai").expect("écriture");
        writer.flush().expect("vidage");
    }
}
