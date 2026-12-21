//! The picture sizes an image model accepts: what `/v1/media/models` lists and what a request
//! is checked against.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The smallest side of any picture, in pixels.
pub const MIN_SIDE: u32 = 64;
/// The largest side of any picture, in pixels.
pub const MAX_SIDE: u32 = 2048;

/// `[media.models.sizes]`: narrower limits than the server-wide ones, for one model. Every part
/// is optional; without the table a model takes any side from 64 to 2048.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SizeLimits {
    /// The smallest side in pixels (at least 64).
    pub min_side: Option<u32>,
    /// The largest side in pixels (at most 2048).
    pub max_side: Option<u32>,
    /// Sides must be a multiple of this.
    pub step: Option<u32>,
    /// The most pixels in a picture, width times height.
    pub max_pixels: Option<u64>,
    /// Sizes for an app to offer in a menu, as `WIDTHxHEIGHT`. They suggest; they do not
    /// restrict.
    pub presets: Vec<String>,
}

impl SizeLimits {
    fn min(&self) -> u32 {
        self.min_side.unwrap_or(MIN_SIDE)
    }

    fn max(&self) -> u32 {
        self.max_side.unwrap_or(MAX_SIDE)
    }

    /// Whether a picture of `width` by `height` is within the limits. The error says why, for
    /// the client.
    pub fn allows(&self, width: u32, height: u32) -> Result<(), String> {
        let (min, max) = (self.min(), self.max());
        if ![width, height]
            .iter()
            .all(|side| (min..=max).contains(side))
        {
            return Err(format!(
                "`size` {width}x{height}: sides must be from {min} to {max}"
            ));
        }
        let off_the_grid =
            |step: &u32| !width.is_multiple_of(*step) || !height.is_multiple_of(*step);
        if let Some(step) = self.step.filter(off_the_grid) {
            return Err(format!(
                "`size` {width}x{height}: sides must be multiples of {step}"
            ));
        }
        match self.max_pixels {
            Some(most) if u64::from(width) * u64::from(height) > most => {
                Err(format!("`size` {width}x{height}: at most {most} pixels"))
            }
            _ => Ok(()),
        }
    }

    /// Settings that parse but could never work. The error is for the person who wrote them.
    pub fn check(&self) -> Result<(), String> {
        let (min, max) = (self.min(), self.max());
        if min < MIN_SIDE {
            return Err(format!("min_side = {min} is less than {MIN_SIDE}"));
        }
        if max > MAX_SIDE {
            return Err(format!("max_side = {max} is more than {MAX_SIDE}"));
        }
        if min > max {
            return Err(format!("min_side = {min} is more than max_side = {max}"));
        }
        if self.step == Some(0) {
            return Err("step must not be 0".into());
        }
        for preset in &self.presets {
            let (width, height) = parse_preset(preset)
                .ok_or_else(|| format!("preset {preset:?} must look like 1024x1024"))?;
            self.allows(width, height)
                .map_err(|why| format!("preset {preset:?} is not allowed: {why}"))?;
        }
        Ok(())
    }

    /// What `/v1/media/models` says about the sizes.
    pub fn describe(&self) -> Value {
        let mut sizes = json!({"min_side": self.min(), "max_side": self.max()});
        if let Some(step) = self.step {
            sizes["step"] = json!(step);
        }
        if let Some(most) = self.max_pixels {
            sizes["max_pixels"] = json!(most);
        }
        if !self.presets.is_empty() {
            sizes["presets"] = json!(self.presets);
        }
        sizes
    }
}

fn parse_preset(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    Some((width.parse().ok()?, height.parse().ok()?))
}
