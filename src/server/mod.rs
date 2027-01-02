//! HTTP server — OpenAI and Anthropic compatible API on a single axum router.
//!
//! Both endpoint families are always active on the same port:
//!
//! | Method | Path                     | Protocol  |
//! |--------|--------------------------|-----------|
//! | GET    | `/v1/models`             | both      |
//! | POST   | `/v1/chat/completions`   | OpenAI    |
//! | POST   | `/v1/messages`           | Anthropic |
//! | POST   | `/v1/images/generations` | OpenAI    |
//! | POST   | `/v1/images/background-removal` | Inferix |
//! | POST   | `/v1/images/upscale` | Inferix |
//! | POST   | `/v1/images/reflection-removal` | Inferix |
//! | POST   | `/v1/images/similarity` | Inferix |
//! | POST   | `/v1/3d/generations` | Inferix |
//! | POST   | `/v1/video/generations`  | Inferix   |
//! | POST   | `/v1/video/upscale`      | Inferix   |
//! | POST   | `/v1/audio/voices/design` and `/speak` | Inferix |
//! | GET    | `/health`                | both      |
//! | GET    | `/metrics`               | Prometheus|
//! | GET    | `/v1/admin/stats`        | both      |
//! | GET    | `/v1/admin/status`       | both      |
//! | POST   | `/v1/admin/restart`      | both      |
//! | POST   | `/v1/admin/load`         | both      |
//!
//! Every request passes the access check in [`access`].

mod access;
mod access_guard;
#[cfg(test)]
mod access_guard_tests;
#[cfg(test)]
mod access_tests;
mod adapter_request;
#[cfg(test)]
mod adapter_request_tests;
mod anthropic_reply;
#[cfg(test)]
mod anthropic_reply_tests;
mod anthropic_request;
#[cfg(test)]
mod anthropic_request_tests;
pub mod capabilities;
mod client_request;
mod error;
mod gpu_host;
mod hold;
#[cfg(test)]
mod hold_tests;
mod listener;
mod llama_args;
mod llama_output;
pub mod llama_process;
mod media;
mod model_availability;
mod model_swap;
mod openai_reply;
#[cfg(test)]
mod openai_reply_tests;
mod openai_request;
#[cfg(test)]
mod openai_request_tests;
pub mod profiles;
pub mod proxy;
mod relay;
mod reply_summary;
#[cfg(test)]
mod reply_summary_tests;
mod request_limit;
#[cfg(test)]
mod request_limit_tests;
mod routes;
mod sse;
mod sse_decoder;
#[cfg(test)]
mod sse_decoder_tests;
mod startup_launch;
#[cfg(test)]
mod test_support;
mod tracking;
pub mod types;
mod upstream;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use tokio::sync::RwLock;
use tracing::info;

use crate::config::{apply_definition, AppConfig, StartupReport};
use crate::conversation_log::ConversationLogger;
use crate::metrics::MetricsCollector;
use crate::model::registry::ModelRegistry;
use access::AccessPolicy;
use access_guard::{guard, serve_with_peers};
use llama_process::{LlamaProcess, ProcessState};
use media::media_process::MediaProcess;
use media::slot::GpuSlot;
use media::video_jobs::VideoJobs;
use model_swap::SwapOutcome;
use request_limit::allow_large_requests;

