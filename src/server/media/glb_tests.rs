use serde_json::{json, Value};

use super::glb::stand;

const BINARY: &[u8] = b"\x04\x00\x00\x00BIN\0\x01\x02\x03\x04";

/// A .glb whose one mesh fills the box from `low` to `high`.
fn glb(low: [f64; 3], high: [f64; 3]) -> Vec<u8> {
    let document = json!({
        "asset": {"version": "2.0", "extras": {"seed": 7, "generated": "then", "build": "then"}},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "accessors": [{"min": low, "max": high}],
    });
    let mut text = serde_json::to_vec(&document).unwrap();
    text.resize(text.len().next_multiple_of(4), b' ');
    let total = (20 + text.len() + BINARY.len()) as u32;
    let mut out = b"glTF".to_vec();
    for word in [2, total, text.len() as u32, 0x4E4F_534A] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend_from_slice(&text);
    out.extend_from_slice(BINARY);
    out
}

fn document(glb: &[u8]) -> Value {
    let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + length]).unwrap()
}

fn numbers(value: &Value) -> Vec<f64> {
    let values = value.as_array().unwrap();
    values.iter().map(|v| v.as_f64().unwrap()).collect()
}

#[test]
fn the_model_is_scaled_to_the_height_and_stood_on_the_origin() {
    let placed = stand(&glb([-1.0, -0.25, 0.0], [3.0, 0.25, 2.0]), 2.0).unwrap();
    let document = document(&placed);

    assert_eq!(document["scenes"][0]["nodes"], json!([1]));
    let root = &document["nodes"][1];
    assert_eq!(root["children"], json!([0]));
    assert_eq!(numbers(&root["scale"]), [4.0, 4.0, 4.0]);
    assert_eq!(numbers(&root["translation"]), [-4.0, 1.0, -4.0]);
}

#[test]
fn the_length_in_the_header_is_right_and_the_data_is_untouched() {
    let placed = stand(&glb([0.0; 3], [1.0; 3]), 1.0).unwrap();

    let total = u32::from_le_bytes(placed[8..12].try_into().unwrap());
    assert_eq!(total as usize, placed.len());
    assert!(placed.ends_with(BINARY));
}

#[test]
fn times_are_taken_out_and_the_seed_stays() {
    let placed = stand(&glb([0.0; 3], [1.0; 3]), 1.0).unwrap();

    assert_eq!(document(&placed)["asset"]["extras"], json!({"seed": 7}));
}

#[test]
fn a_flat_model_and_a_file_that_is_no_glb_are_refused() {
    assert!(stand(&glb([0.0; 3], [1.0, 0.0, 1.0]), 1.0).is_err());
    assert!(stand(b"glTF", 1.0).is_err());
    assert!(stand(b"not a model at all, just text", 1.0).is_err());
}
