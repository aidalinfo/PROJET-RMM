//! Images de l'écran du téléphone, de `MediaProjection` à la chaîne de capture de `rmm-desktop`.
//!
//! Côté Java, un `ImageReader` en `RGBA_8888` reçoit l'écran (en demi-définition) ; chaque image est
//! passée par JNI dans un **tampon direct** (`ByteBuffer.allocateDirect`, plan 0 de l'`Image`), sans
//! copie Java. Ici, [`FrameSlot::push_rgba`] la recopie dans un tampon partagé où **la dernière image
//! gagne**, en permutant rouge et bleu (la chaîne de capture travaille en BGRA) et en retirant le
//! remplissage de fin de ligne d'`ImageReader` (`rowStride` ≥ largeur × 4).
//!
//! [`SlotSource`] présente ce tampon à [`rmm_desktop::pipeline::Pipeline`] comme un écran unique :
//! même encodeur (tuiles JPEG), même cadence adaptative et mêmes mesures que sur les autres systèmes.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use rmm_desktop::DesktopError;
use rmm_desktop::geometry::{CaptureArea, Rect, Screen, number_screens};
use rmm_desktop::pipeline::{Captured, ScreenSource};
use rmm_desktop::pixels::Frame;
use rmm_protocol::desktop::DesktopKind;

/// Plus grand côté d'image accepté (garde-fou contre une taille aberrante venue du pont).
pub const MAX_SIDE: u32 = 8192;

/// Image refusée par [`FrameSlot::push_rgba`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    #[error("dimensions d'image invalides : {0}×{1}")]
    BadSize(u32, u32),
    #[error("largeur de ligne {stride} inférieure à {needed} octets")]
    BadStride { stride: usize, needed: usize },
    #[error("tampon de {got} octets, {needed} attendus")]
    Truncated { got: usize, needed: usize },
}

#[derive(Debug, Default)]
struct Slot {
    width: u32,
    height: u32,
    /// BGRA, lignes contiguës (`width * 4` octets) ; vide tant qu'aucune image n'est arrivée.
    data: Vec<u8>,
    /// Numéro de la dernière image reçue (0 : aucune).
    seq: u64,
}

/// Dernière image de l'écran, partagée entre le pont JNI et la chaîne de capture.
#[derive(Debug, Default)]
pub struct FrameSlot {
    inner: Mutex<Slot>,
}

impl FrameSlot {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Taille de l'image capturée (annoncée au démarrage de la capture, puis celle des images).
    pub fn size(&self) -> (u32, u32) {
        let slot = self.lock();
        (slot.width, slot.height)
    }

    /// Nouvelle capture (ou rotation) : taille annoncée, image précédente oubliée.
    pub fn reset(&self, width: u32, height: u32) {
        let mut slot = self.lock();
        slot.width = width.min(MAX_SIDE);
        slot.height = height.min(MAX_SIDE);
        slot.data.clear();
        slot.seq = 0;
    }

    /// Recopie une image RGBA (`row_stride` octets par ligne) en BGRA contigu.
    pub fn push_rgba(
        &self,
        source: &[u8],
        width: u32,
        height: u32,
        row_stride: usize,
    ) -> Result<(), FrameError> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(FrameError::BadSize(width, height));
        }
        let row = width as usize * 4;
        if row_stride < row {
            return Err(FrameError::BadStride {
                stride: row_stride,
                needed: row,
            });
        }
        let needed = row_stride * (height as usize - 1) + row;
        if source.len() < needed {
            return Err(FrameError::Truncated {
                got: source.len(),
                needed,
            });
        }
        let mut slot = self.lock();
        slot.width = width;
        slot.height = height;
        slot.data.resize(row * height as usize, 0);
        for (y, out) in slot.data.chunks_exact_mut(row).enumerate() {
            let line = &source[y * row_stride..y * row_stride + row];
            let (out_pixels, _) = out.as_chunks_mut::<4>();
            let (in_pixels, _) = line.as_chunks::<4>();
            for (dst, &[r, g, b, a]) in out_pixels.iter_mut().zip(in_pixels) {
                *dst = [b, g, r, a];
            }
        }
        slot.seq = slot.seq.wrapping_add(1).max(1);
        Ok(())
    }

    /// Copie l'image dans `frame` (déjà dimensionnée, au plus la taille de l'image) si elle a changé
    /// depuis `seen`.
    fn copy_into(&self, frame: &mut Frame, seen: &mut u64) -> Captured {
        let slot = self.lock();
        if slot.data.is_empty() || slot.seq == *seen {
            return Captured::Unchanged;
        }
        let row = slot.width as usize * 4;
        let out_row = (frame.width.min(slot.width)) as usize * 4;
        let rows = frame.height.min(slot.height) as usize;
        let stride = frame.width as usize * 4;
        for y in 0..rows {
            frame.data[y * stride..y * stride + out_row]
                .copy_from_slice(&slot.data[y * row..y * row + out_row]);
        }
        *seen = slot.seq;
        Captured::New
    }
}

