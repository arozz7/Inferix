//! The folder of reference clips for cloned voices: `name.wav`, and `name.txt` with the
//! words spoken in the clip.

use std::path::{Path, PathBuf};

use super::speech_text::plain_english;

/// One reference clip.
#[derive(Debug, Clone)]
pub(crate) struct Clip {
    pub wav: PathBuf,
    /// What is said in the clip, as plain ASCII. ZipVoice needs it.
    pub transcript: Option<String>,
}

/// May `name` be a clip's name? Letters, digits, `-` and `_` keep it inside the folder.
pub(super) fn is_clip_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The names of all clips, in order.
pub(super) fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path.file_stem()?.to_str()?.to_string();
            let is_wav = path.extension()?.eq_ignore_ascii_case("wav");
            (is_wav && is_clip_name(&stem)).then_some(stem)
        })
        .collect();
    names.sort();
    names
}

/// The clip called `name`, if it is there.
pub(super) fn find(folder: &Path, name: &str) -> Option<Clip> {
    if !is_clip_name(name) {
        return None;
    }
    let wav = folder.join(format!("{name}.wav"));
    if !wav.is_file() {
        return None;
    }
    let transcript = std::fs::read(folder.join(format!("{name}.txt")))
        .ok()
        .map(|bytes| plain_english(&String::from_utf8_lossy(&bytes)))
        .filter(|text| !text.is_empty());
    Some(Clip { wav, transcript })
}

/// The words spoken in the clip `name`, exactly as saved: UTF-8, accents included.
pub(super) fn raw_transcript(folder: &Path, name: &str) -> Option<String> {
    if !is_clip_name(name) {
        return None;
    }
    let bytes = std::fs::read(folder.join(format!("{name}.txt"))).ok()?;
    let text = String::from_utf8_lossy(&bytes).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Save a clip and its words as `name`, if there is no clip of that name.
pub(super) fn save(folder: &Path, name: &str, wav: &[u8], transcript: &str) -> std::io::Result<()> {
    use std::io::Write;
    if !is_clip_name(name) {
        return Err(std::io::Error::other("the clip's name is not plain"));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(folder.join(format!("{name}.wav")))?;
    file.write_all(wav)?;
    std::fs::write(folder.join(format!("{name}.txt")), transcript)
}
