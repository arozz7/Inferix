//! Turns what went wrong in a job into a sentence a client can act on.
//!
//! The error chain of a failed job holds paths, command lines and tool output, so none of it
//! is sent to a client. It is only read here, to name one of a few known causes; the client
//! gets a fixed sentence for the cause, and the full chain stays in the server log.

use anyhow::Error;

/// Longest part of a program's last line of output that goes into an error.
const OUTPUT_LIMIT: usize = 200;

/// A cause a client can do something about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cause {
    OutOfMemory,
    ModelMissing,
    ToolCrashed,
    TimedOut,
}

impl Cause {
    /// A short fixed phrase for an error chain that must not hold the tool's own words. It
    /// is one of the signs below, so `reason` finds the cause again.
    pub(crate) fn phrase(self) -> &'static str {
        match self {
            Self::OutOfMemory => "out of memory",
            Self::ModelMissing => "failed to load model",
            Self::ToolCrashed => "media i/o failed",
            Self::TimedOut => "timed out",
        }
    }

    /// What to tell a client, after "<job> failed: ".
    fn advice(self) -> &'static str {
        match self {
            Self::OutOfMemory => {
                "it ran out of memory; try a smaller size or fewer frames, or retry when other jobs have finished"
            }
            Self::ModelMissing => {
                "a model file could not be found or opened; ask whoever runs this server to check the model paths"
            }
            Self::ToolCrashed => "a media tool crashed while working; this can pass on a retry",
            Self::TimedOut => {
                "it took longer than the time limit and was stopped; try a shorter or smaller job"
            }
        }
    }
}

/// Phrases that name a cause, matched against lower-case text. Order matters: the first
/// cause with a match wins, and running out of memory is the likeliest explanation for
/// a crash that mentions it.
const SIGNS: [(Cause, &[&str]); 4] = [
    (
        Cause::OutOfMemory,
        &[
            "out of memory",
            "outofdevicememory",
            "out of device memory",
            "bad_alloc",
            "memoryerror",
            "failed to allocate",
            "cudamalloc failed",
            "exceeds device buffer size limit",
        ],
    ),
    (
        Cause::ModelMissing,
        &[
            "no such file or directory",
            "file not found",
            "cannot find the file",
            "cannot find the path",
            "failed to load model",
            "failed to open model",
        ],
    ),
    (
        Cause::TimedOut,
        &[
            "not done within",
            "were not compared within",
            "took longer than the limit",
            "timed out",
        ],
    ),
    (
        Cause::ToolCrashed,
        &[
            "stack smashing",
            "access violation",
            "segmentation fault",
            "ffmpeg exited",
            "media i/o failed",
            "-1073740791",
            "-1073741819",
        ],
    ),
];

/// The cause named by `text`, if it names one.
pub(crate) fn classify(text: &str) -> Option<Cause> {
    let text = text.to_lowercase();
    SIGNS
        .iter()
        .find(|(_, phrases)| phrases.iter().any(|phrase| text.contains(phrase)))
        .map(|(cause, _)| *cause)
}

/// What a client is told when the job `what` ("video generation") failed with `error`.
pub(crate) fn reason(error: &Error, what: &str) -> String {
    match classify(&format!("{error:#}")) {
        Some(cause) => format!("{what} failed: {}", cause.advice()),
        None => format!("{what} failed; see the server log"),
    }
}

/// The last line a program printed, cut short, for the server log and for `reason` to read.
pub(crate) fn last_line(output: &str) -> String {
    output
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(OUTPUT_LIMIT).collect())
        .unwrap_or_default()
}
