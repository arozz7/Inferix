//! Removes the text blocks `sd-server` puts in its pictures. They hold the prompt and a
//! script of the settings, including the path of every model file, and must not leave
//! the machine.

use base64::Engine;

const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

/// Chunks that carry text or camera data: `tEXt`, `zTXt`, `iTXt` and `eXIf`.
const METADATA: [&[u8; 4]; 4] = [b"tEXt", b"zTXt", b"iTXt", b"eXIf"];

/// Returns `png` without its text and EXIF chunks, or `None` if it is not a whole PNG.
/// The other chunks are copied as they are, so the picture does not change.
pub(crate) fn strip_png_metadata(png: &[u8]) -> Option<Vec<u8>> {
    let chunks = png.strip_prefix(&SIGNATURE)?;
    let mut clean = SIGNATURE.to_vec();
    let mut at = 0usize;
    loop {
        let header = chunks.get(at..at.checked_add(8)?)?;
        let length = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        let kind = &header[4..8];
        // Length, type, data and the 4-byte checksum.
        let end = at.checked_add(12)?.checked_add(length)?;
        let chunk = chunks.get(at..end)?;
        if !METADATA.iter().any(|dropped| dropped.as_slice() == kind) {
            clean.extend_from_slice(chunk);
        }
        at = end;
        if kind == b"IEND" {
            return Some(clean);
        }
    }
}

/// A base64 picture without metadata; anything that is not a base64 PNG comes back as it was.
pub(crate) fn clean_base64(image: &str) -> String {
    let engine = base64::engine::general_purpose::STANDARD;
    engine
        .decode(image)
        .ok()
        .and_then(|bytes| strip_png_metadata(&bytes))
        .map_or_else(|| image.to_string(), |clean| engine.encode(clean))
}
