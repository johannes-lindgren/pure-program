//! What tags ask of the functions that are passed for a parameter.

use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K, type_flags};

use super::{own_parameters, parameters_of};
use crate::callees::ParameterKey;
use crate::context::Context;
use crate::effect_list::{Requirement, Tag, covers};
use crate::syntax::{arguments_of, find_ancestor, is_within};

/// An argument that must be a function with this tag.
pub struct RequiredTag<'a> {
    pub requirement: Requirement,
    /// It must be a promise that is never rejected, instead of a function.
    pub is_promise: bool,
    /// After `...list`, it is not clear what the argument is.
    pub is_clear: bool,
    pub argument: Node<'a>,
}

fn asks_for_no_throw(tag: &Requirement) -> bool {
    covers(
        std::slice::from_ref(tag),
        &Requirement::of(Tag::NoThrow),
        false,
    )
}

pub(super) fn outer_function(node: Node) -> Option<Node> {
    find_ancestor(node.parent()?, |node| node.kind().is_function_like())
}

impl<'a> Context<'a> {
    /// The tags on a parameter, if each caller has to show them about what it passes. The rule does not look at the calls inside of a package.
    pub fn tags_of(self, parameter: Node<'a>) -> Rc<[Requirement]> {
        let file = parameter.file;
        let is_own = || {
            !file.file_name.contains("/node_modules/")
                && self
                    .program
                    .file(&file.file_name)
                    .is_some_and(|own| std::ptr::eq(own, file))
        };
        if !self.has_tags(file) || !is_own() || self.is_changed(parameter) {
            return [].into();
        }
        self.context_of(file).parameter_tags(parameter)
    }

    /// Whether what is passed for a parameter does what a tag asks for. With `is_called`, that is the tag of a function that calls it.
    pub fn is_tagged(self, parameter: Node<'a>, required: &Requirement, is_called: bool) -> bool {
        covers(&self.tags_of(parameter), required, is_called)
    }

    pub fn tags_required_by(self, call: Node<'a>) -> Vec<RequiredTag<'a>> {
        let mut found = vec![];
        if !self.uses_tags() {
            return found;
        }
        let Some(declaration) = self.program.resolved_signature(call).declaration() else {
            return found;
        };
        let arguments = arguments_of(call);
        let spread = arguments.iter().position(|each| each.is(K::SpreadElement));
        let offset = usize::from(call.is(K::TaggedTemplateExpression));
        for (index, parameter) in own_parameters(declaration).enumerate() {
            let tags = self.parameter_tags(parameter);
            // A tag gets the text first.
            let is_text = index < offset && parameter.dot_dot_dot_token().is_none();
            if tags.is_empty() || is_text {
                continue;
            }
            let position = index.saturating_sub(offset);
            let passed = match spread {
                Some(spread) if spread <= position => &arguments[spread..=spread],
                _ => {
                    let rest = arguments.get(position..).unwrap_or_default();
                    let is_rest = parameter.dot_dot_dot_token().is_some();
                    &rest[..if is_rest {
                        rest.len()
                    } else {
                        rest.len().min(1)
                    }]
                }
            };
            let is_promise_taken = self.takes_promise(parameter);
            for &argument in passed {
                found.extend(self.required_for(argument, &tags, is_promise_taken));
            }
        }
        found
    }

    fn required_for(
        self,
        argument: Node<'a>,
        tags: &[Requirement],
        is_promise_taken: bool,
    ) -> Vec<RequiredTag<'a>> {
        let is_clear = !argument.is(K::SpreadElement);
        let is_function = is_clear && self.is_function_type(self.type_at(argument));
        let is_promise = is_clear && is_promise_taken && !is_function;
        let required = |requirement: &Requirement| RequiredTag {
            requirement: requirement.clone(),
            is_promise,
            is_clear,
            argument,
        };
        if is_promise {
            // More than one tag can ask for the same about a promise.
            let first = tags.iter().find(|&tag| asks_for_no_throw(tag));
            return first.into_iter().map(required).collect();
        }
        // `undefined` for a callback that can be left out.
        let is_other = is_clear
            && !is_function
            && !self.type_at(argument).has_flags(type_flags::ANY)
            && !self.is_class(argument);
        if is_other {
            return vec![];
        }
        tags.iter().map(required).collect()
    }

    pub fn tags_lost_at(self, expression: Node<'a>) -> Vec<Requirement> {
        if !self.uses_tags() {
            return vec![];
        }
        let r#type = self.type_at(expression);
        if !self.is_function_type(r#type) {
            return vec![];
        }
        let mut tagged = parameters_of(r#type);
        tagged.retain(|&(parameter, _)| !self.parameter_tags(parameter).is_empty());
        if tagged.is_empty() {
            return vec![];
        }
        // `f.call(null, x)` does not call the declaration of `f`.
        let parent = expression.outer();
        let is_indirect = parent.is(K::PropertyAccessExpression)
            && parent.expression() == expression
            && parent
                .name()
                .is_some_and(|name| matches!(name.text(), "call" | "apply" | "bind"));
        if is_indirect {
            return tagged
                .into_iter()
                .flat_map(|(parameter, _)| self.parameter_tags(parameter).to_vec())
                .collect();
        }
        let expected = self
            .program
            .contextual_type(expression)
            .map(|r#type| r#type.non_nullable())
            .filter(|&r#type| self.is_function_type(r#type));
        let Some(expected) = expected.map(parameters_of) else {
            return vec![];
        };
        let mut lost = vec![];
        for (parameter, index) in tagged {
            let others: Vec<_> = expected
                .iter()
                .filter(|&&(_, position)| position == index)
                .map(|&(other, _)| self.parameter_tags(other))
                .collect();
            // Without that parameter, nothing is passed for it.
            if others.is_empty() {
                continue;
            }
            let is_lost =
                |required: &&Requirement| !others.iter().all(|tags| covers(tags, required, false));
            lost.extend(
                self.parameter_tags(parameter)
                    .iter()
                    .filter(is_lost)
                    .cloned(),
            );
        }
        lost
    }

    /// A function that was passed to a function around this one, and that this one
    /// calls. No caller of this function reports what that does. This is not about
    /// `node` if it is `arrayOf(isText)`: outside of `arrayOf`, what was passed is known.
    pub fn outer_callback_in(
        self,
        declaration: Node<'a>,
        required: &Requirement,
        node: Node<'a>,
    ) -> Option<Node<'a>> {
        declaration.body()?;
        let own = self.context_of(declaration.file);
        std::iter::successors(outer_function(declaration), |&outer| outer_function(outer))
            .filter(|&outer| is_within(node, outer))
            .flat_map(|outer| outer.parameters().iter())
            .find(|&parameter| {
                !self.is_tagged(parameter, required, true)
                    && own.calls(declaration, ParameterKey::of(parameter, false))
            })
    }

    /// A function that is passed to this one, that this one calls, and that may do more according to its own tag.
    pub fn callback_beyond(
        self,
        declaration: Node<'a>,
        required: &Requirement,
    ) -> Option<Node<'a>> {
        declaration.body()?;
        let own = self.context_of(declaration.file);
        declaration.parameters().iter().find(|&parameter| {
            self.tags_of(parameter).iter().any(|tag| tag.list.is_some())
                && !self.is_tagged(parameter, required, true)
                && [false, true]
                    .into_iter()
                    .any(|is_inside| own.calls(declaration, ParameterKey::of(parameter, is_inside)))
        })
    }
}
