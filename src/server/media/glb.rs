//! Placing a generated `.glb` in the scene: a given height, centred, standing on the ground.
//!
//! Only the file's JSON is changed. A node holding the scale and the move is put above the
//! scene's nodes, so the mesh and its textures stay byte for byte what the model wrote.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

const MAGIC: &[u8] = b"glTF";
const VERSION: u32 = 2;
const HEADER: usize = 12;
const CHUNK_HEADER: usize = 8;
const JSON_CHUNK: u32 = 0x4E4F_534A;

/// `glb` with its model `height` metres tall, centred on the origin and standing on it.
///
/// Expects what the generators write: a Y-up model whose nodes carry no transforms.
pub(crate) fn stand(glb: &[u8], height: f32) -> Result<Vec<u8>> {
    let (mut document, rest) = split(glb)?;
    let (low, high) = bounds(&document)?;
    let tall = high[1] - low[1];
    if tall <= f64::EPSILON {
        bail!("the model has no height");
    }
    let scale = f64::from(height) / tall;
    let middle = |axis: usize| (low[axis] + high[axis]) / 2.0;
    let translation = [-middle(0) * scale, -low[1] * scale, -middle(2) * scale];

    let scene = document["scene"].as_u64().unwrap_or(0) as usize;
    let nodes = document["nodes"].as_array_mut().context("no nodes")?;
    let root = nodes.len();
    nodes.push(Value::Null);
    let roots = document["scenes"][scene]["nodes"].take();
    document["nodes"][root] = json!({
        "children": roots,
        "scale": [scale, scale, scale],
        "translation": translation,
    });
    document["scenes"][scene]["nodes"] = json!([root]);
    // When the file was made and built is nobody's business downstream.
    if let Some(extras) = document["asset"]["extras"].as_object_mut() {
        extras.remove("generated");
        extras.remove("build");
    }
    join(&document, rest)
}

/// The JSON chunk, parsed, and the chunks after it as they are.
fn split(glb: &[u8]) -> Result<(Value, &[u8])> {
    if glb.len() < HEADER + CHUNK_HEADER || !glb.starts_with(MAGIC) {
        bail!("not a .glb file");
    }
    let length = word(glb, HEADER)? as usize;
    if word(glb, HEADER + 4)? != JSON_CHUNK {
        bail!("the .glb file does not start with its JSON");
    }
    let start = HEADER + CHUNK_HEADER;
    let json = glb.get(start..start + length).context("cut-off .glb")?;
    Ok((serde_json::from_slice(json)?, &glb[start + length..]))
}

fn word(bytes: &[u8], at: usize) -> Result<u32> {
    let four = bytes.get(at..at + 4).context("cut-off .glb")?;
    Ok(u32::from_le_bytes(four.try_into()?))
}

fn join(document: &Value, rest: &[u8]) -> Result<Vec<u8>> {
    let mut json = serde_json::to_vec(document)?;
    json.resize(json.len().next_multiple_of(4), b' ');
    let total = u32::try_from(HEADER + CHUNK_HEADER + json.len() + rest.len())?;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&total.to_le_bytes());
    out.extend_from_slice(&u32::try_from(json.len())?.to_le_bytes());
    out.extend_from_slice(&JSON_CHUNK.to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(rest);
    Ok(out)
}

/// The box around every mesh, from the bounds glTF requires on each `POSITION`.
fn bounds(document: &Value) -> Result<([f64; 3], [f64; 3])> {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    let meshes = document["meshes"].as_array().context("no meshes")?;
    let primitives = meshes
        .iter()
        .filter_map(|mesh| mesh["primitives"].as_array())
        .flatten();
    for primitive in primitives {
        let index = primitive["attributes"]["POSITION"]
            .as_u64()
            .context("a mesh without positions")?;
        let accessor = &document["accessors"][index as usize];
        for axis in 0..3 {
            let min = accessor["min"][axis].as_f64().context("no bounds")?;
            let max = accessor["max"][axis].as_f64().context("no bounds")?;
            low[axis] = low[axis].min(min);
            high[axis] = high[axis].max(max);
        }
    }
    if !low[1].is_finite() {
        bail!("the model is empty");
    }
    Ok((low, high))
}
