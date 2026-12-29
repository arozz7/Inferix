//! Music made from clips that the client sends: continued, partly rewritten, restyled,
//! imitated or joined. This decides what ACE-Step is asked to do; nothing here runs it.

use std::sync::Arc;

use serde::Deserialize;

use super::music_loop::Pcm;

/// Longest clip that is accepted, and longest track that is made from clips, in seconds.
pub(crate) const MAX_SECONDS: f64 = 600.0;
/// Shortest clip to work from, in seconds.
const MIN_SECONDS: f64 = 5.0;
/// Shortest clip to merge: enough that music is left either side of the transition.
const MIN_MERGE_SECONDS: f64 = 10.0;

/// An extension starts this long before the clip ends, where a clip may be fading out.
const EXTEND_OVERLAP: f64 = 3.0;
/// The shortest extension worth asking for, in seconds.
const MIN_ADDED_SECONDS: f64 = 5.0;
const DEFAULT_ADDED_SECONDS: f64 = 30.0;
const MIN_REPLACED_SECONDS: f64 = 1.0;
const DEFAULT_STRENGTH: f64 = 0.6;
/// The instruments that can be added to a clip, as ACE-Step names them.
pub(crate) const INSTRUMENTS: [&str; 10] = [
    "drums",
    "bass",
    "guitar",
    "keyboard",
    "percussion",
    "strings",
    "synth",
    "fx",
    "brass",
    "woodwinds",
];

/// Seconds dropped from the end of the first clip and the start of the second.
const MERGE_TRIM: f64 = 4.0;
/// Seconds of silence laid between the two clips, for the transition to be written into.
const MERGE_GAP: f64 = 8.0;
/// Seconds of each clip next to the gap that are rewritten along with it.
const MERGE_REACH: f64 = 4.0;

/// The ways of working from a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    /// Continue the clip past its end.
    Extend,
    /// Rewrite part of the clip and keep the rest.
    Replace,
    /// The clip's tune in another style.
    Restyle,
    /// A new tune that sounds like the clip.
    Match,
    /// The first clip turning into the second.
    Merge,
    /// One more instrument for the clip, as a track of its own.
    Add,
    /// A whole accompaniment for a single track, such as a voice or one instrument.
    Accompany,
    /// A guide track played again as a real instrument: `/v1/audio/perform`, not a `mode`.
    #[serde(skip_deserializing)]
    Perform,
}

impl Mode {
    pub(crate) const ALL: [Self; 7] = [
        Self::Extend,
        Self::Replace,
        Self::Restyle,
        Self::Match,
        Self::Merge,
        Self::Add,
        Self::Accompany,
    ];

    /// The name clients send as `mode`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Extend => "extend",
            Self::Replace => "replace",
            Self::Restyle => "restyle",
            Self::Match => "match",
            Self::Merge => "merge",
            Self::Add => "add",
            Self::Accompany => "accompany",
            Self::Perform => "perform",
        }
    }

    fn clips(self) -> std::ops::RangeInclusive<usize> {
        match self {
            Self::Extend
            | Self::Replace
            | Self::Match
            | Self::Add
            | Self::Accompany
            | Self::Perform => 1..=1,
            Self::Restyle => 1..=2,
            Self::Merge => 2..=2,
        }
    }
}

