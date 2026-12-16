use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use anyhow::{anyhow, Result};
use axum::body::Bytes;

use super::mesh_check::{best_of, read_score, Attempts, Finished, Kept, Plan};
use super::mesh_process::Made;

/// Stands in for the generator and the scorer: each attempt takes the next score.
/// `None` for a score means that attempt's generator fails.
struct Fake<'a> {
    scores: Mutex<VecDeque<Option<Result<Option<f32>>>>>,
    seeds: Mutex<Vec<i64>>,
    /// Set when the first attempt has been scored.
    cancel_after_scoring: Option<&'a AtomicBool>,
}

impl Fake<'_> {
    fn with(scores: Vec<Option<Result<Option<f32>>>>) -> Self {
        Self {
            scores: Mutex::new(scores.into()),
            seeds: Mutex::default(),
            cancel_after_scoring: None,
        }
    }

    fn scoring(scores: &[f32]) -> Self {
        Self::with(scores.iter().map(|s| Some(Ok(Some(*s)))).collect())
    }

    fn seeds(&self) -> Vec<i64> {
        self.seeds.lock().unwrap().clone()
    }
}

impl Attempts for Fake<'_> {
    async fn make(&self, seed: i64) -> Result<Made> {
        self.seeds.lock().unwrap().push(seed);
        let mut scores = self.scores.lock().unwrap();
        if let Some(None) = scores.front() {
            scores.pop_front();
            return Err(anyhow!("the generator fell over"));
        }
        Ok(Made::Model(Bytes::from(seed.to_string())))
    }

    async fn score(&self, _model: &Bytes) -> Result<Option<f32>> {
        if let Some(cancel) = self.cancel_after_scoring {
            cancel.store(true, Ordering::SeqCst);
        }
        let next = self.scores.lock().unwrap().pop_front();
        next.flatten().expect("an unexpected attempt")
    }
}

async fn run(fake: &Fake<'_>, attempts: u32, cancel: &AtomicBool) -> Result<Finished> {
    let plan = Plan {
        attempts,
        seed: 42,
        min_match: 0.72,
    };
    let mut seeds = [42, 7, 99].into_iter();
    best_of(fake, plan, cancel, || seeds.next().unwrap(), |_| {}).await
}

async fn kept(fake: &Fake<'_>, attempts: u32) -> Kept {
    match run(fake, attempts, &AtomicBool::new(false)).await.unwrap() {
        Finished::Kept(kept) => kept,
        Finished::Cancelled => panic!("cancelled"),
    }
}

#[tokio::test]
async fn a_model_that_matches_is_not_made_again() {
    let fake = Fake::scoring(&[0.8]);
    let kept = kept(&fake, 3).await;
    assert_eq!((kept.seed, kept.score, kept.attempts), (42, Some(0.8), 1));
}

#[tokio::test]
async fn a_model_that_does_not_match_is_made_again_with_another_seed() {
    let fake = Fake::scoring(&[0.68, 0.81]);
    let kept = kept(&fake, 2).await;
    // 42 comes out of the seed source first and is passed over: it was just tried.
    assert_eq!(fake.seeds(), [42, 7]);
    assert_eq!((kept.seed, kept.score, kept.attempts), (7, Some(0.81), 2));
    assert_eq!(kept.model, "7");
}

#[tokio::test]
async fn the_best_attempt_is_kept_even_if_it_was_the_first() {
    let fake = Fake::scoring(&[0.68, 0.65]);
    let kept = kept(&fake, 2).await;
    assert_eq!((kept.seed, kept.score, kept.attempts), (42, Some(0.68), 2));
    assert_eq!(kept.model, "42");
}

#[tokio::test]
async fn one_attempt_is_scored_and_not_repeated() {
    let fake = Fake::scoring(&[0.3]);
    assert_eq!(kept(&fake, 1).await.score, Some(0.3));
}

#[tokio::test]
async fn a_retry_that_fails_leaves_the_first_model() {
    let fake = Fake::with(vec![Some(Ok(Some(0.68))), None]);
    let kept = kept(&fake, 2).await;
    assert_eq!((kept.seed, kept.score, kept.attempts), (42, Some(0.68), 2));
}

#[tokio::test]
async fn a_first_attempt_that_fails_fails_the_job() {
    let fake = Fake::with(vec![None]);
    assert!(run(&fake, 2, &AtomicBool::new(false)).await.is_err());
}

#[tokio::test]
async fn a_check_that_fails_delivers_the_model_without_a_score() {
    let fake = Fake::with(vec![Some(Err(anyhow!("no python")))]);
    let kept = kept(&fake, 2).await;
    assert_eq!((kept.score, kept.attempts), (None, 1));
}

#[tokio::test]
async fn without_a_checker_the_model_is_delivered_as_it_is() {
    let fake = Fake::with(vec![Some(Ok(None))]);
    let kept = kept(&fake, 1).await;
    assert_eq!((kept.score, kept.attempts), (None, 1));
}

#[tokio::test]
async fn a_cancel_between_attempts_stops_before_the_next_one() {
    let cancel = AtomicBool::new(false);
    let fake = Fake {
        cancel_after_scoring: Some(&cancel),
        ..Fake::scoring(&[0.5])
    };
    let finished = run(&fake, 2, &cancel).await.unwrap();
    assert!(matches!(finished, Finished::Cancelled));
    assert_eq!(fake.seeds(), [42]);
}

#[test]
fn a_score_is_one_finite_number() {
    assert_eq!(read_score(b"0.6789\n").unwrap(), 0.6789);
    assert_eq!(read_score(b"1.0000002").unwrap(), 1.0);
    for answer in [&b"NaN"[..], b"null", b"[0.5]", b"sorry", b""] {
        assert!(read_score(answer).is_err());
    }
}
