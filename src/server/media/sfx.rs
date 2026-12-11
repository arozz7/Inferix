//! Checks a sound effect request and turns it into the worker's.

use serde::Deserialize;
use serde_json::{json, Value};

use super::images::{invalid, Rejected};
use crate::config::{SfxConfig, SFX_MODEL};

/// Longest prompt, in characters.
const MAX_PROMPT: usize = 500;
/// Shortest clip, in seconds.
const MIN_SECONDS: f64 = 0.5;
/// The fewest and most denoising steps that make sense.
const STEPS: std::ops::RangeInclusive<u32> = 5..=200;
const DEFAULT_SECONDS: f64 = 5.0;

#[derive(Debug, Deserialize)]
struct SfxRequest {
    prompt: Option<String>,
    negative_prompt: Option<String>,
    duration_seconds: Option<f64>,
    steps: Option<u32>,
    seed: Option<i64>,
    model: Option<String>,
    response_format: Option<String>,
}

/// A request that has been checked.
#[derive(Debug)]
pub(crate) struct SfxJob {
    /// The body to send to the worker.
    pub body: Value,
    pub seed: i64,
}

/// Check a request. `random_seed` is used when the client sends none, so that the seed of
/// every clip can be reported.
pub(crate) fn prepare(body: &[u8], sfx: &SfxConfig, random_seed: i64) -> Result<SfxJob, Rejected> {
    if !sfx.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let request: SfxRequest =
        serde_json::from_slice(body).map_err(|e| invalid(format!("invalid request: {e}")))?;

    if request
        .model
        .as_deref()
        .is_some_and(|model| model != SFX_MODEL)
    {
        return Err(invalid(format!(
            "unknown sound model; available: {SFX_MODEL}"
        )));
    }
    if request
        .response_format
        .as_deref()
        .is_some_and(|format| format != "wav")
    {
        return Err(invalid("only `response_format: wav` is supported"));
    }
    let prompt = request.prompt.unwrap_or_default();
    if prompt.trim().is_empty() {
        return Err(invalid("`prompt` is required"));
    }
    let negative = request.negative_prompt.unwrap_or_default();
    if prompt.chars().count() > MAX_PROMPT || negative.chars().count() > MAX_PROMPT {
        return Err(invalid(format!(
            "`prompt` and `negative_prompt` must be at most {MAX_PROMPT} characters"
        )));
    }
    let seconds = request.duration_seconds.unwrap_or(DEFAULT_SECONDS);
    if !(MIN_SECONDS..=sfx.max_seconds).contains(&seconds) {
        return Err(invalid(format!(
            "`duration_seconds` must be from {MIN_SECONDS} to {}",
            sfx.max_seconds
        )));
    }
    let steps = request.steps.unwrap_or(sfx.default_steps);
    if !STEPS.contains(&steps) {
        return Err(invalid(format!(
            "`steps` must be from {} to {}",
            STEPS.start(),
            STEPS.end()
        )));
    }

    let seed = request
        .seed
        .filter(|seed| *seed >= 0)
        .unwrap_or(random_seed);
    Ok(SfxJob {
        body: json!({
            "prompt": prompt,
            "negative_prompt": negative,
            "duration_seconds": seconds,
            "steps": steps,
            "seed": seed,
        }),
        seed,
    })
}
