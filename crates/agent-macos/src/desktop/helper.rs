//! Assistant de bureau macOS (`rmm-agent desktop-helper`), lancé par le démon **dans la session
//! graphique de l'utilisateur de la console et sous son compte** (`launchctl asuser <uid> sudo -n
//! -H -u <nom>`), relié au démon par ses entrée et sortie standard (tubes anonymes créés par le
//! démon ; `sudo` ne transmet que les descripteurs 0 à 2, c'est tout ce qu'il faut).
//!
//! **Première trame de la sortie : le compte rendu de démarrage** ([`HelperStartup`]) : `ready`,
//! ou `failed` avec sa cause juste avant de s'arrêter :
//!
//! - frameworks, fonctions ou classes absents (macOS trop ancien) → `other`, avec leur nom ;
//! - autorisation « Enregistrement de l'écran » manquante → `screen_recording_denied` (l'invite du
//!   système est demandée au passage : `CGRequestScreenCaptureAccess`) ;
//! - autorisation « Accessibilité » manquante → `accessibility_denied` (invite :
//!   `AXIsProcessTrustedWithOptions`).
//!
//! Puis la boucle commune ([`rmm_desktop::helper::serve`]) : capture ScreenCaptureKit et tuiles
//! JPEG sur le fil principal, entrées CoreGraphics sur leur fil, presse-papiers `NSPasteboard`
//! dans les deux sens. Le journal va sur la sortie d'erreur.

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use rmm_desktop::DesktopError;
use rmm_desktop::helper::{Clipboard, report, report_failure, serve};
use rmm_desktop::jpeg::JpegTiles;
use rmm_desktop::pipeline::{FrameEncoder, Pipeline};
use rmm_protocol::desktop::HelperStartup;
use rmm_protocol::messages::DisplayFailure;

use super::capture::MacSource;
use super::clipboard::MacClipboard;
use super::cpu::CpuMeter;
use super::ffi::events::EventPoster;
use super::ffi::pasteboard::Pasteboard;
use super::ffi::screen::{CaptureFailure, ScreenKit};
use super::ffi::tcc::Tcc;
use super::ffi::{DynamicLoader, Loader};
use super::inject::MacInjector;
use super::tcc::{Missing, first_missing};

/// Rend compte de l'échec `cause` (`detail`) et le rend comme erreur.
fn fail(images: &mut impl Write, cause: DisplayFailure, detail: String) -> DesktopError {
    tracing::error!(?cause, %detail, "bureau distant macOS indisponible");
    report_failure(images, cause, &detail);
    DesktopError::other("bureau distant macOS", detail)
}

/// Binaire de l'assistant (celui qui porte les autorisations TCC).
fn binary() -> String {
    std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| crate::BINARY_PATH.to_owned())
}

/// Point d'entrée de l'assistant : `controls` (entrée standard), `images` (sortie standard). Rend
/// la main à la fin de la session (entrée fermée par le démon, ou sortie fermée).
pub fn run_helper(
    controls: impl Read + Send + 'static,
    images: impl Write + Send + 'static,
) -> Result<(), DesktopError> {
    run_helper_with(&mut DynamicLoader::new(), controls, images)
}

