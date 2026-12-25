//! The file that somebody wrote, for code that a content mapper made from it.
//!
//! TypeScript cannot read a file such as `Button.vue`. A content mapper, which is a
//! package that the `tsconfig.json` names, gives it TypeScript instead, and says
//! which parts of that come from where. The rest was added by the mapper.

use std::cell::OnceCell;
use std::ops::Range;

use crate::ast::Node;
use crate::text::Text;

pub struct Written {
    pub text: Text,
    /// The package that made the code, without its version.
    pub mapper: String,
    /// What the file would be called if it had the made code, such as `Button.vue.ts`.
    pub made_name: String,
    /// In the order of the made code, and never two for the same part of it.
    segments: Vec<Segment>,
    line_starts: OnceCell<Vec<u32>>,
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
            line_starts: OnceCell::new(),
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
        let mut at = node.start();
        for child in node.children() {
            if at < child.start() && self.has_written(text, at..child.start()) {
                return true;
            }
            at = at.max(child.end());
        }
        at < node.end() && self.has_written(text, at..node.end())
    }

    /// Where somebody wrote this. `None` for code that the mapper added.
    pub fn place(&self, made: Range<u32>) -> Option<Range<u32>> {
        let made = made.start..made.end.max(made.start + 1);
        let place = |segment: &Segment| {
            if !segment.is_same {
                return segment.written.clone();
            }
            let from = made.start.max(segment.made.start) - segment.made.start;
            let to = made.end.min(segment.made.end) - segment.made.start;
            segment.written.start + from..segment.written.start + to
        };
        let mut places = self.segments_in(made.clone()).map(place);
        let first = places.next()?;
        // What follows can come from anywhere.
        let end = places.last().map_or(first.end, |last| last.end);
        Some(first.start..if end > first.start { end } else { first.end })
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
    }

    #[test]
    fn knows_what_was_written() {
        let (written, made) = (written(), Text::new(b"const x = f(a);"));
        assert!(written.has_written(&made, 0..15));
        assert!(!written.has_written(&made, 0..12));
        assert_eq!(written.parts(0..15).collect::<Vec<_>>(), [(12..13, 7..8)]);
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
