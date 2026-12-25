//! The text of a file. TypeScript counts positions in UTF-16 code units, and Rust in bytes.

/// Text with positions as in JavaScript.
pub struct Text {
    text: String,
    /// The byte at which each code unit starts, unless both are the same.
    offsets: Option<Vec<u32>>,
}

impl Text {
    /// Takes the text as TypeScript sends it, in which half a character is possible.
    pub(crate) fn new(bytes: &[u8]) -> Self {
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => without_halves(bytes),
        };
        let offsets = (!text.is_ascii()).then(|| {
            let mut offsets = Vec::with_capacity(text.len() + 1);
            for (offset, character) in text.char_indices() {
                offsets.extend(std::iter::repeat_n(offset as u32, character.len_utf16()));
            }
            offsets.push(text.len() as u32);
            offsets
        });
        Self { text, offsets }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The byte at which a position is.
    pub fn byte(&self, position: u32) -> usize {
        match &self.offsets {
            None => (position as usize).min(self.text.len()),
            Some(offsets) => offsets
                .get(position as usize)
                .map_or(self.text.len(), |&offset| offset as usize),
        }
    }

    /// The position at which a byte is.
    pub fn position(&self, byte: usize) -> u32 {
        match &self.offsets {
            None => byte as u32,
            Some(offsets) => offsets.partition_point(|&offset| (offset as usize) < byte) as u32,
        }
    }

    pub fn slice(&self, start: u32, end: u32) -> &str {
        &self.text[self.byte(start)..self.byte(end).max(self.byte(start))]
    }

    /// Where each line starts.
    pub(crate) fn line_starts(&self) -> Vec<u32> {
        let bytes = self.text.as_bytes();
        let mut starts = vec![0];
        for (index, character) in self.text.char_indices() {
            let is_end = match character {
                '\r' => bytes.get(index + 1) != Some(&b'\n'),
                '\n' | '\u{2028}' | '\u{2029}' => true,
                _ => false,
            };
            if is_end {
                starts.push(self.position(index + character.len_utf8()));
            }
        }
        starts
    }

    /// The position after the space and comments that start here.
    pub(crate) fn skip_trivia(&self, position: u32, stop_at_comments: bool) -> u32 {
        let start = self.byte(position);
        let mut rest = &self.text[start..];
        loop {
            let trimmed = rest.trim_start_matches(is_space);
            let is_line_start = self.text.len() == trimmed.len()
                || self.text[..self.text.len() - trimmed.len()].ends_with(is_line_break);
            rest = if !stop_at_comments && trimmed.starts_with("//") {
                until_line_break(trimmed)
            } else if !stop_at_comments && trimmed.starts_with("/*") {
                trimmed[2..]
                    .find("*/")
                    .map_or("", |end| &trimmed[2 + end + 2..])
            } else if (self.text.len() == trimmed.len() && trimmed.starts_with("#!"))
                || (is_line_start && is_conflict_marker(trimmed))
            {
                until_line_break(trimmed)
            } else {
                return self.position(self.text.len() - trimmed.len());
            };
        }
    }
}

fn is_line_break(character: char) -> bool {
    matches!(character, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn until_line_break(text: &str) -> &str {
    text.find(is_line_break).map_or("", |end| &text[end..])
}

/// What git leaves in a file that it could not merge. That is a syntax error, but the rest is still read.
fn is_conflict_marker(text: &str) -> bool {
    ["<<<<<<< ", ">>>>>>> ", "=======", "|||||||"]
        .iter()
        .any(|marker| text.starts_with(marker))
}

fn is_space(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200b}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// Half of a pair of code units takes three bytes, and becomes a character that also does.
fn without_halves(bytes: &[u8]) -> String {
    let mut fixed = bytes.to_vec();
    for index in 0..fixed.len().saturating_sub(2) {
        if fixed[index] == 0xed && fixed[index + 1] >= 0xa0 {
            fixed[index..index + 3].copy_from_slice("\u{fffd}".as_bytes());
        }
    }
    String::from_utf8_lossy(&fixed).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_as_javascript_does() {
        let text = Text::new("const é = \"😀\"; // a\nf()".as_bytes());
        assert_eq!(text.slice(6, 7), "é");
        assert_eq!(text.slice(10, 14), "\"😀\"");
        assert_eq!(text.line_starts(), [0, 21]);
        assert_eq!(text.skip_trivia(15, false), 21);
        assert_eq!(text.skip_trivia(15, true), 16);
    }

    #[test]
    fn skips_comments_and_other_things_that_do_nothing() {
        let skipped = |code: &str| Text::new(code.as_bytes()).skip_trivia(0, false) as usize;
        for before in [
            "",
            " \t\r\n",
            "/* a */ // b\n",
            "#!/usr/bin/env node\n",
            "<<<<<<< ours\n",
            "/**/",
        ] {
            assert_eq!(skipped(&format!("{before}f()")), before.len(), "{before:?}");
        }
        assert_eq!(skipped("/* not closed"), 13);
    }

    #[test]
    fn accepts_half_a_character() {
        let text = Text::new(b"\"\xed\xa0\x80\";f");
        assert_eq!(text.slice(4, 5), "f");
    }
}
