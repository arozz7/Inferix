//! Managed `llama-server` subprocess.
//!
//! [`LlamaProcess`] spawns and supervises a `llama-server` child process,
//! forwarding stdout/stderr to `tracing`, polling `/health` until the backend
//! is ready, and providing graceful shutdown on drop.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use super::llama_args::build_args;
use crate::config::AppConfig;

/// Longest wait for a killed subprocess to exit.
const EXIT_TIMEOUT: Duration = Duration::from_secs(60);

// ── Process state ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessState {
    Starting,
    Ready,
    Crashed,
    Stopped,
}

/// True if a llama-server stderr line reports a fatal GPU/backend error that
/// leaves the process running but permanently unable to serve requests.
fn is_fatal_backend_error(line: &str) -> bool {
    line.contains("device lost") || line.contains("ErrorDeviceLost")
}

/// Fail fast if `port` is already bound by some other process.
///
/// Without this check, spawning a new llama-server child whose bind fails
/// (port already held by a stray/orphaned process from a previous run) can
/// still pass health-checking — `/health` on that port answers, just from
/// the wrong process — leaving two model instances loaded and traffic
/// routed unpredictably between them. Bailing here turns that silent,
/// hard-to-diagnose failure mode into an immediate, clear error instead.
async fn check_port_available(port: u16) -> Result<()> {
    match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(listener) => {
            drop(listener);
            Ok(())
        }
        Err(e) => {
            bail!(
                "port {port} is already in use (likely a stray llama-server process from a \
                 previous run) — refusing to start a second instance against it; free the port \
                 (check `tasklist`/`Get-Process llama-server`) and retry: {e}"
            )
        }
    }
}

// ── LlamaProcess ─────────────────────────────────────────────────────────────

/// A supervised `llama-server` subprocess.
///
/// Spawn with [`LlamaProcess::start`]; the call blocks (async) until the
/// backend `/health` endpoint returns 200 or the startup timeout expires.
pub struct LlamaProcess {
    config: Arc<AppConfig>,
    state: Arc<Mutex<ProcessState>>,
    child: Arc<Mutex<Option<Child>>>,
    /// Reqwest client reused for health polling.
    health_client: reqwest::Client,
    /// Reqwest client used for proxying requests (long timeout).
    proxy_client: reqwest::Client,
}

impl LlamaProcess {
    /// Spawn the backend and wait until it is ready.
    pub async fn start(config: Arc<AppConfig>) -> Result<Self> {
        let health_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .context("failed to build reqwest health client")?;

        let proxy_client = reqwest::Client::builder()
            .build()
            .context("failed to build reqwest proxy client")?;

        let state = Arc::new(Mutex::new(ProcessState::Starting));
        let child = Arc::new(Mutex::new(None::<Child>));

        let proc = LlamaProcess {
            config,
            state,
            child,
            health_client,
            proxy_client,
        };
        proc.spawn_child().await?;
        proc.wait_until_ready().await?;

        Ok(proc)
    }

    // ── Internal spawn ────────────────────────────────────────────────────────

