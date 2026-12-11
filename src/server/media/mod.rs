//! Media endpoints. Images: `sd-server` takes the GPU from llama-server for as long as it
//! is needed. Speech: a program run for each request, on the CPU.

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
pub(crate) mod speech;
mod speech_args;
#[cfg(test)]
mod speech_args_tests;
pub(crate) mod speech_process;
#[cfg(test)]
mod speech_tests;
mod speech_text;
#[cfg(test)]
mod speech_text_tests;
