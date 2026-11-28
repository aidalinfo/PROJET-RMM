//! Tests **réels** du bureau X11, contre un vrai serveur X (Xvfb) : ignorés par défaut (les runners
//! de `seve test` n'ont pas de serveur X), lancés par l'étape `test-x11` de
//! `build/agent-linux/Dockerfile` (`cargo test -p rmm-agent-linux --test x11 -- --ignored`, avec
//! `DISPLAY` posé). Sans `DISPLAY`, ils échouent : jamais de succès à vide.

// Crate de test : `allow-expect-in-tests` (clippy.toml) ne couvre pas ses fonctions utilitaires.
#![allow(clippy::expect_used)]
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use rmm_agent_linux::desktop::helper::run_helper;
use rmm_agent_linux::desktop::input::InputAction;
use rmm_agent_linux::desktop::x11::{Display, X11Source};
use rmm_desktop::framing::{read_frame, write_frame};
use rmm_desktop::geometry::capture_area;
use rmm_desktop::pipeline::ScreenSource;
use rmm_desktop::pixels::Frame;
use rmm_protocol::desktop::{DesktopControl, HelperStartup, VideoCodec, VideoFrame};
use rmm_protocol::relay::RelayFrame;

fn display() -> Display {
    assert!(
        std::env::var_os("DISPLAY").is_some(),
        "DISPLAY requis : ce test se lance avec un serveur X (étape test-x11)"
    );
    Display::connect().expect("connexion au serveur X")
}

#[test]
#[ignore = "serveur X requis (étape test-x11 de build/agent-linux/Dockerfile)"]
fn la_capture_lit_l_ecran_et_xtest_deplace_le_pointeur() {
    let display = display();
    let screens = display.screens().expect("écrans");
    assert!(!screens.is_empty());
    assert!(screens.iter().any(|screen| screen.primary));
    let area = capture_area(&screens, Some(0)).expect("zone");
    let (width, height) = area.encoded_size();
    let mut frame = Frame::new(width, height);
    display
        .grab(area.rect.x, area.rect.y, &mut frame)
        .expect("capture");
    assert_eq!(frame.data.len(), (width * height * 4) as usize);

    assert!(display.has_xtest(), "extension XTEST attendue");
    display
        .inject(&[InputAction::Move { x: 123, y: 45 }])
        .expect("déplacement");
    assert_eq!(display.pointer().expect("pointeur"), (123, 45));
    display
        .inject(&[
            InputAction::Button {
                button: 1,
                down: true,
            },
            InputAction::Button {
                button: 1,
                down: false,
            },
            InputAction::Key {
                keycode: 38,
                down: true,
            },
            InputAction::Key {
                keycode: 38,
                down: false,
            },
        ])
        .expect("clic et touche acceptés par le serveur");

    // Deux captures d'un écran immobile : la seconde est « inchangée ».
    let mut source = X11Source::new(display);
    let mut first = Frame::new(width, height);
    source.capture(&area, &mut first).expect("capture");
    let mut second = Frame::new(width, height);
    assert_eq!(
        source.capture(&area, &mut second).expect("capture"),
        rmm_desktop::pipeline::Captured::Unchanged
    );
}

#[test]
#[ignore = "serveur X requis (étape test-x11 de build/agent-linux/Dockerfile)"]
fn l_assistant_envoie_ses_ecrans_puis_une_image_cle_en_tuiles_jpeg() {
    assert!(std::env::var_os("DISPLAY").is_some(), "DISPLAY requis");
    let (controls_read, mut controls_write) = std::io::pipe().expect("tube des contrôles");
    let (mut images_read, images_write) = std::io::pipe().expect("tube des images");
    let helper = std::thread::spawn(move || run_helper(controls_read, images_write));

    // Première trame : le compte rendu de démarrage.
    let startup = read_frame(&mut images_read)
        .expect("lecture")
        .expect("compte rendu de démarrage");
    assert_eq!(HelperStartup::parse(&startup), Some(HelperStartup::Ready));

    let keyframe =
        RelayFrame::Control(DesktopControl::RequestKeyframe.to_json().expect("encodage")).encode();
    write_frame(&mut controls_write, &keyframe).expect("demande d'image clé");
    controls_write.flush().expect("envoi");

    let deadline = Instant::now() + Duration::from_secs(20);
    let (mut screens, mut encoder, mut image) = (false, false, None);
    while Instant::now() < deadline && !(screens && encoder && image.is_some()) {
        let bytes = read_frame(&mut images_read)
            .expect("lecture")
            .expect("assistant arrêté trop tôt");
        match RelayFrame::decode(&bytes).expect("trame") {
            RelayFrame::Control(json) => match serde_json::from_slice(&json) {
                Ok(DesktopControl::Screens { screens: list, .. }) => screens = !list.is_empty(),
                Ok(DesktopControl::Encoder { codec, .. }) => {
                    assert_eq!(codec, VideoCodec::JpegTiles);
                    encoder = true;
                }
                _ => {}
            },
            RelayFrame::Data(data) => {
                let video = VideoFrame::decode(&data).expect("image");
                if video.header.keyframe {
                    image = Some(video);
                }
            }
            RelayFrame::Close(reason) => panic!("fermeture inattendue : {reason}"),
        }
    }
    assert!(screens, "écrans annoncés");
    assert!(encoder, "encodeur annoncé");
    let image = image.expect("image clé reçue");
    assert_eq!(image.header.codec, VideoCodec::JpegTiles);
    assert!(image.header.width > 0 && image.header.height > 0);

    // Entrée fermée : l'assistant s'arrête proprement.
    drop(controls_write);
    let mut rest = Vec::new();
    if let Err(error) = images_read.read_to_end(&mut rest) {
        panic!("lecture de la fin : {error}");
    }
    helper
        .join()
        .expect("fil de l'assistant")
        .expect("assistant terminé sans erreur");
}
