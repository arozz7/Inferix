//! The tempo, time signature and key a client may fix, and the named styles.

use serde_json::json;

use super::music_meta::Meta;
use super::music_styles::{self, STYLES};

fn meta(bpm: Option<f64>, signature: Option<&str>, key: Option<&str>) -> Result<Meta, String> {
    Meta::parse(bpm, signature, key)
}

#[test]
fn nothing_fixed_is_empty_and_adds_nothing() {
    let none = meta(None, None, None).unwrap();
    assert!(none.is_empty());
    let mut request = json!({"caption": "a"});
    none.add_to(&mut request);
    assert_eq!(request, json!({"caption": "a"}));
}

#[test]
fn the_tempo_is_rounded_and_kept_within_the_models_range() {
    assert_eq!(meta(Some(124.4), None, None).unwrap().bpm, Some(124));
    assert_eq!(meta(Some(30.0), None, None).unwrap().bpm, Some(30));
    assert_eq!(meta(Some(300.0), None, None).unwrap().bpm, Some(300));
    for bad in [29.9, 300.1, 0.0, -5.0, f64::NAN, f64::INFINITY] {
        assert!(
            meta(Some(bad), None, None).unwrap_err().contains("`bpm`"),
            "{bad}"
        );
    }
}

#[test]
fn a_time_signature_is_told_to_the_composer_as_its_number() {
    for (written, code) in [
        ("2/4", "2"),
        ("3/4", "3"),
        ("4/4", "4"),
        ("6/8", "6"),
        (" 3/4 ", "3"),
        ("6", "6"),
    ] {
        let fixed = meta(None, Some(written), None).unwrap();
        let mut request = json!({});
        fixed.add_to(&mut request);
        assert_eq!(request["timesignature"], code, "{written}");
    }
    assert!(meta(None, Some("5/4"), None).unwrap_err().contains("4/4"));
    assert!(meta(None, Some("waltz"), None).is_err());
}

#[test]
fn a_key_is_written_the_way_the_composer_writes_it() {
    for (given, kept) in [
        ("A minor", "A minor"),
        ("a minor", "A minor"),
        ("Am", "A minor"),
        ("C", "C major"),
        ("C Major", "C major"),
        ("F# minor", "F# minor"),
        ("Bb major", "Bb major"),
        ("bb", "Bb major"),
        ("Ebmin", "Eb minor"),
        (" G maj ", "G major"),
    ] {
        let fixed = meta(None, None, Some(given)).unwrap();
        let mut request = json!({});
        fixed.add_to(&mut request);
        assert_eq!(request["keyscale"], kept, "{given}");
    }
    for bad in ["H minor", "", "C dorian", "major", "C##"] {
        assert!(
            meta(None, None, Some(bad))
                .unwrap_err()
                .contains("`keyscale`"),
            "{bad}"
        );
    }
}

#[test]
fn what_is_fixed_goes_to_the_composer() {
    let fixed = meta(Some(124.0), Some("4/4"), Some("A minor")).unwrap();
    let mut request = json!({"caption": "a"});
    fixed.add_to(&mut request);
    assert_eq!(
        request,
        json!({"caption": "a", "bpm": 124, "timesignature": "4", "keyscale": "A minor"})
    );
}

#[test]
fn a_style_is_found_in_any_case_and_an_unknown_one_lists_the_rest() {
    assert_eq!(music_styles::find("Deep-House").unwrap().bpm, 122);
    let error = music_styles::find("polka").unwrap_err();
    assert!(
        error.contains("house") && error.contains("cumbia"),
        "{error}"
    );
}

#[test]
fn every_style_has_a_tempo_the_model_takes_and_words_to_start_with() {
    for style in &STYLES {
        assert!(
            meta(Some(f64::from(style.bpm)), None, None).is_ok(),
            "{}",
            style.name
        );
        assert!(style.caption.len() > 20, "{}", style.name);
        assert_eq!(style.name, style.name.to_ascii_lowercase());
    }
    let names: std::collections::HashSet<_> = STYLES.iter().map(|s| s.name).collect();
    assert_eq!(names.len(), STYLES.len());
    assert_eq!(music_styles::listing().len(), STYLES.len());
}
