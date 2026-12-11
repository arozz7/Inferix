use super::speech_args::{for_command_line, Encoding};

#[test]
fn ascii_is_the_same_in_every_encoding() {
    for encoding in [Encoding::Direct, Encoding::Windows1252, Encoding::AsciiOnly] {
        assert_eq!(for_command_line("Hello, 3 pm.", encoding), "Hello, 3 pm.");
    }
}

#[test]
fn the_text_is_given_as_it_is_where_arguments_are_utf8() {
    assert_eq!(
        for_command_line("se\u{F1}or", Encoding::Direct),
        "se\u{F1}or"
    );
}

#[test]
fn under_windows_1252_each_utf8_byte_is_sent_as_the_character_that_becomes_it() {
    // n with tilde is C3 B1 in UTF-8: 0xC3 is "A tilde" and 0xB1 is "plus-minus".
    assert_eq!(
        for_command_line("\u{F1}", Encoding::Windows1252),
        "\u{C3}\u{B1}"
    );
    // 0xE2 0x80 0x99 is a curly apostrophe; 0x80 is the euro sign in that code page.
    assert_eq!(
        for_command_line("\u{2019}", Encoding::Windows1252),
        "\u{E2}\u{20AC}\u{2122}"
    );
}

#[test]
fn bytes_that_code_page_1252_leaves_undefined_are_kept_as_they_are() {
    // U+4F60 is E4 BD A0; U+0101 is C4 81, and 0x81 has no character in 1252.
    assert_eq!(
        for_command_line("\u{101}", Encoding::Windows1252),
        "\u{C4}\u{81}"
    );
}