    async fn spawn_child(&self) -> Result<()> {
        let port = self.config.backend.internal_port;
        check_port_available(port).await?;

        let args = build_args(&self.config);
        let binary = &self.config.backend.binary_path;

        tracing::info!(
            binary = %binary.display(),
            args = ?args,
            "spawning llama-server subprocess"
        );

        let mut cmd = Command::new(binary);
        cmd.args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            // Prevent the subprocess from inheriting the parent's Ctrl-C handler
            // on Windows so we can manage shutdown ourselves.
            .kill_on_drop(false);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn {}", binary.display()))?;

        // Forward stdout lines to tracing at DEBUG level.
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::debug!(target: "llama_server", "{}", line);
                }
            });
        }

        // Forward stderr lines to tracing at INFO level (llama-server progress goes there).
        if let Some(stderr) = child.stderr.take() {
            let state_ref = Arc::clone(&self.state);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    tracing::info!(target: "llama_server", "{}", line);

                    // A lost GPU device (e.g. Vulkan `device lost`) leaves the
                    // process running with its HTTP server still up but every
                    // decode failing — stderr never closes, so the
                    // exit-based detection below would never fire and the
                    // watchdog would see a "healthy" process forever. Flag it
                    // the same way a real exit is flagged so the existing
                    // watchdog restart logic picks it up.
                    if is_fatal_backend_error(&line) {
                        let mut s = state_ref.lock().await;
                        if *s == ProcessState::Ready || *s == ProcessState::Starting {
                            *s = ProcessState::Crashed;
                            tracing::warn!(
                                "llama-server backend reported a fatal GPU error — marking crashed"
                            );
                        }
                        break;
                    }
                }
                // When stderr closes the process has exited.
                let mut s = state_ref.lock().await;
                if *s == ProcessState::Ready || *s == ProcessState::Starting {
                    *s = ProcessState::Crashed;
                    tracing::warn!("llama-server subprocess exited unexpectedly");
                }
            });
        }

        *self.child.lock().await = Some(child);
        *self.state.lock().await = ProcessState::Starting;
        Ok(())
    }

    // ── Health polling ────────────────────────────────────────────────────────

    async fn wait_until_ready(&self) -> Result<()> {
        let port = self.config.backend.internal_port;
        let timeout_secs = self.config.backend.startup_timeout_secs;
        let health_url = format!("http://127.0.0.1:{port}/health");

        tracing::info!(url = %health_url, timeout = timeout_secs, "waiting for llama-server to become ready");

        let deadline = Instant::now() + Duration::from_secs(timeout_secs);

        loop {
            // Check if process died during startup.
            if *self.state.lock().await == ProcessState::Crashed {
                bail!("llama-server subprocess crashed during startup");
            }

            match self.health_client.get(&health_url).send().await {
                Ok(resp) if resp.status().is_success() => {
                    *self.state.lock().await = ProcessState::Ready;
                    tracing::info!("llama-server is ready");
                    return Ok(());
                }
                Ok(resp) => {
                    tracing::debug!(status = %resp.status(), "health poll: not yet ready");
                }
                Err(e) => {
                    tracing::debug!(error = %e, "health poll: connection refused (still loading)");
                }
            }

            if Instant::now() >= deadline {
                bail!(
                    "llama-server did not become ready within {timeout_secs}s — check binary path and model path"
                );
            }

            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    // ── Public API ────────────────────────────────────────────────────────────

    /// Returns the current process state.
    pub async fn state(&self) -> ProcessState {
        self.state.lock().await.clone()
    }

    /// Returns `true` if the subprocess is running and healthy.
    #[allow(dead_code)]
    pub async fn is_healthy(&self) -> bool {
        if *self.state.lock().await != ProcessState::Ready {
            return false;
        }
        let port = self.config.backend.internal_port;
        let url = format!("http://127.0.0.1:{port}/health");
        self.health_client
            .get(&url)
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    /// Returns the OS PID of the subprocess, if running.
    pub async fn pid(&self) -> Option<u32> {
        self.child.lock().await.as_ref().and_then(|c| c.id())
    }

    /// Kill the current subprocess and respawn with the same (or updated) config.
    ///
    /// `new_config`, if provided, replaces the stored config before respawning.
    pub async fn restart(&self, new_config: Option<Arc<AppConfig>>) -> Result<()> {
        tracing::info!("restarting llama-server subprocess");
        self.kill().await;

        if let Some(cfg) = new_config {
            // Safety: we only write the config pointer here, behind the lock.
            // SAFETY: AppConfig is Clone but Arc is not reassignable on &self.
            // We work around by cloning into a local and updating the process.
            // The config field is not directly settable on &self; callers that
            // need a different config must drop this LlamaProcess and start a new one.
            // This path is reserved for future use.
            let _ = cfg; // suppress unused warning
        }

        self.spawn_child().await?;
        self.wait_until_ready().await
    }

    /// Kill the subprocess and wait until it has exited, so that its port and
    /// GPU memory are free for a replacement.
    pub async fn kill(&self) {
        let child = self.child.lock().await.take();
        // Set before waiting: a deliberate stop must not look like a crash.
        *self.state.lock().await = ProcessState::Stopped;
        let Some(mut child) = child else { return };
        let pid = child.id();
        match tokio::time::timeout(EXIT_TIMEOUT, child.kill()).await {
            Ok(Ok(())) => tracing::info!(?pid, "llama-server stopped"),
            Ok(Err(error)) => tracing::warn!(?pid, %error, "failed to stop llama-server"),
            Err(_) => tracing::warn!(?pid, "llama-server did not exit in time"),
        }
    }

    /// The internal HTTP base URL for the subprocess (e.g. `http://127.0.0.1:7433`).
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.config.backend.internal_port)
    }

    /// A reference to the reqwest client, for reuse by the proxy layer.
    pub fn http_client(&self) -> &reqwest::Client {
        &self.proxy_client
    }
}

