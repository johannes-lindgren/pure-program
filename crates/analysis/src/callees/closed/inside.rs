//! What can be in an object that is written in place and that a variable always has, as in
//! `const all = {}; all[name] = run; all[other]`. Everything that may put something in another
//! object that is not known counts too, but what is put in other objects of the same kind does not.

use pure_typescript::{Node, SyntaxKind as K, modifier_flags};

use super::{Key, RunBy, Search, is_callee};
use crate::context::Context;
use crate::ownership::is_pattern_target;
use crate::syntax::{
    arguments_of, assignment_targets, is_function_literal, is_indirect, is_property_or_element,
    is_within, outermost, unwrap,
};

/// How far a value is followed to where it comes from.
const MOST_STEPS: usize = 200;

impl<'a> Search<'a> {
    /// Adds what an object that is written in place can have, for the variable that always has it.
    pub(super) fn add_all_inside(&mut self, variable: Node<'a>) -> Option<()> {
        let context = self.context;
        let (_, literal) = context.literal_in(variable.name()?)?;
        for property in literal.properties().iter() {
            if property.is(K::SpreadAssignment) {
                return self.add_other(Key::AnyProperty);
            }
            self.add_member(property)?;
        }
        let writes = context.unclear_writes();
        let is_kept = context.is_never_passed_on(variable, literal);
        let is_here = |object: Option<Node<'a>>| {
            object.is_none_or(|object| {
                if is_kept {
                    let object = unwrap(object);
                    object == literal || context.is_name_of(object, variable)
                } else {
                    context.may_have_object_of(object, variable)
                }
            })
        };
        for write in writes.by_name.all().chain(&writes.unnamed) {
            // The others are among the copies.
            let Some(target) = write.target else {
                continue;
            };
            if context.runs_in_import(target) && is_here(Some(target.expression())) {
                self.add_write(target, write.value)?;
            }
        }
        for copy in &writes.copies {
            let is_run = copy.place.is_none_or(|place| context.runs_in_import(place));
            // Nothing else can be about an object that is never passed on.
            let is_apart = is_kept && copy.place.is_some_and(|place| !is_within(place, variable));
            if !is_run || is_apart || !is_here(copy.target) {
                continue;
            }
            // `Object.assign(box, ...others)`
            let gets_all = (copy.names.is_none() && copy.sources.is_some())
                || copy.place.is_none_or(|place| context.keeps_names(place));
            if gets_all {
                return self.add_other(Key::AnyProperty);
            }
            self.add_copied(copy, None)?;
        }
        Some(())
    }
}

