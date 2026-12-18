//! Photographs without the reflections in glass: the request, as `/v1/images/reflection-removal`
//! checks it.

use axum::body::Bytes;

use super::cutout::flatten;
use super::edits::{check_pictures, upright};
use super::images::{invalid, Rejected};
use crate::config::MediaConfig;

/// Largest picture accepted. WindowSeat works in tiles, never more than four across, and a
/// tile takes a few seconds.
const MAX_PIXELS: usize = 4096 * 4096;

/// The id of the model in the model list.
pub(crate) const MODEL_ID: &str = "windowseat";
/// The licence of the model, the base model it is a LoRA of, and the program.
pub(crate) const LICENSE: &str = "Apache-2.0";

/// Check the parts of a `/v1/images/reflection-removal` form: one opaque photograph.
pub(crate) fn prepare(parts: Vec<(String, Bytes)>, media: &MediaConfig) -> Result<Bytes, Rejected> {
    if !media.reflection.is_configured() || !media.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut images = Vec::new();
    for (name, content) in parts {
        if name != "image" {
            return Err(invalid(format!("unknown field `{name}`; send `image`")));
        }
        images.push(content);
    }
    if images.len() > 1 {
        return Err(invalid("send one `image` at a time"));
    }
    check_pictures(&images)?;
    let picture = images.pop().ok_or_else(|| invalid("`image` is required"))?;
    let size = imagesize::blob_size(&picture).map_err(|_| invalid("`image` could not be read"))?;
    if size.width.saturating_mul(size.height) > MAX_PIXELS {
        return Err(invalid(
            "`image` is too large: at most about 4096x4096 pixels",
        ));
    }
    if flatten(picture.clone())?.was_transparent {
        return Err(invalid("`image` must be an opaque photograph"));
    }
    upright(picture, 0)
}