/// [`run_helper`] avec le chargeur `loader` (chargeur simulé dans les tests).
pub fn run_helper_with(
    loader: &mut dyn Loader,
    controls: impl Read + Send + 'static,
    mut images: impl Write + Send + 'static,
) -> Result<(), DesktopError> {
    // 1. Autorisations, avant tout : un refus clair plutôt qu'un écran noir.
    let tcc = Tcc::load(loader)
        .map_err(|error| fail(&mut images, DisplayFailure::Other, error.to_string()))?;
    if let Some(missing) = first_missing(tcc.check()) {
        // L'invite du système (ou l'ouverture des Réglages) pour la prochaine fois.
        let granted = match missing {
            Missing::ScreenRecording => tcc.request_screen_recording(),
            Missing::Accessibility => tcc.request_accessibility(),
        };
        tracing::info!(
            ?missing,
            granted,
            "autorisation TCC demandée à l'utilisateur"
        );
        return Err(fail(
            &mut images,
            missing.cause(),
            missing.detail(&binary()),
        ));
    }

    // 2. Capture, injection, presse-papiers.
    let kit = ScreenKit::load(loader)
        .map_err(|error| fail(&mut images, DisplayFailure::Other, error.to_string()))?;
    let source = match MacSource::new(kit) {
        Ok(source) => source,
        Err(CaptureFailure::Denied) => {
            let missing = Missing::ScreenRecording;
            return Err(fail(
                &mut images,
                missing.cause(),
                missing.detail(&binary()),
            ));
        }
        Err(CaptureFailure::Other(detail)) => {
            return Err(fail(&mut images, DisplayFailure::Other, detail));
        }
    };
    let poster = EventPoster::load(loader)
        .map_err(|error| fail(&mut images, DisplayFailure::Other, error.to_string()))?;
    let clipboard: Option<Box<dyn Clipboard>> = match Pasteboard::load(loader) {
        Ok(board) => Some(Box::new(MacClipboard::new(board))),
        Err(error) => {
            tracing::warn!(%error, "presse-papiers indisponible : session sans presse-papiers");
            None
        }
    };

    // 3. Chaîne de capture (tuiles JPEG : pas d'encodeur H.264 sans SDK, ADR 0016).
    let input_seq = Arc::new(AtomicU32::new(0));
    let encoders: Vec<Box<dyn FrameEncoder>> = vec![Box::new(JpegTiles::new())];
    let mut cpu = CpuMeter::default();
    let pipeline = Pipeline::new(
        Box::new(source),
        encoders,
        Box::new(move || cpu.permille()),
        Arc::clone(&input_seq),
        Instant::now(),
    );
    let pipeline = match pipeline {
        Ok(pipeline) => pipeline,
        Err(error) => return Err(fail(&mut images, DisplayFailure::Other, error.to_string())),
    };
    report(&mut images, &HelperStartup::Ready)?;
    tracing::info!("assistant de bureau macOS prêt");
    serve(
        pipeline,
        input_seq,
        controls,
        images,
        MacInjector::new(poster),
        clipboard,
    )
}

#[cfg(test)]
mod tests {
    use rmm_desktop::framing::read_frame;

    use super::super::ffi::fake::FakeLoader;
    use super::*;

    /// Lance l'assistant avec `loader` et rend la première trame de sa sortie.
    fn startup_with(loader: &mut dyn Loader) -> (DesktopError, HelperStartup, bool) {
        let (mut reader, images) = std::io::pipe().expect("tube des images");
        let error = run_helper_with(loader, std::io::empty(), images).expect_err("échec attendu");
        let first = read_frame(&mut reader)
            .expect("lecture")
            .expect("compte rendu attendu");
        let startup = HelperStartup::parse(&first).expect("compte rendu lisible");
        let nothing_after = read_frame(&mut reader).expect("fin").is_none();
        (error, startup, nothing_after)
    }

    #[test]
    fn sans_frameworks_l_assistant_rend_compte_de_l_echec_puis_s_arrete() {
        // Sous Linux, aucun framework d'Apple : le chargeur réel échoue proprement.
        let (error, startup, nothing_after) = startup_with(&mut DynamicLoader::new());
        let HelperStartup::Failed { cause, detail } = startup else {
            panic!("échec attendu");
        };
        assert_eq!(cause, DisplayFailure::Other);
        assert!(detail.contains("introuvable"), "{detail}");
        assert!(error.to_string().contains("introuvable"), "{error}");
        assert!(nothing_after, "rien après l'échec");
    }

    #[test]
    fn une_fonction_absente_est_nommee_dans_le_compte_rendu() {
        let mut loader = FakeLoader::default();
        loader
            .missing_symbols
            .insert("CGPreflightScreenCaptureAccess".into());
        let (_, startup, _) = startup_with(&mut loader);
        let HelperStartup::Failed { cause, detail } = startup else {
            panic!("échec attendu");
        };
        assert_eq!(cause, DisplayFailure::Other);
        assert!(
            detail.contains("CGPreflightScreenCaptureAccess"),
            "{detail}"
        );
        assert!(detail.contains("version de macOS"), "{detail}");
    }

    #[test]
    fn un_framework_absent_est_nomme_dans_le_compte_rendu() {
        let mut loader = FakeLoader::default();
        loader.missing_libraries.insert("ApplicationServices");
        let (_, startup, _) = startup_with(&mut loader);
        assert!(
            matches!(
                &startup,
                HelperStartup::Failed { detail, .. } if detail.starts_with("ApplicationServices introuvable")
            ),
            "{startup:?}"
        );
    }
}
