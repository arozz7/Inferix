use std::io::Cursor;
use std::sync::Mutex;

use anyhow::Result;
use base64::Engine;
use image::{DynamicImage, GrayImage, ImageFormat, Luma, Rgb, RgbImage};
use serde_json::{json, Value};

use super::images::{prepare, Rejected};
use super::tileable::{band, blend, cover, even_light, make, roll, spot, Painter};
use crate::config::{MediaConfig, MediaModel};

fn numbered(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| Rgb([x as u8, y as u8, 0]))
}

#[test]
fn rolling_moves_pixels_round_the_edges() {
    let rolled = roll(&numbered(8, 6), 3, 2);
    assert_eq!(rolled.get_pixel(3, 2).0, [0, 0, 0]);
    assert_eq!(rolled.get_pixel(0, 0).0, [5, 4, 0]);
}

#[test]
fn an_upright_band_covers_the_middle_column_and_not_the_edges() {
    let mask = band(128, 64, true);
    assert_eq!(mask.get_pixel(64, 0).0, [255]);
    assert_eq!(mask.get_pixel(64, 63).0, [255]);
    assert_eq!(mask.get_pixel(0, 32).0, [0]);
}

#[test]
fn a_level_band_covers_the_middle_row() {
    let mask = band(128, 64, false);
    assert_eq!(mask.get_pixel(0, 32).0, [255]);
    assert_eq!(mask.get_pixel(64, 0).0, [0]);
}

#[test]
fn the_spot_covers_the_centre_only() {
    let mask = spot(128, 128);
    assert_eq!(mask.get_pixel(64, 64).0, [255]);
    assert_eq!(mask.get_pixel(64, 4).0, [0]);
}

#[test]
fn blending_follows_the_mask() {
    let under = RgbImage::from_pixel(2, 1, Rgb([10, 10, 10]));
    let over = RgbImage::from_pixel(2, 1, Rgb([250, 250, 250]));
    let mask = GrayImage::from_fn(2, 1, |x, _| Luma([if x == 0 { 0 } else { 255 }]));
    let out = blend(&under, &over, &mask);
    assert_eq!(out.get_pixel(0, 0).0, [10, 10, 10]);
    assert_eq!(out.get_pixel(1, 0).0, [250, 250, 250]);
}

#[test]
fn evening_the_light_flattens_a_brightness_slope() {
    let slope = RgbImage::from_fn(256, 256, |x, _| Rgb([60 + (x / 2) as u8; 3]));
    let even = even_light(&slope);
    let spread = |p: &RgbImage| p.get_pixel(208, 128).0[0].abs_diff(p.get_pixel(48, 128).0[0]);
    assert!(spread(&even) < spread(&slope) / 2);
}

#[test]
fn what_is_under_the_mask_is_replaced_by_texture_from_elsewhere() {
    let mask = band(128, 128, true);
    let marked = RgbImage::from_fn(128, 128, |x, y| {
        if mask.get_pixel(x, y).0[0] > 12 {
            Rgb([255, 0, 255])
        } else {
            Rgb([40, 160, 40])
        }
    });
    let covered = cover(&marked, &mask);
    assert_eq!(covered.get_pixel(64, 64).0, [40, 160, 40]);
}

/// Answers every request with a plain picture and remembers what was asked.
#[derive(Default)]
struct Fake {
    inpaints: Mutex<Vec<Value>>,
}

fn reply(width: u32, height: u32) -> Value {
    let picture = DynamicImage::from(RgbImage::from_pixel(width, height, Rgb([90, 120, 60])));
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).unwrap();
    let encoded = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    json!({"data": [{"b64_json": encoded}]})
}

impl Painter for Fake {
    async fn generate(&self, _body: &Value) -> Result<Value> {
        Ok(reply(128, 96))
    }

    async fn inpaint(&self, body: &Value) -> Result<Value> {
        self.inpaints.lock().unwrap().push(body.clone());
        Ok(reply(128, 96))
    }
}

#[tokio::test]
async fn a_texture_is_repaired_three_times_with_the_prompt_of_the_request() {
    let painter = Fake::default();
    let answer = make(&painter, &json!({"prompt": "grass<tag>"}))
        .await
        .unwrap();

    let asked = painter.inpaints.lock().unwrap();
    assert_eq!(asked.len(), 3);
    for body in asked.iter() {
        assert_eq!(body["prompt"], "grass<tag>");
        assert_eq!(body["denoising_strength"], 1.0);
        assert_eq!((&body["width"], &body["height"]), (&json!(128), &json!(96)));
        assert_eq!(body["extra_images"], body["init_images"]);
        assert!(body["mask"].is_string());
    }
    assert!(answer["data"][0]["b64_json"].is_string());
}

fn request(extra: Value) -> Result<bool, Rejected> {
    let media = MediaConfig {
        sd_server_path: Some("sd-server".into()),
        models: vec![MediaModel {
            name: "klein".into(),
            ..MediaModel::default()
        }],
        background: crate::config::BackgroundConfig {
            python: Some("python".into()),
            model: Some("model.onnx".into()),
            ..Default::default()
        },
        ..MediaConfig::default()
    };
    let mut body = json!({"prompt": "grass"});
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    prepare(body.to_string().as_bytes(), &media, 7).map(|job| job.tileable)
}

#[test]
fn a_request_is_tileable_only_if_it_says_so() {
    assert_eq!(request(json!({})), Ok(false));
    assert_eq!(request(json!({"tileable": true})), Ok(true));
}

#[test]
fn a_tileable_picture_cannot_be_transparent() {
    let refused = request(json!({"tileable": true, "background": "transparent"}));
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("transparent")));
}

#[test]
fn textures_are_made_one_at_a_time() {
    let refused = request(json!({"tileable": true, "n": 2}));
    assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("`n`")));
}

#[test]
fn a_tileable_size_must_suit_the_model() {
    for size in ["520x512", "128x128"] {
        let refused = request(json!({"tileable": true, "size": size}));
        assert!(matches!(refused, Err(Rejected::Invalid(m)) if m.contains("`size`")));
    }
}
