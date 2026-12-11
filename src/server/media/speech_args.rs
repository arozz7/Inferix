//! Gets text through a command line intact.
//!
//! The speech program reads its text as UTF-8, but on Windows its arguments reach it in
//! the system code page. Under Windows-1252, which maps every byte to a character, the
//! text can be sent so that the conversion gives back the original UTF-8 bytes.

/// How the program receives the characters of an argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// As UTF-8, as they are written. Not met on Windows outside the tests.
    #[cfg_attr(windows, allow(dead_code))]
    Direct,
    /// Windows-1252: each byte of the UTF-8 text goes as the character with that byte.
    Windows1252,
    /// Another Windows code page: only ASCII is safe.
    AsciiOnly,
}

impl Encoding {
    /// The encoding of this system.
    pub(crate) fn current() -> Self {
        #[cfg(windows)]
        {
            extern "system" {
                fn GetACP() -> u32;
            }
            // SAFETY: GetACP takes no arguments, reads no memory of ours and cannot fail.
            match unsafe { GetACP() } {
                1252 => Encoding::Windows1252,
                _ => Encoding::AsciiOnly,
            }
        }
        #[cfg(not(windows))]
        Encoding::Direct
    }

    /// Can `text` reach the program unchanged?
    pub(crate) fn can_carry(self, text: &str) -> bool {
        self != Encoding::AsciiOnly || text.is_ascii()
    }
}

/// `text` as the argument to give the program.
pub(crate) fn for_command_line(text: &str, encoding: Encoding) -> String {
    match encoding {
        Encoding::Windows1252 => text.bytes().map(windows_1252).collect(),
        Encoding::Direct | Encoding::AsciiOnly => text.to_string(),
    }
}

/// The character Windows-1252 has for `byte`. Five bytes have none; they stay as they are.
fn windows_1252(byte: u8) -> char {
    const C1: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}',
        '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}',
        '\u{178}',
    ];
    match byte {
        0x80..=0x9F => C1[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}
