//! Spells out numbers, so that a speech model that skips digits still says them.

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const SCALES: [(u64, &str); 3] = [
    (1_000_000_000, "billion"),
    (1_000_000, "million"),
    (1_000, "thousand"),
];
/// Numbers with more digits than this are read one digit at a time.
const LONGEST: usize = 12;

/// `text` with its numbers written as words.
pub(super) fn spell_numbers(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut said = String::with_capacity(text.len() + 16);
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        let before = at.checked_sub(1).map(|i| chars[i]);
        let dollar = c == '$' && chars.get(at + 1).is_some_and(char::is_ascii_digit);
        let minus = c == '-'
            && chars.get(at + 1).is_some_and(char::is_ascii_digit)
            && before.is_none_or(|b| b.is_whitespace() || b == '(');
        if dollar || minus || c.is_ascii_digit() {
            let start = if dollar || minus { at + 1 } else { at };
            if minus {
                said.push_str("minus ");
            } else if before.is_some_and(char::is_alphabetic) {
                said.push(' ');
            }
            at = start + number(&chars[start..], dollar, &mut said);
            if chars.get(at).is_some_and(|c| c.is_alphabetic()) {
                said.push(' ');
            }
        } else {
            said.push(c);
            at += 1;
        }
    }
    said
}

/// A digit that starts a number is read with what goes with it. Returns how many
/// characters were used.
fn number(chars: &[char], dollars: bool, said: &mut String) -> usize {
    let (whole, mut used) = digits(chars);
    let fraction = fraction(&chars[used..]);
    if let Some(fraction) = &fraction {
        used += 1 + fraction.len();
    }
    let rest = &chars[used..];

    if dollars {
        said.push_str(&money(&whole, fraction.as_deref()));
        return used;
    }
    if fraction.is_none() {
        if let Some((minutes, length)) = minutes(rest, &whole) {
            said.push_str(&time(&whole, &minutes, rest.get(length)));
            return used + length;
        }
        if let Some((date, length)) = date(&whole, rest) {
            said.push_str(&date);
            return used + length;
        }
        if let Some(length) = ordinal_suffix(rest) {
            said.push_str(&ordinal(&say_whole(&whole)));
            return used + length;
        }
    }
    said.push_str(&say_whole(&whole));
    if let Some(fraction) = fraction {
        said.push_str(" point");
        for digit in fraction.chars() {
            said.push(' ');
            said.push_str(ONES[digit.to_digit(10).unwrap_or(0) as usize]);
        }
    }
    match rest.first() {
        Some('%') => {
            said.push_str(" percent");
            used + 1
        }
        Some('/') if rest.get(1).is_some_and(char::is_ascii_digit) => {
            said.push_str(" slash ");
            used + 1
        }
        _ => used,
    }
}

/// The digits at the start, with the thousands separators taken out, and how many
/// characters they used.
fn digits(chars: &[char]) -> (String, usize) {
    let mut whole = String::new();
    let mut used = 0;
    while let Some(&c) = chars.get(used) {
        if c.is_ascii_digit() {
            whole.push(c);
            used += 1;
        } else if c == ',' && is_thousands_group(&chars[used + 1..]) && !whole.is_empty() {
            used += 1;
        } else {
            break;
        }
    }
    (whole, used)
}

/// Three digits and then something that is not a digit.
fn is_thousands_group(chars: &[char]) -> bool {
    chars.len() >= 3
        && chars[..3].iter().all(char::is_ascii_digit)
        && !chars.get(3).is_some_and(char::is_ascii_digit)
}

/// `.` and digits, if a digit follows the point.
fn fraction(chars: &[char]) -> Option<String> {
    if chars.first() != Some(&'.') {
        return None;
    }
    let fraction: String = chars[1..]
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    (!fraction.is_empty()).then_some(fraction)
}

/// `:` and two digits after an hour of one or two digits.
fn minutes(rest: &[char], hour: &str) -> Option<(String, usize)> {
    let pair = rest.get(1..3)?;
    let valid = rest.first() == Some(&':')
        && hour.len() <= 2
        && pair.iter().all(char::is_ascii_digit)
        && !rest.get(3).is_some_and(char::is_ascii_digit);
    valid.then(|| (pair.iter().collect(), 3))
}

fn time(hour: &str, minutes: &str, after: Option<&char>) -> String {
    let hour = say_whole(hour);
    match minutes {
        "00" if after.is_some_and(|c| c.is_whitespace()) => hour,
        "00" => format!("{hour} o'clock"),
        _ if minutes.starts_with('0') => format!("{hour} oh {}", say_pair(minutes)),
        _ => format!("{hour} {}", say_pair(minutes)),
    }
}

