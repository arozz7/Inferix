use super::speech_numbers::spell_numbers;

fn said(text: &str) -> String {
    spell_numbers(text)
}

#[test]
fn text_without_digits_is_left_alone() {
    assert_eq!(
        said("No numbers here, 100% words."),
        "No numbers here, one hundred percent words."
    );
    assert_eq!(said("Plain words."), "Plain words.");
}

#[test]
fn whole_numbers_are_spelled_out() {
    for (digits, words) in [
        ("0", "zero"),
        ("3", "three"),
        ("13", "thirteen"),
        ("21", "twenty one"),
        ("100", "one hundred"),
        ("1204", "one thousand two hundred four"),
        ("2026", "two thousand twenty six"),
        ("1000000", "one million"),
        ("1,200", "one thousand two hundred"),
    ] {
        assert_eq!(said(digits), words, "{digits}");
    }
}

#[test]
fn zeros_in_front_and_very_long_numbers_are_read_digit_by_digit() {
    assert_eq!(said("007"), "zero zero seven");
    assert_eq!(
        said("1234567890123"),
        "one two three four five six seven eight nine zero one two three"
    );
}

#[test]
fn a_digit_inside_a_word_is_still_said() {
    assert_eq!(said("Qwen4 and mp3"), "Qwen four and mp three");
}

#[test]
fn decimals_percentages_and_negatives() {
    assert_eq!(said("3.14"), "three point one four");
    assert_eq!(said("50%"), "fifty percent");
    assert_eq!(said("It was -5 degrees"), "It was minus five degrees");
    assert_eq!(said("a 5-star room"), "a five-star room");
}

#[test]
fn a_full_stop_after_a_number_is_not_a_decimal_point() {
    assert_eq!(said("I have 3. Then 4."), "I have three. Then four.");
}

#[test]
fn times_are_said_as_people_say_them() {
    assert_eq!(said("3:45 pm"), "three forty five pm");
    assert_eq!(said("3:05 pm"), "three oh five pm");
    assert_eq!(said("9:00"), "nine o'clock");
    assert_eq!(said("12:00 pm"), "twelve pm");
}

#[test]
fn dollars_and_cents() {
    assert_eq!(said("$5.50"), "five dollars fifty cents");
    assert_eq!(said("$1"), "one dollar");
    assert_eq!(said("$2.01"), "two dollars one cent");
    assert_eq!(said("It costs $5."), "It costs five dollars.");
    assert_eq!(said("$1,200"), "one thousand two hundred dollars");
}

#[test]
fn ordinals() {
    assert_eq!(
        said("the 3rd, 21st and 12th"),
        "the third, twenty first and twelfth"
    );
    assert_eq!(
        said("1st 2nd 5th 8th 9th 20th 40th"),
        "first second fifth eighth ninth twentieth fortieth"
    );
}

#[test]
fn dates_and_other_slashes() {
    assert_eq!(said("12/11/2026"), "twelve eleven twenty twenty six");
    assert_eq!(said("on 4/7/1987"), "on four seven nineteen eighty seven");
    assert_eq!(said("1/2 a cup"), "one slash two a cup");
}
