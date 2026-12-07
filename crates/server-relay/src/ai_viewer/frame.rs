//! Image courante d'une session de bureau, reconstituée **côté serveur** à partir du flux que
//! l'agent envoie aux navigateurs : H.264 (Annex B, décodé par OpenH264) ou tuiles JPEG du repli
//! (décodeur Rust pur). Sert les captures rendues à un agent IA (ADR 0022, dépannage visuel).
//!
//! - H.264 : chaque image doit être décodée dans l'ordre (une image delta s'applique à la
//!   précédente). Rien n'est rendu avant la première image clé ; une erreur de décodage ou une
//!   perte d'images ([`FrameStore::reset`]) fait attendre la prochaine image clé, que l'appelant
//!   redemande à l'agent.
//! - Tuiles JPEG : une image clé couvre tout l'écran ; une image delta remplace les tuiles
//!   modifiées dans l'image courante.
//!
//! La capture ([`FrameStore::snapshot`]) est réduite à `max_side` pixels de grand côté (ratio
//! gardé), encodée en PNG, avec son empreinte SHA-256 : l'image elle-même n'est jamais conservée
//! au-delà de la session.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{ImageFormat, RgbImage};
use openh264::decoder::{DecodedYUV, Decoder};
use openh264::formats::YUVSource;
use openh264::nal_units;
use rmm_protocol::desktop::{VideoCodec, VideoFrame, decode_tiles};
use sha2::{Digest, Sha256};

/// Pixels au plus d'une image reconstituée (huit écrans 4K assemblés tiennent dessous) : un en-tête
/// démesuré ne fait pas allouer des gigaoctets au serveur.
pub const MAX_PIXELS: u64 = 80_000_000;

/// Image d'une trame inexploitable.
#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("image trop grande : {0}×{1}")]
    TooLarge(u32, u32),
    #[error("décodage H.264 : {0}")]
    H264(String),
    #[error("tuiles JPEG : {0}")]
    Tiles(String),
    #[error("capture PNG : {0}")]
    Png(String),
}

/// Géométrie de l'image courante : ce qu'un agent IA voit, et ce que l'agent du poste attend en
/// coordonnées d'entrée (pixels de l'image reçue, `DesktopControl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    /// Écran affiché (index de `ScreenInfo`), ou `ALL_SCREENS`.
    pub screen: u8,
}

/// Capture rendue à un agent IA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Image PNG, réduite.
    pub png: Vec<u8>,
    /// Dimensions de la capture.
    pub width: u32,
    pub height: u32,
    /// Image d'origine (coordonnées d'entrée de l'agent du poste).
    pub frame: Geometry,
    /// Empreinte SHA-256 (hexadécimal) de `png`.
    pub sha256: String,
}

/// Dimensions d'une capture réduite à `max_side` pixels de grand côté, ratio gardé.
pub fn scaled(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let side = width.max(height);
    if side <= max_side || side == 0 {
        return (width, height);
    }
    let scale = |value: u32| {
        let scaled =
            (u64::from(value) * u64::from(max_side) + u64::from(side) / 2) / u64::from(side);
        u32::try_from(scaled.max(1)).unwrap_or(1)
    };
    (scale(width), scale(height))
}

fn check_size(width: u32, height: u32) -> Result<(), FrameError> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(FrameError::TooLarge(width, height));
    }
    Ok(())
}

