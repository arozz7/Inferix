use base64::Engine;

use super::png_clean::{clean_base64, strip_png_metadata};

const SECRET: &str = "J:/PrivateTools/models/secret.gguf";

/// A 2x2 PNG made by the `image` crate, with no metadata.
fn plain_png() -> Vec<u8> {
    let picture =
        image::RgbImage::from_fn(2, 2, |x, y| image::Rgb([x as u8 * 90, y as u8 * 90, 7]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(picture)
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("encode");
    out.into_inner()
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out
}

/// `png` with extra chunks put in front of its last chunk (`IEND`).
fn with_chunks(png: &[u8], extra: &[Vec<u8>]) -> Vec<u8> {
    let end = png.len() - 12;
    let mut out = png[..end].to_vec();
    for piece in extra {
        out.extend_from_slice(piece);
    }
    out.extend_from_slice(&png[end..]);
    out
}

fn leaky_png() -> Vec<u8> {
    with_chunks(
        &plain_png(),
        &[
            chunk(b"tEXt", format!("parameters\0{SECRET}").as_bytes()),
            chunk(
                b"iTXt",
                format!("dgl\0\0\0\0\0model_path = {SECRET}").as_bytes(),
            ),
            chunk(b"zTXt", b"note\0\0x"),
            chunk(b"eXIf", SECRET.as_bytes()),
        ],
    )
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

fn pixels(png: &[u8]) -> Vec<u8> {
    image::load_from_memory(png)
        .expect("decode")
        .to_rgb8()
        .into_raw()
}

#[test]
fn text_and_exif_chunks_are_removed() {
    let leaky = leaky_png();
    assert!(contains(&leaky, SECRET), "the test picture must leak");

    let clean = strip_png_metadata(&leaky).expect("a PNG");

    assert!(!contains(&clean, SECRET));
    for kind in ["tEXt", "iTXt", "zTXt", "eXIf"] {
        assert!(!contains(&clean, kind), "{kind} chunk must be gone");
    }
}

#[test]
fn the_picture_itself_is_unchanged() {
    let clean = strip_png_metadata(&leaky_png()).expect("a PNG");

    assert_eq!(clean, plain_png());
    assert_eq!(pixels(&clean), pixels(&plain_png()));
}

#[test]
fn a_picture_without_metadata_comes_back_byte_for_byte() {
    assert_eq!(strip_png_metadata(&plain_png()), Some(plain_png()));
}

#[test]
fn data_that_is_not_a_png_is_refused() {
    assert_eq!(strip_png_metadata(b"GIF89a not a png"), None);
    assert_eq!(strip_png_metadata(&[]), None);
}

#[test]
fn a_cut_short_png_is_refused_not_half_copied() {
    let leaky = leaky_png();
    assert_eq!(strip_png_metadata(&leaky[..leaky.len() - 20]), None);
}

#[test]
fn a_base64_picture_is_cleaned_and_stays_valid_base64() {
    let engine = base64::engine::general_purpose::STANDARD;
    let encoded = engine.encode(leaky_png());

    let clean = clean_base64(&encoded);

    let bytes = engine.decode(clean).expect("valid base64");
    assert!(!contains(&bytes, SECRET));
    assert_eq!(bytes, plain_png());
}

#[test]
fn text_that_is_not_a_picture_comes_back_as_it_was() {
    assert_eq!(clean_base64("not base64 at all!"), "not base64 at all!");
    let engine = base64::engine::general_purpose::STANDARD;
    let not_png = engine.encode(b"RIFFxxxxWEBPdata");
    assert_eq!(clean_base64(&not_png), not_png);
}
