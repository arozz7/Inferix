//! What a client may fix about a new track: its tempo, time signature and key. Left out, the
//! composer picks them from the description, and it picks its own tempo whatever the
//! description says ("124 BPM" in the prompt is ignored).

use std::ops::RangeInclusive;

use serde_json::{json, Value};

/// The tempos the model accepts, in beats per minute.
pub(crate) const BPM_RANGE: RangeInclusive<f64> = 30.0..=300.0;

/// The time signatures the model knows: as a client writes them, and as the composer is told.
const SIGNATURES: [(&str, &str); 4] = [("2/4", "2"), ("3/4", "3"), ("4/4", "4"), ("6/8", "6")];

/// The tempo, time signature and key a client asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub bpm: Option<u16>,
    /// As written, such as `3/4`.
    pub time_signature: Option<&'static str>,
    /// Such as `A minor` or `Bb major`.
    pub keyscale: Option<String>,
}

impl Meta {
    /// Check what a request sent. The error is for the client.
    pub(crate) fn parse(
        bpm: Option<f64>,
        time_signature: Option<&str>,
        keyscale: Option<&str>,
    ) -> Result<Self, String> {
        let bpm = bpm
            .map(|bpm| {
                if BPM_RANGE.contains(&bpm) {
                    Ok(bpm.round() as u16)
                } else {
                    Err(format!(
                        "`bpm` must be from {} to {}",
                        BPM_RANGE.start(),
                        BPM_RANGE.end()
                    ))
                }
            })
            .transpose()?;
        let time_signature = time_signature.map(signature).transpose()?;
        let keyscale = keyscale.map(key).transpose()?;
        Ok(Self {
            bpm,
            time_signature,
            keyscale,
        })
    }

    /// Whether the client fixed nothing.
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Put what is fixed into the composer's request, which keeps it and plans the rest.
    pub(crate) fn add_to(&self, request: &mut Value) {
        if let Some(bpm) = self.bpm {
            request["bpm"] = json!(bpm);
        }
        if let Some(signature) = self.time_signature {
            let code = SIGNATURES.iter().find(|(written, _)| *written == signature);
            request["timesignature"] = json!(code.map(|(_, code)| *code));
        }
        if let Some(key) = &self.keyscale {
            request["keyscale"] = json!(key);
        }
    }
}

fn signature(text: &str) -> Result<&'static str, String> {
    let text = text.trim();
    SIGNATURES
        .iter()
        .find(|(written, code)| *written == text || *code == text)
        .map(|(written, _)| *written)
        .ok_or_else(|| {
            let names: Vec<_> = SIGNATURES.iter().map(|(written, _)| *written).collect();
            format!("`time_signature` must be one of: {}", names.join(", "))
        })
}

/// A key as `C major`, `F# minor` or `Bb major`; `Am` and `C` are read as `A minor` and `C major`.
fn key(text: &str) -> Result<String, String> {
    let wrong = || {
        "`keyscale` must be a key such as `C major`, `A minor`, `F# minor` or `Bb major`"
            .to_string()
    };
    let text = text.trim();
    let mut chars = text.chars();
    let letter = chars
        .next()
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| ('A'..='G').contains(c))
        .ok_or_else(wrong)?;
    // No mode word starts with `#` or `b`, so such a letter is a sharp or a flat.
    let rest = chars.as_str();
    let (accidental, mode) = match rest.chars().next() {
        Some(c @ ('#' | 'b')) => (c.to_string(), rest[1..].trim()),
        _ => (String::new(), rest.trim()),
    };
    let mode = match mode.to_ascii_lowercase().as_str() {
        "" | "major" | "maj" => "major",
        "minor" | "min" | "m" => "minor",
        _ => return Err(wrong()),
    };
    Ok(format!("{letter}{accidental} {mode}"))
}
