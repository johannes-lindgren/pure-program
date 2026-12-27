//! The file that somebody wrote, for code that a content mapper made from it.
//!
//! TypeScript cannot read a file such as `Button.vue`. A content mapper, which is a
//! package that the `tsconfig.json` names, gives it TypeScript instead, and says
//! which parts of that come from where. The rest was added by the mapper.

use std::ops::Range;
use std::sync::OnceLock;

use crate::ast::Node;
use crate::generated::SyntaxKind;
use crate::text::Text;

pub struct Written {
    pub text: Text,
    /// The package that made the code, without its version.
    pub mapper: String,
    /// What the file would be called if it had the made code, such as `Button.vue.ts`.
    pub made_name: String,
    /// In the order of the made code, and never two for the same part of it.
    segments: Vec<Segment>,
    line_starts: OnceLock<Vec<u32>>,
}

/// Positions are in UTF-16 code units, as everywhere.
struct Segment {
    made: Range<u32>,
    written: Range<u32>,
    /// Whether both are the same text. Otherwise the mapper wrote something in its place.
    is_same: bool,
}

/// `[start, length, start in the written text, length there, kind, ...]`
fn segment(numbers: &[u32]) -> Result<Segment, String> {
    let &[made, made_length, written, written_length, kind, ..] = numbers else {
        return Err(
            "This version of TypeScript says in another format where code comes from".into(),
        );
    };
    Ok(Segment {
        made: made..made + made_length,
        written: written..written + written_length,
        is_same: kind == 0,
    })
}

impl Written {
    pub(crate) fn new(
        text: Text,
        mapper: &str,
        made_name: String,
        segments: &[Vec<u32>],
    ) -> Result<Self, String> {
        let name = mapper.rsplit_once('@').map(|(name, _)| name);
        Ok(Self {
            text,
            mapper: name
                .filter(|name| !name.is_empty())
                .unwrap_or(mapper)
                .to_owned(),
            made_name,
            segments: segments
                .iter()
                .map(|numbers| segment(numbers))
                .collect::<Result<_, _>>()?,
            line_starts: OnceLock::new(),
        })
    }

    /// The segments with a part of this code.
    fn segments_in(&self, made: Range<u32>) -> impl Iterator<Item = &Segment> {
        let first = self
            .segments
            .partition_point(|segment| segment.made.end <= made.start);
        self.segments[first..]
            .iter()
            .take_while(move |segment| segment.made.start < made.end)
            .filter(|segment| !segment.made.is_empty())
    }

    /// The parts of this code that somebody wrote: where they are in the made code, and in the file.
    pub fn parts(&self, made: Range<u32>) -> impl Iterator<Item = (Range<u32>, Range<u32>)> {
        self.segments_in(made.clone())
            .filter(|segment| segment.is_same)
            .map(move |segment| {
                let from = made.start.max(segment.made.start);
                let to = made.end.min(segment.made.end);
                let start = segment.written.start + (from - segment.made.start);
                (from..to, start..start + (to - from))
            })
    }

    /// The segment of which all is in the place of this name, such as `count.value` for `count`.
    fn in_place_of(&self, made: Range<u32>, name: &str) -> Option<usize> {
        let index = self
            .segments
            .partition_point(|segment| segment.made.end <= made.start);
        let segment = self.segments.get(index)?;
        let Range { start, end } = segment.written;
        (!segment.is_same && segment.made == made && self.text.slice(start, end) == name)
            .then_some(index)
    }

    /// Whether the mapper wrote all of this in the place of a name.
    pub(crate) fn is_in_place_of(&self, made: Range<u32>, name: &str) -> bool {
        self.in_place_of(made, name).is_some()
    }

    /// Lets the name in it, which is in the made code at `place`, be what somebody wrote.
    pub(crate) fn keep_name(&mut self, made: Range<u32>, name: &str, place: Range<u32>) {
        if let Some(index) = self.in_place_of(made, name) {
            let segment = &mut self.segments[index];
            (segment.made, segment.is_same) = (place, true);
        }
    }

