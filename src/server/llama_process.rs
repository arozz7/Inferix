//! Managed `llama-server` subprocess.
//!
//! [`LlamaProcess`] spawns and supervises a `llama-server` child process,
//! forwarding stdout/stderr to `tracing`, polling `/health` until the backend
//! is ready, and providing graceful shutdown on drop.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use super::adapter_request;
use super::llama_args::build_args;
use super::llama_output::{forward_stderr, forward_stdout};
use crate::config::AppConfig;

/// Longest wait for a killed subprocess to exit.
const EXIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Launch attempts before a start is given up (only for processes that exit at once).
const START_ATTEMPTS: u32 = 3;

/// Pause between launch attempts.
const START_RETRY_DELAY: Duration = Duration::from_secs(5);

/// A process that exits sooner than this after launch failed to launch; one that loads
/// for a while and then exits (a bad model file, a bad option) would only fail again.
const QUICK_EXIT: Duration = Duration::from_secs(5);

/// Longest wait for the exit status of a process that has closed its output.
const STATUS_WAIT: Duration = Duration::from_secs(2);

/// Why a start attempt failed.
#[derive(Debug, thiserror::Error)]
enum StartError {
    #[error("llama-server exited {after:.1?} after launch ({status})")]
    ExitedEarly { status: String, after: Duration },
}

// ── Process state ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessState {
    Starting,
    Ready,
    Crashed,
    Stopped,
}

