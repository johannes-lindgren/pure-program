//! What happens when a promise is rejected.

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use super::callbacks::{is_read, mentions_arguments, real_parameters};
use super::{ErrorUnit, Use, initializer_of, is_generator, is_passed_to, user_of};
use crate::callees::Target;
use crate::context::Context;
use crate::effect_list::{Requirement, Tag, covers};
use crate::syntax::{
    arguments_of, find_ancestor, is_async, is_call, is_indirect, is_property_or_element, is_within,
    unwrap,
};

pub fn may_be_promise(r#type: Type) -> bool {
    if r#type.is_union() {
        return r#type.types().iter().any(|&part| may_be_promise(part));
    }
    // The type of `crypto.randomUUID()` has parts to fill in, but it is a text.
    if r#type.has_flags(type_flags::STRING_LIKE) {
        return false;
    }
    if r#type.has_flags(type_flags::INSTANTIABLE) {
        return r#type.constraint().is_none_or(|constraint| {
            constraint.has_flags(type_flags::UNKNOWN) || may_be_promise(constraint)
        });
    }
    r#type.has_flags(type_flags::OBJECT | type_flags::INTERSECTION)
        && r#type.property("then").is_some()
}

/// Not for a type that only could be one, such as that of `value` in `<T>(value: T) => value`.
pub fn is_certainly_promise(r#type: Type) -> bool {
    if r#type.is_union() {
        return r#type
            .types()
            .iter()
            .any(|&part| is_certainly_promise(part));
    }
    !r#type.has_flags(type_flags::INSTANTIABLE) && may_be_promise(r#type)
}

fn holds_promises(r#type: Type) -> bool {
    may_be_promise(r#type) || r#type.number_index_type().is_some_and(may_be_promise)
}

/// Whether an expression such as `flag ? a : b` can be this part of it.
fn is_passed_on_by<'a>(parent: Node<'a>, child: Node<'a>) -> bool {
    match parent.kind() {
        K::ConditionalExpression => parent.condition() != child,
        K::BinaryExpression => match parent.operator() {
            K::BarBarToken | K::QuestionQuestionToken => true,
            K::AmpersandAmpersandToken | K::CommaToken => parent.right() == child,
            _ => false,
        },
        _ => false,
    }
}

/// The function that returns this.
fn returning(Use { child, parent }: Use) -> Option<Node> {
    if parent.is(K::ReturnStatement) {
        find_ancestor(parent, |node| node.kind().is_function_like())
    } else {
        Some(parent).filter(|parent| parent.is(K::ArrowFunction) && parent.body() == Some(child))
    }
}

/// The call in `promise.then(...)`.
fn call_of_method(Use { child, parent }: Use) -> Option<Node> {
    let call = Some(parent)
        .filter(|parent| parent.is(K::PropertyAccessExpression) && parent.expression() == child)?
        .parent()?;
    Some(call).filter(|call| call.is(K::CallExpression) && call.expression() == parent)
}

fn is_chained(name: &str) -> bool {
    matches!(name, "Promise.then" | "Promise.catch" | "Promise.finally")
}

fn takes_list(name: &str) -> bool {
    matches!(
        name,
        "PromiseConstructor.all" | "PromiseConstructor.any" | "PromiseConstructor.race"
    )
}

impl<'a> Context<'a> {
    /// The name of the function of JavaScript itself that is called, if it is one.
    fn standard_name_of(self, call: Node<'a>) -> Option<std::rc::Rc<str>> {
        match &*self.callee_of(call, None).targets {
            [Target::Function(target)] if self.is_standard_library(target.declaration) => {
                Some(self.name_of(target.declaration))
            }
            _ => None,
        }
    }

    fn has_standard_name(self, call: Node<'a>, test: impl Fn(&str) -> bool) -> bool {
        self.standard_name_of(call).is_some_and(|name| test(&name))
    }

    /// `promise.catch(undefined)` handles nothing.
    fn is_handler(self, argument: Option<Node<'a>>) -> bool {
        argument
            .filter(|argument| !argument.is(K::SpreadElement))
            .is_some_and(|argument| {
                let r#type = self.type_at(argument);
                r#type
                    .members()
                    .into_iter()
                    .all(|part| self.is_function_type(part))
            })
    }

