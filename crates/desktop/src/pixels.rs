//! Images capturées (BGRA 8 bits, lignes contiguës) et leurs conversions : réduction de moitié,
//! conversion en NV12 (YUV 4:2:0, BT.601 plage limitée, l'entrée des encodeurs H.264), zones
//! modifiées entre deux images (repli JPEG). Portable, testé sous Linux.

use crate::geometry::Rect;

/// Image BGRA, `width * 4` octets par ligne.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Frame {
    /// Image noire.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; (width as usize) * (height as usize) * 4],
        }
    }

    /// Redimensionne le tampon (contenu indéfini) ; ne réalloue que si la taille change.
    pub fn resize(&mut self, width: u32, height: u32) {
        if self.width != width || self.height != height {
            *self = Self::new(width, height);
        }
    }

    /// Vrai si tous les pixels sont noirs. Le quatrième octet est ignoré : GDI le laisse à 0, DXGI
    /// le met à 255.
    pub fn is_black(&self) -> bool {
        lit_pixels(&self.data).next().is_none()
    }

    pub fn stride(&self) -> usize {
        self.width as usize * 4
    }

    /// Copie `rows` lignes de `src` (pas `src_stride`) à la position `(x, y)` de l'image, en
    /// rognant ce qui dépasse.
    pub fn blit(&mut self, x: u32, y: u32, src: &[u8], src_stride: usize, width: u32, rows: u32) {
        if x >= self.width || y >= self.height {
            return;
        }
        let width = width.min(self.width - x) as usize;
        let rows = rows.min(self.height - y) as usize;
        let stride = self.stride();
        for row in 0..rows {
            let from = row * src_stride;
            let Some(line) = src.get(from..from + width * 4) else {
                return;
            };
            let to = (y as usize + row) * stride + x as usize * 4;
            self.data[to..to + width * 4].copy_from_slice(line);
        }
    }

    /// Image réduite de moitié (moyenne de chaque carré de 2×2 pixels).
    pub fn half(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let mut out = Self::new(width, height);
        let stride = self.stride();
        for y in 0..height as usize {
            for x in 0..width as usize {
                let sx = (2 * x).min(self.width as usize - 1);
                let sy = (2 * y).min(self.height as usize - 1);
                let sx1 = (sx + 1).min(self.width as usize - 1);
                let sy1 = (sy + 1).min(self.height as usize - 1);
                for c in 0..4 {
                    let p = |xx: usize, yy: usize| u32::from(self.data[yy * stride + xx * 4 + c]);
                    let sum = p(sx, sy) + p(sx1, sy) + p(sx, sy1) + p(sx1, sy1);
                    out.data[(y * width as usize + x) * 4 + c] = ((sum + 2) / 4) as u8;
                }
            }
        }
        out
    }

    /// Partie `rect` de l'image, en BGRA contigu (tuile JPEG).
    pub fn crop(&self, rect: &Rect) -> Vec<u8> {
        let (x, y) = (rect.x.max(0) as usize, rect.y.max(0) as usize);
        let width = (rect.width as usize).min(self.width as usize - x.min(self.width as usize));
        let height = (rect.height as usize).min(self.height as usize - y.min(self.height as usize));
        let stride = self.stride();
        let mut out = Vec::with_capacity(width * height * 4);
        for row in y..y + height {
            let from = row * stride + x * 4;
            out.extend_from_slice(&self.data[from..from + width * 4]);
        }
        out
    }
}

/// Pixels non noirs d'une suite de pixels BGRA (quatrième octet ignoré).
pub fn lit_pixels(bgra: &[u8]) -> impl Iterator<Item = &[u8; 4]> {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] | px[1] | px[2] != 0)
}

/// Convertit une image BGRA de dimensions paires en NV12 : plan Y (`width * height` octets), puis
/// plan UV entrelacé (`width * height / 2` octets). BT.601, plage limitée (16 à 235), l'espace que
/// les encodeurs H.264 et les décodeurs des navigateurs supposent sans autre indication.
pub fn bgra_to_nv12(frame: &Frame, out: &mut Vec<u8>) {
    let (w, h) = (frame.width as usize & !1, frame.height as usize & !1);
    out.clear();
    out.resize(w * h + w * h / 2, 0);
    let stride = frame.stride();
    let (luma, chroma) = out.split_at_mut(w * h);
    for y in 0..h {
        let line = &frame.data[y * stride..y * stride + w * 4];
        for (x, px) in line.as_chunks::<4>().0.iter().enumerate() {
            let (b, g, r) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
            luma[y * w + x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
        }
    }
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let (mut r, mut g, mut b) = (0i32, 0i32, 0i32);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let at = (y + dy) * stride + (x + dx) * 4;
                b += i32::from(frame.data[at]);
                g += i32::from(frame.data[at + 1]);
                r += i32::from(frame.data[at + 2]);
            }
            let (r, g, b) = ((r + 2) / 4, (g + 2) / 4, (b + 2) / 4);
            let at = (y / 2) * w + x;
            chroma[at] = (((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128) as u8;
            chroma[at + 1] = (((112 * r - 94 * g - 18 * b + 128) >> 8) + 128) as u8;
        }
    }
}

