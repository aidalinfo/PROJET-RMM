//! Boucle commune des assistants de bureau Unix (X11 : ADR 0010 ; macOS : ADR 0019), lancés par le
//! service sous le compte de l'utilisateur de la session et reliés à lui par leurs tubes standard.
//!
//! Entrée : les contrôles des spectateurs (trames du relais, préfixées par leur longueur,
//! [`crate::framing`]), déjà vérifiés par le service et **revérifiés ici** (rôle spectateur).
//! Sortie : le compte rendu de démarrage ([`HelperStartup`], première trame), puis les images et
//! les contrôles de l'assistant (écrans, encodeur, mesures, `pong`, presse-papiers).
//!
//! Fils : lecture des contrôles, injection, presse-papiers (s'il y en a un), écriture vers le
//! service ; la capture et l'encodage tournent sur le fil appelant ([`Pipeline`]). **Le fil de
//! lecture répond lui-même au `ping`** et les entrées ont leur fil : ni le `pong` ni une entrée
//! n'attendent la fin de l'image en cours (défaut L1 de la recette du lot 9).
//!
//! Ce qui dépend du système est derrière deux traits : [`Injector`] (clavier, souris, molette) et
//! [`Clipboard`] (texte du presse-papiers, facultatif : absent sous X11).

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rmm_protocol::desktop::{DesktopControl, HelperStartup, MAX_CLIPBOARD_BYTES};
use rmm_protocol::messages::DisplayFailure;
use rmm_protocol::relay::{LegRole, RelayFrame};

use crate::DesktopError;
use crate::framing::{read_frame, write_frame};
use crate::geometry::CaptureArea;
use crate::pipeline::Pipeline;

/// Trames en attente vers le service ; au-delà, l'image est sautée (et le débit baisse).
pub const OUTGOING_QUEUE: usize = 32;
/// Période à laquelle le fil d'écriture regarde si la session est finie, faute de trame.
const WRITER_POLL: Duration = Duration::from_millis(100);
/// Période de relève du presse-papiers du poste (copie faite par l'utilisateur).
pub const CLIPBOARD_POLL: Duration = Duration::from_millis(500);

/// Où va un contrôle reçu du service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Clavier, souris, molette, relâchement : fil des entrées.
    Input,
    /// `ping` : `pong` renvoyé aussitôt par le fil de lecture, sans passer par la capture.
    Pong,
    /// Image clé, choix d'écran, qualité : chaîne de capture.
    Capture,
    /// Texte à écrire dans le presse-papiers du poste.
    Clipboard,
    /// Sans objet sur ce système (Ctrl+Alt+Suppr ; presse-papiers sans [`Clipboard`]) : ignoré.
    Ignored,
}

/// Aiguillage d'un contrôle ; `clipboard` : l'assistant relaie le presse-papiers.
pub fn route(control: &DesktopControl, clipboard: bool) -> Route {
    match control {
        DesktopControl::Key { .. }
        | DesktopControl::PointerMove { .. }
        | DesktopControl::PointerButton { .. }
        | DesktopControl::Wheel { .. }
        | DesktopControl::ReleaseAll => Route::Input,
        DesktopControl::Ping { .. } => Route::Pong,
        DesktopControl::Clipboard { .. } if clipboard => Route::Clipboard,
        DesktopControl::SecureAttention | DesktopControl::Clipboard { .. } => Route::Ignored,
        _ => Route::Capture,
    }
}

/// Injection des entrées d'un système. Vit sur le fil des entrées.
pub trait Injector: Send + 'static {
    /// Joue le contrôle d'entrée `control` (positions relatives à l'image de `area`).
    fn inject(&mut self, control: &DesktopControl, area: &CaptureArea) -> Result<(), DesktopError>;
    /// Numéro de la dernière entrée traitée (mesure de latence).
    fn last_seq(&self) -> u32;
    /// Relâche tout ce qui est enfoncé (fin de session).
    fn release_all(&mut self) -> Result<(), DesktopError>;
}

/// Presse-papiers texte du poste. Vit sur le fil du presse-papiers.
pub trait Clipboard: Send + 'static {
    /// Compteur de modifications (change à chaque copie sur le poste) ; `None` : illisible.
    fn sequence(&mut self) -> Option<i64>;
    /// Texte du presse-papiers (`None` : pas de texte).
    fn read_text(&mut self) -> Result<Option<String>, DesktopError>;
    fn write_text(&mut self, text: &str) -> Result<(), DesktopError>;
}

/// Envoie une trame au service sans jamais bloquer la capture : `false` si la file est pleine.
pub fn offer(outgoing: &SyncSender<Vec<u8>>, frame: &RelayFrame) -> bool {
    outgoing.try_send(frame.encode()).is_ok()
}

