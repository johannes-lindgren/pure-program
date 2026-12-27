//! Use of what its author marked with `@deprecated`.

use pure_typescript::{Diagnostic, SyntaxKind as K, Visit};

use crate::Errors;
use crate::check::Check;

const NAME: &str = "no-deprecated";

/// The first paragraph after `@deprecated`, in one line and without code blocks.
fn reason_in(tag: &str) -> Option<String> {
    let text = tag.trim().strip_prefix("@deprecated")?;
    let text = text.trim_end_matches("*/");
    let lines = text
        .lines()
        .map(|line| line.trim().trim_start_matches('*').trim());
    let words: Vec<&str> = lines
        .skip_while(|line| line.is_empty())
        .take_while(|line| !line.is_empty() && !line.starts_with("```"))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

impl<'a> Check<'_, 'a> {
    /// TypeScript finds these itself, but only shows them in editors.
    pub fn deprecated(&self) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let found = self.types.program.deprecated_uses(self.file);
        if found.is_empty() {
            return;
        }
        // The import only names what the code uses, which has an error of its own.
        let imports: Vec<_> = self
            .file
            .root()
            .statements()
            .iter()
            .filter(|statement| statement.is(K::ImportDeclaration))
            .map(|statement| statement.range())
            .collect();
        let mut last = None;
        for used in found {
            let place = (used.pos, used.end);
            let is_import = imports
                .iter()
                .any(|import| import.start <= used.pos && used.end <= import.end);
            if is_import || last == Some(place) {
                continue;
            }
            last = Some(place);
            let name = self.file.text.slice(used.pos, used.end);
            let message = match self.reason(&used) {
                Some(reason) => format!("`{name}` is deprecated: {reason}"),
                None => format!("`{name}` is deprecated."),
            };
            self.report_range(NAME, used.pos, used.end, message);
        }
    }

    fn reason(&self, used: &Diagnostic) -> Option<String> {
        let Some(tag) = used.related_information.first() else {
            return self.reason_of_variable(used);
        };
        let file = self.types.program.file(tag.file_name.as_deref()?)?;
        let written = file.written.as_ref();
        let text = written.map_or(&file.text, |written| &written.text);
        reason_in(text.slice(tag.pos, tag.end))
    }

    /// TypeScript does not say where the tag of a variable is, because that is in front of the whole statement.
    fn reason_of_variable(&self, used: &Diagnostic) -> Option<String> {
        let mut name = None;
        self.file.root().visit(&mut |node| {
            if node.is(K::Identifier) && node.start() == used.pos {
                name = Some(node);
            }
            if name.is_none() && node.start() <= used.pos && used.pos < node.end() {
                Visit::Continue
            } else {
                Visit::Skip
            }
        });
        let symbol = self.types.program.symbol_at(name?)?;
        let symbol = if symbol.is_alias() {
            symbol.aliased()
        } else {
            symbol
        };
        let statement = symbol
            .declarations()
            .first()?
            .ancestors()
            .find(|node| node.is(K::VariableStatement))?;
        let (_, comment) = statement.comments_before().pop()?;
        let tag = &comment[comment.find("@deprecated")?..];
        let end = tag[1..].find("* @").map_or(tag.len(), |end| end + 1);
        reason_in(&tag[..end])
    }
}
