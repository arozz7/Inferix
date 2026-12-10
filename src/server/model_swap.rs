//! Replace the running model, and put the previous one back if the new one will not start.
//!
//! Before this, a failed start left Inferix with no model at all: the old process was
//! already killed and marked stopped (not crashed), so the watchdog never restarted it
//! and every request failed until Inferix itself was restarted.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Error, Result};

use crate::config::AppConfig;

/// Why a model switch asked for by a client is held back.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SwitchBlock {
    /// A reply is being generated; switching now would cut it off.
    ReplyInProgress,
    /// The last request finished less than `model_idle_timeout_secs` ago.
    UsedRecently,
}

/// May a client-triggered switch start now?
///
/// A switch never starts while a reply is being generated. Between replies it starts at
/// once when `idle_timeout_secs` is 0, and otherwise after that many quiet seconds.
pub(super) fn may_switch(
    active_replies: i64,
    since_last_request: Duration,
    idle_timeout_secs: u64,
) -> Result<(), SwitchBlock> {
    if active_replies > 0 {
        return Err(SwitchBlock::ReplyInProgress);
    }
    if since_last_request.as_secs() < idle_timeout_secs {
        return Err(SwitchBlock::UsedRecently);
    }
    Ok(())
}

/// What happened when a new model was started.
#[derive(Debug)]
pub(super) enum SwapOutcome<P> {
    /// The new model is running.
    Switched(P),
    /// The new model failed to start; the previous model is running again.
    Restored { process: P, error: Error },
    /// Neither the new nor the previous model could be started.
    Failed { error: Error },
}

/// Start `new`; if that fails, start `old` again.
///
/// `start` is the real process start in production and a stand-in in tests.
pub(super) async fn start_or_restore<P, F, Fut>(
    new: Arc<AppConfig>,
    old: Arc<AppConfig>,
    mut start: F,
) -> SwapOutcome<P>
where
    F: FnMut(Arc<AppConfig>) -> Fut,
    Fut: Future<Output = Result<P>>,
{
    let new_error = match start(new).await {
        Ok(process) => return SwapOutcome::Switched(process),
        Err(error) => error,
    };
    tracing::error!(error = %format!("{new_error:#}"), "new model failed to start; starting the previous model again");
    match start(old).await {
        Ok(process) => SwapOutcome::Restored {
            process,
            error: new_error,
        },
        Err(old_error) => SwapOutcome::Failed {
            error: anyhow!(
                "new model failed to start ({new_error:#}); the previous model could not be \
                 started again either ({old_error:#})"
            ),
        },
    }
}

#[cfg(test)]
#[path = "model_swap_tests.rs"]
mod tests;
