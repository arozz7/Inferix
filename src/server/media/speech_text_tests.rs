use super::speech_text::plain_english;

#[test]
fn typographic_punctuation_becomes_its_plain_form() {
    let text = "It\u{2019}s \u{201C}done\u{201D}\u{2014}almost\u{2026}";

    assert_eq!(plain_english(text), "It's \"done\" - almost...");
}

#[test]
fn accents_are_dropped_and_the_letters_kept() {
    assert_eq!(
        plain_english("Caf\u{E9} na\u{EF}ve Stra\u{DF}e S\u{F8}ren"),
        "Cafe naive Strasse Soren"
    );
}

#[test]
fn signs_that_carry_meaning_are_spelled_out() {
    assert_eq!(
        plain_english("\u{A3}5.50 or \u{20AC}1,200."),
        "5.50 pounds or 1,200 euros."
    );
    assert_eq!(plain_english("20\u{B0}C"), "20 degrees C");
    assert_eq!(plain_english("2\u{D7}3"), "2 times 3");
    assert_eq!(plain_english("A\u{2192}B"), "A to B");
    assert_eq!(plain_english("1\u{BD} cups"), "1 1/2 cups");
}

#[test]
fn what_cannot_be_spoken_in_english_is_dropped_without_joining_words() {
    assert_eq!(plain_english("Done\u{1F389}now"), "Done now");
    assert_eq!(plain_english("one\n\ttwo\u{A0}three\u{7}"), "one two three");
}

#[test]
fn the_result_is_always_ascii() {
    let every_sort: String = (0u32..0x3000).filter_map(char::from_u32).collect();

    let plain = plain_english(&every_sort);

    assert!(plain.bytes().all(|b| b == b' ' || b.is_ascii_graphic()));
}