    /// Whether somebody wrote another name than the one that the mapper made of it. Then this is not a
    /// property that somebody passes, but something that the framework does in its own way, such as an
    /// event. `on-save` for `onSave` is the same name.
    pub fn is_renamed(&self, name: Node<'_>) -> bool {
        let simple = |text: &str| -> String {
            let letters = text.chars().filter(|each| each.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        let mut replaced = self
            .segments_in(name.range())
            .filter(|segment| !segment.is_same);
        replaced.any(|Segment { made, written, .. }| {
            let written = self.text.slice(written.start, written.end);
            *made == name.range() && simple(written) != simple(name.text())
        })
    }

    /// Whether somebody wrote any of this, besides white space. `text` is the made code.
    pub fn has_written(&self, text: &Text, made: Range<u32>) -> bool {
        self.parts(made)
            .any(|(part, _)| !text.slice(part.start, part.end).trim().is_empty())
    }

    /// Whether somebody wrote what makes a node what it is: the part that is not
    /// inside of its children, such as `as` in `value as Type`. A mapper can put
    /// what somebody wrote into a statement of its own, and that is nobody's mistake.
    pub fn is_written(&self, node: Node<'_>) -> bool {
        let text = &node.file.text;
        // `(count)` that stands for what the mapper put around the name.
        if node.is(SyntaxKind::ParenthesizedExpression) && node.expression().is_wrapped_name() {
            return true;
        }
        let mut at = node.start();
        let mut only_child = None;
        for (index, child) in node.children().enumerate() {
            if at < child.start() && self.has_written(text, at..child.start()) {
                return true;
            }
            // The `===` in `a === b` is what makes it a comparison.
            let is_word = !child.kind().is_expression() && child.children().next().is_none();
            if is_word && !child.is(SyntaxKind::Identifier) && self.has_written(text, child.range())
            {
                return true;
            }
            at = at.max(child.end());
            only_child = (index == 0).then_some(child);
        }
        // A parameter can be nothing but its name.
        if let Some(child) = only_child.filter(|child| child.range() == node.range()) {
            return self.is_written(child);
        }
        at < node.end() && self.has_written(text, at..node.end())
    }

    /// Where somebody wrote this. `None` for code that the mapper added.
    pub fn place(&self, made: Range<u32>) -> Option<Range<u32>> {
        let mut places = self.places(made);
        let first = places.next()?;
        // What follows can come from anywhere.
        let end = places.last().map_or(first.end, |last| last.end);
        Some(first.start..if end > first.start { end } else { first.end })
    }

    /// Where the made code has this. The first place, if there are several.
    pub(crate) fn made(&self, written: Range<u32>) -> Option<Range<u32>> {
        self.segments.iter().find_map(|segment| {
            if !segment.is_same {
                return (segment.written == written).then(|| segment.made.clone());
            }
            let is_inside =
                segment.written.start <= written.start && written.end <= segment.written.end;
            let start = segment.made.start + written.start.checked_sub(segment.written.start)?;
            is_inside.then(|| start..start + (written.end - written.start))
        })
    }

    /// What somebody wrote for this, if the mapper did not put it together from different places. Then it is the
    /// longest part of it that is in one place.
    pub(crate) fn code(&self, made: Range<u32>) -> Option<&str> {
        let mut found: Vec<Range<u32>> = vec![];
        for place in self.places(made) {
            match found.last_mut() {
                Some(last)
                    if place.start >= last.start
                        && (place.start <= last.end
                            || self.text.slice(last.end, place.start).trim().is_empty()) =>
                {
                    last.end = last.end.max(place.end);
                }
                _ => found.push(place),
            }
        }
        let longest = found.into_iter().rev().max_by_key(|place| place.len())?;
        Some(self.text.slice(longest.start, longest.end))
    }

    fn places(&self, made: Range<u32>) -> impl Iterator<Item = Range<u32>> {
        let made = made.start..made.end.max(made.start + 1);
        let segments = self.segments_in(made.clone());
        segments.map(move |segment| {
            if !segment.is_same {
                return segment.written.clone();
            }
            let from = made.start.max(segment.made.start) - segment.made.start;
            let to = made.end.min(segment.made.end) - segment.made.start;
            segment.written.start + from..segment.written.start + to
        })
    }

    /// The line and column of a position in the file, both from 1.
    pub fn line_and_column(&self, position: u32) -> (usize, usize) {
        let starts = self.line_starts.get_or_init(|| self.text.line_starts());
        let line = starts.partition_point(|&start| start <= position);
        (line, (position - starts[line - 1]) as usize + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `<p>{{ a }}</p>` as `const x = f(a);`, with `f(` in the place of `{{`.
    fn written() -> Written {
        let text = Text::new(b"<p>\n{{ a }}</p>");
        let segments = [vec![10, 2, 4, 2, 1], vec![12, 1, 7, 1, 0, 9]];
        Written::new(
            text,
            "@scope/mapper@1.0.0-alpha.1",
            "a.x.ts".into(),
            &segments,
        )
        .expect("the segments are right")
    }

    #[test]
    fn finds_places() {
        let written = written();
        assert_eq!(written.place(12..13), Some(7..8));
        assert_eq!(written.place(12..12), Some(7..8));
        assert_eq!(written.place(11..14), Some(4..8));
        assert_eq!(written.place(0..10), None);
        assert_eq!(written.place(13..15), None);
        assert_eq!(written.line_and_column(7), (2, 4));
        assert_eq!(written.made(7..8), Some(12..13));
        assert_eq!(written.made(4..6), Some(10..12));
        assert_eq!(written.made(0..3), None);
    }

    #[test]
    fn knows_what_was_written() {
        let (written, made) = (written(), Text::new(b"const x = f(a);"));
        assert!(written.has_written(&made, 0..15));
        assert!(!written.has_written(&made, 0..12));
        assert_eq!(written.parts(0..15).collect::<Vec<_>>(), [(12..13, 7..8)]);
    }

    #[test]
    fn gives_code_from_one_place() {
        // `[a][b, c]` from `b, c <a>`
        let text = Text::new(b"b, c <a>");
        let segments = [
            vec![1, 1, 6, 1, 0],
            vec![4, 1, 0, 1, 0],
            vec![5, 3, 1, 3, 0],
        ];
        let written = Written::new(text, "a", String::new(), &segments);
        let written = written.expect("the segments are right");
        assert_eq!(written.code(0..9), Some("b, c"));
        assert_eq!(written.code(0..3), Some("a"));
        assert_eq!(written.code(2..4), None);
    }

    #[test]
    fn keeps_the_name_in_what_the_mapper_wrote() {
        let text = Text::new(b"{{ count }}");
        let mut written = Written::new(text, "a", String::new(), &[vec![4, 11, 3, 5, 1]])
            .expect("the segments are right");
        // `f = count.value;`
        assert!(written.is_in_place_of(4..15, "count"));
        assert!(!written.is_in_place_of(4..15, "value"));
        assert!(!written.is_in_place_of(4..9, "count"));
        written.keep_name(4..15, "count", 4..9);
        let made = Text::new(b"f = count.value;");
        assert!(written.has_written(&made, 4..9));
        assert!(!written.has_written(&made, 9..15));
        assert_eq!(written.place(4..9), Some(3..8));
    }

    #[test]
    fn reads_the_name_of_the_mapper() {
        assert_eq!(written().mapper, "@scope/mapper");
        let name = |mapper| {
            let written = Written::new(Text::new(b""), mapper, String::new(), &[]);
            written.expect("there is nothing wrong").mapper
        };
        assert_eq!(name("mapper@1.0.0"), "mapper");
        assert_eq!(name("@scope/mapper"), "@scope/mapper");
    }

    #[test]
    fn fails_on_another_format() {
        assert!(Written::new(Text::new(b""), "a", String::new(), &[vec![1, 2]]).is_err());
    }
}
