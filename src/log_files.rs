//! Naming and retention of the rolling operational log files.

use std::path::Path;
use std::time::{Duration, SystemTime};

/// File name prefix of the operational log (`inferix.<YYYY-MM-DD>.log`).
pub const LOG_PREFIX: &str = "inferix";

/// Prefix used before the project was renamed. Still swept by retention so old
/// files do not accumulate forever.
const LEGACY_LOG_PREFIX: &str = "turboquant";

/// Whether `name` is an operational log file written by this server.
fn is_own_log_file(name: &str) -> bool {
    name.ends_with(".log")
        && [LOG_PREFIX, LEGACY_LOG_PREFIX]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// Delete log files in `log_dir` whose last-modified time is older than
/// `retention_days` days. Skips files it cannot stat or remove, printing a
/// warning instead of aborting.
pub fn cleanup_old_logs(log_dir: &Path, retention_days: u32) {
    let cutoff = match SystemTime::now()
        .checked_sub(Duration::from_secs(u64::from(retention_days) * 86_400))
    {
        Some(t) => t,
        None => return,
    };

    let Ok(entries) = std::fs::read_dir(log_dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();

        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !is_own_log_file(name) {
            continue;
        }

        let modified = match entry.metadata().and_then(|m| m.modified()) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("warn: could not stat log file {}: {e}", path.display());
                continue;
            }
        };

        if modified < cutoff {
            if let Err(e) = std::fs::remove_file(&path) {
                eprintln!(
                    "warn: could not remove old log file {}: {e}",
                    path.display()
                );
            } else {
                eprintln!("info: removed old log file: {}", path.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_and_legacy_log_files_are_recognised() {
        assert!(is_own_log_file("inferix.2026-11-27.log"));
        assert!(is_own_log_file("turboquant.2026-08-01.log"));
    }

    #[test]
    fn unrelated_files_are_left_alone() {
        assert!(!is_own_log_file("conversations.2026-11-27.jsonl"));
        assert!(!is_own_log_file("inferix.toml"));
        assert!(!is_own_log_file("other.2026-11-27.log"));
        assert!(!is_own_log_file(""));
    }
}
