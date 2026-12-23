//! Start the first model of the startup plan that runs.
//!
//! Entries with missing files were already passed over by [`crate::config::plan`]; this
//! goes on to the next entry when a launch itself fails, and records why.

use std::future::Future;
use std::sync::Arc;

use anyhow::{bail, Context, Result};

use crate::config::{AppConfig, Skipped, StartupPlan, StartupReport};

/// Longest failure text kept in a skip reason.
const REASON_LIMIT: usize = 160;

/// The first line of an error, cut short, so a reason fits a header and a log line.
fn short_reason(error: &anyhow::Error) -> String {
    let text = format!("{error:#}");
    let line = text.lines().next().unwrap_or("launch failed");
    format!(
        "did not start: {}",
        line.chars().take(REASON_LIMIT).collect::<String>()
    )
}

/// Try each candidate in order with `start`; return the first that starts.
///
/// `start` is the real process start in production and a stand-in in tests. A plan with
/// no preference list has one candidate, whose failure is returned as it is.
pub(super) async fn first_to_start<P, F, Fut>(
    plan: StartupPlan,
    mut start: F,
) -> Result<(P, Arc<AppConfig>, StartupReport)>
where
    F: FnMut(Arc<AppConfig>) -> Fut,
    Fut: Future<Output = Result<P>>,
{
    let StartupPlan {
        wanted,
        candidates,
        mut skipped,
    } = plan;
    let single = wanted.is_none();
    for candidate in candidates {
        let config = Arc::new(candidate.config);
        match start(Arc::clone(&config)).await {
            Ok(process) => {
                let report = StartupReport {
                    wanted,
                    loaded: candidate.name,
                    skipped,
                    loaded_path: config.model.model_path.clone(),
                };
                return Ok((process, config, report));
            }
            Err(error) if single => {
                return Err(error).context("failed to start llama-server subprocess");
            }
            Err(error) => {
                tracing::warn!(model = %candidate.name, %error, "startup model failed to start");
                skipped.push(Skipped {
                    model: candidate.name,
                    reason: short_reason(&error),
                });
            }
        }
    }
    let reasons: Vec<String> = skipped
        .iter()
        .map(|s| format!("{}: {}", s.model, s.reason))
        .collect();
    bail!(
        "no model in default_models could start ({})",
        reasons.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;
    use crate::config::Candidate;

    fn candidate(name: &str) -> Candidate {
        let mut config = AppConfig::default();
        config.model.model_path = format!("/m/{name}.gguf").into();
        Candidate {
            name: name.into(),
            config,
        }
    }

    fn plan(names: &[&str], skipped: Vec<Skipped>) -> StartupPlan {
        StartupPlan {
            wanted: Some("first".into()),
            candidates: names.iter().map(|n| candidate(n)).collect(),
            skipped,
        }
    }

    /// A start that fails for the models named in `bad` and succeeds for the others.
    fn start_unless(
        bad: &'static [&'static str],
    ) -> impl FnMut(Arc<AppConfig>) -> std::future::Ready<Result<String>> {
        move |config: Arc<AppConfig>| {
            let stem = config
                .model
                .model_path
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            std::future::ready(if bad.contains(&stem.as_str()) {
                Err(anyhow!("out of memory\nsecond line"))
            } else {
                Ok(stem)
            })
        }
    }

    #[tokio::test]
    async fn the_first_candidate_that_starts_is_used() {
        let (process, _, report) = first_to_start(plan(&["a", "b"], vec![]), start_unless(&[]))
            .await
            .expect("starts");

        assert_eq!(process, "a");
        assert_eq!(report.loaded, "a");
        assert!(!report.fell_back());
    }

    #[tokio::test]
    async fn a_failed_launch_goes_on_to_the_next_and_is_recorded() {
        let (process, _, report) = first_to_start(plan(&["a", "b"], vec![]), start_unless(&["a"]))
            .await
            .expect("second starts");

        assert_eq!(process, "b");
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped[0].model, "a");
        assert_eq!(report.skipped[0].reason, "did not start: out of memory");
    }

    #[tokio::test]
    async fn skips_from_the_plan_stay_in_the_report() {
        let earlier = vec![Skipped {
            model: "x".into(),
            reason: "model file x.gguf not found".into(),
        }];

        let (_, _, report) = first_to_start(plan(&["a"], earlier), start_unless(&[]))
            .await
            .expect("starts");

        assert_eq!(report.skipped[0].model, "x");
        assert!(report.fell_back());
    }

    #[tokio::test]
    async fn when_nothing_starts_the_error_lists_every_reason() {
        let result = first_to_start(plan(&["a", "b"], vec![]), start_unless(&["a", "b"])).await;

        let message = format!("{:#}", result.expect_err("fails"));
        assert!(message.contains("a: did not start"), "{message}");
        assert!(message.contains("b: did not start"), "{message}");
    }

    #[tokio::test]
    async fn without_a_list_the_launch_error_is_returned_as_it_was() {
        let mut single = plan(&["a"], vec![]);
        single.wanted = None;

        let result = first_to_start(single, start_unless(&["a"])).await;

        let message = format!("{:#}", result.expect_err("fails"));
        assert!(
            message.starts_with("failed to start llama-server subprocess"),
            "{message}"
        );
    }
}
