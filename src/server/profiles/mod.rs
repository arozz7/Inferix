//! Model profiles: what the tests found about each model, served to apps so they can
//! choose one for a task. The file is written by the test harness (`jobs export`); this
//! module reads it, works out which profiles no longer match the files on disk, and
//! ranks models for a task.

pub mod recommend;
pub mod serve;
pub mod types;

pub use types::{load, Profiles};