/// Décode une tuile JPEG annoncée `width × height`. Les dimensions de l'en-tête JPEG sont lues et
/// comparées **avant** tout décodage, puis le décodage est borné à ces dimensions : une tuile qui
/// annonce une image démesurée est refusée sans rien allouer (#54).
fn decode_tile(jpeg: &[u8], width: u16, height: u16) -> Result<RgbImage, FrameError> {
    let (w, h) = (u32::from(width), u32::from(height));
    let announced = image::ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg)
        .into_dimensions()
        .map_err(|error| FrameError::Tiles(error.to_string()))?;
    if announced != (w, h) {
        return Err(FrameError::Tiles("tuile aux dimensions inattendues".into()));
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(w);
    limits.max_image_height = Some(h);
    // Trois octets par pixel (RVB), plus une marge pour les tampons du décodeur comptés par `image`.
    limits.max_alloc = Some(
        u64::from(w)
            .saturating_mul(u64::from(h))
            .saturating_mul(3)
            .saturating_add(TILE_ALLOC_MARGIN),
    );
    let mut reader = image::ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|error| FrameError::Tiles(error.to_string()))?;
    // Niveaux de gris : converti en RVB à la taille de la tuile, déjà vérifiée.
    let rgb = decoded.into_rgb8();
    if rgb.dimensions() != (w, h) {
        return Err(FrameError::Tiles("tuile aux dimensions inattendues".into()));
    }
    Ok(rgb)
}

/// Marge d'allocation accordée au décodage d'une tuile, au-delà de son image RVB.
const TILE_ALLOC_MARGIN: u64 = 1024 * 1024;

/// Image courante d'une session de bureau.
#[derive(Default)]
pub struct FrameStore {
    decoder: Option<Decoder>,
    /// Codec et dimensions (en-tête) de la dernière image clé acceptée.
    stream: Option<(VideoCodec, u16, u16)>,
    image: Option<RgbImage>,
    screen: u8,
    awaiting_keyframe: bool,
    /// Images appliquées depuis l'ouverture.
    applied: u64,
}

impl std::fmt::Debug for FrameStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameStore")
            .field("stream", &self.stream)
            .field("geometry", &self.geometry())
            .field("awaiting_keyframe", &self.awaiting_keyframe)
            .field("applied", &self.applied)
            .finish_non_exhaustive()
    }
}

impl FrameStore {
    pub fn new() -> Self {
        Self {
            awaiting_keyframe: true,
            ..Self::default()
        }
    }

    /// Géométrie de l'image courante, s'il y en a une.
    pub fn geometry(&self) -> Option<Geometry> {
        self.image.as_ref().map(|image| Geometry {
            width: image.width(),
            height: image.height(),
            screen: self.screen,
        })
    }

    /// Images appliquées depuis l'ouverture (une capture « après l'action » attend la suivante).
    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// Faut-il une image clé pour repartir ?
    pub fn awaiting_keyframe(&self) -> bool {
        self.awaiting_keyframe
    }

    /// Des images ont été perdues (file pleine) : l'image courante reste, mais la suite du flux
    /// H.264 n'est plus décodable avant la prochaine image clé.
    pub fn reset(&mut self) {
        self.decoder = None;
        self.awaiting_keyframe = true;
    }

    /// Applique une trame vidéo. `Ok(true)` : l'image courante a changé ; `Ok(false)` : trame
    /// ignorée (image delta avant une image clé). Une erreur remet le flux en attente d'une image
    /// clé : l'appelant en redemande une à l'agent.
    pub fn push(&mut self, frame: &VideoFrame) -> Result<bool, FrameError> {
        let header = &frame.header;
        if self.awaiting_keyframe && !header.keyframe {
            return Ok(false);
        }
        let stream = (header.codec, header.width, header.height);
        if header.keyframe && self.stream != Some(stream) {
            // Autre codec, autres dimensions (écran choisi, repli JPEG) : décodeur neuf.
            self.decoder = None;
        }
        let result = match header.codec {
            VideoCodec::H264 => self.push_h264(&frame.body),
            VideoCodec::JpegTiles => {
                self.push_tiles(header.keyframe, header.width, header.height, &frame.body)
            }
        };
        match result {
            Ok(updated) => {
                if header.keyframe {
                    self.stream = Some(stream);
                    self.awaiting_keyframe = false;
                }
                if updated {
                    self.screen = header.screen;
                    self.applied += 1;
                }
                Ok(updated)
            }
            Err(error) => {
                self.reset();
                Err(error)
            }
        }
    }

