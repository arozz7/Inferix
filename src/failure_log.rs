//! Records why a command failed, so that the log file explains it.

use anyhow::Result;

/// Log the error in `result`, if any, and hand the result back.
pub fn log_failure<T>(result: Result<T>) -> Result<T> {
    if let Err(error) = &result {
        let error = format!("{error:#}");
        tracing::error!(error, "Inferix stopped with an error");
    }
    result
}
