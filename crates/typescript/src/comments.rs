//! Finds comments. TypeScript does not keep them, only the text around the nodes.

use std::sync::OnceLock;

use crate::ast::{File, Visit};
use crate::generated::SyntaxKind as K;

/// A comment, with its place in the file as TypeScript counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comment<'a> {
    pub start: u32,
    pub end: u32,
    pub text: &'a str,
}

/// Text in which `//` is no comment.
fn is_text(kind: K) -> bool {
    matches!(
        kind,
        K::StringLiteral
            | K::NoSubstitutionTemplateLiteral
            | K::TemplateHead
            | K::TemplateMiddle
            | K::TemplateTail
            | K::RegularExpressionLiteral
            | K::JsxText
    )
}

/// Where the next comment is, in bytes.
fn next_comment(text: &str, from: usize) -> Option<(usize, usize)> {
    let mut from = from;
    loop {
        let start = from + text[from..].find('/')?;
        let rest = &text[start..];
        if rest.starts_with("//") {
            let line_break = ['\n', '\r', '\u{2028}', '\u{2029}'];
            let length = rest.find(line_break).unwrap_or(rest.len());
            return Some((start, start + length));
        }
        if let Some(length) = rest
            .strip_prefix("/*")
            .and_then(|content| content.find("*/"))
        {
            return Some((start, start + length + 4));
        }
        from = start + 1;
    }
}

/// The places of all comments in a file, in bytes and as TypeScript counts.
#[derive(Default)]
pub(crate) struct Comments(OnceLock<Vec<[u32; 4]>>);

impl File {
    /// All comments, in the order of the file.
    pub fn comments(&self) -> impl Iterator<Item = Comment<'_>> {
        let found = self.comments.0.get_or_init(|| self.find_comments());
        found.iter().map(|&[start, end, first, last]| Comment {
            start,
            end,
            text: &self.text.as_str()[first as usize..last as usize],
        })
    }

    fn find_comments(&self) -> Vec<[u32; 4]> {
        let text = self.text.as_str();
        if next_comment(text, 0).is_none() {
            return vec![];
        }
        let mut texts = vec![];
        self.root().visit(&mut |node| {
            if !is_text(node.kind()) {
                return Visit::Continue;
            }
            // White space belongs to the text of JSX, so there are no comments before it.
            let is_jsx = node.is(K::JsxText);
            let start = if is_jsx { node.pos() } else { node.start() };
            texts.push((self.text.byte(start), self.text.byte(node.end())));
            Visit::Skip
        });
        texts.push((text.len(), text.len()));

        let mut found = vec![];
        let mut position = 0;
        for (start, end) in texts {
            // An address in a comment can look like a text, but not the other way around.
            while position < start {
                let Some((first, last)) =
                    next_comment(text, position).filter(|&(first, _)| first < start)
                else {
                    break;
                };
                let places = [self.text.position(first), self.text.position(last)];
                found.push([places[0], places[1], first as u32, last as u32]);
                position = last;
            }
            position = position.max(end);
        }
        found
    }
}