    fn push_h264(&mut self, body: &[u8]) -> Result<bool, FrameError> {
        let decoder = match &mut self.decoder {
            Some(decoder) => decoder,
            None => self
                .decoder
                .insert(Decoder::new().map_err(|error| FrameError::H264(error.to_string()))?),
        };
        // Unité par unité (SPS, PPS, tranches) : la dernière image produite est l'image courante.
        let mut latest = None;
        for unit in nal_units(body) {
            let Some(yuv) = decoder
                .decode(unit)
                .map_err(|error| FrameError::H264(error.to_string()))?
            else {
                continue;
            };
            latest = Some(to_rgb(&yuv)?);
        }
        match latest {
            Some(image) => {
                self.image = Some(image);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn push_tiles(
        &mut self,
        keyframe: bool,
        width: u16,
        height: u16,
        body: &[u8],
    ) -> Result<bool, FrameError> {
        let (w, h) = (u32::from(width), u32::from(height));
        check_size(w, h)?;
        let tiles = decode_tiles(body, width, height)
            .map_err(|error| FrameError::Tiles(error.to_string()))?;
        let mut canvas = match self.image.take() {
            Some(image) if !keyframe && image.dimensions() == (w, h) => image,
            Some(_) | None if !keyframe => {
                return Err(FrameError::Tiles(
                    "image delta sans image courante de mêmes dimensions".into(),
                ));
            }
            _ => RgbImage::new(w, h),
        };
        for tile in &tiles {
            let decoded = decode_tile(&tile.jpeg, tile.width, tile.height)?;
            image::imageops::replace(&mut canvas, &decoded, i64::from(tile.x), i64::from(tile.y));
        }
        self.image = Some(canvas);
        Ok(true)
    }

    /// Capture de l'image courante, réduite à `max_side` pixels de grand côté ; `None` avant la
    /// première image.
    pub fn snapshot(&self, max_side: u32) -> Result<Option<Snapshot>, FrameError> {
        let Some(image) = &self.image else {
            return Ok(None);
        };
        let frame = Geometry {
            width: image.width(),
            height: image.height(),
            screen: self.screen,
        };
        let (width, height) = scaled(frame.width, frame.height, max_side);
        let resized;
        let shown = if (width, height) == image.dimensions() {
            image
        } else {
            resized = image::imageops::resize(image, width, height, FilterType::Triangle);
            &resized
        };
        let mut png = Vec::new();
        shown
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .map_err(|error| FrameError::Png(error.to_string()))?;
        let sha256 = hex(&Sha256::digest(&png));
        Ok(Some(Snapshot {
            png,
            width,
            height,
            frame,
            sha256,
        }))
    }
}

/// Image YUV décodée → RVB, aux dimensions du décodeur (et non de l'en-tête).
fn to_rgb(yuv: &DecodedYUV<'_>) -> Result<RgbImage, FrameError> {
    let (width, height) = yuv.dimensions();
    let (w, h) = (
        u32::try_from(width).map_err(|_| FrameError::TooLarge(u32::MAX, 0))?,
        u32::try_from(height).map_err(|_| FrameError::TooLarge(0, u32::MAX))?,
    );
    check_size(w, h)?;
    let mut rgb = vec![0u8; width * height * 3];
    yuv.write_rgb8(&mut rgb);
    RgbImage::from_raw(w, h, rgb)
        .ok_or_else(|| FrameError::H264("image décodée incohérente".into()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use openh264::encoder::Encoder;
    use openh264::formats::{RgbSliceU8, YUVBuffer};
    use rmm_desktop::jpeg::JpegTiles;
    use rmm_desktop::pipeline::FrameEncoder;
    use rmm_desktop::pixels::Frame;
    use rmm_protocol::desktop::{ALL_SCREENS, VideoFrameHeader};

    use super::*;

    const W: usize = 320;
    const H: usize = 240;

    /// Image de référence : moitié gauche rouge, moitié droite bleue, et un carré blanc de 40 px en
    /// (`square_x`, 100).
    fn reference_rgb(square_x: usize) -> Vec<u8> {
        let mut rgb = vec![0u8; W * H * 3];
        for y in 0..H {
            for x in 0..W {
                let at = (y * W + x) * 3;
                let pixel = if (square_x..square_x + 40).contains(&x) && (100..140).contains(&y) {
                    [255, 255, 255]
                } else if x < W / 2 {
                    [220, 30, 30]
                } else {
                    [30, 30, 220]
                };
                rgb[at..at + 3].copy_from_slice(&pixel);
            }
        }
        rgb
    }

    fn header(codec: VideoCodec, keyframe: bool, width: u16, height: u16) -> VideoFrameHeader {
        VideoFrameHeader {
            codec,
            keyframe,
            screen: ALL_SCREENS,
            width,
            height,
            timestamp_us: 0,
            input_seq: 0,
        }
    }

    /// Séquence H.264 de référence (Annex B), encodée par OpenH264 : une image clé, puis deux
    /// images delta où le carré blanc se déplace.
    fn h264_sequence() -> Vec<VideoFrame> {
        let mut encoder = Encoder::new().expect("encodeur");
        [20usize, 120, 220]
            .iter()
            .enumerate()
            .map(|(index, square)| {
                let rgb = reference_rgb(*square);
                let yuv = YUVBuffer::from_rgb8_source(RgbSliceU8::new(&rgb, (W, H)));
                let body = encoder.encode(&yuv).expect("encodage").to_vec();
                VideoFrame {
                    header: header(VideoCodec::H264, index == 0, W as u16, H as u16),
                    body,
                }
            })
            .collect()
    }

    fn pixel(store: &FrameStore, x: u32, y: u32) -> [u8; 3] {
        store.image.as_ref().expect("image").get_pixel(x, y).0
    }

    #[track_caller]
    fn near(actual: [u8; 3], expected: [u8; 3]) {
        let close = actual
            .iter()
            .zip(expected)
            .all(|(a, e)| (i16::from(*a) - i16::from(e)).abs() <= 40);
        assert!(close, "pixel {actual:?}, attendu ≈ {expected:?}");
    }

    #[test]
    fn rien_n_est_rendu_avant_la_premiere_image_cle() {
        let frames = h264_sequence();
        let mut store = FrameStore::new();
        assert_eq!(store.snapshot(1568).expect("capture"), None);
        // Image delta seule : ignorée, toujours rien.
        assert!(!store.push(&frames[1]).expect("ignorée"));
        assert_eq!(store.geometry(), None);
        assert!(store.awaiting_keyframe());
    }

    #[test]
    fn la_sequence_h264_de_reference_est_decodee_images_delta_comprises() {
        let frames = h264_sequence();
        assert!(frames[0].body.starts_with(&[0, 0, 0, 1]), "Annex B");
        let mut store = FrameStore::new();
        assert!(store.push(&frames[0]).expect("image clé"));
        assert_eq!(
            store.geometry(),
            Some(Geometry {
                width: 320,
                height: 240,
                screen: ALL_SCREENS
            })
        );
        near(pixel(&store, 10, 10), [220, 30, 30]);
        near(pixel(&store, 300, 10), [30, 30, 220]);
        near(pixel(&store, 40, 120), [255, 255, 255]);
        // Images delta : le carré a bougé, l'ancienne place a repris la couleur du fond.
        assert!(store.push(&frames[1]).expect("delta"));
        assert!(store.push(&frames[2]).expect("delta"));
        assert_eq!(store.applied(), 3);
        near(pixel(&store, 240, 120), [255, 255, 255]);
        near(pixel(&store, 40, 120), [220, 30, 30]);
        near(pixel(&store, 140, 120), [220, 30, 30]);
    }

    #[test]
    fn une_perte_fait_attendre_la_prochaine_image_cle() {
        let frames = h264_sequence();
        let mut store = FrameStore::new();
        store.push(&frames[0]).expect("image clé");
        store.reset();
        assert!(!store.push(&frames[1]).expect("ignorée"));
        // L'image courante reste lisible en attendant.
        assert!(store.snapshot(1568).expect("capture").is_some());
        // Un corps illisible : erreur, et attente d'une image clé.
        let garbage = VideoFrame {
            header: header(VideoCodec::H264, true, 320, 240),
            body: vec![0, 0, 0, 1, 0x65, 0xff, 0x00, 0x13],
        };
        let mut fresh = FrameStore::new();
        if fresh.push(&garbage).is_err() {
            assert!(fresh.awaiting_keyframe());
        }
    }

    fn bgra_frame(width: u32, height: u32, color: [u8; 3]) -> Frame {
        let mut frame = Frame::new(width, height);
        for px in frame.data.as_chunks_mut::<4>().0 {
            // BGRA
            px.copy_from_slice(&[color[2], color[1], color[0], 255]);
        }
        frame
    }

    #[test]
    fn les_tuiles_jpeg_sont_assemblees_dans_l_image_courante() {
        let mut encoder: Box<dyn FrameEncoder> = Box::new(JpegTiles::new());
        let mut frame = bgra_frame(200, 130, [20, 160, 20]);
        let key = encoder
            .encode(&frame, true, 20_000, 30)
            .expect("encodage")
            .expect("image clé");
        let mut store = FrameStore::new();
        // Delta avant toute image clé : ignorée.
        let early = VideoFrame {
            header: header(VideoCodec::JpegTiles, false, 200, 130),
            body: key.data.clone(),
        };
        assert!(!store.push(&early).expect("ignorée"));
        let first = VideoFrame {
            header: header(VideoCodec::JpegTiles, key.keyframe, 200, 130),
            body: key.data,
        };
        assert!(store.push(&first).expect("image clé"));
        near(pixel(&store, 199, 129), [20, 160, 20]);

        // Une zone change : seule sa tuile part, et elle est remplacée dans l'image.
        for y in 70..130 {
            for x in 140..200 {
                let at = y * frame.stride() + x * 4;
                frame.data[at..at + 4].copy_from_slice(&[240, 240, 240, 255]);
            }
        }
        let delta = encoder
            .encode(&frame, false, 20_000, 30)
            .expect("encodage")
            .expect("tuile modifiée");
        assert!(!delta.keyframe);
        let second = VideoFrame {
            header: header(VideoCodec::JpegTiles, false, 200, 130),
            body: delta.data,
        };
        assert!(store.push(&second).expect("delta"));
        near(pixel(&store, 170, 100), [240, 240, 240]);
        near(pixel(&store, 10, 10), [20, 160, 20]);
        assert_eq!(store.applied(), 2);
    }

    #[test]
    fn la_capture_est_reduite_a_1568_px_en_gardant_le_ratio() {
        assert_eq!(scaled(3840, 1080, 1568), (1568, 441));
        assert_eq!(scaled(1920, 1080, 1568), (1568, 882));
        assert_eq!(scaled(1080, 1920, 1568), (882, 1568));
        assert_eq!(scaled(1280, 720, 1568), (1280, 720));
        assert_eq!(scaled(1568, 10, 1568), (1568, 10));

        let mut store = FrameStore::new();
        let mut encoder: Box<dyn FrameEncoder> = Box::new(JpegTiles::new());
        let key = encoder
            .encode(&bgra_frame(400, 100, [200, 10, 10]), true, 20_000, 30)
            .expect("encodage")
            .expect("image");
        store
            .push(&VideoFrame {
                header: header(VideoCodec::JpegTiles, true, 400, 100),
                body: key.data,
            })
            .expect("image clé");
        let shot = store.snapshot(200).expect("capture").expect("image");
        assert_eq!((shot.width, shot.height), (200, 50));
        assert_eq!((shot.frame.width, shot.frame.height), (400, 100));
        assert!(shot.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert_eq!(shot.sha256, hex(&Sha256::digest(&shot.png)));
        assert_eq!(shot.sha256.len(), 64);
        let decoded = image::load_from_memory_with_format(&shot.png, ImageFormat::Png)
            .expect("png")
            .to_rgb8();
        assert_eq!(decoded.dimensions(), (200, 50));
        near(decoded.get_pixel(100, 25).0, [200, 10, 10]);
    }

    /// JPEG de référence `width × height`, en niveaux de gris ou en RVB.
    fn jpeg(width: u32, height: u32, gray: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let image = if gray {
            image::DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
                width,
                height,
                image::Luma([200]),
            ))
        } else {
            image::DynamicImage::ImageRgb8(RgbImage::from_pixel(
                width,
                height,
                image::Rgb([200, 10, 10]),
            ))
        };
        image
            .write_to(&mut Cursor::new(&mut out), ImageFormat::Jpeg)
            .expect("jpeg");
        out
    }

    /// Réécrit les dimensions de l'en-tête SOF d'un JPEG (sans toucher aux données).
    fn with_header_dimensions(mut jpeg: Vec<u8>, width: u16, height: u16) -> Vec<u8> {
        let mut at = 2;
        while at + 9 < jpeg.len() {
            assert_eq!(jpeg[at], 0xFF, "segment JPEG");
            let marker = jpeg[at + 1];
            let len = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
            if (0xC0..=0xC2).contains(&marker) {
                jpeg[at + 5..at + 7].copy_from_slice(&height.to_be_bytes());
                jpeg[at + 7..at + 9].copy_from_slice(&width.to_be_bytes());
                return jpeg;
            }
            at += 2 + len;
        }
        panic!("en-tête SOF introuvable");
    }

    fn tiles_frame(jpeg: Vec<u8>, width: u16, height: u16) -> VideoFrame {
        let tile = rmm_protocol::desktop::JpegTile {
            x: 0,
            y: 0,
            width,
            height,
            jpeg,
        };
        VideoFrame {
            header: header(VideoCodec::JpegTiles, true, width, height),
            body: rmm_protocol::desktop::encode_tiles(&[tile]).expect("tuiles"),
        }
    }

    /// #54 : une tuile 16 × 16 dont le JPEG annonce 20 000 × 20 000 est refusée sur son en-tête,
    /// sans décodage (le décoder allouerait 1,2 Gio).
    #[test]
    fn une_tuile_au_jpeg_demesure_est_refusee_avant_decodage() {
        let forged = with_header_dimensions(jpeg(16, 16, false), 20_000, 20_000);
        assert_eq!(
            image::ImageReader::with_format(Cursor::new(&forged), ImageFormat::Jpeg)
                .into_dimensions()
                .expect("en-tête"),
            (20_000, 20_000)
        );
        let started = std::time::Instant::now();
        let error = decode_tile(&forged, 16, 16).expect_err("refusée");
        assert!(
            matches!(&error, FrameError::Tiles(reason) if reason.contains("dimensions inattendues")),
            "{error:?}"
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        let mut store = FrameStore::new();
        assert!(store.push(&tiles_frame(forged, 16, 16)).is_err());
        assert!(store.awaiting_keyframe());
        // Niveaux de gris aussi.
        let gray = with_header_dimensions(jpeg(16, 16, true), 20_000, 20_000);
        assert!(decode_tile(&gray, 16, 16).is_err());
    }

    /// Une tuile en niveaux de gris aux bonnes dimensions est décodée et convertie en RVB.
    #[test]
    fn une_tuile_en_niveaux_de_gris_est_rendue_en_rvb() {
        let mut store = FrameStore::new();
        assert!(
            store
                .push(&tiles_frame(jpeg(24, 16, true), 24, 16))
                .expect("tuile")
        );
        near(pixel(&store, 10, 10), [200, 200, 200]);
        let rgb = decode_tile(&jpeg(24, 16, false), 24, 16).expect("rvb");
        near(rgb.get_pixel(5, 5).0, [200, 10, 10]);
    }

    #[test]
    fn une_image_demesuree_est_refusee() {
        let mut store = FrameStore::new();
        let huge = VideoFrame {
            header: header(VideoCodec::JpegTiles, true, u16::MAX, u16::MAX),
            body: rmm_protocol::desktop::encode_tiles(&[]).expect("vide"),
        };
        assert!(matches!(store.push(&huge), Err(FrameError::TooLarge(..))));
        assert!(store.awaiting_keyframe());
    }
}