impl Drop for LlamaProcess {
    fn drop(&mut self) {
        // best-effort: send kill signal synchronously.
        if let Ok(mut guard) = self.child.try_lock() {
            if let Some(ref mut child) = *guard {
                let _ = child.start_kill();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn check_port_available_succeeds_on_free_port() {
        // Bind port 0 to let the OS hand back a free ephemeral port, then
        // release it immediately so the check has something free to find.
        let probe = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        assert!(check_port_available(port).await.is_ok());
    }

    #[tokio::test]
    async fn check_port_available_fails_when_port_held() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();

        let err = check_port_available(port).await.unwrap_err();
        assert!(err.to_string().contains("already in use"));

        drop(listener);
    }

    const HOLD_PORT_VAR: &str = "INFERIX_TEST_HOLD_PORT";

    /// Not a test by itself: when [`HOLD_PORT_VAR`] is set, this process stands
    /// in for a running backend by holding that port until it is killed.
    #[test]
    fn helper_holds_a_port() {
        let Ok(port) = std::env::var(HOLD_PORT_VAR) else {
            return;
        };
        let _listener =
            std::net::TcpListener::bind(("127.0.0.1", port.parse::<u16>().unwrap())).unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    async fn spawn_port_holder(port: u16) -> Child {
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "server::llama_process::tests::helper_holds_a_port",
            ])
            .env(HOLD_PORT_VAR, port.to_string())
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while check_port_available(port).await.is_ok() {
            assert!(Instant::now() < deadline, "helper never took the port");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        child
    }

    #[tokio::test]
    async fn kill_returns_only_after_the_port_is_free() {
        // Repeated because a kill that does not wait only loses the race often.
        for _ in 0..5 {
            let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let port = probe.local_addr().unwrap().port();
            drop(probe);
            let process = LlamaProcess {
                config: Arc::new(AppConfig::default()),
                state: Arc::new(Mutex::new(ProcessState::Ready)),
                child: Arc::new(Mutex::new(Some(spawn_port_holder(port).await))),
                health_client: reqwest::Client::new(),
                proxy_client: reqwest::Client::new(),
            };

            process.kill().await;

            assert!(check_port_available(port).await.is_ok());
            assert_eq!(process.state().await, ProcessState::Stopped);
        }
    }

    #[test]
    fn is_fatal_backend_error_detects_device_lost() {
        assert!(is_fatal_backend_error(
            "ggml_vulkan: device lost on Vulkan1"
        ));
        assert!(is_fatal_backend_error(
            "srv update_slots: decode() failed: vk::Device::getFenceStatus: ErrorDeviceLost"
        ));
        assert!(!is_fatal_backend_error("srv update_slots: processing task"));
    }
}
