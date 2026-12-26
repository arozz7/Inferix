use anyhow::{anyhow, Context};

use super::failure::{classify, last_line, reason, Cause};

#[test]
fn running_out_of_memory_is_named() {
    for text in [
        "ggml_vulkan: Requested buffer size exceeds device buffer size limit: ErrorOutOfDeviceMemory",
        "CUDA error: out of memory",
        "flux: failed to allocate the compute buffer",
        "std::bad_alloc",
    ] {
        assert_eq!(classify(text), Some(Cause::OutOfMemory), "{text}");
    }
}

#[test]
fn the_media_tool_crash_seen_in_use_is_named() {
    let text = "sd_server: media I/O failed: FFmpeg exited with status -1073740791: *** stack smashing detected ***";

    assert_eq!(classify(text), Some(Cause::ToolCrashed));
}

#[test]
fn a_missing_file_and_a_time_limit_are_named() {
    assert_eq!(
        classify("python: can't open file: [Errno 2] No such file or directory"),
        Some(Cause::ModelMissing)
    );
    assert_eq!(
        classify("upscaling was not done within 600s"),
        Some(Cause::TimedOut)
    );
}

#[test]
fn text_that_names_nothing_is_not_guessed_at() {
    assert_eq!(classify("generate_video returned no results"), None);
    assert_eq!(classify(""), None);
}

#[test]
fn the_cause_is_read_through_the_whole_error_chain() {
    let error = Err::<(), _>(anyhow!("CUDA error: out of memory"))
        .context("the sd-cli failed (exit code: 1)")
        .unwrap_err();

    let text = reason(&error, "upscaling");

    assert!(text.starts_with("upscaling failed: it ran out of memory"));
}

#[test]
fn an_unknown_cause_points_at_the_log_and_leaks_nothing() {
    let error = anyhow!(r"cannot read J:\secret\place\model.gguf: strange");

    let text = reason(&error, "music generation");

    assert_eq!(text, "music generation failed; see the server log");
}

#[test]
fn a_known_cause_does_not_repeat_the_raw_error() {
    let error = anyhow!(r"out of memory loading J:\secret\place\model.gguf");

    let text = reason(&error, "video generation");

    assert!(!text.contains("secret"));
    assert!(!text.contains("model.gguf"));
}

#[test]
fn the_last_line_skips_blanks_and_is_cut_short() {
    assert_eq!(last_line("one\ntwo  \n\n  \n"), "two");
    assert_eq!(last_line(""), "");
    assert_eq!(last_line(&"x".repeat(500)).len(), 200);
}