/// Shared state injected into every request handler via axum `State`.
///
/// `process` and `config` are behind `RwLock` so the admin API can hot-swap
/// the backend and update the model path without restarting the server.
#[derive(Clone)]
pub struct AppState {
    /// The running llama-server subprocess. Swapped on `POST /v1/admin/load`.
    pub process: Arc<RwLock<Arc<LlamaProcess>>>,
    /// Configuration of the running model. Replaced on every model switch.
    pub config: Arc<RwLock<Arc<AppConfig>>>,
    /// Configuration read at startup; every model switch starts from it.
    pub base_config: Arc<AppConfig>,
    /// Which startup model runs, and the ones passed over before it.
    pub startup: Arc<StartupReport>,
    /// Rolling request metrics + GPU telemetry.
    pub metrics: Arc<MetricsCollector>,
    /// Set to `true` while a model switch is in progress.
    ///
    /// Handlers check this flag and return 503 when switching; clients should
    /// retry with a short back-off (the switch typically takes 30–180 s).
    pub switching: Arc<AtomicBool>,
    /// Timestamp of the most recent completed inference request.
    ///
    /// Used by the quiet-period check in [`AppState::trigger_model_switch`]: a switch
    /// is held back while the model has been used within `model_idle_timeout_secs`.
    pub last_request_at: Arc<Mutex<Instant>>,
    /// Conversation logger — appends full prompt + response as JSON lines.
    /// No-op when `log_conversations = false` in config.
    pub conv_logger: Arc<ConversationLogger>,
    /// Whether the language model or an image model has the GPU.
    pub(crate) gpu: Arc<GpuSlot<MediaProcess>>,
    /// Video jobs, waiting, running and finished. Kept in memory only.
    pub(crate) video_jobs: Arc<VideoJobs>,
    pub(crate) mesh_jobs: Arc<media::jobs::Jobs<routes::mesh::MeshDetails>>,
    pub(crate) music_jobs: Arc<media::jobs::Jobs<routes::music::MusicDetails>>,
    /// Video clips being made sharper and larger.
    pub(crate) video_upscale_jobs:
        Arc<media::jobs::Jobs<routes::video_upscale::VideoUpscaleDetails>>,
    /// Voices being made and lines being spoken in them.
    pub(crate) voice_jobs: Arc<media::jobs::Jobs<routes::voice_design::VoiceDetails>>,
    /// Tracks being split into stems.
    pub(crate) stems_jobs:
        Arc<media::jobs::Jobs<routes::stems::StemsDetails, media::stems_process::StemFiles>>,
}

impl AppState {
    /// Clone the current `Arc<LlamaProcess>` without holding the lock longer
    /// than necessary. Use for short-lived read access in request handlers.
    pub async fn process_snapshot(&self) -> Arc<LlamaProcess> {
        self.process.read().await.clone()
    }

    /// Clone the current `Arc<AppConfig>`.
    pub async fn config_snapshot(&self) -> Arc<AppConfig> {
        self.config.read().await.clone()
    }

    /// Record that an inference request just completed.
    ///
    /// Call this once per successful chat request (before returning the response)
    /// so the idle guard knows the model is actively in use.
    pub fn touch_last_request(&self) {
        if let Ok(mut t) = self.last_request_at.lock() {
            *t = Instant::now();
        }
    }

    /// Short name of the currently-loaded model (file stem of `model_path`).
    pub async fn current_model_name(&self) -> String {
        let cfg = self.config_snapshot().await;
        cfg.model
            .model_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("local-model")
            .to_string()
    }

    /// Stop the running model and start the one in `new_config`.
    ///
    /// If the new model does not start, the previous model is started again so
    /// that the server is never left without a model; the error is still returned.
    pub async fn swap_model(&self, new_config: Arc<AppConfig>) -> anyhow::Result<()> {
        // Take the GPU from an image model, and keep image jobs out until done.
        let _gpu = self.gpu.release(self).await;
        let old_config = self.config_snapshot().await;
        self.process_snapshot().await.kill().await;
        // Update the config first so the status endpoint shows the incoming model.
        *self.config.write().await = Arc::clone(&new_config);

        match model_swap::start_or_restore(new_config, Arc::clone(&old_config), LlamaProcess::start)
            .await
        {
            SwapOutcome::Switched(process) => {
                *self.process.write().await = Arc::new(process);
                Ok(())
            }
            SwapOutcome::Restored { process, error } => {
                *self.config.write().await = old_config;
                *self.process.write().await = Arc::new(process);
                Err(error.context("the previous model was started again"))
            }
            SwapOutcome::Failed { error } => {
                *self.config.write().await = old_config;
                Err(error)
            }
        }
    }