/// `day/month/year` or `month/day/year` after the first number, said as three numbers.
fn date(first: &str, rest: &[char]) -> Option<(String, usize)> {
    if first.len() > 2 {
        return None;
    }
    let (second, a) = short_number(rest.strip_prefix(&['/'])?)?;
    let after_second = rest.get(1 + a..)?.strip_prefix(&['/'])?;
    let (year, b) = year_digits(after_second)?;
    let said = format!(
        "{} {} {}",
        say_whole(first),
        say_whole(&second),
        say_year(&year)
    );
    Some((said, 1 + a + 1 + b))
}

fn short_number(chars: &[char]) -> Option<(String, usize)> {
    let digits: String = chars.iter().take_while(|c| c.is_ascii_digit()).collect();
    (1..=2).contains(&digits.len()).then(|| {
        let length = digits.len();
        (digits, length)
    })
}

fn year_digits(chars: &[char]) -> Option<(String, usize)> {
    let digits: String = chars.iter().take_while(|c| c.is_ascii_digit()).collect();
    matches!(digits.len(), 2 | 4).then(|| {
        let length = digits.len();
        (digits, length)
    })
}

/// 1987 is "nineteen eighty seven" and 2026 "twenty twenty six".
fn say_year(year: &str) -> String {
    let value: u64 = year.parse().unwrap_or(0);
    if year.len() == 4 && ((1100..=1999).contains(&value) || (2010..=2099).contains(&value)) {
        let (first, second) = (value / 100, value % 100);
        let second = match second {
            0 => "hundred".to_string(),
            1..=9 => format!("oh {}", ONES[second as usize]),
            _ => say_below_hundred(second),
        };
        format!("{} {second}", say_below_hundred(first))
    } else {
        say_whole(year)
    }
}

/// How many characters of `st`, `nd`, `rd` or `th` follow, if they end the word.
fn ordinal_suffix(rest: &[char]) -> Option<usize> {
    let suffix: String = rest.get(..2)?.iter().collect::<String>().to_lowercase();
    let ends = !rest.get(2).is_some_and(|c| c.is_alphanumeric());
    (["st", "nd", "rd", "th"].contains(&suffix.as_str()) && ends).then_some(2)
}

/// "twenty one" becomes "twenty first".
fn ordinal(words: &str) -> String {
    let (front, last) = match words.rsplit_once(' ') {
        Some((front, last)) => (format!("{front} "), last),
        None => (String::new(), words),
    };
    let changed = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        _ if last.ends_with('y') => format!("{}ieth", &last[..last.len() - 1]),
        _ => format!("{last}th"),
    };
    format!("{front}{changed}")
}

fn money(whole: &str, cents: Option<&str>) -> String {
    let dollars = say_whole(whole);
    let unit = if whole == "1" { "dollar" } else { "dollars" };
    let cents = cents.and_then(|c| format!("{c:0<2}").get(..2).map(str::to_string));
    match cents.as_deref() {
        None | Some("00") => format!("{dollars} {unit}"),
        Some(cents) => {
            let word = if cents == "01" { "cent" } else { "cents" };
            format!("{dollars} {unit} {} {word}", say_pair(cents))
        }
    }
}

/// Whole digits as words: a number, or one digit at a time if it begins with a zero or
/// is very long.
fn say_whole(digits: &str) -> String {
    let single = digits == "0" || !digits.starts_with('0');
    if !single || digits.len() > LONGEST {
        return digits
            .chars()
            .map(|c| ONES[c.to_digit(10).unwrap_or(0) as usize])
            .collect::<Vec<_>>()
            .join(" ");
    }
    say_number(digits.parse().unwrap_or(0))
}

/// Two digits as one number, even with a zero in front: "05" is "five".
fn say_pair(digits: &str) -> String {
    say_below_hundred(digits.parse().unwrap_or(0))
}

fn say_number(value: u64) -> String {
    if value < 100 {
        return say_below_hundred(value);
    }
    for (scale, name) in SCALES {
        if value >= scale {
            let rest = value % scale;
            let head = format!("{} {name}", say_number(value / scale));
            return if rest == 0 {
                head
            } else {
                format!("{head} {}", say_number(rest))
            };
        }
    }
    let rest = value % 100;
    let head = format!("{} hundred", ONES[(value / 100) as usize]);
    if rest == 0 {
        head
    } else {
        format!("{head} {}", say_below_hundred(rest))
    }
}

fn say_below_hundred(value: u64) -> String {
    if value < 20 {
        return ONES[value as usize].to_string();
    }
    let tens = TENS[(value / 10) as usize];
    match value % 10 {
        0 => tens.to_string(),
        ones => format!("{tens} {}", ONES[ones as usize]),
    }
}