/// L'écran du téléphone vu par la chaîne de capture.
#[derive(Debug)]
pub struct SlotSource {
    slot: Arc<FrameSlot>,
    seen: u64,
}

impl SlotSource {
    pub fn new(slot: Arc<FrameSlot>) -> Self {
        Self { slot, seen: 0 }
    }
}

impl ScreenSource for SlotSource {
    fn screens(&mut self) -> Result<Vec<Screen>, DesktopError> {
        let (width, height) = self.slot.size();
        if width == 0 || height == 0 {
            return Ok(Vec::new());
        }
        Ok(number_screens(vec![Screen {
            index: 0,
            name: "Écran du téléphone".to_owned(),
            rect: Rect::new(0, 0, width, height),
            primary: true,
        }]))
    }

    fn capture(&mut self, area: &CaptureArea, frame: &mut Frame) -> Result<Captured, DesktopError> {
        let (width, height) = self.slot.size();
        if width != area.rect.width || height != area.rect.height {
            // Rotation : la chaîne relit les écrans et repart sur une image clé.
            return Err(DesktopError::other("capture", "taille de l'écran changée"));
        }
        Ok(self.slot.copy_into(frame, &mut self.seen))
    }

    fn desktop(&mut self) -> DesktopKind {
        DesktopKind::Default
    }
}

/// Temps CPU du processus (`utime + stime`, en tics d'horloge) lu dans `/proc/self/stat`.
pub fn parse_proc_stat(text: &str) -> Option<u64> {
    // Le nom du processus (2e champ) est entre parenthèses et peut contenir des espaces.
    let after = &text[text.rfind(')')? + 1..];
    let mut fields = after.split_whitespace();
    // Après la parenthèse : champ 3 (état) … champs 14 (utime) et 15 (stime).
    let utime: u64 = fields.nth(11)?.parse().ok()?;
    let stime: u64 = fields.next()?.parse().ok()?;
    Some(utime + stime)
}

/// Tics d'horloge par seconde (`CLK_TCK`), 100 sur Linux et Android.
const CLOCK_TICKS: u64 = 100;

