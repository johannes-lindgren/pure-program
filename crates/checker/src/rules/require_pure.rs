//! Functions with `@pure` or `@effects` must be what that says.

use pure_analysis::{Requirement, TAGS, Tag, distance, tag_names_in};
use pure_typescript::{Comment, Node, SyntaxKind as K};

use crate::purity::Doubt;
use crate::rule::{Checked, FileContext, Range, Rule};

pub struct RequirePure;

impl Rule for RequirePure {
    fn name(&self) -> &'static str {
        "require-pure"
    }

    fn check_file(&self, context: &FileContext) -> Checked {
        self.check_comments(context);
        Ok(())
    }

    fn check_node<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) -> Checked {
        if matches!(
            node.kind(),
            K::ArrowFunction
                | K::CallExpression
                | K::ElementAccessExpression
                | K::FunctionExpression
                | K::Identifier
                | K::PropertyAccessExpression
        ) {
            self.check_value(node, context);
        }
        if matches!(
            node.kind(),
            K::CallExpression | K::NewExpression | K::TaggedTemplateExpression
        ) {
            self.check_call(node, context);
        }
        Ok(())
    }
}

/// How sure it is that something is wrong, to go before "it".
fn doubt_words(doubt: &Doubt) -> &'static str {
    if doubt.is_certain() {
        ""
    } else {
        "that cannot be determined: "
    }
}

impl RequirePure {
    fn check_value<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) {
        if is_property_name(node) || is_callee(node) || is_html_tag(node) {
            return;
        }
        for required in context.purity.tags_lost_at(node) {
            let label = required.label();
            context.report(self, node, format!("This function needs a `@{label}` function, but nothing checks what it gets here. Call it directly, or add the tag to the type that is expected."));
        }
    }

    fn check_tag<'a>(&self, node: Node<'a>, required: &Requirement, context: &FileContext<'_, 'a>) {
        if let Some(doubt) = context.purity.tag_problem(node, required) {
            let (label, words) = (required.label(), doubt_words(&doubt));
            context.report_doubt(self, node, &doubt, None, |reason| {
                format!("This function must be `@{label}`, but {words}it {reason}.")
            });
        }
    }

    fn check_promise<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) {
        if let Some(doubt) = context.purity.promise_problem(node) {
            let words = doubt_words(&doubt);
            context.report_doubt(self, node, &doubt, None, |reason| {
                format!("This must be a promise that is never rejected, but {words}it {reason}.")
            });
        }
    }

    fn check_call<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) {
        for required in context.purity.tags_required_by(node) {
            if required.is_promise {
                self.check_promise(required.argument, context);
            } else if required.is_clear {
                self.check_tag(required.argument, &required.requirement, context);
            } else {
                let label = required.requirement.label();
                context.report(self, required.argument, format!("This must be a `@{label}` function, but that cannot be determined for a list of arguments."));
            }
        }
    }

    fn check_comments(&self, context: &FileContext) {
        if !context.file.text.as_str().contains('@') {
            return;
        }
        let written: Vec<_> = context
            .file
            .comments()
            .flat_map(|comment| {
                let names = tag_names_in(content_of(comment.text));
                names.into_iter().map(move |name| (comment, name))
            })
            .collect();
        if written.is_empty() {
            return;
        }
        let tags = context.purity.tags(context.file);
        for (tagged, mistake) in &tags {
            let place = written
                .iter()
                .find(|(comment, _)| comment.start == tagged.comment);
            if let (Some(mistake), Some((comment, _))) = (mistake, place) {
                context.report(self, range_of(comment), mistake.clone());
            } else if let Some(checked) = tagged.checked {
                self.check_tag(checked, &tagged.requirement, context);
            }
        }
        for (comment, name) in &written {
            let Some(tag) = similar_tag(name) else {
                continue;
            };
            let is_used = || {
                tags.iter().any(|(tagged, _)| {
                    tagged.comment == comment.start && tagged.requirement.tag == tag
                })
            };
            let tag_name = tag.name();
            if tag_name != *name {
                let message = format!("There is no tag `@{name}`. Did you mean `@{tag_name}`?");
                context.report(self, range_of(comment), message);
            } else if !is_used() {
                context.report(self, range_of(comment), format!("`@{tag_name}` does nothing here. Put it in a `/** */` comment right before a function that has code, or before a parameter that takes a function. The parameter can also take a promise."));
            }
        }
    }
}

fn range_of(comment: &Comment) -> Range {
    Range {
        start: comment.start,
        end: comment.end,
    }
}

fn content_of(comment: &str) -> &str {
    let content = &comment[2..];
    if comment.starts_with("//") {
        content
    } else {
        content.strip_suffix("*/").unwrap_or(content)
    }
}

fn is_property_name(node: Node) -> bool {
    node.parent()
        .is_some_and(|parent| parent.is(K::PropertyAssignment) && parent.name() == Some(node))
}

/// The `div` of `<div>`. It is not a variable, and TypeScript would look for one with a similar name.
fn is_html_tag(node: Node) -> bool {
    node.is(K::Identifier)
        && node
            .text()
            .starts_with(|letter: char| letter.is_ascii_lowercase())
        && node.parent().is_some_and(|parent| {
            matches!(
                parent.kind(),
                K::JsxOpeningElement | K::JsxSelfClosingElement | K::JsxClosingElement
            ) && parent.tag_name() == node
        })
}

fn is_callee(node: Node) -> bool {
    node.parent().is_some_and(|parent| {
        matches!(parent.kind(), K::CallExpression | K::NewExpression) && parent.expression() == node
    })
}

/// Tags of other tools that look like ours.
const OTHERS: [&str; 1] = ["pre"];

/// Names that suggest themselves for `@pure`, without the capital letters.
const FOR_PURE: [&str; 2] = ["noeffect", "noeffects"];

/// The same for `@effects`, whose list leaves out what a function may not do.
const FOR_EFFECTS: [&str; 6] = [
    "nothrow",
    "nothrows",
    "nomutation",
    "nomutations",
    "nomutate",
    "nomutates",
];

/// The tag that was meant. `None` if this is about something else, such as `@param`.
fn similar_tag(name: &str) -> Option<Tag> {
    if OTHERS.contains(&name) {
        return None;
    }
    let exact = TAGS.into_iter().find(|tag| tag.name() == name);
    exact.or_else(|| {
        let simple = name.to_lowercase().replace(['-', '_'], "");
        if FOR_PURE.contains(&simple.as_str()) {
            return Some(Tag::Pure);
        }
        if FOR_EFFECTS.contains(&simple.as_str()) {
            return Some(Tag::Effects);
        }
        let distance_to = |tag: &Tag| distance(&simple, &tag.name().to_lowercase());
        let closest = TAGS.into_iter().min_by_key(distance_to)?;
        (distance_to(&closest) <= closest.name().len() / 3).then_some(closest)
    })
}
