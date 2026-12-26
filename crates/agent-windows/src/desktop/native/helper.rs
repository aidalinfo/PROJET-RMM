//! Processus assistant (`rmm-agent.exe desktop-helper --pipe …`), lancé par le service en `SYSTEM`
//! dans la session de la console. Quatre fils :
//!
//! - **capture** (fil principal) : suit le bureau d'entrée, capture, encode ([`Pipeline`]) ;
//! - **écriture** : envoie les trames au service par le tube des images ;
//! - **lecture** : lit les contrôles du service, revérifiés, et les répartit (`ping` va au fil de
//!   capture, qui répond `pong` aussitôt, sans attendre d'image) ;
//! - **entrées** : se rattache au bureau d'entrée et injecte (`SendInput`) ;
//! - **presse-papiers** : relaie les copies faites sur le poste, applique celles du technicien.
//!
//! La fin du tube des contrôles (service arrêté, session finie) arrête tout ; les touches encore
//! enfoncées sont relâchées.

use std::fs::File;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rmm_protocol::desktop::DesktopControl;
use rmm_protocol::relay::{LegRole, RelayFrame};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::core::PCWSTR;

use super::capture::DesktopSource;
use super::cpu::CpuMeter;
use super::input_desktop::InputDesktop;
use super::{clipboard, encoder, inject};
use crate::SystemError;
use crate::desktop::geometry::virtual_desktop;
use crate::desktop::input::{Alignment, InputAction, InputState, Mapping, NumLock};
use crate::desktop::jpeg::JpegTiles;
use crate::desktop::pipe::{control_pipe, image_pipe, read_frame, valid_pipe_name, write_frame};
use crate::desktop::pipeline::{FrameEncoder, Pipeline};
use crate::desktop::route::{Route, route};
use crate::wide::to_wide;

/// Trames en attente vers le service (environ une seconde d'images).
const OUTGOING_QUEUE: usize = 32;
/// Période de surveillance du presse-papiers.
const CLIPBOARD_POLL: Duration = Duration::from_millis(500);

fn open_pipe(name: &str, write: bool) -> Result<File, SystemError> {
    let wide = to_wide(name);
    let access = if write {
        FILE_GENERIC_WRITE
    } else {
        FILE_GENERIC_READ
    };
    // SAFETY : nom terminé par un zéro, vivant pendant l'appel ; le handle rendu est confié à
    // `OwnedHandle`.
    let handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            access.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|error| SystemError::from_windows("CreateFileW", &error))?;
    // SAFETY : handle valide, possédé par nous seuls.
    Ok(File::from(unsafe {
        OwnedHandle::from_raw_handle(handle.0)
    }))
}

/// Envoie une trame au service sans jamais bloquer la capture : `false` si la file est pleine.
fn offer(outgoing: &SyncSender<Vec<u8>>, frame: &RelayFrame) -> bool {
    outgoing.try_send(frame.encode()).is_ok()
}

