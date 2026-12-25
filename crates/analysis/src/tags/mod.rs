//! Tags in comments, such as `@pure`, that ask to check a function. A tag never
//! makes the checker believe something: on a function, the function is checked,
//! and on a parameter, what is passed for it.

mod changes;
mod origins;
mod parts;
mod required;

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::LazyLock;

use pure_typescript::{File, Memory, Node, SyntaxKind as K, Type, Visit, type_flags};
use regex::Regex;
use rustc_hash::FxHashSet;

pub use changes::ArgumentChange;
pub use origins::is_this_of;
pub use required::RequiredTag;

use crate::context::Context;
use crate::effect_list::{Requirement, Tag, WrittenList, parse_list, resolve_list};
use crate::errors::is_certainly_promise;
use crate::syntax::{is_class_like, is_function_literal};

/// A tag in a comment that starts with two asterisks.
pub struct Tagged<'a> {
    pub requirement: Requirement,
    /// Where the comment starts.
    pub comment: u32,
    /// What the comment stands before.
    pub before: Node<'a>,
    /// The function to check. `None` for the tag of a parameter, which is checked where the function is called.
    pub checked: Option<Node<'a>>,
}

#[derive(Default)]
pub struct TagMemory<'a> {
    files: Memory<Node<'a>, bool>,
    /// The tags on a parameter.
    parameters: Memory<Node<'a>, Rc<[Requirement]>>,
    keeps_all_parts: Memory<Node<'a>, bool>,
    uses_inherited: Memory<Node<'a>, bool>,
}

/// Whether any file of a program has tags. Without any, there is no need to look for the function of each call.
#[derive(Default)]
pub struct ProgramTags(OnceCell<bool>);

struct WrittenTag {
    tag: Tag,
    comment: u32,
    list: Option<WrittenList>,
}

impl WrittenTag {
    fn resolved(&self, parameters: &[Node]) -> Requirement {
        let names: Vec<_> = parameters
            .iter()
            .map(|parameter| parameter.name().filter(|name| name.is(K::Identifier)))
            .map(|name| name.map(|name| name.text()))
            .collect();
        Requirement {
            tag: self.tag,
            list: self
                .list
                .as_ref()
                .map(|list| Rc::new(resolve_list(list, &names))),
        }
    }
}

static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@(pure|noThrow|noMutation|noEffect|effects)(?-u:\b)").expect("it is valid")
});

/// `@name` that ends the line or that something follows after a space.
static WHOLE_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^@([0-9A-Za-z_-]+)(?:\s+|$)").expect("it is valid"));

/// The same with something right after it, such as a dot.
fn loose_tag(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('@')?;
    let is_part =
        |character: char| character.is_ascii_alphanumeric() || matches!(character, '_' | '-');
    let end = rest.find(|character| !is_part(character))?;
    Some(&rest[..end]).filter(|name| !name.is_empty() && !rest[end..].starts_with('/'))
}

/// Tags stand at the start of a line, and there can be more on one line:
/// `@noThrow @noMutation`. After `@effects`, the rest of the line is its list,
/// which goes on after a line that ends with a comma.
fn read_tags(comment: &str) -> Vec<(&str, Option<String>)> {
    let mut found: Vec<(&str, Option<String>)> = vec![];
    let mut is_list_open = false;
    for line in comment.split('\n') {
        let line = line
            .trim_start_matches(|character: char| character.is_whitespace() || character == '*')
            .trim_end();
        if is_list_open
            && !line.starts_with('@')
            && let Some((_, Some(list))) = found.last_mut()
        {
            *list = format!("{list} {line}").trim().to_owned();
            is_list_open = line.ends_with(',');
            continue;
        }
        is_list_open = false;
        let mut rest = line;
        loop {
            let Some(whole) = WHOLE_TAG.captures(rest) else {
                found.extend(loose_tag(rest).map(|name| {
                    let list = (name == "effects").then(|| rest[name.len() + 1..].to_owned());
                    is_list_open = list.as_ref().is_some_and(|list| list.ends_with(','));
                    (name, list)
                }));
                break;
            };
            let name = whole.get(1).expect("it has a name").as_str();
            rest = &rest[whole[0].len()..];
            if name == "effects" {
                found.push((name, Some(rest.to_owned())));
                is_list_open = rest.ends_with(',');
                break;
            }
            found.push((name, None));
        }
    }
    found
}

