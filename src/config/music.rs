//! `[media.music]`: music, with ACE-Step 1.5 (`[media.music.ace]`) and MusicGen
//! (`[media.music.musicgen]`). Stable Audio Open is offered for music too, where
//! `[media.sfx]` sets it up.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Music generation. Each model can be set up without the others.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicConfig {
    /// ACE-Step 1.5, in its XL and standard sizes.
    pub ace: AceConfig,
    /// MusicGen, whose weights are for non-commercial use only.
    pub musicgen: MusicGenConfig,
    /// Demucs, which splits a track into stems.
    pub stems: StemsConfig,
    /// Basic Pitch and a SoundFont, for note-by-note editing.
    pub notes: NotesConfig,
}

/// The name of the SoundFont in `soundfont`.
pub const DEFAULT_SOUNDFONT: &str = "default";

/// Note-by-note editing, through a Python script run once for each request, on the CPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesConfig {
    /// The Python that has `basic-pitch` and `tinysoundfont`. Unset turns note editing off.
    pub python: Option<PathBuf>,
    /// Full path of the General MIDI SoundFont (`.sf2`) that plays edited notes.
    pub soundfont: Option<PathBuf>,
    /// More SoundFonts a request can choose by name (`soundfont=<name>`), as `name = "path"`.
    /// The one in `soundfont` is always there, as `default`.
    pub soundfonts: BTreeMap<String, PathBuf>,
    /// The script that runs both.
    pub script: PathBuf,
    /// Longest wait for one request.
    pub timeout_secs: u64,
}

impl Default for NotesConfig {
    fn default() -> Self {
        Self {
            python: None,
            soundfont: None,
            soundfonts: BTreeMap::new(),
            script: PathBuf::from("scripts/media/notes.py"),
            timeout_secs: 300,
        }
    }
}

impl NotesConfig {
    /// Is there a Python to run and a SoundFont for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.soundfont.is_some()
    }

    /// The names a request can give for `soundfont`, `default` first.
    pub fn soundfont_names(&self) -> Vec<&str> {
        std::iter::once(DEFAULT_SOUNDFONT)
            .chain(
                self.soundfonts
                    .keys()
                    .map(String::as_str)
                    .filter(|name| *name != DEFAULT_SOUNDFONT),
            )
            .collect()
    }

    /// The file of the SoundFont called `name` (`default`, or none given, is `soundfont`).
    /// The error is for the client.
    pub fn soundfont_named(&self, name: Option<&str>) -> Result<&Path, String> {
        let name = name.map(str::trim).unwrap_or(DEFAULT_SOUNDFONT);
        let file = if name == DEFAULT_SOUNDFONT {
            self.soundfont.as_deref()
        } else {
            self.soundfonts.get(name).map(PathBuf::as_path)
        };
        file.ok_or_else(|| {
            format!(
                "`soundfont` must be one of: {}",
                self.soundfont_names().join(", ")
            )
        })
    }
}

/// Demucs through a Python script, run once for each track, on the CPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StemsConfig {
    /// The Python that has `demucs` and `soundfile`. Unset turns stems off.
    pub python: Option<PathBuf>,
    /// Full path of the Hugging Face home folder that holds the HTDemucs weights.
    pub model_dir: Option<PathBuf>,
    /// The script that runs it.
    pub script: PathBuf,
    /// CPU threads it may use. 0 leaves the choice to PyTorch.
    pub threads: u32,
    /// Longest wait for one track.
    pub timeout_secs: u64,
}

impl Default for StemsConfig {
    fn default() -> Self {
        Self {
            python: None,
            model_dir: None,
            script: PathBuf::from("scripts/media/stems.py"),
            threads: 8,
            timeout_secs: 900,
        }
    }
}

impl StemsConfig {
    /// Is there a Python to run and weights for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.model_dir.is_some()
    }
}

/// The guidance of the 50-step models when neither the settings nor the request name one.
pub const DEFAULT_GUIDANCE: f64 = 4.0;

