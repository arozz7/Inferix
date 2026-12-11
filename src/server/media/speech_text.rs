//! Reduces text to plain ASCII English before it is given to the speech program.
//!
//! On Windows the program reads its arguments in the system code page, so anything
//! beyond ASCII (curly quotes, dashes, accented letters) arrives garbled and is
//! spoken as noise.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// `text` as printable ASCII with single spaces. What has no English form is dropped.
pub(super) fn plain_english(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        // These two are written before the amount and said after it.
        if let Some(currency) = currency(c) {
            while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                plain.push(digit);
                // A separator belongs to the amount only if more digits follow.
                let mut rest = chars.clone();
                if let (Some(separator @ ('.' | ',')), Some(next)) = (rest.next(), rest.next()) {
                    if next.is_ascii_digit() {
                        plain.push(separator);
                        chars.next();
                    }
                }
            }
            plain.push_str(currency);
            // No space before a full stop or comma, one before anything else.
            if chars.peek().is_some_and(|next| next.is_alphanumeric()) {
                plain.push(' ');
            }
        } else if let Some(words) = spoken_form(c) {
            plain.push_str(words);
        } else {
            for part in std::iter::once(c).nfkd() {
                if part.is_ascii_graphic() {
                    plain.push(part);
                } else if part == '\u{2044}' {
                    plain.push('/');
                } else if !is_combining_mark(part) {
                    plain.push(' ');
                }
            }
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn currency(c: char) -> Option<&'static str> {
    match c {
        '\u{A3}' => Some(" pounds"),
        '\u{20AC}' => Some(" euros"),
        _ => None,
    }
}

/// Characters that decomposing alone would lose or misread.
fn spoken_form(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{2032}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{AB}' | '\u{BB}' | '\u{2033}' => "\"",
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2212}' => "-",
        '\u{2013}' | '\u{2014}' | '\u{2015}' => " - ",
        '\u{B0}' => " degrees ",
        '\u{D7}' => " times ",
        '\u{F7}' => " divided by ",
        '\u{2192}' => " to ",
        // Kept apart from a whole number in front: "1 1/2", not "11/2".
        '\u{BC}' => " 1/4",
        '\u{BD}' => " 1/2",
        '\u{BE}' => " 3/4",
        '\u{DF}' => "ss",
        '\u{E6}' | '\u{C6}' => "ae",
        '\u{153}' | '\u{152}' => "oe",
        '\u{F8}' => "o",
        '\u{D8}' => "O",
        '\u{142}' => "l",
        '\u{141}' => "L",
        '\u{111}' => "d",
        _ => return None,
    })
}
