//! The capability file as Inferix reads it. Unlike the model profiles, every field is
//! typed: the reply is built from these values.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use thiserror::Error;

/// The file layout this build understands.
pub const SCHEMA: u32 = 1;

/// Why the capability file could not be used.
#[derive(Debug, Error)]
pub enum CapabilityError {
    /// The file could not be read.
    #[error("cannot read the capability file: {0}")]
    Read(#[from] std::io::Error),
    /// The file is not valid JSON of the expected shape.
    #[error("the capability file is not valid: {0}")]
    Parse(#[from] serde_json::Error),
    /// The file was written by a different version of the tools.
    #[error("the capability file has schema {found}; this build reads schema {SCHEMA}")]
    Schema {
        /// The version in the file.
        found: u32,
    },
}

/// One model that can do a capability, with what the tests found.
#[derive(Debug, Clone, Deserialize)]
pub struct Candidate {
    /// 1 is the first choice in the file.
    pub rank: u32,
    /// The model's name in the config.
    pub model: String,
    /// `commercial`, `conditional`, `research-personal` or `unknown`.
    pub licence: String,
    /// What the ranking rests on.
    pub basis: String,
    /// Seconds for one standard job after loading, when measured.
    pub seconds: Option<f64>,
    /// Settings the model was tested with.
    pub settings: Option<Value>,
    /// What it is good at.
    #[serde(default)]
    pub strengths: Vec<String>,
    /// What to watch for.
    #[serde(default)]
    pub caveats: Vec<String>,
}

/// One capability and its candidates, best first.
#[derive(Debug, Clone, Deserialize)]
pub struct Entry {
    /// What the capability is, in a sentence.
    pub description: String,
    /// Candidates in rank order.
    pub candidates: Vec<Candidate>,
}

/// The whole file.
#[derive(Debug, Clone, Deserialize)]
pub struct Capabilities {
    /// The date the notes were exported.
    pub generated: String,
    /// Capability name to its entry.
    pub capabilities: BTreeMap<String, Entry>,
}

/// Read the file.
pub fn load(path: &Path) -> Result<Capabilities, CapabilityError> {
    parse(&std::fs::read_to_string(path)?)
}

/// Parse the file text. A schema other than [`SCHEMA`] is refused.
pub fn parse(text: &str) -> Result<Capabilities, CapabilityError> {
    let raw: Value = serde_json::from_str(text)?;
    let found = raw.get("schema").and_then(Value::as_u64).unwrap_or(0) as u32;
    if found != SCHEMA {
        return Err(CapabilityError::Schema { found });
    }
    Ok(serde_json::from_value(raw)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const EXAMPLE: &str = include_str!("../../../docs/capability-profiles.example.json");

    #[test]
    fn the_example_file_loads_in_rank_order() {
        let file = parse(EXAMPLE).unwrap();

        assert_eq!(file.generated, "2026-01-01");
        assert_eq!(file.capabilities.len(), 2);
        let generate = &file.capabilities["image.generate"];
        assert_eq!(generate.candidates.len(), 4);
        assert_eq!(generate.candidates[0].model, "example-fast");
        assert_eq!(generate.candidates[0].rank, 1);
        assert_eq!(generate.candidates[0].seconds, Some(4.0));
        assert_eq!(generate.candidates[1].licence, "research-personal");
        assert_eq!(generate.candidates[3].seconds, None);
    }

    #[test]
    fn another_schema_is_refused() {
        let text = EXAMPLE.replace("\"schema\": 1", "\"schema\": 2");

        assert!(matches!(
            parse(&text),
            Err(CapabilityError::Schema { found: 2 })
        ));
    }

    #[test]
    fn text_that_is_not_the_file_is_refused() {
        assert!(matches!(parse("{ nope"), Err(CapabilityError::Parse(_))));
        assert!(matches!(
            parse("{\"schema\": 1}"),
            Err(CapabilityError::Parse(_))
        ));
    }
}