/// What ACE-Step does with the clips.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Task {
    /// Compose and render a new track, as without clips.
    Compose,
    /// Write new music from `start` to `end` of the source, in seconds.
    Repaint { start: f64, end: f64 },
    /// Render the source again, keeping more of it the higher `strength` is.
    Cover { strength: f64 },
    /// Write a part for `instrument` that fits the source. The result is that part alone.
    Layer { instrument: &'static str },
    /// Write a whole accompaniment, played by `parts`, for the source.
    Accompany { parts: Vec<&'static str> },
    /// Render the source again starting from it: the higher `noise` is, the more is kept.
    Perform { noise: f64 },
}

/// The clips of a job, in the roles ACE-Step has for them.
#[derive(Debug, Clone)]
pub(crate) struct ClipWork {
    pub mode: Mode,
    pub task: Task,
    /// The audio that is worked on.
    pub source: Option<Arc<Pcm>>,
    /// Audio whose sound the result should have.
    pub reference: Option<Arc<Pcm>>,
}

/// What a request says about its clips.
#[derive(Debug)]
pub(crate) struct ClipOptions {
    pub mode: Mode,
    pub duration: Option<f64>,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub strength: Option<f64>,
    pub instrument: Option<String>,
}

/// A checked request for music from clips.
#[derive(Debug)]
pub(crate) struct Plan {
    pub work: ClipWork,
    /// How long the result will be. `None` for a new track, whose length is chosen as usual.
    pub seconds: Option<f64>,
}

/// Check `options` against the clips that came with them. The error is for the client.
pub(crate) fn plan(options: &ClipOptions, clips: Vec<Pcm>) -> Result<Plan, String> {
    let mode = options.mode;
    refuse_foreign_options(options)?;
    let wanted = mode.clips();
    if !wanted.contains(&clips.len()) {
        return Err(match mode {
            Mode::Merge => "`merge` needs two clips: `audio`, then `audio2`".into(),
            Mode::Restyle => {
                "`restyle` needs a clip in `audio`, and can take a second in `audio2`".into()
            }
            _ => format!("`{}` needs one clip, in `audio`", mode.name()),
        });
    }
    let shortest = if mode == Mode::Merge {
        MIN_MERGE_SECONDS
    } else {
        MIN_SECONDS
    };
    for clip in &clips {
        let length = seconds_of(clip);
        if length < shortest {
            return Err(format!(
                "a clip for `{}` must be at least {shortest} seconds long",
                mode.name()
            ));
        }
        if length > MAX_SECONDS {
            return Err(format!("a clip may be at most {MAX_SECONDS} seconds long"));
        }
    }

    let mut clips = clips.into_iter();
    let Some(first) = clips.next() else {
        return Err("no clip was sent".into());
    };
    let second = clips.next();
    let length = seconds_of(&first);
    let (task, source, reference, seconds) = match (mode, second) {
        (Mode::Perform, _) => return Err("use /v1/audio/perform".into()),
        (Mode::Extend, _) => {
            let (task, total) = extension(length, options.duration)?;
            (task, Some(first), None, Some(total))
        }
        (Mode::Replace, _) => {
            let task = replacement(length, options.start, options.end)?;
            (task, Some(first), None, Some(length))
        }
        (Mode::Restyle, sound) => {
            let strength = options.strength.unwrap_or(DEFAULT_STRENGTH);
            if !(0.0..=1.0).contains(&strength) {
                return Err("`strength` must be from 0 to 1".into());
            }
            (Task::Cover { strength }, Some(first), sound, Some(length))
        }
        (Mode::Match, _) => (Task::Compose, None, Some(first), None),
        (Mode::Merge, Some(second)) => {
            let (task, joined) = merger(&first, &second)?;
            let total = seconds_of(&joined);
            (task, Some(joined), None, Some(total))
        }
        (Mode::Merge, None) => return Err("`merge` needs two clips".into()),
        (Mode::Add, _) => {
            let task = layer(options.instrument.as_deref())?;
            (task, Some(first), None, Some(length))
        }
        (Mode::Accompany, _) => {
            let task = accompaniment(options.instrument.as_deref())?;
            (task, Some(first), None, Some(length))
        }
    };
    Ok(Plan {
        work: ClipWork {
            mode,
            task,
            source: source.map(Arc::new),
            reference: reference.map(Arc::new),
        },
        seconds,
    })
}

fn refuse_foreign_options(options: &ClipOptions) -> Result<(), String> {
    let mode = options.mode;
    let belongs = [
        (
            "duration_seconds",
            options.duration.is_some(),
            matches!(mode, Mode::Extend | Mode::Match),
        ),
        ("start", options.start.is_some(), mode == Mode::Replace),
        ("end", options.end.is_some(), mode == Mode::Replace),
        (
            "strength",
            options.strength.is_some(),
            mode == Mode::Restyle,
        ),
        (
            "instrument",
            options.instrument.is_some(),
            matches!(mode, Mode::Add | Mode::Accompany),
        ),
    ];
    match belongs.iter().find(|(_, sent, allowed)| *sent && !allowed) {
        Some((field, ..)) => Err(format!(
            "`{field}` does not go with `mode: {}`",
            mode.name()
        )),
        None => Ok(()),
    }
}

fn extension(length: f64, duration: Option<f64>) -> Result<(Task, f64), String> {
    let total = duration.unwrap_or((length + DEFAULT_ADDED_SECONDS).min(MAX_SECONDS));
    let shortest = length + MIN_ADDED_SECONDS;
    if !(shortest..=MAX_SECONDS).contains(&total) {
        return Err(format!(
            "`duration_seconds` is the length of the whole track: at least {MIN_ADDED_SECONDS} \
             seconds more than the clip's {length:.0}, and at most {MAX_SECONDS}"
        ));
    }
    let start = length - EXTEND_OVERLAP.min(length / 4.0);
    Ok((Task::Repaint { start, end: total }, total))
}

/// The parts an accompaniment is played by when the client names none.
pub(crate) const DEFAULT_PARTS: [&str; 4] = ["drums", "bass", "guitar", "keyboard"];
/// The fewest parts an accompaniment may have: asked for one part the model hands the clip back
/// nearly unchanged.
const MIN_PARTS: usize = 2;
/// The most parts an accompaniment may have.
const MAX_PARTS: usize = 6;

/// An accompaniment for the parts in `named`, a comma-separated list, or the default band.
fn accompaniment(named: Option<&str>) -> Result<Task, String> {
    let Some(named) = named else {
        return Ok(Task::Accompany {
            parts: DEFAULT_PARTS.to_vec(),
        });
    };
    let mut parts: Vec<&'static str> = Vec::new();
    for word in named.split(',').map(|word| word.trim().to_lowercase()) {
        let known = INSTRUMENTS.into_iter().find(|known| *known == word);
        let Some(part) = known else {
            return Err(format!(
                "`{word}` is not a part `accompany` can write; use some of: {}",
                INSTRUMENTS.join(", ")
            ));
        };
        if !parts.contains(&part) {
            parts.push(part);
        }
    }
    if parts.len() < MIN_PARTS {
        return Err(format!(
            "`accompany` needs at least {MIN_PARTS} parts in `instrument` (with one the model \
             returns the clip nearly unchanged); use `add` for a single instrument"
        ));
    }
    if parts.len() > MAX_PARTS {
        return Err(format!(
            "`instrument` names {} parts for `accompany`; at most {MAX_PARTS}",
            parts.len()
        ));
    }
    Ok(Task::Accompany { parts })
}

fn layer(instrument: Option<&str>) -> Result<Task, String> {
    let known = INSTRUMENTS
        .into_iter()
        .find(|known| Some(*known) == instrument);
    match known {
        Some(instrument) => Ok(Task::Layer { instrument }),
        None => Err(format!(
            "`add` needs `instrument`, one of: {}",
            INSTRUMENTS.join(", ")
        )),
    }
}

fn replacement(length: f64, start: Option<f64>, end: Option<f64>) -> Result<Task, String> {
    let (Some(start), Some(end)) = (start, end) else {
        return Err("`replace` needs `start` and `end`, in seconds from the clip's start".into());
    };
    let inside = start >= 0.0 && end <= length && end - start >= MIN_REPLACED_SECONDS;
    if !inside {
        return Err(format!(
            "`start` and `end` must lie inside the clip, which is {length:.1} seconds long, at \
             least {MIN_REPLACED_SECONDS} second apart"
        ));
    }
    Ok(Task::Repaint { start, end })
}

/// The two clips with silence between them, and the stretch to write the transition into.
fn merger(first: &Pcm, second: &Pcm) -> Result<(Task, Pcm), String> {
    if (first.rate, first.channels) != (second.rate, second.channels) {
        return Err("the two clips could not be brought to the same format".into());
    }
    let samples_in = |seconds: f64| {
        (seconds * f64::from(first.rate)).round() as usize * usize::from(first.channels)
    };
    let kept = &first.samples[..first.samples.len() - samples_in(MERGE_TRIM)];
    let rest = &second.samples[samples_in(MERGE_TRIM)..];
    let joined = Pcm {
        rate: first.rate,
        channels: first.channels,
        samples: [kept, &vec![0; samples_in(MERGE_GAP)], rest].concat(),
    };
    if seconds_of(&joined) > MAX_SECONDS {
        return Err(format!(
            "the two clips may be at most {MAX_SECONDS} seconds together"
        ));
    }
    let gap = seconds_of(first) - MERGE_TRIM;
    let task = Task::Repaint {
        start: gap - MERGE_REACH,
        end: gap + MERGE_GAP + MERGE_REACH,
    };
    Ok((task, joined))
}

fn seconds_of(clip: &Pcm) -> f64 {
    (clip.samples.len() / usize::from(clip.channels)) as f64 / f64::from(clip.rate)
}
