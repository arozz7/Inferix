//! Style LoRAs: from the name in a request to what `sd-server` is sent.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::images::{invalid, Rejected};
use crate::config::{LoraConfig, MediaModel};

/// Beyond this, the LoRAs tried distort the picture and then turn it to noise.
const MAX_STRENGTH: f32 = 2.0;
/// A safetensors header larger than this is not a LoRA's.
const MAX_HEADER_BYTES: u64 = 16 * 1024 * 1024;
/// Every layer of a LoRA that `sd-server` applies in full is named like this.
const LAYER_PREFIX: &str = "diffusion_model.";

/// The `lora` of a request.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoraRequest {
    pub name: String,
    pub strength: Option<f32>,
}

/// The `lora` field for `sd-server`, if the request asks for one that can be given.
pub(super) fn resolve(
    request: Option<&LoraRequest>,
    config: &LoraConfig,
    model: &MediaModel,
) -> Result<Option<Value>, Rejected> {
    let Some(request) = request else {
        return Ok(None);
    };
    let offered: Vec<&str> = config
        .styles
        .iter()
        .filter(|style| style.models.contains(&model.name))
        .map(|style| style.name.as_str())
        .collect();
    let style = config
        .styles
        .iter()
        .find(|style| style.name == request.name && style.models.contains(&model.name))
        .ok_or_else(|| match offered.as_slice() {
            [] => invalid(format!("no `lora` is available for {}", model.name)),
            names => invalid(format!(
                "unknown `lora` for {}; available: {}",
                model.name,
                names.join(", ")
            )),
        })?;
    let strength = request.strength.unwrap_or(1.0);
    if !(strength > 0.0 && strength <= MAX_STRENGTH) {
        return Err(invalid(format!(
            "`lora` strength must be above 0 and at most {MAX_STRENGTH}"
        )));
    }
    let dir = config
        .dir
        .as_deref()
        .ok_or_else(|| invalid("`lora` is not available on this server"))?;
    if let Err(problem) = check_file(&dir.join(&style.file)) {
        tracing::warn!(lora = %style.name, %problem, "lora file cannot be used");
        return Err(invalid(format!(
            "`lora` {} cannot be used: {problem}",
            style.name
        )));
    }
    Ok(Some(json!([{
        "path": style.file,
        "multiplier": style.strength * strength,
    }])))
}

/// `sd-server` skips layers whose names it does not know and still reports success, so a
/// file in another naming would quietly do little or nothing.
pub(super) fn check_file(path: &Path) -> Result<(), String> {
    let header = read_header(path).ok_or("its file is missing or is not safetensors")?;
    let foreign = header
        .keys()
        .any(|key| key != "__metadata__" && !key.starts_with(LAYER_PREFIX));
    if foreign {
        return Err(
            "its layers are not named as sd-server reads them; convert it with \
             scripts/media/convert_lora.py"
                .to_string(),
        );
    }
    Ok(())
}

fn read_header(path: &Path) -> Option<Map<String, Value>> {
    let mut file = File::open(path).ok()?;
    let mut length = [0u8; 8];
    file.read_exact(&mut length).ok()?;
    let length = u64::from_le_bytes(length);
    if length > MAX_HEADER_BYTES {
        return None;
    }
    let mut header = vec![0u8; usize::try_from(length).ok()?];
    file.read_exact(&mut header).ok()?;
    serde_json::from_slice(&header).ok()
}
