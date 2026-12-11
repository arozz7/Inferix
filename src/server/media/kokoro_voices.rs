//! Kokoro v1.0's voices and the language each is pronounced in.

/// All of Kokoro v1.0's voices. A voice's place here is its speaker number in the model.
pub(super) const VOICES: [&str; 54] = [
    "af_alloy",
    "af_aoede",
    "af_bella",
    "af_heart",
    "af_jessica",
    "af_kore",
    "af_nicole",
    "af_nova",
    "af_river",
    "af_sarah",
    "af_sky",
    "am_adam",
    "am_echo",
    "am_eric",
    "am_fenrir",
    "am_liam",
    "am_michael",
    "am_onyx",
    "am_puck",
    "am_santa",
    "bf_alice",
    "bf_emma",
    "bf_isabella",
    "bf_lily",
    "bm_daniel",
    "bm_fable",
    "bm_george",
    "bm_lewis",
    "ef_dora",
    "em_alex",
    "ff_siwis",
    "hf_alpha",
    "hf_beta",
    "hm_omega",
    "hm_psi",
    "if_sara",
    "im_nicola",
    "jf_alpha",
    "jf_gongitsune",
    "jf_nezumi",
    "jf_tebukuro",
    "jm_kumo",
    "pf_dora",
    "pm_alex",
    "pm_santa",
    "zf_xiaobei",
    "zf_xiaoni",
    "zf_xiaoxiao",
    "zf_xiaoyi",
    "zm_yunjian",
    "zm_yunxi",
    "zm_yunxia",
    "zm_yunyang",
    "em_santa",
];

/// How a voice is pronounced: eSpeak's language code (none for Mandarin, which is read
/// from its lexicon) and the lexicons, in the order they are tried.
pub(super) struct Language {
    pub code: &'static str,
    pub lexicons: &'static [&'static str],
}

/// The language of `voice`, from its first letter. Japanese is left out: the model's
/// lexicon reads kanji as Chinese, so its voices cannot be used.
pub(super) fn language(voice: &str) -> Option<Language> {
    let (code, lexicons): (&'static str, &'static [&'static str]) = match voice.chars().next()? {
        'a' => ("en-us", &["lexicon-us-en.txt"]),
        // British English is `en`; `en-gb` makes the program fail.
        'b' => ("en", &["lexicon-gb-en.txt"]),
        'e' => ("es", &["lexicon-us-en.txt"]),
        'f' => ("fr", &["lexicon-us-en.txt"]),
        'h' => ("hi", &["lexicon-us-en.txt"]),
        'i' => ("it", &["lexicon-us-en.txt"]),
        'p' => ("pt-br", &["lexicon-us-en.txt"]),
        'z' => ("", &["lexicon-zh.txt", "lexicon-us-en.txt"]),
        _ => return None,
    };
    Some(Language { code, lexicons })
}

/// The voices that can be asked for.
pub(super) fn offered() -> impl Iterator<Item = &'static str> {
    VOICES.into_iter().filter(|voice| language(voice).is_some())
}