    /// Attempt to switch to the named model.
    ///
    /// Returns `true` when a switch was triggered (caller should return 503).
    /// Returns `false` when the name cannot be resolved (caller proceeds normally).
    ///
    /// The actual model load runs on a background Tokio task; `switching` is
    /// reset to `false` once the new process is ready (or on failure).
    pub async fn trigger_model_switch(&self, name: &str) -> bool {
        let config = self.config_snapshot().await;

        let Some(def) = ModelRegistry::resolve(name, &self.base_config) else {
            tracing::warn!(model = %name, "model not found in registry or models_dir — ignoring switch request");
            return false;
        };

        // A registry name can differ from the file name of the loaded model;
        // reloading identical settings would only interrupt the client.
        let new_config = apply_definition(&self.base_config, &def);
        if new_config.same_settings(&config) {
            return false;
        }

        // Hold the switch back while a reply is being generated, or (when a quiet
        // period is configured) while the model has been used recently.
        let idle = self
            .last_request_at
            .lock()
            .map(|t| t.elapsed())
            .unwrap_or_default();
        let active = self.metrics.active_requests.load(Ordering::Relaxed);
        if let Err(block) =
            model_swap::may_switch(active, idle, config.model.model_idle_timeout_secs)
        {
            tracing::info!(
                model = %name,
                ?block,
                idle_secs = idle.as_secs(),
                required_idle_secs = config.model.model_idle_timeout_secs,
                "model switch held back"
            );
            return false;
        }

        // CAS: set switching false→true. If already true, a switch is in flight.
        if self
            .switching
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            tracing::info!(model = %name, "model switch already in progress");
            return true;
        }

        self.spawn_switch(Arc::new(new_config));
        true
    }

    /// Load `new_config` on a background task. The caller has set `switching`.
    pub(super) fn spawn_switch(&self, new_config: Arc<AppConfig>) {
        let state = self.clone();
        tokio::spawn(async move {
            let model_display = new_config.model.model_path.display().to_string();
            tracing::info!(model = %model_display, "model switch started");

            match state.swap_model(new_config).await {
                Ok(()) => tracing::info!(model = %model_display, "model switch complete"),
                Err(e) => {
                    tracing::error!(error = %format!("{e:#}"), model = %model_display, "model switch failed");
                }
            }

            state.switching.store(false, Ordering::SeqCst);
        });
    }
}

/// How long a finished video job, and its clip, is kept.
const VIDEO_KEEP: std::time::Duration = std::time::Duration::from_secs(3600);

