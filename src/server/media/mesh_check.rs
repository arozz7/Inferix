//! Making a 3D model until it looks like its picture: each attempt is scored against the
//! picture, and one that scores too low is made again with another seed.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use axum::body::Bytes;

use super::mesh_process::Made;

/// What one job may do.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Plan {
    /// Models to make at most, counting the first.
    pub attempts: u32,
    /// Seed of the first attempt.
    pub seed: i64,
    /// A score from which a model is good enough to stop at.
    pub min_match: f32,
}

/// The model a job ends up with.
#[derive(Debug)]
pub(crate) struct Kept {
    pub model: Bytes,
    /// The seed this model was made with.
    pub seed: i64,
    /// How much it looks like the picture, if it could be checked.
    pub score: Option<f32>,
    /// Models that were started, counting this one.
    pub attempts: u32,
}

#[derive(Debug)]
pub(crate) enum Finished {
    Kept(Kept),
    Cancelled,
}

/// Makes and scores models, so that tests can stand in for both programs.
pub(crate) trait Attempts {
    async fn make(&self, seed: i64) -> Result<Made>;
    /// How much `model` looks like the picture, or `None` if models are not checked.
    async fn score(&self, model: &Bytes) -> Result<Option<f32>>;
}

/// Make a model, and make it again while it scores under the plan's mark and attempts
/// remain. The best-scoring one is kept. `stage` is told what is going on.
pub(crate) async fn best_of<A: Attempts>(
    maker: &A,
    plan: Plan,
    cancel: &AtomicBool,
    mut next_seed: impl FnMut() -> i64,
    stage: impl Fn(&str),
) -> Result<Finished> {
    let mut best: Option<Kept> = None;
    let mut seed = plan.seed;
    for attempt in 1..=plan.attempts {
        if cancel.load(Ordering::SeqCst) {
            return Ok(Finished::Cancelled);
        }
        if attempt == 1 {
            stage("making the model");
        } else {
            stage(&format!(
                "trying again, attempt {attempt} of {}",
                plan.attempts
            ));
            let previous = seed;
            while seed == previous {
                seed = next_seed();
            }
        }
        let model = match maker.make(seed).await {
            Ok(Made::Model(model)) => model,
            Ok(Made::Cancelled) => return Ok(Finished::Cancelled),
            Err(error) => match best.as_mut() {
                // There is a model already; a retry that fails is no reason to lose it.
                Some(kept) => {
                    tracing::warn!(error = %format!("{error:#}"), "3D retry failed");
                    kept.attempts = attempt;
                    break;
                }
                None => return Err(error),
            },
        };
        stage("checking the model");
        let score = maker.score(&model).await.unwrap_or_else(|error| {
            tracing::warn!(error = %format!("{error:#}"), "3D model could not be checked");
            None
        });
        let better = best.as_ref().is_none_or(|kept| score > kept.score);
        if better {
            best = Some(Kept {
                model,
                seed,
                score,
                attempts: attempt,
            });
        } else if let Some(kept) = best.as_mut() {
            kept.attempts = attempt;
        }
        // Without a score there is nothing to improve on.
        if score.is_none_or(|score| score >= plan.min_match) {
            break;
        }
    }
    if cancel.load(Ordering::SeqCst) {
        return Ok(Finished::Cancelled);
    }
    Ok(best.map_or(Finished::Cancelled, Finished::Kept))
}

/// The score in the check script's answer: one number.
pub(crate) fn read_score(answer: &[u8]) -> Result<f32> {
    let score: f32 = serde_json::from_slice(answer)?;
    anyhow::ensure!(score.is_finite(), "the score is not a number");
    // Rounding in the model can land a hair outside what a cosine can be.
    Ok(score.clamp(-1.0, 1.0))
}