    /// Whether it is handled when a promise is rejected: by `catch`, or by waiting for
    /// it where errors are caught. With `is_inside`, the promises are in a list.
    pub fn is_rejection_caught(
        self,
        promise: Node<'a>,
        unit: ErrorUnit<'a>,
        is_inside: bool,
    ) -> bool {
        let used = user_of(promise);
        let Use { child, parent } = used;
        // This is about a promise itself, and not about a function.
        if is_within(unit.node, child) {
            return !is_inside && unit.handled.rejects;
        }
        let is_promise = || may_be_promise(self.type_at(promise));
        if !is_inside && parent.is(K::VariableDeclaration) && parent.initializer() == Some(child) {
            return is_promise() && self.is_handled_by_name(parent, unit);
        }
        if !is_inside
            && is_passed_to(parent, child)
            && is_promise()
            && let Some(own) = self.handled_by_receiver(parent, child, unit)
        {
            return own;
        }
        match parent.kind() {
            K::AwaitExpression => return !is_inside && self.is_error_caught(parent, unit),
            K::ArrayLiteralExpression => {
                return !is_inside && self.is_rejection_caught(parent, unit, true);
            }
            K::SpreadElement if is_inside && parent.outer().is(K::ArrayLiteralExpression) => {
                return self.is_rejection_caught(parent.outer(), unit, true);
            }
            _ => {}
        }
        if is_passed_on_by(parent, child) {
            return self.is_rejection_caught(parent, unit, is_inside);
        }

        // `() => load()` is rejected if `load()` is.
        if let Some(function) = returning(used) {
            let handled = || {
                if function == unit.node {
                    unit.handled
                } else {
                    self.handled_for_function(function, unit)
                }
            };
            return !is_inside && !is_generator(function) && handled().rejects;
        }
        if let Some(call) = call_of_method(used).filter(|_| !is_inside) {
            let Some(name) = self.standard_name_of(call) else {
                return false;
            };
            let arguments = call.arguments();
            return (&*name == "Promise.catch" && self.is_handler(arguments.get(0)))
                || (&*name == "Promise.then" && self.is_handler(arguments.get(1)))
                || (is_chained(&name) && self.is_rejection_caught(call, unit, false));
        }
        if parent.is(K::CallExpression) && parent.arguments().first() == Some(child) {
            return match self.standard_name_of(parent).as_deref() {
                Some("PromiseConstructor.allSettled") => is_inside,
                Some("PromiseConstructor.resolve") => {
                    !is_inside && self.is_rejection_caught(parent, unit, false)
                }
                Some(name) if takes_list(name) => {
                    is_inside && self.is_rejection_caught(parent, unit, false)
                }
                _ => false,
            };
        }
        false
    }

    /// Whether it is handled if the promise is rejected that is passed here. `None` if the function that gets it is not one of the project.
    fn handled_by_receiver(
        self,
        call: Node<'a>,
        argument: Node<'a>,
        unit: ErrorUnit<'a>,
    ) -> Option<bool> {
        let targets = self.callee_of(call, None).targets;
        let called = match &*targets {
            [Target::Function(target)] if !target.is_bound => target.declaration,
            _ => return None,
        };
        if called.body().is_none() || call.is(K::TaggedTemplateExpression) || is_indirect(call) {
            return None;
        }
        let arguments = arguments_of(call);
        let index = arguments.iter().position(|&passed| passed == argument);
        let parameter = index.and_then(|index| real_parameters(called).get(index).copied());
        let (Some(index), Some(parameter)) = (index, parameter) else {
            return Some(false);
        };
        let is_unclear = parameter.dot_dot_dot_token().is_some()
            || arguments[..=index]
                .iter()
                .any(|each| each.is(K::SpreadElement))
            || is_generator(called)
            || mentions_arguments(called);
        if is_unclear {
            return Some(false);
        }
        let inner = ErrorUnit {
            node: called,
            handled: self.handled_for_callee(call, Some(called), unit),
        };
        let own = self.context_of(called.file);
        Some(own.is_handled_by_name(parameter, inner))
    }