pub fn tag_names_in(comment: &str) -> Vec<&str> {
    read_tags(comment)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

fn tag_named(name: &str) -> Option<Tag> {
    [
        Tag::Pure,
        Tag::NoThrow,
        Tag::NoMutation,
        Tag::NoEffect,
        Tag::Effects,
    ]
    .into_iter()
    .find(|tag| tag.name() == name)
}

/// This reads the text, because the parser of TypeScript can be set to skip these comments.
fn tags_before(node: Node) -> Vec<WrittenTag> {
    let mut found = vec![];
    for (position, comment) in node.comments_before() {
        let Some(text) = comment.strip_prefix("/**") else {
            continue;
        };
        let text = text.strip_suffix("*/").unwrap_or(text);
        let mut first_list: Option<usize> = None;
        for (name, text) in read_tags(text) {
            let Some(tag) = tag_named(name) else {
                continue;
            };
            let list = text.map(|text| parse_list(&text));
            match (list, first_list) {
                (Some(other), Some(first)) => {
                    let written: &mut WrittenTag = &mut found[first];
                    if let Some(list) = &mut written.list
                        && list.mistake.is_none()
                    {
                        list.mistake = other.mistake.or_else(|| {
                            Some(
                                "Put all effects after one `@effects`, with commas in between."
                                    .to_owned(),
                            )
                        });
                    }
                }
                (list, _) => {
                    if list.is_some() {
                        first_list = Some(found.len());
                    }
                    found.push(WrittenTag {
                        tag,
                        comment: position,
                        list,
                    });
                }
            }
        }
    }
    found
}

fn value_at(node: Node) -> Option<Node> {
    if is_function_literal(node) {
        return Some(node);
    }
    match node.kind() {
        K::VariableStatement => {
            let declarations = node.declaration_list().declarations();
            declarations
                .first()
                .filter(|_| declarations.len() == 1)?
                .initializer()
        }
        K::PropertyAssignment | K::PropertyDeclaration => node.initializer(),
        K::ShorthandPropertyAssignment => node.name(),
        K::ExportAssignment => Some(node.expression()),
        // `exports.f = () => 1`
        K::ExpressionStatement => Some(node.expression())
            .filter(|assignment| {
                assignment.is(K::BinaryExpression) && assignment.operator() == K::EqualsToken
            })
            .map(|assignment| assignment.right()),
        _ => None,
    }
}

/// The parameters that get an argument, so not `this`.
fn own_parameters(declaration: Node) -> impl Iterator<Item = Node> {
    declaration
        .parameters()
        .iter()
        .filter(|parameter| parameter.is(K::Parameter) && !is_this(*parameter))
}

fn is_this(parameter: Node) -> bool {
    parameter
        .name()
        .is_some_and(|name| name.is(K::Identifier) && name.text() == "this")
}

/// The parameters of the functions of a type, with their positions.
fn parameters_of(r#type: Type) -> Vec<(Node, usize)> {
    r#type
        .members()
        .into_iter()
        .flat_map(|part| part.call_signatures())
        .filter_map(|signature| signature.declaration())
        .flat_map(|declaration| own_parameters(declaration).enumerate())
        .map(|(index, parameter)| (parameter, index))
        .collect()
}

impl<'a> Context<'a> {
    /// The parameters of a function or of what a callback gets, for the names in a list.
    fn parameters_for_list(self, node: Node<'a>) -> Vec<Node<'a>> {
        if node.kind().is_function_like() {
            return own_parameters(node).collect();
        }
        let mut found: indexmap::IndexMap<usize, Node<'a>> = indexmap::IndexMap::new();
        for (parameter, index) in parameters_of(self.passed_to(node).non_nullable()) {
            found.insert(index, parameter);
        }
        found.into_values().collect()
    }

    /// The function that a tag before this node is about.
    fn function_tagged_at(self, node: Node<'a>) -> Option<Node<'a>> {
        if matches!(
            node.kind(),
            K::FunctionDeclaration
                | K::MethodDeclaration
                | K::GetAccessor
                | K::SetAccessor
                | K::Constructor
        ) {
            if node.body().is_some() {
                return Some(node);
            }
            // The first of several overloads.
            let is_it = |other: &Node<'a>| other.kind() == node.kind() && other.body().is_some();
            return match node.name() {
                Some(name) => {
                    let declarations = self.symbol_at(name)?.declarations();
                    declarations.iter().copied().find(is_it)
                }
                None => node
                    .parent()
                    .filter(|&class| is_class_like(class))?
                    .members()
                    .iter()
                    .find(is_it),
            };
        }
        value_at(node).filter(|&value| self.is_function_type(self.type_at(value)))
    }

    /// The tags in a file that are at a place where they mean something.
    pub fn tagged_in(self, file: &'a File) -> Vec<Tagged<'a>> {
        let mut found = vec![];
        if !self.has_tags(file) {
            return found;
        }
        let mut seen: FxHashSet<u32> = FxHashSet::default();
        file.root().visit(&mut |node| {
            let kind = node.kind();
            let is_parameter = node.is(K::Parameter);
            let may_have = is_parameter
                || kind.is_statement()
                || kind.is_class_element()
                || kind.is_object_literal_element_like()
                || is_function_literal(node);
            if !may_have || !TAG.is_match(file.text.slice(node.pos(), node.start())) {
                return Visit::Continue;
            }
            let is_function = is_parameter && self.may_take_function(node);
            let is_callback = is_function || (is_parameter && self.takes_promise(node));
            let mut tags = tags_before(node);
            // The other tags say nothing about whether a promise can be rejected.
            tags.retain(|written| {
                !seen.contains(&written.comment)
                    && (!is_callback
                        || is_function
                        || !matches!(written.tag, Tag::NoMutation | Tag::NoEffect))
            });
            if tags.is_empty() {
                return Visit::Continue;
            }
            let checked = if is_callback {
                None
            } else {
                self.function_tagged_at(node)
            };
            if is_callback || checked.is_some() {
                let parameters = self.parameters_for_list(checked.unwrap_or(node));
                for written in &tags {
                    found.push(Tagged {
                        requirement: written.resolved(&parameters),
                        comment: written.comment,
                        before: node,
                        checked,
                    });
                }
                seen.extend(tags.iter().map(|written| written.comment));
            }
            Visit::Continue
        });
        found
    }

    fn may_take_function(self, parameter: Node<'a>) -> bool {
        let passed = self.passed_to(parameter);
        passed.has_flags(type_flags::ANY) || self.is_function_type(passed.apparent())
    }

    /// A tag on it asks for a promise that is never rejected.
    fn takes_promise(self, parameter: Node<'a>) -> bool {
        is_certainly_promise(self.passed_to(parameter))
    }

    /// The type of a value. For `...fs: Run[]`, it is that of each of them.
    fn passed_to(self, node: Node<'a>) -> Type<'a> {
        let r#type = self.type_at(node);
        if node.is(K::Parameter) && node.dot_dot_dot_token().is_some() {
            r#type.number_index_type().unwrap_or(r#type)
        } else {
            r#type
        }
    }

    fn has_tags(self, file: &'a File) -> bool {
        let known = &self.shared.tags.files;
        known.get(file.root(), || TAG.is_match(file.text.as_str()))
    }

    fn uses_tags(self) -> bool {
        *self.data().tags.0.get_or_init(|| {
            self.program
                .own_file_names()
                .any(|name| TAG.is_match(&self.program.text_of(name)))
        })
    }

    fn parameter_tags(self, parameter: Node<'a>) -> Rc<[Requirement]> {
        if !self.has_tags(parameter.file) {
            return [].into();
        }
        self.shared.tags.parameters.get(parameter, || {
            let written = tags_before(parameter);
            if written.is_empty() {
                return [].into();
            }
            let parameters = self.parameters_for_list(parameter);
            written
                .iter()
                .map(|tag| tag.resolved(&parameters))
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tags_from_comments() {
        assert_eq!(
            tag_names_in(" @noThrow @noMutation "),
            ["noThrow", "noMutation"]
        );
        assert_eq!(tag_names_in("\n * @pure.\n * a @pure"), ["pure"]);
        assert_eq!(tag_names_in("@pure/other"), [""; 0]);
        let tags = read_tags("@effects throws,\n * log\n * @pure");
        assert_eq!(
            tags,
            [("effects", Some("throws, log".to_owned())), ("pure", None)]
        );
    }
}