/// Point d'entrée de l'assistant ; rend la main à la fin de la session.
pub fn run_helper(base: &str) -> Result<(), SystemError> {
    if !valid_pipe_name(base) {
        return Err(SystemError::other(
            "assistant de bureau",
            "nom de tube refusé",
        ));
    }
    // Coordonnées en pixels physiques sur chaque écran.
    // SAFETY : aucun pointeur.
    if let Err(error) =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
    {
        tracing::debug!(%error, "sensibilité au DPI non réglée");
    }
    let mut images = open_pipe(&image_pipe(base), true)?;
    let mut controls = open_pipe(&control_pipe(base), false)?;
    tracing::info!("assistant de bureau connecté au service");

    let stop = Arc::new(AtomicBool::new(false));
    let input_seq = Arc::new(AtomicU32::new(0));
    let mapping: Arc<Mutex<Option<Mapping>>> = Arc::new(Mutex::new(None));
    let (outgoing, outgoing_rx) = mpsc::sync_channel::<Vec<u8>>(OUTGOING_QUEUE);
    let (capture_tx, capture_rx) = mpsc::channel::<DesktopControl>();
    let (input_tx, input_rx) = mpsc::channel::<DesktopControl>();
    let (clipboard_tx, clipboard_rx) = mpsc::channel::<String>();

    // Écriture vers le service.
    let writer = {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-ecriture".into())
            .spawn(move || {
                while let Ok(bytes) = outgoing_rx.recv() {
                    if let Err(error) = write_frame(&mut images, &bytes) {
                        tracing::info!(%error, "tube des images fermé");
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(|error| SystemError::other("thread", error.to_string()))?
    };

    // Lecture des contrôles du service.
    {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-lecture".into())
            .spawn(move || {
                loop {
                    let frame = match read_frame(&mut controls) {
                        Ok(Some(frame)) => frame,
                        Ok(None) => break,
                        Err(error) => {
                            tracing::info!(%error, "tube des contrôles fermé");
                            break;
                        }
                    };
                    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&frame) else {
                        continue;
                    };
                    let Ok(control) = DesktopControl::parse_from(&json, LegRole::Viewer) else {
                        continue;
                    };
                    let delivered = match (route(&control), control) {
                        (Route::Clipboard, DesktopControl::Clipboard { text }) => {
                            clipboard_tx.send(text).is_ok()
                        }
                        (Route::Input, control) => input_tx.send(control).is_ok(),
                        (_, control) => capture_tx.send(control).is_ok(),
                    };
                    if !delivered {
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(|error| SystemError::other("thread", error.to_string()))?;
    }

    // Entrées.
    {
        let mapping = Arc::clone(&mapping);
        let input_seq = Arc::clone(&input_seq);
        std::thread::Builder::new()
            .name("bureau-entrees".into())
            .spawn(move || {
                let mut desktop = InputDesktop::default();
                let mut state = InputState::default();
                let mut num_lock = NumLock::default();
                while let Ok(control) = input_rx.recv() {
                    let Some(map) = *mapping.lock().unwrap_or_else(PoisonError::into_inner) else {
                        continue;
                    };
                    match desktop.follow() {
                        Ok((_, changed)) => num_lock.desktop_followed(changed),
                        Err(error) => {
                            tracing::debug!(%error, "bureau d'entrée inaccessible pour l'injection");
                        }
                    }
                    let actions = state.translate(&control, &map);
                    if let Some(InputAction::NumLock { on }) = actions.first() {
                        match num_lock.align(*on, &mut inject::SystemNumLock) {
                            Ok(Alignment::GivenUp) => tracing::warn!(
                                "Verr. num du poste illisible : alignement abandonné"
                            ),
                            Ok(Alignment::Unchanged | Alignment::Toggled) => {}
                            Err(error) => tracing::debug!(%error, "Verr. num non aligné"),
                        }
                    }
                    if let Err(error) = inject::apply(&actions) {
                        tracing::debug!(%error, "injection refusée");
                    }
                    input_seq.store(state.last_seq, Ordering::SeqCst);
                }
                // Fin de session : rien ne doit rester enfoncé sur le poste.
                if let Err(error) = inject::apply(&state.release_all()) {
                    tracing::debug!(%error, "relâchement final des touches");
                }
            })
            .map_err(|error| SystemError::other("thread", error.to_string()))?;
    }

    // Presse-papiers.
    {
        let outgoing = outgoing.clone();
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-presse-papiers".into())
            .spawn(move || {
                let mut seen = clipboard::sequence();
                let mut last_set: Option<String> = None;
                while !stop.load(Ordering::SeqCst) {
                    match clipboard_rx.recv_timeout(CLIPBOARD_POLL) {
                        Ok(text) => {
                            match clipboard::write_text(&text) {
                                Ok(()) => last_set = Some(text),
                                Err(error) => tracing::debug!(%error, "presse-papiers non écrit"),
                            }
                            seen = clipboard::sequence();
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let now = clipboard::sequence();
                    if now == seen {
                        continue;
                    }
                    seen = now;
                    match clipboard::read_text() {
                        Ok(Some(text))
                            if last_set.as_deref() != Some(text.as_str())
                                && text.len() <= rmm_protocol::desktop::MAX_CLIPBOARD_BYTES =>
                        {
                            let control = DesktopControl::Clipboard { text };
                            match control.to_json() {
                                Ok(json) => {
                                    if !offer(&outgoing, &RelayFrame::Control(json)) {
                                        tracing::debug!("copie du poste non relayée (file pleine)");
                                    }
                                }
                                Err(error) => {
                                    tracing::warn!(%error, "copie du poste non encodée");
                                }
                            }
                        }
                        Ok(_) => {}
                        Err(error) => tracing::debug!(%error, "presse-papiers illisible"),
                    }
                }
            })
            .map_err(|error| SystemError::other("thread", error.to_string()))?;
    }

    // Capture et encodage, sur ce fil (rattaché au bureau d'entrée, sans fenêtre : COM en
    // multithread).
    // SAFETY : aucun pointeur ; COM reste initialisé jusqu'à la fin du processus.
    if let Err(error) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        tracing::debug!(%error, "COM déjà initialisé");
    }
    let mut encoders: Vec<Box<dyn FrameEncoder<SystemError>>> = encoder::h264_encoders();
    encoders.push(Box::new(JpegTiles::new()));
    let mut cpu = CpuMeter::new();
    let mut pipeline = Pipeline::new(
        Box::new(DesktopSource::new()),
        encoders,
        Box::new(move || cpu.permille()),
        Arc::clone(&input_seq),
        Instant::now(),
    )?;
    if let Some(info) = pipeline.encoder_info() {
        tracing::info!(codec = ?info.codec, hardware = info.hardware, name = %info.name, "encodeur du bureau distant");
    }
    let result = loop {
        if stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        let now = Instant::now();
        match capture_rx.recv_timeout(pipeline.wait(now).min(Duration::from_millis(50))) {
            Ok(control) => {
                // Réponse immédiate (`pong`), sans attendre la prochaine image.
                let replied = pipeline
                    .handle(&control)
                    .is_none_or(|reply| offer(&outgoing, &reply));
                if !replied {
                    tracing::debug!("réponse au spectateur non relayée (file pleine)");
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
        if let Err(error) = pipeline.step(Instant::now(), &mut |frame| offer(&outgoing, &frame)) {
            break Err(error);
        }
        if let Some(area) = pipeline.area() {
            let map = Mapping {
                area,
                desktop: virtual_desktop(pipeline.screens()),
            };
            *mapping.lock().unwrap_or_else(PoisonError::into_inner) = Some(map);
        }
    };
    // Les autres fils voient l'arrêt (le presse-papiers lâche sa copie de la file), puis l'écriture
    // finit quand la file est vide et fermée.
    stop.store(true, Ordering::SeqCst);
    drop(outgoing);
    if writer.join().is_err() {
        tracing::debug!("fil d'écriture interrompu");
    }
    tracing::info!(ok = result.is_ok(), "assistant de bureau terminé");
    result
}