/// Charge CPU du processus en pour mille d'un cœur, depuis l'appel précédent.
pub fn cpu_meter() -> Box<dyn FnMut() -> u32 + Send> {
    let mut previous: Option<(Instant, u64)> = None;
    Box::new(move || {
        let Some(ticks) = std::fs::read_to_string("/proc/self/stat")
            .ok()
            .as_deref()
            .and_then(parse_proc_stat)
        else {
            return 0;
        };
        let now = Instant::now();
        let permille = match previous {
            Some((at, before)) => {
                let elapsed_ms = now.duration_since(at).as_millis().max(1) as u64;
                let busy_ms = ticks.saturating_sub(before) * 1000 / CLOCK_TICKS;
                u32::try_from(busy_ms * 1000 / elapsed_ms).unwrap_or(u32::MAX)
            }
            None => 0,
        };
        previous = Some((now, ticks));
        permille
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmm_desktop::geometry::capture_area;

    /// Image RGBA 3×2 avec 4 octets de remplissage par ligne.
    fn rgba_with_padding() -> (Vec<u8>, usize) {
        let stride = 3 * 4 + 4;
        let mut data = vec![0xEE; stride * 2];
        for y in 0..2 {
            for x in 0..3 {
                let at = y * stride + x * 4;
                data[at..at + 4].copy_from_slice(&[10 * (x as u8 + 1), y as u8, 200, 255]);
            }
        }
        (data, stride)
    }

    #[test]
    fn rgba_devient_bgra_sans_le_remplissage() {
        let slot = FrameSlot::new();
        let (data, stride) = rgba_with_padding();
        slot.push_rgba(&data, 3, 2, stride).expect("image");
        assert_eq!(slot.size(), (3, 2));
        let mut frame = Frame::new(3, 2);
        let mut seen = 0;
        assert_eq!(slot.copy_into(&mut frame, &mut seen), Captured::New);
        // Pixel (1, 1) : R=20, G=1, B=200 → B, G, R, A.
        assert_eq!(
            &frame.data[(3 + 1) * 4..(3 + 1) * 4 + 4],
            &[200, 1, 20, 255]
        );
        assert!(!frame.data.contains(&0xEE), "remplissage recopié");
        assert_eq!(slot.copy_into(&mut frame, &mut seen), Captured::Unchanged);
    }

    #[test]
    fn les_tampons_incoherents_sont_refuses() {
        let slot = FrameSlot::new();
        assert_eq!(slot.push_rgba(&[], 0, 2, 0), Err(FrameError::BadSize(0, 2)));
        assert_eq!(
            slot.push_rgba(&[0; 64], 4, 1, 8),
            Err(FrameError::BadStride {
                stride: 8,
                needed: 16
            })
        );
        assert_eq!(
            slot.push_rgba(&[0; 19], 2, 2, 12),
            Err(FrameError::Truncated {
                got: 19,
                needed: 20
            })
        );
        assert_eq!(slot.size(), (0, 0), "rien n'a été pris");
    }

    #[test]
    fn la_source_suit_la_taille_et_signale_une_rotation() {
        let slot = Arc::new(FrameSlot::new());
        let mut source = SlotSource::new(Arc::clone(&slot));
        assert!(
            source.screens().expect("écrans").is_empty(),
            "pas encore de capture"
        );
        slot.reset(540, 1200);
        let screens = source.screens().expect("écrans");
        assert_eq!(screens.len(), 1);
        assert!(screens[0].primary);
        let area = capture_area(&screens, Some(0)).expect("zone");
        assert_eq!(area.scale, 1);
        let mut frame = Frame::new(540, 1200);
        // Aucune image encore : rien de neuf (l'image noire part en image clé).
        assert_eq!(source.capture(&area, &mut frame), Ok(Captured::Unchanged));
        let image = vec![7u8; 540 * 4 * 1200];
        slot.push_rgba(&image, 540, 1200, 540 * 4).expect("image");
        assert_eq!(source.capture(&area, &mut frame), Ok(Captured::New));
        // Rotation : nouvelle taille, la zone en cours n'est plus valable.
        slot.push_rgba(&image, 1200, 540, 1200 * 4)
            .expect("image tournée");
        assert!(source.capture(&area, &mut frame).is_err());
        assert_eq!(source.desktop(), DesktopKind::Default);
    }

    #[test]
    fn une_taille_impaire_est_rognee_par_la_chaine() {
        let slot = Arc::new(FrameSlot::new());
        let mut source = SlotSource::new(Arc::clone(&slot));
        let image = vec![1u8; 5 * 4 * 3];
        slot.push_rgba(&image, 5, 3, 20).expect("image");
        let screens = source.screens().expect("écrans");
        let area = capture_area(&screens, Some(0)).expect("zone");
        let (width, height) = area.encoded_size();
        assert_eq!((width, height), (4, 2));
        let mut frame = Frame::new(width, height);
        assert_eq!(source.capture(&area, &mut frame), Ok(Captured::New));
    }

    #[test]
    fn le_temps_cpu_se_lit_dans_proc_stat() {
        let line = "1234 (rmm agent (x)) S 1 2 3 4 5 6 7 8 9 10 250 50 0 0 20 0 1 0";
        assert_eq!(parse_proc_stat(line), Some(300));
        assert_eq!(parse_proc_stat("pas de parenthèse"), None);
        assert_eq!(parse_proc_stat("1 (x) S 1 2"), None);
    }
}
