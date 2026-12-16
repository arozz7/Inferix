//! How alike pictures look: the request, checked, and the reply.

use anyhow::{bail, Result};
use axum::body::Bytes;
use serde_json::{json, Value};

use super::edits::{check_picture, upright};
use super::images::{invalid, Rejected};
use crate::config::MediaConfig;

/// Pictures one request may compare against its reference.
const MAX_CANDIDATES: usize = 32;

/// A checked request.
#[derive(Debug)]
pub(crate) struct SimilarityJob {
    /// The picture the others are compared with.
    pub reference: Bytes,
    pub candidates: Vec<Bytes>,
}

/// Check the parts of a `/v1/images/similarity` form.
pub(crate) fn prepare(
    parts: Vec<(String, Bytes)>,
    media: &MediaConfig,
) -> Result<SimilarityJob, Rejected> {
    if !media.similarity.is_configured() {
        return Err(Rejected::NotConfigured);
    }
    let mut images = Vec::new();
    let mut candidates = Vec::new();
    for (name, content) in parts {
        match name.as_str() {
            "image" => images.push(content),
            "candidate" => candidates.push(content),
            _ => {
                return Err(invalid(format!(
                    "unknown field `{name}`; send `image` and one or more `candidate`"
                )))
            }
        }
    }
    if images.len() > 1 {
        return Err(invalid(
            "send one `image`; the pictures to compare with it are each a `candidate`",
        ));
    }
    let reference = images.pop().ok_or_else(|| invalid("`image` is required"))?;
    if candidates.is_empty() {
        return Err(invalid("send at least one `candidate` to compare"));
    }
    if candidates.len() > MAX_CANDIDATES {
        return Err(invalid(format!(
            "at most {MAX_CANDIDATES} candidates in one request"
        )));
    }
    let checked = |picture: Bytes, field: &str| {
        check_picture(&picture, field)?;
        upright(picture, 0).map_err(|_| invalid(format!("{field} could not be read")))
    };
    Ok(SimilarityJob {
        reference: checked(reference, "`image`")?,
        candidates: candidates
            .into_iter()
            .enumerate()
            .map(|(index, picture)| checked(picture, &format!("candidate {index}:")))
            .collect::<Result<_, _>>()?,
    })
}

/// Scores pictures, so that tests can stand in for the model.
pub(crate) trait Scorer {
    /// How alike each candidate is to the reference, from -1 to 1, in the order sent.
    async fn score(&self, job: &SimilarityJob) -> Result<Vec<f32>>;
}

/// The reply to `job`, scored by `scorer`.
pub(crate) async fn compare<S: Scorer>(
    scorer: &S,
    job: &SimilarityJob,
    model: &str,
) -> Result<Value> {
    let scores = scorer.score(job).await?;
    let data: Vec<Value> = scores
        .iter()
        .enumerate()
        .map(|(index, score)| json!({"index": index, "similarity": rounded(*score)}))
        .collect();
    Ok(json!({"model": model, "data": data}))
}

/// Four decimals is more than the score is good for.
fn rounded(score: f32) -> f64 {
    (f64::from(score) * 10_000.0).round() / 10_000.0
}

/// The scores in the script's answer, a JSON list with one number per candidate.
pub(crate) fn read_scores(answer: &[u8], candidates: usize) -> Result<Vec<f32>> {
    let scores: Vec<f32> = serde_json::from_slice(answer)?;
    if scores.len() != candidates {
        bail!("{} scores for {candidates} candidates", scores.len());
    }
    if scores.iter().any(|score| !score.is_finite()) {
        bail!("a score is not a number");
    }
    // Rounding in the model can land a hair outside what a cosine can be.
    Ok(scores.into_iter().map(|s| s.clamp(-1.0, 1.0)).collect())
}