    /// Whether code waits here for a promise that it did not make itself, and that
    /// nothing is known about: a parameter without a tag, or something outside. Who
    /// made it may not have cared that it can be rejected.
    pub fn is_foreign_promise(self, node: Node<'a>, unit: ErrorUnit<'a>) -> bool {
        let mut used = user_of(node);
        while is_passed_on_by(used.parent, used.child) && !is_within(unit.node, used.child) {
            used = user_of(used.parent);
        }
        let Use { child, parent } = used;
        if node.outer().is(K::PropertyAccessExpression) && node.outer().name() == Some(node) {
            return false;
        }
        let is_run_here = is_within(unit.node, child);
        let is_argument = is_passed_to(parent, child);
        // Most arguments are something else.
        if is_argument && !is_run_here && !holds_promises(self.type_at(node)) {
            return false;
        }
        if parent.is(K::ForOfStatement)
            && parent.await_modifier().is_some()
            && parent.expression() == child
        {
            return !self.is_known_promise(node, unit) && !self.is_error_caught(parent, unit);
        }
        let is_list = is_argument && self.has_standard_name(parent, takes_list);
        let is_in_list = || {
            parent.is(K::ArrayLiteralExpression) && {
                let call = user_of(parent).parent;
                is_call(call)
                    && self.has_standard_name(call, |name| name.starts_with("PromiseConstructor."))
            }
        };
        let is_waited_for = is_run_here
            || is_list
            || parent.is(K::AwaitExpression)
            || is_in_list()
            || (is_argument
                && self.has_standard_name(parent, |name| name == "PromiseConstructor.resolve"))
            || returning(used).is_some_and(is_async)
            || call_of_method(used).is_some_and(|call| self.has_standard_name(call, is_chained));
        if !is_waited_for {
            return false;
        }
        let r#type = self.type_at(node);
        let is_promise = is_certainly_promise(r#type);
        let is_list_of_promises =
            || is_list && r#type.number_index_type().is_some_and(is_certainly_promise);
        (is_promise || is_list_of_promises())
            && !self.is_known_promise(node, unit)
            && !self.is_rejection_caught(node, unit, !is_promise)
    }

    /// Whether errors of a promise are counted where it was made, or its maker had to show that there are none.
    fn is_known_promise(self, expression: Node<'a>, unit: ErrorUnit<'a>) -> bool {
        let node = unwrap(expression);
        let is_known = |part: Node<'a>| self.is_known_promise(part, unit);
        if node.is(K::ConditionalExpression) {
            return is_known(node.when_true()) && is_known(node.when_false());
        }
        if node.is(K::BinaryExpression) {
            return is_known(node.left()) && is_known(node.right());
        }
        if is_property_or_element(node) {
            return self.has_property_with(node, |part| {
                part.is(K::GetAccessor) && part.body().is_some()
            });
        }
        if !node.is(K::Identifier) {
            return true;
        }
        let variable = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some(variable) = variable else {
            return false;
        };
        if variable.is(K::Parameter) {
            return covers(
                &self.tags_of(variable),
                &Requirement::of(Tag::NoThrow),
                false,
            );
        }
        // For a promise itself, what is outside of it is followed.
        if !unit.node.kind().is_function_like()
            && unit.node.kind().is_expression()
            && initializer_of(self, node).is_some()
        {
            return true;
        }
        variable.is(K::VariableDeclaration)
            && variable.initializer().is_some_and(|initializer| {
                is_within(variable, unit.node)
                    && self.keeps_initial_value(variable)
                    && is_known(initializer)
            })
    }

    /// Whether a property that is used has a declaration like this.
    pub(super) fn has_property_with(
        self,
        access: Node<'a>,
        test: impl Fn(Node<'a>) -> bool,
    ) -> bool {
        let name = if access.is(K::PropertyAccessExpression) {
            access.name()
        } else {
            Some(access.argument_expression())
        };
        name.and_then(|name| self.symbol_at(name))
            .is_some_and(|property| property.declarations().iter().any(|&part| test(part)))
    }

    /// For a promise that is made of others: what one of those is that has a name, if it is made outside of this.
    pub fn outer_promise_of(self, node: Node<'a>, unit: ErrorUnit<'a>) -> Option<Node<'a>> {
        if !is_read(node) {
            return None;
        }
        let variable = self.symbol_of(node)?.value_declaration()?;
        if is_within(variable, unit.node) || !holds_promises(self.type_at(node)) {
            return None;
        }
        initializer_of(self, node)
            .filter(|_| !self.is_rejection_caught(node, unit, false))
            .map(unwrap)
    }

    pub fn may_return_promise(self, declaration: Node<'a>) -> bool {
        declaration.body().is_some()
            && self
                .program
                .signature_of(declaration)
                .is_some_and(|signature| may_be_promise(signature.return_type()))
    }
}