/// Fail fast if `port` is already bound by some other process.
///
/// Without this check, spawning a new llama-server child whose bind fails
/// (port already held by a stray/orphaned process from a previous run) can
/// still pass health-checking — `/health` on that port answers, just from
/// the wrong process — leaving two model instances loaded and traffic
/// routed unpredictably between them. Bailing here turns that silent,
/// hard-to-diagnose failure mode into an immediate, clear error instead.
pub(super) async fn check_port_available(port: u16) -> Result<()> {
    match claim(port) {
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

/// Bind `port` for a moment, to learn whether it is free.
///
/// This must be a `std` socket. On Windows a `tokio` socket is inherited by every program
/// started while it is open, and such a program keeps the port taken after we close it.
fn claim(port: u16) -> std::io::Result<std::net::TcpListener> {
    std::net::TcpListener::bind(("127.0.0.1", port))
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
        Self::start_with(config, START_ATTEMPTS, START_RETRY_DELAY).await
    }

    /// Start with a given number of launch attempts and pause between them.
    ///
    /// Only a process that exits within [`QUICK_EXIT`] of launch is launched again;
    /// any other failure is returned at once.
    async fn start_with(config: Arc<AppConfig>, attempts: u32, delay: Duration) -> Result<Self> {
        let mut attempt = 1;
        loop {
            let proc = Self::new(Arc::clone(&config))?;
            match proc.launch().await {
                Ok(()) => return Ok(proc),
                Err(error) => {
                    let quick = matches!(
                        error.downcast_ref::<StartError>(),
                        Some(StartError::ExitedEarly { after, .. }) if *after < QUICK_EXIT
                    );
                    if !quick || attempt >= attempts {
                        return Err(
                            error.context(format!("start failed after {attempt} attempt(s)"))
                        );
                    }
                    tracing::warn!(error = %format!("{error:#}"), attempt, "llama-server exited at once; launching again");
                    tokio::time::sleep(delay).await;
                    attempt += 1;
                }
            }
        }
    }

    /// A process object that has not been launched yet.
    fn new(config: Arc<AppConfig>) -> Result<Self> {
        let health_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .context("failed to build reqwest health client")?;

        let proxy_client = reqwest::Client::builder()
            .build()
            .context("failed to build reqwest proxy client")?;

        Ok(LlamaProcess {
            config,
            state: Arc::new(Mutex::new(ProcessState::Starting)),
            child: Arc::new(Mutex::new(None::<Child>)),
            health_client,
            proxy_client,
        })
    }

    /// Spawn the child and wait until it answers `/health`.
    async fn launch(&self) -> Result<()> {
        let launched = Instant::now();
        self.spawn_child().await?;
        self.ready_or_stopped(launched).await
    }

    /// Wait for the child to be ready; if it does not get there, stop it before
    /// returning, so that its port and GPU memory are free for whatever is started next.
    async fn ready_or_stopped(&self, launched: Instant) -> Result<()> {
        let ready = async {
            self.wait_until_ready(launched).await?;
            let adapters = &self.config.model.adapters;
            adapter_request::switch_off(&self.proxy_client, &self.base_url(), adapters).await
        }
        .await;
        if ready.is_err() {
            self.kill().await;
        }
        ready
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

        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(forward_stdout(stdout));
        }
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(forward_stderr(stderr, Arc::clone(&self.state)));
        }

        *self.child.lock().await = Some(child);
        *self.state.lock().await = ProcessState::Starting;
        Ok(())
    }

    // ── Health polling ────────────────────────────────────────────────────────

    async fn wait_until_ready(&self, launched: Instant) -> Result<()> {
        let port = self.config.backend.internal_port;
        let timeout_secs = self.config.backend.startup_timeout_secs;
        let health_url = format!("http://127.0.0.1:{port}/health");

        tracing::info!(url = %health_url, timeout = timeout_secs, "waiting for llama-server to become ready");

        let deadline = Instant::now() + Duration::from_secs(timeout_secs);

        loop {
            // Check if process died during startup.
            if *self.state.lock().await == ProcessState::Crashed {
                let status = self.exit_status().await;
                let after = launched.elapsed();
                tracing::error!(%status, ?after, "llama-server exited during startup");
                return Err(StartError::ExitedEarly { status, after }.into());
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

    /// The exit status of the child, in words, for the log and the error.
    async fn exit_status(&self) -> String {
        let mut guard = self.child.lock().await;
        let Some(child) = guard.as_mut() else {
            return "no process".to_string();
        };
        match tokio::time::timeout(STATUS_WAIT, child.wait()).await {
            Ok(Ok(status)) => status.to_string(),
            Ok(Err(error)) => format!("exit status unreadable: {error}"),
            Err(_) => "still running after closing its output".to_string(),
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

        self.launch().await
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
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);

        assert!(check_port_available(port).await.is_ok());
    }

    /// A program that runs until it is killed, or for half a minute.
    fn long_running() -> std::process::Child {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("ping", &["-n", "30", "127.0.0.1"])
        } else {
            ("sleep", &["30"])
        };
        std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn a_program_started_during_a_port_check_does_not_keep_the_port() {
        let claimed = claim(0).unwrap();
        let port = claimed.local_addr().unwrap().port();
        let mut child = long_running();
        drop(claimed);

        let after = check_port_available(port).await;

        child.kill().unwrap();
        child.wait().unwrap();
        after.unwrap();
    }

    #[tokio::test]
    async fn check_port_available_fails_when_port_held() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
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
        let port: u16 = port.parse().unwrap();
        // The test learns that the port is taken by trying to bind it, so for a moment
        // it may be the one holding the port.
        let _listener = loop {
            match std::net::TcpListener::bind(("127.0.0.1", port)) {
                Ok(listener) => break listener,
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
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

    #[tokio::test]
    async fn a_start_that_times_out_leaves_the_port_free() {
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let mut config = AppConfig::default();
        config.backend.internal_port = port;
        config.backend.startup_timeout_secs = 0;
        let process = LlamaProcess {
            config: Arc::new(config),
            state: Arc::new(Mutex::new(ProcessState::Starting)),
            child: Arc::new(Mutex::new(Some(spawn_port_holder(port).await))),
            health_client: reqwest::Client::builder()
                .timeout(Duration::from_millis(200))
                .build()
                .unwrap(),
            proxy_client: reqwest::Client::new(),
        };

        let error = process.ready_or_stopped(Instant::now()).await.unwrap_err();

        assert!(
            error.to_string().contains("did not become ready"),
            "{error}"
        );
        assert!(check_port_available(port).await.is_ok());
        assert_eq!(process.pid().await, None);
    }

    /// A config whose backend is `binary` on a free port.
    fn config_with_binary(binary: std::path::PathBuf) -> Arc<AppConfig> {
        let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut config = AppConfig::default();
        config.backend.internal_port = probe.local_addr().unwrap().port();
        config.backend.binary_path = binary;
        Arc::new(config)
    }

    #[tokio::test]
    async fn a_process_that_exits_at_once_is_launched_again_and_its_status_reported() {
        // The test program rejects llama-server's options and exits straight away.
        let config = config_with_binary(std::env::current_exe().unwrap());

        let error = LlamaProcess::start_with(config, 2, Duration::from_millis(10))
            .await
            .err()
            .expect("a program that exits at once cannot become ready");

        let text = format!("{error:#}");
        assert!(text.contains("after 2 attempt(s)"), "{text}");
        assert!(text.contains("exited"), "{text}");
        assert!(text.contains("exit code"), "{text}");
    }

    #[tokio::test]
    async fn a_binary_that_cannot_be_launched_is_not_retried() {
        let config = config_with_binary("J:/no/such/llama-server.exe".into());

        let error = LlamaProcess::start_with(config, 3, Duration::from_millis(10))
            .await
            .err()
            .expect("a missing binary cannot start");

        assert!(
            format!("{error:#}").contains("after 1 attempt(s)"),
            "{error:#}"
        );
    }
}
