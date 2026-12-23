//! Assistant de bureau macOS (`rmm-agent desktop-helper`), lancé par le démon **dans la session
//! graphique de l'utilisateur de la console et sous son compte** (`launchctl asuser <uid> sudo -n
//! -H -u <nom>`), relié au démon par ses entrée et sortie standard (tubes anonymes créés par le
//! démon ; `sudo` ne transmet que les descripteurs 0 à 2, c'est tout ce qu'il faut).
//!
//! **Avant tout, l'assistant authentifie le démon** ([`super::peer`], #52) : son entrée et sa
//! sortie standard doivent être une paire de sockets Unix dont le pair est root. Lancé par un autre
//! programme (LaunchAgent de l'utilisateur, terminal…), il s'arrête avec `failed` sans rien charger
//! de TCC, sans capturer ni injecter.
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
use std::os::fd::AsFd;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use rmm_desktop::DesktopError;
use rmm_desktop::clipboard::Clipboard;
use rmm_desktop::helper::{report, report_failure, serve};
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
use super::peer::{DAEMON_UID, check_daemon};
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
    controls: impl Read + AsFd + Send + 'static,
    images: impl Write + AsFd + Send + 'static,
) -> Result<(), DesktopError> {
    run_helper_with(&mut DynamicLoader::new(), DAEMON_UID, controls, images)
}

/// [`run_helper`] avec le chargeur `loader` (chargeur simulé dans les tests) et l'uid attendu du
/// démon `daemon_uid` (celui du test, qui ne tourne pas forcément en root).
pub fn run_helper_with(
    loader: &mut dyn Loader,
    daemon_uid: u32,
    controls: impl Read + AsFd + Send + 'static,
    mut images: impl Write + AsFd + Send + 'static,
) -> Result<(), DesktopError> {
    // 0. Le pair est-il le démon ? Rien de TCC n'est chargé avant (#52).
    if let Err(detail) = check_daemon(controls.as_fd(), images.as_fd(), daemon_uid) {
        return Err(fail(&mut images, DisplayFailure::Other, detail));
    }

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

    // 3. Chaîne de capture (tuiles JPEG : pas d'encodeur H.264 sans SDK, ADR 0019).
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
    use std::os::unix::net::UnixStream;

    use rmm_desktop::framing::read_frame;

    use super::super::ffi::fake::FakeLoader;
    use super::*;

    /// Uid du test, qui joue le démon.
    fn me() -> u32 {
        // SAFETY: `getuid` n'échoue jamais.
        unsafe { libc::getuid() }
    }

    /// Première trame de `reader`, et l'absence de trame après elle.
    fn first_frame(mut reader: impl Read) -> (HelperStartup, bool) {
        let first = read_frame(&mut reader)
            .expect("lecture")
            .expect("compte rendu attendu");
        let startup = HelperStartup::parse(&first).expect("compte rendu lisible");
        let nothing_after = read_frame(&mut reader).expect("fin").is_none();
        (startup, nothing_after)
    }

    /// Lance l'assistant comme le démon (paire de sockets créée par l'uid `daemon_uid`) avec
    /// `loader` et rend la première trame de sa sortie.
    fn startup_as(loader: &mut dyn Loader, daemon_uid: u32) -> (DesktopError, HelperStartup, bool) {
        let (helper, daemon) = UnixStream::pair().expect("paire de sockets");
        let controls = helper.try_clone().expect("entrée");
        let error =
            run_helper_with(loader, daemon_uid, controls, helper).expect_err("échec attendu");
        let (startup, nothing_after) = first_frame(daemon);
        (error, startup, nothing_after)
    }

    /// [`startup_as`] avec le démon attendu (l'uid du test).
    fn startup_with(loader: &mut dyn Loader) -> (DesktopError, HelperStartup, bool) {
        startup_as(loader, me())
    }

    #[test]
    fn lance_par_des_tubes_l_assistant_s_arrete_avant_tout_appel_tcc() {
        // Lancement hors du démon (LaunchAgent, terminal) : tubes ou FIFO, pas de pair (#52).
        let mut loader = FakeLoader::default();
        let (controls, _writer) = std::io::pipe().expect("tube des contrôles");
        let (reader, images) = std::io::pipe().expect("tube des images");
        let error =
            run_helper_with(&mut loader, me(), controls, images).expect_err("refus attendu");
        let (startup, nothing_after) = first_frame(reader);
        let HelperStartup::Failed { cause, detail } = startup else {
            panic!("échec attendu");
        };
        assert_eq!(cause, DisplayFailure::Other);
        assert!(detail.contains("hors du démon"), "{detail}");
        assert!(error.to_string().contains("hors du démon"), "{error}");
        assert!(nothing_after, "rien après le refus");
        assert!(
            loader.looked_up.is_empty(),
            "aucun framework chargé : {:?}",
            loader.looked_up
        );
    }

    #[test]
    fn relie_a_un_autre_uid_que_le_demon_l_assistant_s_arrete_avant_tout_appel_tcc() {
        // Paire de sockets créée par l'utilisateur lui-même : son pair n'est pas root.
        let mut loader = FakeLoader::default();
        let (_, startup, _) = startup_as(&mut loader, me().wrapping_add(1));
        let HelperStartup::Failed { detail, .. } = startup else {
            panic!("échec attendu");
        };
        assert!(detail.contains("hors du démon"), "{detail}");
        assert!(
            loader.looked_up.is_empty(),
            "aucun framework chargé : {:?}",
            loader.looked_up
        );
    }

    #[test]
    fn relie_au_demon_l_assistant_passe_aux_autorisations() {
        let mut loader = FakeLoader::default();
        loader.missing_libraries.insert("ApplicationServices");
        let (_, startup, _) = startup_with(&mut loader);
        assert!(!loader.looked_up.is_empty(), "autorisations TCC vérifiées");
        assert!(
            matches!(&startup, HelperStartup::Failed { detail, .. } if detail.contains("ApplicationServices")),
            "{startup:?}"
        );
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
