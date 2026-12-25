//! Works around a crash of TypeScript 7.1. It writes numbers out, `1e20` as
//! `100000000000000000000`, and fails to give the syntax tree of a file if that is longer than all of the
//! text up to there. So this can only happen at the start of a file.

use std::borrow::Cow;
use std::fs::File;
use std::io::Read;
use std::ops::Range;

/// A written-out number has up to 25 characters. A `bigint` can have more, but is only a fifth longer than in the code.
const START: usize = 256;

/// Where the numbers at the start of a file are.
fn numbers_in(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let is_name = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$' | 128..);
    let mut found = vec![];
    let mut index = 0;
    // `/1e20/` has no number. After a value, it would be a division.
    let mut is_after_value = false;
    while index < bytes.len().min(START) {
        let start = index;
        let rest = &bytes[start..];
        let length = |is_part: &dyn Fn(&u8) -> bool| {
            rest.iter()
                .position(|byte| !is_part(byte))
                .unwrap_or(rest.len())
        };
        let is_number = rest[0].is_ascii_digit()
            || (rest[0] == b'.' && rest.get(1).is_some_and(u8::is_ascii_digit));
        let (size, is_value) = match rest {
            [byte, ..] if byte.is_ascii_whitespace() => (1, is_after_value),
            [b'/', b'/', ..] => (length(&|&byte| byte != b'\n'), is_after_value),
            [b'/', b'*', ..] => {
                let end = text.get(start + 2..).and_then(|rest| rest.find("*/"));
                (end.map_or(rest.len(), |end| end + 4), is_after_value)
            }
            [quote @ (b'"' | b'\'' | b'`'), ..] => (length_of_quoted(rest, *quote), true),
            [b'/', ..] if !is_after_value => (length_of_quoted(rest, b'/'), true),
            _ if is_number => {
                let size = length_of_number(rest);
                found.push(start..start + size);
                (size, true)
            }
            [byte, ..] if is_name(byte) => (length(&is_name), true),
            [byte, ..] => (1, matches!(byte, b')' | b']')),
            [] => break,
        };
        index += size;
        is_after_value = is_value;
    }
    found
}

/// Up to the same character again. In a regular expression, `/` can be inside of brackets.
fn length_of_quoted(text: &[u8], quote: u8) -> usize {
    let mut is_in_list = false;
    let mut index = 1;
    while let Some(&byte) = text.get(index) {
        match byte {
            b'\\' => index += 1,
            b'[' if quote == b'/' => is_in_list = true,
            b']' => is_in_list = false,
            b'\n' if quote != b'`' => return index,
            _ if byte == quote && !is_in_list => return index + 1,
            _ => {}
        }
        index += 1;
    }
    text.len()
}

fn length_of_number(text: &[u8]) -> usize {
    let is_other_base = matches!(text, [b'0', b'x' | b'X' | b'b' | b'B' | b'o' | b'O', ..]);
    let is_part = |index: usize| match text[index] {
        b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'_' => true,
        b'.' => !is_other_base,
        b'+' | b'-' => !is_other_base && matches!(text[index - 1], b'e' | b'E'),
        _ => false,
    };
    (1..text.len())
        .find(|&index| !is_part(index))
        .unwrap_or(text.len())
}

