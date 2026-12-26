//! Why a chat request is told to wait, in words a client can show.
//!
//! The GPU is shared: while picture, video or sound jobs have it, chat waits for them and
//! for a quiet period after the last one, and then the language model has to load again.
//! A bare "retry in a few seconds" hid all of that, so each wait now says which of the
//! three it is and how long to wait before asking again.

use std::time::Duration;

use super::media::slot::Wait;

/// A `Retry-After` while media jobs are running: their end is not known, so ask rarely.
const JOBS_RETRY_SECS: u64 = 30;
/// A `Retry-After` while a model loads.
const LOADING_RETRY_SECS: u64 = 15;
/// Bounds on a `Retry-After` that counts down the quiet period.
const QUIET_RETRY_SECS: (u64, u64) = (5, 60);

/// Why chat cannot be served now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    /// Media jobs are waiting or running.
    MediaJobs { jobs: usize },
    /// No job is running, but the quiet period after the last one has not passed.
    QuietPeriod { remaining_secs: u64 },
    /// A language model is being loaded.
    ModelLoading,
}

impl From<Wait> for Hold {
    fn from(wait: Wait) -> Self {
        match wait {
            Wait::Jobs(jobs) => Self::MediaJobs { jobs },
            Wait::Quiet(left) => Self::QuietPeriod {
                remaining_secs: ceil_secs(left),
            },
        }
    }
}

impl Hold {
    /// A stable word for the reason, for clients and for the log.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::MediaJobs { .. } => "media_jobs_running",
            Self::QuietPeriod { .. } => "waiting_for_quiet_period",
            Self::ModelLoading => "model_loading",
        }
    }

    /// What to tell a person.
    pub(crate) fn message(self) -> String {
        match self {
            Self::MediaJobs { jobs } => format!(
                "the graphics card is busy with {jobs} media {}; chat can start about a minute \
                 after the last one finishes, and the language model then takes one to three \
                 minutes to load",
                if jobs == 1 { "job" } else { "jobs" }
            ),
            Self::QuietPeriod { remaining_secs } => format!(
                "no media job is running; the language model starts loading in about \
                 {remaining_secs} s and takes one to three minutes to load"
            ),
            Self::ModelLoading => {
                "a model is loading; this usually takes one to three minutes".to_string()
            }
        }
    }

    /// Seconds after which asking again is worth it.
    pub(crate) fn retry_after_secs(self) -> u64 {
        match self {
            Self::MediaJobs { .. } => JOBS_RETRY_SECS,
            Self::QuietPeriod { remaining_secs } => {
                remaining_secs.clamp(QUIET_RETRY_SECS.0, QUIET_RETRY_SECS.1)
            }
            Self::ModelLoading => LOADING_RETRY_SECS,
        }
    }
}

fn ceil_secs(duration: Duration) -> u64 {
    duration.as_secs() + u64::from(duration.subsec_nanos() > 0)
}
