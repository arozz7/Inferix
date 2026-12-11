//! Image generation: `sd-server` takes the GPU from llama-server for as long as it is needed.

pub(crate) mod edits;
#[cfg(test)]
mod edits_tests;
pub(crate) mod images;
#[cfg(test)]
mod images_tests;
pub(crate) mod sd_process;
pub(crate) mod slot;
#[cfg(test)]
mod slot_tests;
