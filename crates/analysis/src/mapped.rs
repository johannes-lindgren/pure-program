//! Files that TypeScript cannot read, such as those of a framework. A content mapper makes TypeScript from them.
//!
//! What a mapper does not tell is when the code runs. If nothing in the settings
//! says otherwise, all of it runs on import.

use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use pure_typescript::{File, Memory, Node, SyntaxKind as K, Written};
use regress::Regex;
use serde::{Deserialize, Deserializer};

use crate::context::Context;
use crate::modules::{ImportEffect, asset_effect};
use crate::syntax::{callee_of, is_call};

/// By the name of the package.
pub type ContentMappers = BTreeMap<String, ContentMapper>;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ContentMapper {
    /// Files that nothing else can read, such as `.vue`.
    pub extensions: Vec<String>,
    /// What this finds runs later, or the first group, if there is one.
    #[serde(deserialize_with = "expression")]
    pub not_on_import: Option<Regex>,
    /// Finds comments that only the mapper understands, and that turn off type errors.
    #[serde(deserialize_with = "expression")]
    pub hides_errors: Option<Regex>,
}

/// JSON has no regular expressions, so they come as their two parts.
fn expression<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Regex>, D::Error> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Expression {
        reg_exp: Parts,
    }
    #[derive(Deserialize)]
    struct Parts {
        source: String,
        flags: String,
    }
    let Some(Expression { reg_exp }) = Option::deserialize(value)? else {
        return Ok(None);
    };
    Regex::with_flags(&reg_exp.source, reg_exp.flags.as_str())
        .map(Some)
        .map_err(|error| {
            serde::de::Error::custom(format!("a regular expression cannot be used: {error}"))
        })
}

impl ContentMapper {
    /// The bytes of the code that runs later.
    fn later_in(&self, text: &str) -> Vec<Range<usize>> {
        let found = self.not_on_import.iter().flat_map(|expression| {
            let has_groups = |found: &regress::Match| !found.captures.is_empty();
            expression.find_iter(text).filter_map(move |found| {
                if has_groups(&found) {
                    found.group(1)
                } else {
                    Some(found.range())
                }
            })
        });
        found.collect()
    }
}

/// The bytes of the code that runs later, by the name of the file.
pub type MappedMemory = Memory<String, Rc<[Range<usize>]>>;

impl<'a> Context<'a> {
    /// Whether somebody wrote something in a statement of a module, or in a part of one, that is there when the module is imported.
    pub fn runs_on_import(self, code: Node<'a>) -> bool {
        let Some(written) = &code.file.written else {
            return true;
        };
        // Imports run first, wherever they are.
        if code.is(K::ImportDeclaration) {
            return true;
        }
        let later = self.later_in(code.file, written);
        // What the mapper added is not there when the program runs.
        let mut parts = written.parts(code.start()..code.end());
        parts.any(|(made, place)| {
            let text = code.file.text.slice(made.start, made.end);
            let start = written.text.byte(place.start) + (text.len() - text.trim_start().len());
            let end = start + text.trim().len();
            !text.trim().is_empty()
                && !later
                    .iter()
                    .any(|range| range.start <= start && end <= range.end)
        })
    }

    /// Where somebody wrote comments that turn off type errors, and that only the content mapper understands.
    pub fn comments_for_mapper(self, written: &Written) -> Vec<Range<u32>> {
        let mapper = self.settings().content_mappers.get(&written.mapper);
        let expression = mapper.and_then(|mapper| mapper.hides_errors.as_ref());
        let text = &written.text;
        let found = expression
            .into_iter()
            .flat_map(|expression| expression.find_iter(text.as_str()));
        found
            .map(|found| text.position(found.start())..text.position(found.end()))
            .collect()
    }

    fn later_in(self, file: &File, written: &Written) -> Rc<[Range<usize>]> {
        self.shared.mapped.get(file.file_name.clone(), || {
            let mapper = self.settings().content_mappers.get(&written.mapper);
            mapper.map_or_else(Rc::default, |mapper| {
                mapper.later_in(written.text.as_str()).into()
            })
        })
    }

    /// The code that a content mapper made from the file that an import leads to.
    pub fn find_mapped(self, specifier: Node<'a>) -> Option<&'a File> {
        // TypeScript finds all others without the extension too.
        if !has_other_extension(specifier.text()) {
            return None;
        }
        let found = self.program.resolved_module(specifier)?;
        let file = self.program.file(&found.resolved_file_name)?;
        file.written.is_some().then_some(file)
    }
}

impl<'a> Context<'a> {
    /// Whether an import leads to something that is neither code nor an asset, and the settings do not say what it does.
    pub fn is_unknown_import(self, specifier: Node<'a>) -> bool {
        asset_effect(specifier.text(), true) == ImportEffect::Unknown
            && self.find_written_import(specifier, None).is_none()
    }
}

/// Whether a content mapper added this, for TypeScript only. It is not there when the program runs.
pub fn is_added_by_mapper(node: Node) -> bool {
    let Some(written) = &node.file.written else {
        return false;
    };
    let has_written = |part: Node| written.has_written(&part.file.text, part.start()..part.end());
    let is_called_by_somebody = is_call(node) && has_written(callee_of(node));
    !is_called_by_somebody && !written.is_written(node)
}

/// Whether a path ends like that of a file that TypeScript cannot read by itself.
pub fn has_other_extension(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    let known = ["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs", "json"];
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty() && !extension.is_empty() && !known.contains(&extension)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(expression: &str, text: &str) -> Vec<String> {
        let value = serde_json::json!({ "notOnImport": { "regExp": { "source": expression, "flags": "m" } } });
        let mapper: ContentMapper = serde_json::from_value(value).expect("it can be read");
        let found = mapper.later_in(text).into_iter();
        found.map(|range| text[range].to_owned()).collect()
    }

    #[test]
    fn finds_what_runs_later() {
        assert_eq!(later("b+", "éabba"), ["bb"]);
        // Only the group counts, so others can be left out.
        assert_eq!(later("-(b)-|b", "b-b-b"), ["b"]);
        assert_eq!(later("-(?:b)", "a-b"), ["-b"]);
    }

    #[test]
    fn refuses_what_is_no_expression() {
        let read = |value| serde_json::from_value::<ContentMapper>(value);
        assert!(read(serde_json::json!({ "notOnImport": "b" })).is_err());
        let wrong =
            serde_json::json!({ "notOnImport": { "regExp": { "source": "(", "flags": "" } } });
        assert!(read(wrong).is_err());
    }

    #[test]
    fn knows_the_files_of_typescript() {
        for path in ["./a", "./a.ts", "../b/a.js", "..", ".", "@a/b", "./.x"] {
            assert!(!has_other_extension(path), "{path}");
        }
        for path in ["./a.vue", "@/a.vue", "../a.b.svelte"] {
            assert!(has_other_extension(path), "{path}");
        }
    }
}
