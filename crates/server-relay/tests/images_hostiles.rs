//! Images du bureau reçues par le spectateur IA, sous mutations (#73) : H.264 et tuiles JPEG d'un
//! agent qui n'est pas de confiance.

#![allow(clippy::expect_used)]

#[path = "../../protocol/tests/fuzz/mod.rs"]
mod fuzz;

use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};
use openh264::encoder::Encoder;
use openh264::formats::{RgbSliceU8, YUVBuffer};
use rmm_protocol::desktop::{JpegTile, VideoCodec, VideoFrame, VideoFrameHeader, encode_tiles};
use rmm_server_relay::ai_viewer::frame::{FrameStore, MAX_PIXELS};

const WIDTH: u16 = 64;
const HEIGHT: u16 = 48;

fn frame(codec: VideoCodec, keyframe: bool, body: Vec<u8>) -> VideoFrame {
    VideoFrame {
        header: VideoFrameHeader {
            codec,
            keyframe,
            screen: 0,
            width: WIDTH,
            height: HEIGHT,
            timestamp_us: 0,
            input_seq: 0,
        },
        body,
    }
}

/// Une image clé H.264 et une image delta, encodées par OpenH264.
fn h264() -> Vec<VideoFrame> {
    let (width, height) = (usize::from(WIDTH), usize::from(HEIGHT));
    let mut encoder = Encoder::new().expect("encodeur");
    [40u8, 200]
        .iter()
        .enumerate()
        .map(|(index, level)| {
            let rgb = vec![*level; width * height * 3];
            let yuv = YUVBuffer::from_rgb8_source(RgbSliceU8::new(&rgb, (width, height)));
            let body = encoder.encode(&yuv).expect("encodage").to_vec();
            frame(VideoCodec::H264, index == 0, body)
        })
        .collect()
}

/// Une tuile JPEG qui couvre toute l'image.
fn tiles() -> VideoFrame {
    let (width, height) = (u32::from(WIDTH), u32::from(HEIGHT));
    let mut jpeg = Vec::new();
    RgbImage::from_pixel(width, height, Rgb([200, 10, 10]))
        .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
        .expect("jpeg");
    let tile = JpegTile {
        x: 0,
        y: 0,
        width: WIDTH,
        height: HEIGHT,
        jpeg,
    };
    frame(
        VideoCodec::JpegTiles,
        true,
        encode_tiles(&[tile]).expect("tuile"),
    )
}

/// Une image altérée ne fait ni paniquer ni garder une image hors bornes, et une image clé saine
/// suffit à repartir après n'importe quel refus.
#[test]
fn les_images_supportent_les_mutations() {
    let healthy = h264().swap_remove(0);
    let mut corpus: Vec<Vec<u8>> = h264().iter().map(VideoFrame::encode).collect();
    corpus.push(tiles().encode());
    let mut store = FrameStore::new();
    let summary = fuzz::run("images du bureau", 1_000, &corpus, |input| {
        let Ok(mut frame) = VideoFrame::decode(input) else {
            return false;
        };
        // Petites images : la passe reste courte.
        frame.header.width = frame.header.width.min(1_024);
        frame.header.height = frame.header.height.min(1_024);
        let result = store.push(&frame);
        if let Some(geometry) = store.geometry() {
            assert!(u64::from(geometry.width) * u64::from(geometry.height) <= MAX_PIXELS);
        }
        if result.is_err() {
            assert!(store.awaiting_keyframe());
            assert!(store.push(&healthy).expect("image clé saine"));
            assert!(!store.awaiting_keyframe());
        }
        result.is_ok_and(|updated| updated)
    });
    assert!(summary.accepted > 0 && summary.accepted < summary.executions);
}
