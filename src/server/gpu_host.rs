//! The server's side of the GPU slot: stopping and starting the two backends, and the
//! gate chat requests pass through.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures::future::BoxFuture;
use futures::FutureExt;

use super::hold::Hold;
use super::llama_process::LlamaProcess;
use super::media::media_process::MediaProcess;
use super::media::slot::{ChatGate, GpuHost};
use super::AppState;
use crate::config::{apply_definition, MediaModel};
use crate::model::registry::ModelRegistry;

impl GpuHost for AppState {
    type Process = MediaProcess;

    fn chat_replies(&self) -> i64 {
        self.metrics.active_requests.load(Ordering::SeqCst)
    }

    fn stop_llm(&self) -> BoxFuture<'_, ()> {
        async move { self.process_snapshot().await.kill().await }.boxed()
    }

    fn restore_llm(&self) -> BoxFuture<'_, Result<()>> {
        async move {
            let process = LlamaProcess::start(self.config_snapshot().await).await?;
            *self.process.write().await = Arc::new(process);
            Ok(())
        }
        .boxed()
    }

    fn start_media<'a>(&'a self, model: &'a MediaModel) -> BoxFuture<'a, Result<MediaProcess>> {
        async move {
            let output = self.base_config.logging.log_dir.join("sd-output");
            MediaProcess::start(&self.base_config.media, model, &output).await
        }
        .boxed()
    }

    fn stop_media<'a>(&'a self, process: MediaProcess) -> BoxFuture<'a, ()> {
        async move { process.kill().await }.boxed()
    }

    fn media_alive<'a>(&'a self, process: &'a MediaProcess) -> BoxFuture<'a, bool> {
        process.is_alive().boxed()
    }
}

impl AppState {
    /// Must a chat request for `requested` wait? `Some` means answer 503, and says why:
    /// the GPU is busy with media jobs, or a model change has just been started.
    pub(crate) async fn hold_for_model(&self, requested: &str) -> Option<Hold> {
        let quiet = Duration::from_secs(self.base_config.media.quiet_period_secs);
        let hold = match self.gpu.chat_gate(quiet) {
            ChatGate::Busy(wait) => Some(Hold::from(wait)),
            ChatGate::Reclaim => {
                self.take_gpu_back(requested).await;
                Some(Hold::ModelLoading)
            }
            ChatGate::Serve => {
                let current = self.current_model_name().await;
                let models = &self.base_config.models;
                let switching = !ModelRegistry::matches_current(requested, &current, models)
                    && self.trigger_model_switch(requested).await;
                switching.then_some(Hold::ModelLoading)
            }
        };
        if let Some(hold) = hold {
            tracing::info!(
                reason = hold.code(),
                retry_after = hold.retry_after_secs(),
                "chat request held"
            );
        }
        hold
    }

    /// Replace the idle image model with the language model the client asked for, or
    /// with the one that ran before if the name is not known.
    async fn take_gpu_back(&self, requested: &str) {
        let current = self.config_snapshot().await;
        let name = self.current_model_name().await;
        let models = &self.base_config.models;
        let wanted = if ModelRegistry::matches_current(requested, &name, models) {
            current
        } else {
            ModelRegistry::resolve(requested, &self.base_config)
                .map(|def| Arc::new(apply_definition(&self.base_config, &def)))
                .unwrap_or(current)
        };
        if self
            .switching
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.spawn_switch(wanted);
        }
    }
}
