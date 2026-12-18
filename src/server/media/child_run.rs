//! Runs a generator program to its end, stopping it on a cancellation or a time limit.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use tokio::process::Command;
use tokio::time::Instant;

/// All a generator is given of this process's environment: enough to start and find the
/// GPU. Nothing else, so that no key or token reaches third-party code this way.
const KEPT: [&str; 7] = [
    "SYSTEMROOT",
    "PATH",
    "TEMP",
    "TMP",
    "HOME",
    "LD_LIBRARY_PATH",
    "CUDA_VISIBLE_DEVICES",
];
/// How often a running program is checked for a cancellation.
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// A command for `program` with nothing of this process's environment but `KEPT`.
pub(crate) fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for name in KEPT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

/// A command for a Python program that runs in `folder`, the folder of one job. Only the
/// script and its arguments are left to add.
pub(crate) fn python(python: &Path, folder: &Path) -> Command {
    let mut command = command(python);
    command
        // The weights are on disk already, and a saved Hugging Face token is not ours to send.
        .env("HF_HOME", folder)
        .env("HF_HUB_OFFLINE", "1")
        .env("HF_HUB_DISABLE_IMPLICIT_TOKEN", "1")
        // PyTorch asks for a user name to name its cache folder, and stops without one in
        // this environment. It is not the real one, and the cache goes with the job.
        .env("USERNAME", "inferix")
        .env("TORCHINDUCTOR_CACHE_DIR", folder.join("inductor"))
        .arg("-I")
        // The programs print symbols that a Windows console cannot.
        .args(["-X", "utf8"])
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    command
}

/// Run `command` to its end. `false` if it was stopped because `cancel` was set. `log` is
/// where the command's output goes, and `what` names the program in errors.
pub(crate) async fn finished(
    mut command: Command,
    what: &str,
    log: &Path,
    limit: Duration,
    cancel: &AtomicBool,
) -> Result<bool> {
    let mut child = command
        .spawn()
        .with_context(|| format!("the {what} did not start"))?;
    let deadline = Instant::now() + limit;
    loop {
        if let Ok(status) = tokio::time::timeout(CHECK_EVERY, child.wait()).await {
            let status = status?;
            if status.success() {
                return Ok(true);
            }
            let said = tokio::fs::read(log).await.unwrap_or_default();
            let said = String::from_utf8_lossy(&said);
            let last = said.lines().rev().find(|line| !line.trim().is_empty());
            tracing::warn!(
                program = what,
                output = last.unwrap_or(""),
                "generator failed"
            );
            bail!("the {what} failed ({status}); see the server log");
        }
        let cancelled = cancel.load(Ordering::SeqCst);
        if cancelled || Instant::now() >= deadline {
            child
                .kill()
                .await
                .with_context(|| format!("the {what} did not stop"))?;
            if cancelled {
                return Ok(false);
            }
            bail!("the {what} was not done within {limit:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quick() -> Command {
        if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit 3"]);
            command
        } else {
            let mut command = Command::new("sh");
            command.args(["-c", "exit 3"]);
            command
        }
    }

    fn slow() -> Command {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("ping");
            command.args(["-n", "30", "127.0.0.1"]);
            command
        } else {
            let mut command = Command::new("sleep");
            command.arg("30");
            command
        };
        command
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true);
        command
    }

    async fn run(command: Command, limit: Duration, cancelled: bool) -> Result<bool> {
        let cancel = AtomicBool::new(cancelled);
        finished(command, "test program", Path::new("no-log"), limit, &cancel).await
    }

    #[tokio::test]
    async fn a_program_that_fails_is_an_error() {
        let error = run(quick(), Duration::from_secs(30), false).await;
        assert!(error
            .unwrap_err()
            .to_string()
            .contains("test program failed"));
    }

    #[tokio::test]
    async fn a_program_that_hangs_is_stopped_at_the_limit() {
        let error = run(slow(), Duration::from_millis(100), false).await;
        assert!(error.unwrap_err().to_string().contains("not done within"));
    }

    #[tokio::test]
    async fn a_cancellation_stops_the_program() {
        assert!(!run(slow(), Duration::from_secs(30), true).await.unwrap());
    }
}
