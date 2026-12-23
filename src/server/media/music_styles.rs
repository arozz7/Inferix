//! Named styles for a new track: the words that describe it, and the tempo to start from. The
//! composer picks a slow tempo for most dance styles (81 BPM for deep house), so a style gives a
//! tempo that suits it. A `bpm` in the request wins.

/// One style: its name, its description and its tempo.
#[derive(Debug)]
pub(crate) struct Style {
    pub name: &'static str,
    /// Put in front of the client's prompt: the model weights the first words most.
    pub caption: &'static str,
    pub bpm: u16,
}

/// The styles a request may name, in the order they are listed.
pub(crate) const STYLES: [Style; 13] = [
    Style {
        name: "house",
        caption: "house music, four on the floor kick, warm bass, crisp hi-hats",
        bpm: 124,
    },
    Style {
        name: "deep-house",
        caption: "deep house, warm sub-bass, soft pads, crisp hi-hats",
        bpm: 122,
    },
    Style {
        name: "tech-house",
        caption: "tech house, punchy kick, rolling bassline, percussive hi-hats",
        bpm: 126,
    },
    Style {
        name: "techno",
        caption: "techno, driving kick, hypnotic synth stabs, dark atmosphere",
        bpm: 132,
    },
    Style {
        name: "trance",
        caption: "trance, supersaw lead, uplifting arpeggios, building energy",
        bpm: 138,
    },
    Style {
        name: "drum-and-bass",
        caption: "drum and bass, fast breakbeat, deep reese bass",
        bpm: 174,
    },
    Style {
        name: "dubstep",
        caption: "dubstep, heavy wobble bass, half-time drums",
        bpm: 140,
    },
    Style {
        name: "synthwave",
        caption: "synthwave, retro analog synths, gated drums, nostalgic",
        bpm: 100,
    },
    Style {
        name: "lofi",
        caption: "lo-fi hip hop, dusty drums, mellow electric piano, vinyl crackle",
        bpm: 80,
    },
    Style {
        name: "hip-hop",
        caption: "hip hop beat, boom bap drums, deep 808 bass",
        bpm: 90,
    },
    Style {
        name: "ambient",
        caption: "ambient, evolving pads, soft textures, spacious",
        bpm: 70,
    },
    Style {
        name: "chiptune",
        caption: "chiptune, 8-bit square wave leads, fast arpeggios",
        bpm: 140,
    },
    Style {
        name: "cumbia",
        caption: "cumbia, accordion, guiro, alegre drum, upbeat",
        bpm: 95,
    },
];

/// The style called `name`. The error is for the client.
pub(crate) fn find(name: &str) -> Result<&'static Style, String> {
    let name = name.trim();
    STYLES
        .iter()
        .find(|style| style.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            let names: Vec<_> = STYLES.iter().map(|style| style.name).collect();
            format!("`style` must be one of: {}", names.join(", "))
        })
}

/// The styles for `/v1/media/models`.
pub(crate) fn listing() -> Vec<serde_json::Value> {
    STYLES
        .iter()
        .map(|style| serde_json::json!({"name": style.name, "bpm": style.bpm}))
        .collect()
}
