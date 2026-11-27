//! Repli sans encodeur vidéo (Media Foundation absent : Windows N sans le Media Feature Pack, Server
//! Core) : seules les tuiles de 64×64 pixels modifiées depuis l'image précédente sont envoyées, en
//! JPEG (encodeur en Rust pur). Une image clé envoie tout l'écran. Portable, testé sous Linux.

use jpeg_encoder::{ColorType, Encoder};
use rmm_protocol::desktop::{JpegTile, VideoCodec, encode_tiles};

use crate::DesktopError;
use crate::geometry::Rect;
use crate::pipeline::{Encoded, EncoderInfo, FrameEncoder};
use crate::pixels::{Frame, changed_tiles};

/// Côté des tuiles.
pub const TILE: u32 = 64;

/// Qualité JPEG selon le débit visé.
fn quality_for(kbps: u32) -> u8 {
    match kbps {
        0..=1000 => 50,
        1001..=3000 => 65,
        3001..=8000 => 75,
        _ => 85,
    }
}

/// Encodeur de repli par tuiles JPEG.
#[derive(Debug, Default)]
pub struct JpegTiles {
    previous: Option<Frame>,
}

impl JpegTiles {
    pub fn new() -> Self {
        Self::default()
    }
}

fn encode_tile(frame: &Frame, rect: &Rect, quality: u8) -> Result<Vec<u8>, DesktopError> {
    let pixels = frame.crop(rect);
    let width =
        u16::try_from(rect.width).map_err(|_| DesktopError::other("jpeg", "tuile trop large"))?;
    let height =
        u16::try_from(rect.height).map_err(|_| DesktopError::other("jpeg", "tuile trop haute"))?;
    let mut out = Vec::new();
    Encoder::new(&mut out, quality)
        .encode(&pixels, width, height, ColorType::Bgra)
        .map_err(|error| DesktopError::other("jpeg", error.to_string()))?;
    Ok(out)
}

impl<E: From<DesktopError>> FrameEncoder<E> for JpegTiles {
    fn info(&self) -> EncoderInfo {
        EncoderInfo {
            codec: VideoCodec::JpegTiles,
            hardware: false,
            name: "JPEG (tuiles modifiées)".to_owned(),
        }
    }

    fn encode(
        &mut self,
        frame: &Frame,
        keyframe: bool,
        kbps: u32,
        _fps: u8,
    ) -> Result<Option<Encoded>, E> {
        let previous = if keyframe {
            None
        } else {
            self.previous.as_ref()
        };
        let rects = changed_tiles(previous, frame, TILE);
        if rects.is_empty() {
            return Ok(None);
        }
        let quality = quality_for(kbps);
        let mut tiles = Vec::with_capacity(rects.len());
        for rect in &rects {
            tiles.push(JpegTile {
                x: u16::try_from(rect.x).unwrap_or(0),
                y: u16::try_from(rect.y).unwrap_or(0),
                width: u16::try_from(rect.width).unwrap_or(0),
                height: u16::try_from(rect.height).unwrap_or(0),
                jpeg: encode_tile(frame, rect, quality)?,
            });
        }
        let data =
            encode_tiles(&tiles).map_err(|error| DesktopError::other("jpeg", error.to_string()))?;
        let full = previous.is_none();
        self.previous = Some(frame.clone());
        Ok(Some(Encoded {
            data,
            keyframe: full,
        }))
    }
}

#[cfg(test)]
mod tests {
    use rmm_protocol::desktop::decode_tiles;

    use super::*;

    #[test]
    fn une_image_cle_envoie_tout_puis_seulement_ce_qui_change() {
        let mut encoder: Box<dyn FrameEncoder> = Box::new(JpegTiles::new());
        let mut frame = Frame::new(130, 70);
        let first = encoder
            .encode(&frame, false, 4000, 30)
            .expect("encodage")
            .expect("première image");
        assert!(first.keyframe, "sans image précédente, tout l'écran part");
        let tiles = decode_tiles(&first.data, 130, 70).expect("tuiles");
        assert_eq!(tiles.len(), 6);
        assert!(
            tiles
                .iter()
                .all(|t| t.jpeg.starts_with(&[0xFF, 0xD8]) && t.jpeg.ends_with(&[0xFF, 0xD9]))
        );

        assert_eq!(encoder.encode(&frame, false, 4000, 30).expect("rien"), None);

        let at = 66 * frame.stride() + 129 * 4;
        frame.data[at] = 255;
        let delta = encoder
            .encode(&frame, false, 4000, 30)
            .expect("encodage")
            .expect("tuile modifiée");
        assert!(!delta.keyframe);
        let tiles = decode_tiles(&delta.data, 130, 70).expect("tuiles");
        assert_eq!(
            tiles
                .iter()
                .map(|t| (t.x, t.y, t.width, t.height))
                .collect::<Vec<_>>(),
            vec![(128, 64, 2, 6)]
        );

        let key = encoder
            .encode(&frame, true, 4000, 30)
            .expect("encodage")
            .expect("image clé");
        assert!(key.keyframe);
        assert_eq!(decode_tiles(&key.data, 130, 70).expect("tuiles").len(), 6);
        assert_eq!(encoder.info().codec, VideoCodec::JpegTiles);
    }
}
