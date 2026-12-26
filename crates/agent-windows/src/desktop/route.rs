//! Aiguillage, dans le processus assistant, des contrôles reçus du service. Portable, testé sous
//! Linux : le fil de lecture de l'assistant (`native::helper`, Windows seulement) ne fait
//! qu'appeler [`route`].

use rmm_protocol::desktop::DesktopControl;

/// Fil de l'assistant auquel va un contrôle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Clavier, souris, molette, relâchement : fil des entrées (`SendInput`).
    Input,
    /// Texte à poser dans le presse-papiers du poste.
    Clipboard,
    /// Le reste (image clé, choix d'écran, qualité, `ping`) : chaîne de capture, qui répond
    /// aussitôt quand il le faut (`pong`, voir `Pipeline::handle`).
    Capture,
}

/// Aiguillage d'un contrôle.
pub fn route(control: &DesktopControl) -> Route {
    match control {
        DesktopControl::Key { .. }
        | DesktopControl::PointerMove { .. }
        | DesktopControl::PointerButton { .. }
        | DesktopControl::Wheel { .. }
        | DesktopControl::ReleaseAll => Route::Input,
        DesktopControl::Clipboard { .. } => Route::Clipboard,
        _ => Route::Capture,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU32;
    use std::time::Instant;

    use rmm_desktop::DesktopError;
    use rmm_protocol::desktop::{DesktopKind, VideoCodec};
    use rmm_protocol::relay::{LegRole, RelayFrame};

    use super::*;
    use crate::desktop::geometry::{CaptureArea, Rect, Screen};
    use crate::desktop::pipeline::{
        Captured, Encoded, EncoderInfo, FrameEncoder, Pipeline, ScreenSource,
    };
    use crate::desktop::pixels::Frame;

    /// Un écran, rien ne change jamais.
    struct StillSource;

    impl ScreenSource for StillSource {
        fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
            Ok(vec![Screen {
                index: 0,
                name: "DISPLAY1".into(),
                rect: Rect::new(0, 0, 800, 600),
                primary: true,
            }])
        }

        fn capture(&mut self, _: &CaptureArea, _: &mut Frame) -> Result<Captured, DesktopError> {
            Ok(Captured::Unchanged)
        }

        fn desktop(&mut self) -> DesktopKind {
            DesktopKind::Default
        }
    }

    /// N'encode jamais rien.
    struct NoEncoder;

    impl FrameEncoder for NoEncoder {
        fn info(&self) -> EncoderInfo {
            EncoderInfo {
                codec: VideoCodec::JpegTiles,
                hardware: false,
                name: "aucun".into(),
            }
        }

        fn encode(
            &mut self,
            _: &Frame,
            _: bool,
            _: u32,
            _: u8,
        ) -> Result<Option<Encoded>, DesktopError> {
            Ok(None)
        }
    }

    #[test]
    fn chaque_controle_va_a_son_fil() {
        let inputs = [
            DesktopControl::Key {
                code: "KeyA".into(),
                down: true,
                input_seq: 1,
                num_lock: None,
            },
            DesktopControl::PointerMove {
                x: 1,
                y: 1,
                input_seq: 2,
            },
            DesktopControl::Wheel {
                dx: 0,
                dy: 120,
                input_seq: 3,
            },
            DesktopControl::ReleaseAll,
        ];
        for control in inputs {
            assert_eq!(route(&control), Route::Input, "{control:?}");
        }
        let clipboard = DesktopControl::Clipboard { text: "x".into() };
        assert_eq!(route(&clipboard), Route::Clipboard);
        for control in [
            DesktopControl::RequestKeyframe,
            DesktopControl::SelectScreen { screen: None },
            DesktopControl::Ping { seq: 1 },
        ] {
            assert_eq!(route(&control), Route::Capture, "{control:?}");
        }
    }

    /// Défaut D1 de la recette du lot 4 : un `ping` arrivé par le tube des contrôles doit revenir
    /// en `pong` du même numéro, sans attendre d'image. Même chemin que le fil de lecture puis le
    /// fil de capture de l'assistant : trame du tube, contrôle revérifié, aiguillage, `handle`.
    #[test]
    fn un_ping_recu_par_le_tube_revient_en_pong_sans_image() {
        let encoders: Vec<Box<dyn FrameEncoder>> = vec![Box::new(NoEncoder)];
        let mut pipeline: Pipeline = Pipeline::new(
            Box::new(StillSource),
            encoders,
            Box::new(|| 0),
            Arc::new(AtomicU32::new(0)),
            Instant::now(),
        )
        .expect("chaîne de capture");
        let ping = DesktopControl::Ping { seq: 0xDEAD_BEEF };
        let json = ping.to_json().expect("encodage");
        let frame = RelayFrame::Control(json).encode();

        let Ok(RelayFrame::Control(json)) = RelayFrame::decode(&frame) else {
            panic!("trame de contrôle attendue");
        };
        let parsed = DesktopControl::parse_from(&json, LegRole::Viewer);
        let control = parsed.expect("contrôle");
        assert_eq!(route(&control), Route::Capture);
        let reply = pipeline.handle(&control).expect("réponse immédiate");
        let RelayFrame::Control(json) = reply else {
            panic!("contrôle attendu, reçu {reply:?}");
        };
        assert_eq!(
            DesktopControl::parse_from(&json, LegRole::Agent),
            Ok(DesktopControl::Pong { seq: 0xDEAD_BEEF })
        );
    }
}