/// Build the axum router with all API routes mounted.
pub fn build_router(state: AppState) -> Router {
    let router = Router::new()
        // ── Inference ─────────────────────────────────────────────────────────
        .route("/v1/models", get(routes::models::list_models))
        .route("/v1/models/profiles", get(routes::profiles::list))
        .route("/v1/models/recommend", get(routes::profiles::pick))
        .route("/v1/capabilities", get(routes::capabilities::list))
        .route("/v1/recommend", get(routes::capabilities::recommend))
        .route(
            "/v1/chat/completions",
            post(routes::openai::chat_completions),
        )
        .route("/v1/messages", post(routes::anthropic::create_message))
        .route("/v1/images/generations", post(routes::images::generations))
        .route("/v1/images/edits", post(routes::images::edits))
        .route(
            "/v1/images/background-removal",
            post(routes::background::create),
        )
        .route("/v1/images/upscale", post(routes::upscale::create))
        .route(
            "/v1/images/reflection-removal",
            post(routes::reflection::create),
        )
        .route("/v1/images/similarity", post(routes::similarity::create))
        .route("/v1/images/segment", post(routes::segment::create))
        .route("/v1/3d/generations", post(routes::mesh::create))
        .route("/v1/3d/jobs/:id", get(routes::mesh::status))
        .route("/v1/3d/jobs/:id/content", get(routes::mesh::content))
        .route("/v1/3d/jobs/:id/cancel", post(routes::mesh::cancel))
        .route("/v1/video/generations", post(routes::video::create))
        .route("/v1/video/upscale", post(routes::video_upscale::create))
        .route(
            "/v1/video/upscale/jobs/:id",
            get(routes::video_upscale::status),
        )
        .route(
            "/v1/video/upscale/jobs/:id/content",
            get(routes::video_upscale::content),
        )
        .route(
            "/v1/video/upscale/jobs/:id/cancel",
            post(routes::video_upscale::cancel),
        )
        .route("/v1/video/jobs/:id", get(routes::video::status))
        .route("/v1/video/jobs/:id/content", get(routes::video::content))
        .route("/v1/video/jobs/:id/cancel", post(routes::video::cancel))
        .route("/v1/audio/speech", post(routes::speech::create))
        .route(
            "/v1/audio/voices/design",
            post(routes::voice_design::design),
        )
        .route(
            "/v1/audio/voices/speak",
            post(routes::voice_design::speak_line),
        )
        .route(
            "/v1/audio/voices/jobs/:id",
            get(routes::voice_design::status),
        )
        .route(
            "/v1/audio/voices/jobs/:id/content",
            get(routes::voice_design::content),
        )
        .route(
            "/v1/audio/voices/jobs/:id/cancel",
            post(routes::voice_design::cancel),
        )
        .route("/v1/audio/sfx", post(routes::sfx::create))
        .route("/v1/audio/music", post(routes::music::create))
        .route(
            "/v1/audio/perform",
            // A guide arrives as base64 in JSON: a long stem is well past the usual limit.
            post(routes::music::perform).layer(DefaultBodyLimit::max(
                media::music_perform::MAX_REQUEST_BYTES,
            )),
        )
        .route("/v1/audio/music/jobs/:id", get(routes::music::status))
        .route(
            "/v1/audio/music/jobs/:id/content",
            get(routes::music::content),
        )
        .route(
            "/v1/audio/music/jobs/:id/cancel",
            post(routes::music::cancel),
        )
        .route("/v1/audio/midi", post(routes::notes::transcribe))
        .route("/v1/audio/notes", post(routes::notes::replay))
        .route(
            "/v1/audio/notes/instruments",
            get(routes::notes::instruments),
        )
        .route("/v1/audio/stems", post(routes::stems::create))
        .route("/v1/audio/stems/jobs/:id", get(routes::stems::status))
        .route(
            "/v1/audio/stems/jobs/:id/content/:stem",
            get(routes::stems::content),
        )
        .route(
            "/v1/audio/stems/jobs/:id/cancel",
            post(routes::stems::cancel),
        )
        .route("/v1/media/models", get(routes::media_models::list))
        // ── Observability ─────────────────────────────────────────────────────
        .route("/health", get(routes::metrics::health))
        .route("/metrics", get(routes::metrics::prometheus_metrics))
        .route("/v1/admin/stats", get(routes::metrics::admin_stats))
        // ── Admin ─────────────────────────────────────────────────────────────
        .route("/v1/admin/status", get(routes::admin::status))
        .route("/v1/admin/restart", post(routes::admin::restart))
        .route("/v1/admin/load", post(routes::admin::load));
    let policy = AccessPolicy::new(&state.base_config.server);
    let router = allow_large_requests(router).with_state(state.clone());
    let router = router.layer(axum::middleware::from_fn_with_state(
        state,
        model_availability::fallback_header,
    ));
    guard(router, policy)
}