/// How many characters TypeScript needs for a number, or a little more for a large `bigint`. `None` if it is no whole number, such as `0x`.
fn written_length(literal: &str) -> Option<usize> {
    let text = literal.replace('_', "").to_ascii_lowercase();
    let radix = match text.get(..2) {
        Some("0x") => 16,
        Some("0o") => 8,
        Some("0b") => 2,
        _ => 10,
    };
    let is_hex = radix == 16;
    let big = text.strip_suffix('n');
    let digits = &big.unwrap_or(&text)[if radix == 10 { 0 } else { 2 }..];
    if digits.is_empty() || (radix != 10 && !digits.chars().all(|digit| digit.is_digit(radix))) {
        return None;
    }
    if big.is_some() {
        if !digits.chars().all(|digit| digit.is_digit(radix)) {
            return None;
        }
        let count = digits.trim_start_matches('0').len();
        let length = count as f64 * f64::from(radix).log10();
        return Some(length.ceil() as usize + 1);
    }
    let value = if is_hex || radix != 10 {
        digits
            .chars()
            .filter_map(|digit| digit.to_digit(radix))
            .fold(0.0, |sum, digit| sum * f64::from(radix) + f64::from(digit))
    } else {
        digits.parse::<f64>().ok()?
    };
    let has_exponent = value >= 1e21 || (value > 0.0 && value < 1e-6);
    Some(if has_exponent {
        format!("{value:e}").len() + 1
    } else {
        value.to_string().len()
    })
}

/// Digits only, and not a zero first, which would make it an octal number.
fn without_exponent(literal: &str) -> String {
    let (number, end) = match literal.strip_suffix('n') {
        Some(number) => (number, "n"),
        None => (literal, ""),
    };
    let digits = number.char_indices().map(|(index, each)| {
        let is_kept = each.is_ascii_digit() && !(index == 0 && each == '0');
        if is_kept { each } else { '1' }
    });
    digits.chain(end.chars()).collect()
}

/// Gives such numbers another value of the same length, so that all positions stay the same. What a number is does not matter for effects.
pub(crate) fn with_short_numbers(text: &str) -> Cow<'_, str> {
    let mut safe = Cow::Borrowed(text);
    let is_first = |byte: &u8| byte.is_ascii_digit();
    if !text.as_bytes().iter().take(START).any(is_first) {
        return safe;
    }
    for range in numbers_in(text) {
        let literal = &text[range.clone()];
        let end = text[..range.end].chars().count();
        if written_length(literal).is_some_and(|length| length > end) {
            safe.to_mut()
                .replace_range(range, &without_exponent(literal));
        }
    }
    safe
}

/// Whether a file has to be looked at as a whole. This only reads its start, because there can be thousands.
pub(crate) fn may_have_long_number(file_name: &str) -> bool {
    let mut start = [0; START];
    // Not every file of a program is on the disk.
    let Ok(count) = File::open(file_name).and_then(|mut file| file.read(&mut start)) else {
        return false;
    };
    let mut digits = 0;
    start[..count].windows(2).any(|pair| {
        digits = if pair[0].is_ascii_digit() {
            digits + 1
        } else {
            0
        };
        digits >= 16
            || (matches!(pair[0], b'0'..=b'9' | b'.' | b'_') && matches!(pair[1], b'e' | b'E'))
            || (pair[0] == b'0' && matches!(pair[1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O'))
    })
}

#[cfg(test)]
mod tests {
    use super::with_short_numbers;

    #[test]
    fn only_changes_numbers_that_are_longer_written_out() {
        assert_eq!(with_short_numbers("let a = 1e20;"), "let a = 1120;");
        assert_eq!(
            with_short_numbers("0xffffffffffffffff;"),
            "111111111111111111;"
        );
        assert_eq!(
            with_short_numbers(&format!("[0x{}n]", "f".repeat(30))),
            format!("[{}n]", "1".repeat(32))
        );
        for text in [
            "let a = 1e5;",
            "let a = 0x10;",
            "let a = '1e20';",
            "a = /1e20/;",
            "/* 1e20 */",
            "let a = 1e21;",
            "let a = 0x;",
            "a1e20;",
            "let é = \"é\"; /* that is a long text */ let b = 1e20;",
        ] {
            assert_eq!(with_short_numbers(text), text);
        }
        assert_eq!(with_short_numbers("a / 1e20 / b"), "a / 1120 / b");
        assert_eq!(with_short_numbers("a=/[/]/;1e20"), "a=/[/]/;1120");
    }
}
