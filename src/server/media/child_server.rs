//! A child process that serves HTTP on this machine: started, waited for, and stopped.

use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::server::llama_output::forward_sd_output;
use crate::server::llama_process::check_port_available;

/// Pause between looks at whether the server is up.
const READY_CHECK: Duration = Duration::from_millis(500);

/// How long to wait for the port of a server that has just been stopped to be given back.
const PORT_RELEASE_WAIT: Duration = Duration::from_secs(10);

/// Wait until `port` can be bound, up to `wait`. Windows gives a port back a moment after
/// the process that held it has gone, and a model switch starts the next server at once.
pub(super) async fn wait_for_free_port(port: u16, wait: Duration) -> Result<()> {
    let started = Instant::now();
    loop {
        match check_port_available(port).await {
            Err(error) if started.elapsed() >= wait => return Err(error),
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            Ok(()) => return Ok(()),
        }
    }
}

/// A running server and the means to talk to it.
pub(super) struct ChildServer {
    child: Mutex<Child>,
    base_url: String,
    pub(super) client: reqwest::Client,
    label: &'static str,
}

impl ChildServer {
    /// Start `command`, which must listen on `port`, and wait until `ready_path` answers.
    /// `label` names the server in the log.
    pub(super) async fn start(
        mut command: Command,
        label: &'static str,
        port: u16,
        ready_path: &str,
        startup_timeout: Duration,
    ) -> Result<Self> {
        wait_for_free_port(port, PORT_RELEASE_WAIT).await?;
        let mut child = command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("failed to start {label}"))?;
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(forward_sd_output(stdout));
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(forward_sd_output(stderr));
        }

        let server = ChildServer {
            child: Mutex::new(child),
            base_url: format!("http://127.0.0.1:{port}"),
            client: reqwest::Client::new(),
            label,
        };
        if let Err(error) = server.wait_until_ready(ready_path, startup_timeout).await {
            // llama-server is started next and needs the memory this one holds.
            server.kill().await;
            return Err(error);
        }
        Ok(server)
    }

    /// The address of `path` on this server.
    pub(super) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    async fn wait_until_ready(&self, ready_path: &str, timeout: Duration) -> Result<()> {
        let started = Instant::now();
        let url = self.url(ready_path);
        let label = self.label;
        loop {
            if let Some(status) = self.child.lock().await.try_wait()? {
                bail!("{label} exited during startup ({status}); see the log for its output");
            }
            let answer = self.client.get(&url).timeout(READY_CHECK * 4).send().await;
            if answer.is_ok_and(|r| r.status().is_success()) {
                tracing::info!(after = ?started.elapsed(), "{label} is ready");
                return Ok(());
            }
            if started.elapsed() >= timeout {
                bail!("{label} did not become ready within {timeout:?}");
            }
            tokio::time::sleep(READY_CHECK).await;
        }
    }

    pub(super) async fn is_alive(&self) -> bool {
        matches!(self.child.lock().await.try_wait(), Ok(None))
    }

    /// Stop the server and wait until it has gone, so that its memory is free.
    pub(super) async fn kill(&self) {
        match self.child.lock().await.kill().await {
            Ok(()) => tracing::info!("{} stopped", self.label),
            Err(error) => tracing::warn!(%error, "failed to stop {}", self.label),
        }
    }
}
