//! Which parameter gets which argument, also with `arguments` and `call` or `apply`.

use pure_typescript::{Memory, Node, SyntaxKind as K, Visit};

use super::{FunctionTarget, is_arguments_element};
use crate::context::Context;
use crate::syntax::{arguments_of, callee_of, is_indirect, unwrap};

#[derive(Default)]
pub struct ArgumentsMemory<'a> {
    uses_arguments: Memory<Node<'a>, bool>,
    uses_one: Memory<Node<'a>, bool>,
}

/// Whether some node in a function passes a test, without the functions inside that have `arguments` of their own.
fn has_in_function<'a>(declaration: Node<'a>, test: impl Fn(Node<'a>) -> bool) -> bool {
    let mut is_found = false;
    declaration.visit(&mut |node| {
        if is_found
            || (node != declaration && node.kind().is_function_like() && !node.is(K::ArrowFunction))
        {
            return Visit::Skip;
        }
        is_found = test(node);
        Visit::Continue
    });
    is_found
}

impl<'a> Context<'a> {
    /// Whether a function uses `arguments`, for more than its length.
    pub fn uses_arguments(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.callees.arguments.uses_arguments;
        known.get(declaration, || {
            let is_use = |node: Node<'a>| {
                if !node.is(K::Identifier) || node.text() != "arguments" {
                    return false;
                }
                let parent = node.outer();
                !(parent.is(K::PropertyAccessExpression)
                    && parent
                        .name()
                        .is_some_and(|name| name.text() == "length" || name == node))
            };
            !declaration.is(K::ArrowFunction) && has_in_function(declaration, is_use)
        })
    }

    /// Whether a function has `arguments[index]` and does more with that than to return it or pass it on.
    pub fn uses_one_of_arguments(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.callees.arguments.uses_one;
        known.get(declaration, || {
            let is_use = |node: Node<'a>| {
                node.is(K::ElementAccessExpression)
                    && is_arguments_element(node)
                    && !self.is_only_passed_on(node)
            };
            !declaration.is(K::ArrowFunction) && has_in_function(declaration, is_use)
        })
    }

    /// Whether there is no parameter for an argument, but the function can pass it on
    /// with `body.apply(this, arguments)`. For anything else that it does with an
    /// argument from there, it is not known which function that is.
    pub fn is_only_in_arguments(
        self,
        target: &FunctionTarget<'a>,
        call: Node<'a>,
        index: usize,
    ) -> bool {
        self.uses_arguments(target.declaration)
            && (target.is_bound
                || is_indirect(call)
                || self
                    .parameters_for(target.declaration, call, index)
                    .is_empty())
    }

    /// The parameters that an argument can be passed for.
    pub fn parameters_for(
        self,
        declaration: Node<'a>,
        call: Node<'a>,
        index: usize,
    ) -> Vec<Node<'a>> {
        let arguments = arguments_of(call);
        let parameters = declaration.parameters().iter().enumerate();
        if is_indirect(call) {
            return parameters
                .filter(|&(position, _)| {
                    passed_at(call, position).is_none_or(|passed| {
                        arguments
                            .get(index)
                            .is_some_and(|each| passed.contains(each))
                    })
                })
                .map(|(_, parameter)| parameter)
                .collect();
        }
        // A tag gets the text first.
        let place = index + usize::from(call.is(K::TaggedTemplateExpression));
        let is_spread = arguments
            .iter()
            .take(index + 1)
            .any(|each| each.is(K::SpreadElement));
        parameters
            .filter(|&(position, parameter)| {
                position == place
                    || (position < place && parameter.dot_dot_dot_token().is_some())
                    || (is_spread && position >= place)
            })
            .map(|(_, parameter)| parameter)
            .collect()
    }

    /// The one function that is called, if it is known and was not created by another function.
    pub fn direct_callee(self, call: Node<'a>) -> Option<Node<'a>> {
        let callee = self.evaluate_callee(call, None);
        match &*callee.targets {
            [target] if callee.captured.is_empty() => target.declaration(),
            _ => None,
        }
    }
}

/// What a call can pass for a parameter of a function. For `f.call(object, a, b)`,
/// the first one gets `a`. It is `object` if someone gave a method the name `call`,
/// and `b` if `f` is the `call` of another function, so this gives all of those.
pub fn passed_at(call: Node, index: usize) -> Option<Vec<Node>> {
    let mut arguments = arguments_of(call);
    let has_spread = |arguments: &[Node]| arguments.iter().any(|each| each.is(K::SpreadElement));
    if is_indirect(call) {
        let method = unwrap(callee_of(call)).name()?;
        if method.text() != "call" || has_spread(&arguments) {
            return None;
        }
        return Some(arguments.split_off(index.min(arguments.len())));
    }
    // A tag gets the text first.
    let place = if call.is(K::TaggedTemplateExpression) {
        index.checked_sub(1)
    } else {
        Some(index)
    };
    let Some(place) = place else {
        return Some(vec![]);
    };
    arguments.truncate(place + 1);
    if has_spread(&arguments) {
        return None;
    }
    Some(arguments.split_off(place.min(arguments.len())))
}
