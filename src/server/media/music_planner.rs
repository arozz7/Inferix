//! The planner of ACE-Step (`ace-lm`): which size of it plans a new track, and how freely.
//!
//! The planner turns a description into a composition (tempo, key, structure and the codes the
//! renderer works from). A smaller one is faster and chose a wider range of tempos in a test;
//! the larger one kept to 81 to 88 BPM whatever was asked. Temperature is how freely it picks.

use serde_json::{json, Value};

use crate::config::AceConfig;

/// The lowest and highest temperature a client may ask for.
pub(crate) const TEMPERATURE_RANGE: std::ops::RangeInclusive<f64> = 0.1..=1.5;

/// The sizes of planner, as a client names them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Size {
    /// The 4 billion parameter planner, the default.
    #[default]
    Large,
    /// The 1.7 billion parameter planner.
    Small,
}

impl Size {
    pub(crate) const ALL: [Self; 2] = [Self::Large, Self::Small];

    /// The name a client sends as `planner`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Large => "4b",
            Self::Small => "1.7b",
        }
    }

    /// The weights file, from the settings.
    fn file(self, ace: &AceConfig) -> &str {
        match self {
            Self::Large => &ace.lm,
            Self::Small => &ace.lm_small,
        }
    }

    /// The sizes whose weights are there.
    pub(crate) fn available(ace: &AceConfig) -> Vec<Self> {
        Self::ALL
            .into_iter()
            .filter(|size| ace.has(size.file(ace)))
            .collect()
    }
}

/// How a job's composition is planned.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Planner {
    pub size: Size,
    /// How freely the planner chooses, or its own default when unset.
    pub temperature: Option<f64>,
}

impl Planner {
    /// Check what a client asked for.
    pub(crate) fn parse(
        size: Option<&str>,
        temperature: Option<f64>,
        ace: &AceConfig,
    ) -> Result<Self, String> {
        let available = Size::available(ace);
        let size = match size {
            None => Size::default(),
            Some(name) => available
                .iter()
                .copied()
                .find(|size| size.name().eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| {
                    let names: Vec<_> = available.iter().map(|size| size.name()).collect();
                    format!("`planner` must be one of: {}", names.join(", "))
                })?,
        };
        if let Some(value) = temperature {
            if !TEMPERATURE_RANGE.contains(&value) {
                return Err(format!(
                    "`temperature` must be from {} to {}",
                    TEMPERATURE_RANGE.start(),
                    TEMPERATURE_RANGE.end()
                ));
            }
        }
        Ok(Self { size, temperature })
    }

    /// Was nothing chosen?
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The weights file that plans the track.
    pub(crate) fn model<'a>(&self, ace: &'a AceConfig) -> &'a str {
        self.size.file(ace)
    }

    /// Put the choice into a request for `ace-lm`.
    pub(crate) fn add_to(&self, request: &mut Value) {
        if let Some(temperature) = self.temperature {
            request["lm_temperature"] = json!(temperature);
        }
    }
}
