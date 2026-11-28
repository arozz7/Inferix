//! Metrics and the conversation log for one request.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use crate::conversation_log::{now_iso8601, ConversationEntry, ConversationLogger, LogMessage};
use crate::metrics::{MetricsCollector, RequestMetrics};
use crate::server::reply_summary::ReplySummary;

/// What is known about a request before the backend answers.
pub struct RequestInfo {
    pub id: String,
    /// Short name of the loaded model.
    pub model: String,
    /// `"openai"` or `"anthropic"`.
    pub protocol: &'static str,
    pub stream: bool,
    pub messages: Vec<LogMessage>,
}

/// Follows one request from start to finish.
///
/// The request counts as active until this value is dropped, however it ends.
pub struct RequestTracker {
    metrics: Arc<MetricsCollector>,
    logger: Arc<ConversationLogger>,
    info: RequestInfo,
    started: Instant,
    first_output_ms: Option<u64>,
}

impl RequestTracker {
    pub fn start(
        metrics: Arc<MetricsCollector>,
        logger: Arc<ConversationLogger>,
        info: RequestInfo,
    ) -> Self {
        metrics.active_requests.fetch_add(1, Ordering::Relaxed);
        Self {
            metrics,
            logger,
            info,
            started: Instant::now(),
            first_output_ms: None,
        }
    }

    pub fn info(&self) -> &RequestInfo {
        &self.info
    }

    /// Note that output arrived; the first call sets the time to first token.
    pub fn saw_output(&mut self) {
        if self.first_output_ms.is_none() {
            self.first_output_ms = Some(self.elapsed_ms());
        }
    }

    /// Record a finished reply.
    pub async fn complete(mut self, summary: &ReplySummary) {
        let generation_ms = self.elapsed_ms();
        // A reply that arrived in one piece has no earlier first token.
        let ttft_ms = self.first_output_ms.unwrap_or(generation_ms);
        let completion_tokens = summary.completion_tokens();
        let tps = if generation_ms > 0 {
            completion_tokens as f32 / (generation_ms as f32 / 1000.0)
        } else {
            0.0
        };
        let finish_reason = summary
            .finish_reason
            .clone()
            .unwrap_or_else(|| "stop".to_string());

        tracing::info!(
            model = %self.info.model,
            prompt_tokens = summary.prompt_tokens,
            completion_tokens,
            ttft_ms,
            generation_ms,
            tps = format!("{tps:.1}"),
            finish_reason = %finish_reason,
            "request complete"
        );

        self.logger.log(&ConversationEntry {
            ts: now_iso8601(),
            id: self.info.id.clone(),
            model: self.info.model.clone(),
            protocol: self.info.protocol,
            stream: self.info.stream,
            messages: std::mem::take(&mut self.info.messages),
            response: summary.log_text(),
            prompt_tokens: summary.prompt_tokens,
            completion_tokens,
            tps,
            finish_reason: finish_reason.clone(),
        });

        self.metrics.inc_requests();
        self.metrics
            .record(RequestMetrics {
                ttft_ms,
                generation_ms,
                tokens_per_second: tps,
                prompt_tokens: summary.prompt_tokens,
                completion_tokens,
                finish_reason,
                cached_tokens: summary.cached_tokens,
            })
            .await;
    }

    /// Record a request that did not produce a complete reply.
    pub fn fail(self, error: &str) {
        tracing::warn!(model = %self.info.model, error, "request failed");
        self.metrics.inc_errors();
    }

    fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

impl Drop for RequestTracker {
    fn drop(&mut self) {
        self.metrics.active_requests.fetch_sub(1, Ordering::Relaxed);
    }
}
