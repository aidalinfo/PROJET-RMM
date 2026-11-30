//! Source d'images du bureau macOS pour la chaîne de capture commune : écrans en points
//! ([`super::geometry`]), une capture ScreenCaptureKit par écran visible dans la zone, assemblées
//! dans l'image de la zone (un écran, ou tous).

use rmm_desktop::DesktopError;
use rmm_desktop::geometry::{CaptureArea, Screen};
use rmm_desktop::pipeline::{Captured, ScreenSource};
use rmm_desktop::pixels::Frame;
use rmm_protocol::desktop::DesktopKind;

use super::ffi::screen::{CaptureFailure, Pixels, ScreenKit};
use super::geometry::{self, Display, Placement, display_of, placement};

fn capture_error(failure: CaptureFailure) -> DesktopError {
    DesktopError::other("ScreenCaptureKit", failure.to_string())
}

/// Copie `pixels` dans `frame` à la position `at` (peut être négative), en rognant ce qui dépasse.
pub fn blit_at(frame: &mut Frame, pixels: &Pixels, at: Placement) {
    let skip_x = u32::try_from((-at.x).max(0)).unwrap_or(u32::MAX);
    let skip_y = u32::try_from((-at.y).max(0)).unwrap_or(u32::MAX);
    if skip_x >= pixels.width || skip_y >= pixels.height {
        return;
    }
    let (Ok(x), Ok(y)) = (u32::try_from(at.x.max(0)), u32::try_from(at.y.max(0))) else {
        return;
    };
    let stride = pixels.width as usize * 4;
    let start = skip_y as usize * stride + skip_x as usize * 4;
    let Some(source) = pixels.data.get(start..) else {
        return;
    };
    frame.blit(
        x,
        y,
        source,
        stride,
        pixels.width - skip_x,
        pixels.height - skip_y,
    );
}

/// Capture des écrans d'un Mac.
#[derive(Debug)]
pub struct MacSource {
    kit: ScreenKit,
    displays: Vec<Display>,
}

impl MacSource {
    /// Relève les écrans une première fois : un refus de l'autorisation « Enregistrement de
    /// l'écran » apparaît dès ici ([`CaptureFailure::Denied`]).
    pub fn new(mut kit: ScreenKit) -> Result<Self, CaptureFailure> {
        let displays = kit.displays().map_err(CaptureFailure::Other)?;
        kit.refresh()?;
        for found in &displays {
            tracing::info!(
                id = found.id,
                width = found.width,
                height = found.height,
                scale = found.scale,
                main = found.main,
                "écran du Mac (capturé en points)"
            );
        }
        Ok(Self { kit, displays })
    }
}

impl ScreenSource for MacSource {
    fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
        self.displays = self
            .kit
            .displays()
            .map_err(|message| DesktopError::other("CGGetActiveDisplayList", message))?;
        self.kit.refresh().map_err(capture_error)?;
        Ok(geometry::screens(&self.displays))
    }

    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, DesktopError> {
        let screens = geometry::screens(&self.displays);
        let mut captured = false;
        for screen in &screens {
            let Some(at) = placement(&screen.rect, area) else {
                continue;
            };
            let Some(display) = display_of(&self.displays, &screen.name) else {
                continue;
            };
            let pixels = self
                .kit
                .capture(display.id, screen.rect.width, screen.rect.height)
                .map_err(capture_error)?;
            blit_at(frame, &pixels, at);
            captured = true;
        }
        if !captured {
            return Err(DesktopError::other("capture", "aucun écran dans la zone"));
        }
        // Les tuiles inchangées sont écartées par l'encodeur (`JpegTiles`).
        Ok(Captured::New)
    }

    fn desktop(&mut self) -> DesktopKind {
        DesktopKind::Default
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(width: u32, height: u32, value: u8) -> Pixels {
        Pixels {
            width,
            height,
            data: vec![value; (width * height * 4) as usize],
        }
    }

    #[test]
    fn deux_ecrans_sont_assembles_cote_a_cote() {
        let mut frame = Frame::new(6, 2);
        blit_at(&mut frame, &pixels(2, 2, 7), Placement { x: 0, y: 0 });
        blit_at(&mut frame, &pixels(4, 2, 9), Placement { x: 2, y: 0 });
        assert_eq!(&frame.data[0..8], &[7; 8]);
        assert_eq!(&frame.data[8..24], &[9; 16]);
    }

    #[test]
    fn ce_qui_deborde_est_rogne() {
        let mut frame = Frame::new(2, 2);
        // Écran décalé de -1 en x : sa première colonne n'est pas dans la zone.
        let mut image = pixels(3, 2, 0);
        for (index, pixel) in image.data.chunks_mut(4).enumerate() {
            pixel.fill(index as u8);
        }
        blit_at(&mut frame, &image, Placement { x: -1, y: 0 });
        assert_eq!(frame.data[0], 1, "deuxième colonne de l'écran en x = 0");
        assert_eq!(frame.data[4], 2);
        assert_eq!(frame.data[8], 4, "deuxième ligne");
        // Entièrement hors de la zone : rien.
        let mut untouched = Frame::new(2, 2);
        blit_at(&mut untouched, &image, Placement { x: -5, y: 0 });
        assert!(untouched.data.iter().all(|byte| *byte == 0));
    }
}
