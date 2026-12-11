//! The `sherpa-onnx-offline-tts` arguments for each speech model.

use std::path::Path;

use super::kokoro_voices::language;
use super::speech::{Engine, SpeechJob};
use super::speech_args::for_command_line;
use super::speech_voices::Clip;
use crate::config::SpeechConfig;

/// The program's arguments for `job`. `output` is the sound file it is to write.
pub(super) fn args(job: &SpeechJob, speech: &SpeechConfig, output: &str) -> Vec<String> {
    let mut args = match &job.engine {
        Engine::Kokoro { speaker } => kokoro(job, *speaker, speech),
        Engine::ZipVoice(clip) => zipvoice(clip, speech),
        Engine::Pocket(clip) => pocket(clip, speech),
    };
    args.extend([
        format!("--num-threads={}", speech.threads),
        format!("--output-filename={output}"),
        // Whatever follows is text, even if it looks like an option.
        "--".to_string(),
        for_command_line(&job.text, job.encoding),
    ]);
    args
}

fn in_folder(folder: &Option<std::path::PathBuf>, name: &str) -> String {
    let folder = folder.as_deref().unwrap_or(Path::new("."));
    folder.join(name).display().to_string()
}

fn kokoro(job: &SpeechJob, speaker: usize, speech: &SpeechConfig) -> Vec<String> {
    let file = |name: &str| in_folder(&speech.model_dir, name);
    let language = language(&job.voice).expect("only voices with a language are accepted");
    let lexicons: Vec<String> = language.lexicons.iter().map(|name| file(name)).collect();
    let mut args = vec![
        format!("--kokoro-model={}", file("model.onnx")),
        format!("--kokoro-voices={}", file("voices.bin")),
        format!("--kokoro-tokens={}", file("tokens.txt")),
        format!("--kokoro-data-dir={}", file("espeak-ng-data")),
        format!("--kokoro-lexicon={}", lexicons.join(",")),
    ];
    if !language.code.is_empty() {
        args.push(format!("--kokoro-lang={}", language.code));
    }
    args.extend([
        format!("--sid={speaker}"),
        // The program takes a length: the longer, the slower.
        format!("--kokoro-length-scale={}", 1.0 / job.speed),
    ]);
    args
}

fn zipvoice(clip: &Clip, speech: &SpeechConfig) -> Vec<String> {
    let file = |name: &str| in_folder(&speech.zipvoice_dir, name);
    let vocoder = speech
        .zipvoice_vocoder
        .as_deref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    vec![
        format!("--zipvoice-encoder={}", file("encoder.int8.onnx")),
        format!("--zipvoice-decoder={}", file("decoder.int8.onnx")),
        format!("--zipvoice-data-dir={}", file("espeak-ng-data")),
        format!("--zipvoice-lexicon={}", file("lexicon.txt")),
        format!("--zipvoice-tokens={}", file("tokens.txt")),
        format!("--zipvoice-vocoder={vocoder}"),
        format!("--reference-audio={}", clip.wav.display()),
        format!(
            "--reference-text={}",
            clip.transcript.as_deref().unwrap_or_default()
        ),
    ]
}

fn pocket(clip: &Clip, speech: &SpeechConfig) -> Vec<String> {
    let file = |name: &str| in_folder(&speech.pocket_dir, name);
    vec![
        format!("--pocket-lm-flow={}", file("lm_flow.int8.onnx")),
        format!("--pocket-lm-main={}", file("lm_main.int8.onnx")),
        format!("--pocket-encoder={}", file("encoder.onnx")),
        format!("--pocket-decoder={}", file("decoder.int8.onnx")),
        format!(
            "--pocket-text-conditioner={}",
            file("text_conditioner.onnx")
        ),
        format!("--pocket-vocab-json={}", file("vocab.json")),
        format!("--pocket-token-scores-json={}", file("token_scores.json")),
        format!("--reference-audio={}", clip.wav.display()),
    ]
}