/// Carrés de `tile` pixels (les derniers rognés au bord) qui diffèrent entre `previous` et
/// `current` ; tous si `previous` est absent ou d'une autre taille.
pub fn changed_tiles(previous: Option<&Frame>, current: &Frame, tile: u32) -> Vec<Rect> {
    let tile = tile.max(1);
    let same_size =
        previous.is_some_and(|p| p.width == current.width && p.height == current.height);
    let stride = current.stride();
    let mut out = Vec::new();
    for ty in (0..current.height).step_by(tile as usize) {
        for tx in (0..current.width).step_by(tile as usize) {
            let w = tile.min(current.width - tx);
            let h = tile.min(current.height - ty);
            let changed = match previous {
                Some(previous) if same_size => (ty..ty + h).any(|y| {
                    let from = y as usize * stride + tx as usize * 4;
                    let to = from + w as usize * 4;
                    previous.data[from..to] != current.data[from..to]
                }),
                _ => true,
            };
            if changed {
                out.push(Rect::new(tx as i32, ty as i32, w, h));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, bgra: [u8; 4]) -> Frame {
        let mut frame = Frame::new(width, height);
        for px in frame.data.as_chunks_mut::<4>().0.iter_mut() {
            *px = bgra;
        }
        frame
    }

    #[test]
    fn les_couleurs_franches_donnent_les_valeurs_bt601_attendues() {
        let mut out = Vec::new();
        // Blanc : Y 235, U et V neutres ; noir : Y 16.
        bgra_to_nv12(&solid(4, 2, [255, 255, 255, 255]), &mut out);
        assert_eq!(out.len(), 4 * 2 * 3 / 2);
        assert!(out[..8].iter().all(|&y| y == 235));
        assert!(out[8..].iter().all(|&c| c == 128));
        bgra_to_nv12(&solid(2, 2, [0, 0, 0, 255]), &mut out);
        assert_eq!(out, vec![16, 16, 16, 16, 128, 128]);
        // Rouge pur : Y 82, U 90, V 240.
        bgra_to_nv12(&solid(2, 2, [0, 0, 255, 255]), &mut out);
        assert_eq!(out, vec![82, 82, 82, 82, 90, 240]);
    }

    #[test]
    fn une_image_noire_l_est_quel_que_soit_son_quatrieme_octet() {
        assert!(solid(4, 2, [0, 0, 0, 0]).is_black(), "GDI");
        assert!(solid(4, 2, [0, 0, 0, 255]).is_black(), "DXGI");
        for channel in 0..3 {
            let mut frame = solid(4, 2, [0, 0, 0, 255]);
            frame.data[7 * 4 + channel] = 1;
            assert!(!frame.is_black());
            assert_eq!(lit_pixels(&frame.data).count(), 1);
        }
    }

    #[test]
    fn la_copie_rogne_et_la_reduction_moyenne() {
        let mut frame = Frame::new(4, 4);
        let src = vec![9u8; 3 * 4 * 2];
        frame.blit(2, 3, &src, 3 * 4, 3, 2);
        // Seuls les pixels (2,3) et (3,3) sont dans l'image.
        let written: Vec<usize> = frame
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, px)| px[0] == 9)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(written, vec![14, 15]);

        let mut checker = Frame::new(2, 2);
        checker.data[..4].copy_from_slice(&[200, 200, 200, 255]);
        let half = checker.half();
        assert_eq!((half.width, half.height), (1, 1));
        assert_eq!(&half.data, &[50, 50, 50, 64]);
    }

    #[test]
    fn seules_les_tuiles_modifiees_sont_retenues() {
        let before = solid(100, 70, [1, 2, 3, 255]);
        let mut after = before.clone();
        assert_eq!(changed_tiles(Some(&before), &after, 64), vec![]);
        // Un pixel change dans la tuile en bas à droite (rognée : 36×6).
        let at = (66 * after.stride()) + 70 * 4;
        after.data[at] = 0;
        assert_eq!(
            changed_tiles(Some(&before), &after, 64),
            vec![Rect::new(64, 64, 36, 6)]
        );
        assert_eq!(changed_tiles(None, &after, 64).len(), 4);
        assert_eq!(changed_tiles(Some(&Frame::new(1, 1)), &after, 64).len(), 4);
        assert_eq!(after.crop(&Rect::new(64, 64, 36, 6)).len(), 36 * 6 * 4);
    }
}