/// Trame de contrôle de l'assistant.
fn control_frame(control: &DesktopControl) -> Option<RelayFrame> {
    match control.to_json() {
        Ok(json) => Some(RelayFrame::Control(json)),
        Err(error) => {
            tracing::debug!(%error, "contrôle de l'assistant non encodé");
            None
        }
    }
}

fn thread_error(error: std::io::Error) -> DesktopError {
    DesktopError::other("fil de l'assistant", error.to_string())
}

/// Écrit le compte rendu de démarrage, première trame de la sortie.
pub fn report(images: &mut impl Write, startup: &HelperStartup) -> Result<(), DesktopError> {
    let json = startup
        .to_json()
        .map_err(|error| DesktopError::other("compte rendu de démarrage", error.to_string()))?;
    write_frame(images, &json)
        .map_err(|error| DesktopError::other("compte rendu de démarrage", error.to_string()))
}

/// Rend compte d'un échec de démarrage au service (au mieux : il est peut-être déjà parti).
pub fn report_failure(images: &mut impl Write, cause: DisplayFailure, detail: &str) {
    if let Err(failure) = report(images, &HelperStartup::failed(cause, detail)) {
        tracing::info!(%failure, "compte rendu d'échec non remis au service");
    }
}

/// Fait vivre une session ouverte : `pipeline` capture et encode sur le fil appelant, `controls`
/// apporte les contrôles du service, `images` emporte les trames vers le service, `injector` joue
/// les entrées et publie dans `input_seq` le numéro de la dernière (le même compteur que
/// `pipeline`), `clipboard` relaie le presse-papiers dans les deux sens. Rend la main à la fin de
/// la session (entrée fermée par le service, ou sortie fermée).
pub fn serve(
    mut pipeline: Pipeline,
    input_seq: Arc<AtomicU32>,
    mut controls: impl Read + Send + 'static,
    mut images: impl Write + Send + 'static,
    mut injector: impl Injector,
    clipboard: Option<Box<dyn Clipboard>>,
) -> Result<(), DesktopError> {
    let stop = Arc::new(AtomicBool::new(false));
    // Zone connue dès l'ouverture : les entrées n'attendent pas la première image.
    let area: Arc<Mutex<Option<CaptureArea>>> = Arc::new(Mutex::new(pipeline.area()));
    let (outgoing, outgoing_rx) = mpsc::sync_channel::<Vec<u8>>(OUTGOING_QUEUE);
    let (capture_tx, capture_rx) = mpsc::channel::<DesktopControl>();
    let (input_tx, input_rx) = mpsc::channel::<DesktopControl>();
    let (clipboard_tx, clipboard_rx) = mpsc::channel::<String>();
    let relays_clipboard = clipboard.is_some();

    // Écriture vers le service. Le fil de lecture tient lui aussi un émetteur (pour le `pong`) et
    // peut rester bloqué sur l'entrée : la fin se lit donc aussi sur `stop`, pas seulement sur la
    // fermeture de la file.
    let writer = {
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-ecriture".into())
            .spawn(move || {
                loop {
                    let bytes = match outgoing_rx.recv_timeout(WRITER_POLL) {
                        Ok(bytes) => bytes,
                        Err(RecvTimeoutError::Timeout) if stop.load(Ordering::SeqCst) => break,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    if let Err(error) = write_frame(&mut images, &bytes) {
                        tracing::info!(%error, "sortie vers le service fermée");
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(thread_error)?
    };

    // Lecture des contrôles du service ; le `ping` y reçoit sa réponse, sans attendre la capture.
    {
        let stop = Arc::clone(&stop);
        let outgoing = outgoing.clone();
        std::thread::Builder::new()
            .name("bureau-lecture".into())
            .spawn(move || {
                loop {
                    let frame = match read_frame(&mut controls) {
                        Ok(Some(frame)) => frame,
                        Ok(None) => break,
                        Err(error) => {
                            tracing::info!(%error, "entrée du service fermée");
                            break;
                        }
                    };
                    let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&frame) else {
                        continue;
                    };
                    // Revérifié ici aussi : l'injection n'accepte que des contrôles de spectateur.
                    let Ok(control) = DesktopControl::parse_from(&json, LegRole::Viewer) else {
                        continue;
                    };
                    let delivered = match route(&control, relays_clipboard) {
                        Route::Input => input_tx.send(control).is_ok(),
                        Route::Capture => capture_tx.send(control).is_ok(),
                        Route::Clipboard => match control {
                            DesktopControl::Clipboard { text } => clipboard_tx.send(text).is_ok(),
                            _ => true,
                        },
                        Route::Pong => {
                            if let DesktopControl::Ping { seq } = control
                                && let Some(reply) = control_frame(&DesktopControl::Pong { seq })
                                && !offer(&outgoing, &reply)
                            {
                                tracing::debug!("pong non relayé (file pleine)");
                            }
                            true
                        }
                        Route::Ignored => true,
                    };
                    if !delivered {
                        break;
                    }
                }
                stop.store(true, Ordering::SeqCst);
            })
            .map_err(thread_error)?;
    }

    // Entrées.
    {
        let area = Arc::clone(&area);
        let input_seq = Arc::clone(&input_seq);
        std::thread::Builder::new()
            .name("bureau-entrees".into())
            .spawn(move || {
                while let Ok(control) = input_rx.recv() {
                    let Some(zone) = *area.lock().unwrap_or_else(PoisonError::into_inner) else {
                        continue;
                    };
                    if let Err(error) = injector.inject(&control, &zone) {
                        tracing::debug!(%error, "injection refusée");
                    }
                    input_seq.store(injector.last_seq(), Ordering::SeqCst);
                }
                // Fin de session : rien ne doit rester enfoncé sur le poste.
                if let Err(error) = injector.release_all() {
                    tracing::debug!(%error, "relâchement final des touches");
                }
            })
            .map_err(thread_error)?;
    }

    // Presse-papiers : dans les deux sens, automatique (comme sous Windows).
    if let Some(mut clipboard) = clipboard {
        let outgoing = outgoing.clone();
        let stop = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("bureau-presse-papiers".into())
            .spawn(move || {
                let mut seen = clipboard.sequence();
                let mut last_set: Option<String> = None;
                while !stop.load(Ordering::SeqCst) {
                    match clipboard_rx.recv_timeout(CLIPBOARD_POLL) {
                        Ok(text) => {
                            match clipboard.write_text(&text) {
                                Ok(()) => last_set = Some(text),
                                Err(error) => tracing::debug!(%error, "presse-papiers non écrit"),
                            }
                            seen = clipboard.sequence();
                            continue;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    let now = clipboard.sequence();
                    if now == seen {
                        continue;
                    }
                    seen = now;
                    match clipboard.read_text() {
                        Ok(Some(text)) if should_announce(&text, last_set.as_deref()) => {
                            let control = DesktopControl::Clipboard { text };
                            if let Some(frame) = control_frame(&control)
                                && !offer(&outgoing, &frame)
                            {
                                tracing::debug!("copie du poste non relayée (file pleine)");
                            }
                        }
                        Ok(_) => {}
                        Err(error) => tracing::debug!(%error, "presse-papiers illisible"),
                    }
                }
            })
            .map_err(thread_error)?;
    }

    let result = loop {
        if stop.load(Ordering::SeqCst) {
            break Ok(());
        }
        let now = Instant::now();
        match capture_rx.recv_timeout(pipeline.wait(now).min(Duration::from_millis(50))) {
            Ok(control) => {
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
        *area.lock().unwrap_or_else(PoisonError::into_inner) = pipeline.area();
    };
    stop.store(true, Ordering::SeqCst);
    drop(outgoing);
    if writer.join().is_err() {
        tracing::debug!("fil d'écriture interrompu");
    }
    tracing::info!(ok = result.is_ok(), "assistant de bureau terminé");
    result
}

/// Une copie faite sur le poste part vers les spectateurs, sauf si c'est le texte qu'ils viennent
/// d'y déposer (pas d'écho) ou s'il dépasse la taille admise par le protocole.
pub fn should_announce(text: &str, last_set: Option<&str>) -> bool {
    !text.is_empty() && last_set != Some(text) && text.len() <= MAX_CLIPBOARD_BYTES
}

#[cfg(test)]
mod tests {
    use rmm_protocol::desktop::MouseButton;

    use super::*;

    #[test]
    fn les_controles_sont_aiguilles_selon_le_presse_papiers() {
        let clip = DesktopControl::Clipboard { text: "x".into() };
        assert_eq!(route(&clip, true), Route::Clipboard);
        assert_eq!(route(&clip, false), Route::Ignored);
        assert_eq!(
            route(&DesktopControl::SecureAttention, true),
            Route::Ignored
        );
        assert_eq!(route(&DesktopControl::Ping { seq: 1 }, true), Route::Pong);
        assert_eq!(
            route(&DesktopControl::RequestKeyframe, true),
            Route::Capture
        );
        assert_eq!(
            route(
                &DesktopControl::PointerButton {
                    button: MouseButton::Left,
                    down: true,
                    x: 0,
                    y: 0,
                    input_seq: 1
                },
                false
            ),
            Route::Input
        );
    }

    #[test]
    fn une_copie_du_poste_n_est_pas_renvoyee_en_echo() {
        assert!(should_announce("bonjour", None));
        assert!(should_announce("bonjour", Some("autre")));
        assert!(!should_announce("bonjour", Some("bonjour")));
        assert!(!should_announce("", None));
        assert!(!should_announce(&"x".repeat(MAX_CLIPBOARD_BYTES + 1), None));
    }
}
