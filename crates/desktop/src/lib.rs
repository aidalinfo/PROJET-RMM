//! Chaîne de capture du bureau distant, indépendante du système (lot 4 ; lot 9 pour Linux ; CDC
//! §4.3 mécanisme 5, annexe C.3 ; décisions : `docs/adr/0006-bureau-distant-windows.md`).
//!
//! - [`geometry`] : écrans du poste, zone capturée, traduction des coordonnées ;
//! - [`pixels`] : images BGRA, réduction, NV12, tuiles modifiées ;
//! - [`rate`] : débit adaptatif et cadence ;
//! - [`jpeg`] : encodeur par tuiles JPEG (Rust pur) ;
//! - [`pipeline`] : capture → encodage → trame du relais, contrôles des spectateurs, mesures ;
//! - [`watch`] : épisodes d'échec ou d'écran noir, signalés une fois dans le journal ;
//! - [`framing`] : trames préfixées par leur longueur entre le service et son processus assistant ;
//! - [`helper`] : boucle commune des assistants Unix (X11, macOS) reliés au service par leurs tubes ;
//! - [`clipboard`] : relais du presse-papiers de ces assistants, et ce qu'il en dit au journal ;
//! - [`tray`] : icône des sessions de techniciens (protocole service ⇄ assistant, contenu affiché).
//!
//! La capture ([`pipeline::ScreenSource`]) et les encodeurs ([`pipeline::FrameEncoder`]) sont des
//! traits génériques sur le type d'erreur de la plateforme : `SystemError` sous Windows,
//! [`DesktopError`] ailleurs. Tout est testé sous Linux. Partagé par les agents Windows, Linux et
//! macOS.

// Les tests peuvent `expect` (lint `expect_used` du workspace). Dispense portée par chaque crate
// (et non par un `clippy.toml`, que les chaînes de construction des binaires ne copient pas).
#![cfg_attr(test, allow(clippy::expect_used))]

pub mod clipboard;
pub mod framing;
pub mod geometry;
pub mod helper;
pub mod jpeg;
pub mod pipeline;
pub mod pixels;
pub mod rate;
pub mod tray;
pub mod watch;

/// Échec de la chaîne de capture (hors appel au système).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("échec de {call} : {message}")]
pub struct DesktopError {
    /// Étape ou fonction en cause.
    pub call: &'static str,
    pub message: String,
}

impl DesktopError {
    pub fn other(call: &'static str, message: impl Into<String>) -> Self {
        Self {
            call,
            message: message.into(),
        }
    }
}