/// Polls the subprocess state every 5 s and restarts it when a crash is detected.
///
/// Uses the same `switching` flag as model hot-swaps so in-flight and incoming
/// requests receive clean 503 + Retry-After responses while the restart is in
/// progress (up to 3 attempts, 15 s apart before giving up).
async fn crash_watchdog(state: AppState) {
    let mut ticker = tokio::time::interval(Duration::from_secs(5));
    ticker.tick().await; // skip the immediate first tick

    loop {
        ticker.tick().await;

        // Don't interfere with an in-progress model switch or a prior restart.
        if state.switching.load(Ordering::SeqCst) {
            continue;
        }

        let proc = state.process_snapshot().await;
        if proc.state().await != ProcessState::Crashed {
            continue;
        }

        // CAS switching false→true so request handlers return 503 + Retry-After.
        if state
            .switching
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            continue;
        }

        tracing::warn!("watchdog: llama-server crashed — restarting (503 gate open)");

        let state_ref = state.clone();
        tokio::spawn(async move {
            for attempt in 1u32..=3 {
                match proc.restart(None).await {
                    Ok(()) => {
                        tracing::info!(attempt, "watchdog: llama-server restarted successfully");
                        break;
                    }
                    Err(e) => {
                        tracing::error!(error = %e, attempt, "watchdog: restart attempt failed");
                        if attempt < 3 {
                            tokio::time::sleep(Duration::from_secs(15)).await;
                        } else {
                            tracing::error!("watchdog: giving up after 3 restart attempts — server will remain unavailable");
                        }
                    }
                }
            }
            state_ref.switching.store(false, Ordering::SeqCst);
        });
    }
}

/// Start the llama-server subprocess, build the router, and serve until interrupted.
pub async fn serve(config: AppConfig) -> Result<()> {
    let host = config.server.host.clone();
    let port = config.server.port;
    let restart_on_crash = config.backend.restart_on_crash;

    info!(host = %host, port, "starting Inferix");

    let base_config = Arc::new(config);
    let plan = crate::config::plan(&base_config);
    for skipped in &plan.skipped {
        tracing::warn!(model = %skipped.model, reason = %skipped.reason, "startup model unavailable");
    }
    let (process, config, startup) =
        startup_launch::first_to_start(plan, LlamaProcess::start).await?;
    if startup.fell_back() {
        tracing::warn!(
            wanted = startup.wanted.as_deref().unwrap_or(""),
            loaded = %startup.loaded,
            "started with a model after the first choice"
        );
    }

    info!(
        internal_port = config.backend.internal_port,
        "llama-server ready; starting API server"
    );

    let metrics = MetricsCollector::start();

    let conv_logger = ConversationLogger::new(
        config.logging.log_dir.clone(),
        config.logging.log_conversations,
    )
    .context("failed to create conversation logger")?;

    if conv_logger.is_enabled() {
        info!(
            "conversation logging enabled — writing to {}/conversations.<date>.jsonl",
            config.logging.log_dir.display()
        );
    }

    let switching = Arc::new(AtomicBool::new(false));
    let state = AppState {
        gpu: Arc::new(GpuSlot::new(Arc::clone(&switching))),
        video_jobs: Arc::new(VideoJobs::new("vid", VIDEO_KEEP)),
        mesh_jobs: Arc::new(media::jobs::Jobs::new("mesh", VIDEO_KEEP)),
        music_jobs: Arc::new(media::jobs::Jobs::new("music", VIDEO_KEEP)),
        stems_jobs: Arc::new(media::jobs::Jobs::new("stems", VIDEO_KEEP).holding(2)),
        video_upscale_jobs: Arc::new(media::jobs::Jobs::new("vup", VIDEO_KEEP).holding(2)),
        voice_jobs: Arc::new(media::jobs::Jobs::new("qtts", VIDEO_KEEP).holding(20)),
        process: Arc::new(RwLock::new(Arc::new(process))),
        base_config,
        config: Arc::new(RwLock::new(config)),
        startup: Arc::new(startup),
        metrics,
        switching,
        last_request_at: Arc::new(Mutex::new(Instant::now())),
        conv_logger: Arc::new(conv_logger),
    };

    if restart_on_crash {
        tokio::spawn(crash_watchdog(state.clone()));
    }

    let router = build_router(state);

    let bind_addr = format!("{host}:{port}");
    let listener = listener::bind(&bind_addr)
        .await
        .with_context(|| format!("failed to bind to {bind_addr}"))?;

    info!(addr = %listener.local_addr().unwrap(), "API server listening");
    media::temp_sweep::spawn();

    serve_with_peers(listener, router, async {
        let _ = tokio::signal::ctrl_c().await;
        info!("shutdown signal received");
    })
    .await
    .context("server error")?;

    Ok(())
}