/// ACE-Step 1.5 through `ace-lm` and `ace-synth` from acestep.cpp, each run once for a track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AceConfig {
    /// Full path of the folder with `ace-lm` and `ace-synth`. Unset turns ACE-Step off.
    pub bin_dir: Option<PathBuf>,
    /// Full path of the folder with the GGUF weights.
    pub model_dir: Option<PathBuf>,
    /// The device the programs run on, as acestep.cpp names it.
    pub device: String,
    /// File name of the model that composes.
    pub lm: String,
    /// File name of the smaller planner. `planner: 1.7b` is offered if the file is there.
    pub lm_small: String,
    /// File name of the XL model that renders. It is offered if the file is there.
    pub xl: String,
    /// File name of the XL SFT model, a second XL sound. `ace-step-xl-sft` is offered if the
    /// file is there.
    pub xl_sft: String,
    /// File name of the standard model that renders. It is offered if the file is there.
    pub standard: String,
    /// How closely the 50-step models follow the description and the clip: the SFT model's new
    /// tracks, and an added instrument or an accompaniment. A request may set its own, from 1 to 10.
    pub guidance: f64,
    /// File name of the XL base model, which writes an added instrument. `add` is offered
    /// if the file is there.
    pub base: String,
    /// Longest wait for each of the two programs.
    pub timeout_secs: u64,
}

impl Default for AceConfig {
    fn default() -> Self {
        Self {
            bin_dir: None,
            model_dir: None,
            device: "CUDA0".into(),
            lm: "acestep-5Hz-lm-4B-Q8_0.gguf".into(),
            lm_small: "acestep-5Hz-lm-1.7B-Q8_0.gguf".into(),
            xl: "acestep-v15-xl-turbo-Q8_0.gguf".into(),
            xl_sft: "acestep-v15-xl-sft-Q8_0.gguf".into(),
            standard: "acestep-v15-turbo-Q8_0.gguf".into(),
            guidance: DEFAULT_GUIDANCE,
            base: "acestep-v15-xl-base-Q8_0.gguf".into(),
            timeout_secs: 600,
        }
    }
}

impl AceConfig {
    /// Is `file` among the weights, with programs to run it?
    pub fn has(&self, file: &str) -> bool {
        match (&self.bin_dir, &self.model_dir) {
            (Some(_), Some(weights)) => weights.join(file).is_file(),
            _ => false,
        }
    }
}

/// MusicGen through a Python script, run once for each track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicGenConfig {
    /// The Python that has `torch`, `transformers` and `soundfile`. Unset turns MusicGen off.
    pub python: Option<PathBuf>,
    /// Folder of a MusicGen model, in the `transformers` layout.
    pub model_dir: Option<PathBuf>,
    /// The script that runs it.
    pub script: PathBuf,
    /// Longest wait for one track.
    pub timeout_secs: u64,
}

impl Default for MusicGenConfig {
    fn default() -> Self {
        Self {
            python: None,
            model_dir: None,
            script: PathBuf::from("scripts/media/musicgen.py"),
            timeout_secs: 300,
        }
    }
}

impl MusicGenConfig {
    /// Is there a Python to run and a model for it?
    pub fn is_configured(&self) -> bool {
        self.python.is_some() && self.model_dir.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> NotesConfig {
        let mut notes = NotesConfig {
            soundfont: Some("general.sf2".into()),
            ..NotesConfig::default()
        };
        notes.soundfonts.insert("piano".into(), "grand.sf2".into());
        notes
            .soundfonts
            .insert("default".into(), "ignored.sf2".into());
        notes
    }

    #[test]
    fn the_default_soundfont_is_the_one_in_soundfont_whatever_the_table_says() {
        let notes = notes();
        assert_eq!(notes.soundfont_named(None), Ok(Path::new("general.sf2")));
        assert_eq!(
            notes.soundfont_named(Some(" default ")),
            Ok(Path::new("general.sf2"))
        );
        assert_eq!(notes.soundfont_names(), ["default", "piano"]);
    }

    #[test]
    fn another_soundfont_is_chosen_by_name_and_an_unknown_one_lists_the_names() {
        let notes = notes();
        assert_eq!(
            notes.soundfont_named(Some("piano")),
            Ok(Path::new("grand.sf2"))
        );
        let error = notes.soundfont_named(Some("organ")).unwrap_err();
        assert!(error.contains("default, piano"), "{error}");
    }

    #[test]
    fn soundfonts_are_read_from_a_table() {
        let notes: NotesConfig =
            toml::from_str("soundfont = \"a.sf2\"\n[soundfonts]\nretro = \"b.sf2\"\n").unwrap();
        assert_eq!(notes.soundfont_named(Some("retro")), Ok(Path::new("b.sf2")));
    }
}
