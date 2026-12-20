//! Capabilities: what Inferix can do and which model to use for each, from measured
//! results. The file is written by the test harness (`capabilities export`); this module
//! reads it and chooses among the candidates that can run on this server now.

pub mod select;
#[cfg(test)]
mod select_tests;
pub mod types;

pub use types::{load, Capabilities};