impl<'a> Context<'a> {
    /// The variable of `box` in `box[key]`, if `add_all_inside` tells everything that this can give.
    pub(super) fn holder_of(self, object: Node<'a>, key: Node<'a>) -> Option<Node<'a>> {
        let (variable, _) = self.literal_in(object)?;
        // `push.call(box, run)` can put something at a number.
        let is_clear = self.is_plain_object(object)
            && self.proxies().is_empty()
            && self.texts_of(key).is_some_and(|texts| !texts.has_numbers());
        is_clear.then_some(variable)
    }

    fn is_name_of(self, node: Node<'a>, variable: Node<'a>) -> bool {
        node.is(K::Identifier)
            && self
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                == Some(variable)
    }

    /// Whether no other code gets the object that a variable has. Its methods get it as `this`.
    fn is_never_passed_on(self, variable: Node<'a>, literal: Node<'a>) -> bool {
        if variable.combined_modifier_flags() & modifier_flags::EXPORT != 0 {
            return false;
        }
        let mut is_called = false;
        let is_kept = self.references_to(variable).iter().all(|&reference| {
            let whole = outermost(reference);
            let user = whole.outer();
            if is_property_or_element(user) && user.expression() == whole {
                is_called |= is_callee(user);
                return true;
            }
            let is_listed = || {
                let callee = unwrap(user.expression());
                user.expression() != whole
                    && self.is_of_object(callee)
                    && matches!(self.accessed_name(callee), Some("hasOwn" | "keys"))
            };
            Some(reference) == variable.name()
                || (user.is(K::BinaryExpression)
                    && user.operator() == K::InKeyword
                    && user.right() == whole)
                || (user.is(K::ForInStatement) && user.expression() == whole)
                || (user.is(K::CallExpression) && is_listed())
        });
        is_kept && !(is_called && self.may_use_this(variable, literal))
    }

    /// Whether a method of an object can get at the object.
    fn may_use_this(self, variable: Node<'a>, literal: Node<'a>) -> bool {
        let is_clear = |property: Node<'a>| {
            let value = match property.kind() {
                K::ShorthandPropertyAssignment => property.name(),
                K::PropertyAssignment => property.initializer(),
                _ => None,
            };
            value.map(unwrap).is_some_and(|value| {
                let function = if is_function_literal(value) {
                    Some(value)
                } else {
                    self.function_named(value)
                };
                value.is(K::NullKeyword)
                    || function.is_some_and(|function| {
                        let mut nodes = function.walk(|_| true);
                        !nodes.any(|node| node.is(K::ThisKeyword))
                    })
            })
        };
        let is_changed = self.references_to(variable).iter().any(|&reference| {
            let access = outermost(reference).outer();
            is_property_or_element(access)
                && (is_pattern_target(access)
                    || assignment_targets(outermost(access).outer())
                        .into_iter()
                        .any(|target| unwrap(target) == access))
        });
        is_changed || !literal.properties().iter().all(is_clear)
    }

    /// Whether an expression can give the object that this variable always has.
    fn may_have_object_of(self, expression: Node<'a>, variable: Node<'a>) -> bool {
        let literal = variable.name().and_then(|name| self.literal_in(name));
        let mut left = vec![unwrap(expression)];
        let mut seen: Vec<Node<'a>> = vec![];
        while let Some(node) = left.pop() {
            if seen.contains(&node) {
                continue;
            }
            seen.push(node);
            let is_it = literal.is_some_and(|(_, literal)| literal == node);
            if is_it || seen.len() > MOST_STEPS {
                return true;
            }
            let Some(origins) = self.origins_of(node, variable) else {
                return true;
            };
            left.extend(origins.into_iter().map(unwrap));
        }
        false
    }

    /// The expressions of which one gives this value. `None` if it can be what the variable has.
    fn origins_of(self, node: Node<'a>, variable: Node<'a>) -> Option<Vec<Node<'a>>> {
        let is_new = is_function_literal(node)
            || matches!(
                node.kind(),
                K::ObjectLiteralExpression | K::ArrayLiteralExpression | K::ClassExpression
            );
        if is_new {
            return Some(vec![]);
        }
        if let Some(branches) = self.branches_of(node) {
            return Some(branches);
        }
        match node.kind() {
            K::BinaryExpression if node.operator() == K::EqualsToken => Some(vec![node.right()]),
            K::Identifier => self.origins_of_name(node, variable),
            K::CallExpression if !is_indirect(node) => {
                let function = self.function_named(unwrap(node.expression()))?;
                Some(self.returned_by(function).to_vec())
            }
            _ => None,
        }
    }

    fn origins_of_name(self, node: Node<'a>, variable: Node<'a>) -> Option<Vec<Node<'a>>> {
        let declaration = self.symbol_of(node)?.value_declaration()?;
        if declaration == variable {
            return None;
        }
        match declaration.kind() {
            K::FunctionDeclaration if self.is_never_replaced(declaration) => Some(vec![]),
            K::VariableDeclaration => {
                let is_fixed =
                    declaration.name()?.is(K::Identifier) && self.keeps_initial_value(declaration);
                Some(vec![declaration.initializer().filter(|_| is_fixed)?])
            }
            K::Parameter => self.passed_for(declaration),
            _ => None,
        }
    }

    /// What the calls that run pass for a parameter.
    fn passed_for(self, parameter: Node<'a>) -> Option<Vec<Node<'a>>> {
        let function = parameter.outer();
        let is_plain = parameter.name()?.is(K::Identifier)
            && !self.has_assignments(parameter)
            && !self.uses_arguments(function);
        if !is_plain {
            return None;
        }
        // That is always a new list.
        if parameter.dot_dot_dot_token().is_some() {
            return Some(vec![]);
        }
        let index = function.parameters().position(parameter)?;
        let mut passed: Vec<_> = parameter.initializer().into_iter().collect();
        for run in self.runs_of(function) {
            let RunBy::Call(call) = run else {
                return None;
            };
            let arguments = arguments_of(call);
            let mut before = arguments.iter().take(index + 1);
            let is_clear = !call.is(K::TaggedTemplateExpression)
                && !is_indirect(call)
                && !before.any(|each| each.is(K::SpreadElement));
            if !is_clear {
                return None;
            }
            passed.extend(arguments.get(index));
        }
        Some(passed)
    }

    /// The function that a name always stands for.
    fn function_named(self, name: Node<'a>) -> Option<Node<'a>> {
        let declaration = Some(name)
            .filter(|name| name.is(K::Identifier))
            .and_then(|name| self.symbol_of(name)?.value_declaration())?;
        if declaration.is(K::FunctionDeclaration) {
            return (declaration.body().is_some() && self.is_never_replaced(declaration))
                .then_some(declaration);
        }
        let is_fixed =
            declaration.is(K::VariableDeclaration) && self.keeps_initial_value(declaration);
        let function = unwrap(declaration.initializer().filter(|_| is_fixed)?);
        is_function_literal(function).then_some(function)
    }
}
