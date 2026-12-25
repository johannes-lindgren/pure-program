//! Methods of objects that a call passes or returns.

use pure_typescript::{Memory, Node, SyntaxKind as K, Visit};

use super::is_arguments_element;
use super::program_types::may_have;
use super::writes::ReplacingWrite;
use super::{Environment, Target, Value, is_assigned_to, is_loop_variable};
use crate::context::Context;
use crate::syntax::{find_ancestor, is_indirect, is_javascript, is_property_or_element, unwrap};

#[derive(Default)]
pub struct HeldMemory {
    put_anywhere: Memory<Box<str>, bool>,
}

/// An object that only holds what is written there.
pub struct FixedObject<'a> {
    pub object: Node<'a>,
    pub context: Context<'a>,
    pub env: Option<Environment<'a>>,
}

fn is_own(node: Node) -> bool {
    node.kind().is_function_like() && !node.is(K::ArrowFunction)
}

/// Whether nothing changes the list `arguments` of a function or takes it somewhere else.
fn only_reads_arguments(function: Node) -> bool {
    let mut is_only_read = true;
    function.visit(&mut |node| {
        if !is_only_read || (node != function && is_own(node)) {
            return Visit::Skip;
        }
        if node.is(K::Identifier) && node.text() == "arguments" {
            let parent = node.outer();
            is_only_read = match parent.kind() {
                K::PropertyAccessExpression => {
                    let name = parent.name();
                    name == Some(node)
                        || (name.is_some_and(|name| name.text() == "length")
                            && !is_assigned_to(parent))
                }
                K::ElementAccessExpression => {
                    parent.expression() == node && !is_assigned_to(parent)
                }
                _ => false,
            };
        }
        Visit::Continue
    });
    is_only_read
}

impl<'a> Context<'a> {
    /// The parameters that `arguments[index]` can be. A function that a call passes
    /// for no parameter counts as not known there, so that is not looked at here.
    pub fn parameters_in_arguments(self, node: Node<'a>) -> Option<Vec<Node<'a>>> {
        if !is_arguments_element(node) {
            return None;
        }
        let run = find_ancestor(node, is_own)?;
        run.body()?;
        let is_plain = |parameter: Node<'a>| {
            parameter
                .name()
                .is_some_and(|name| name.is(K::Identifier) && name.text() != "arguments")
                && parameter.dot_dot_dot_token().is_none()
                && !self.is_changed(parameter)
        };
        let parameters = run.parameters();
        let is_clear =
            !parameters.is_empty() && parameters.iter().all(is_plain) && only_reads_arguments(run);
        is_clear.then(|| parameters.iter().collect())
    }

    fn parameter_or_variable(self, node: Node<'a>) -> Option<Node<'a>> {
        if node.is(K::Identifier) {
            self.symbol_of(node)?.value_declaration()
        } else {
            None
        }
    }

    /// `box.items.set` for `const box = { items: null }`, where only `new Map()` is put later.
    pub fn method_of_held(self, object: Node<'a>, name: &str) -> Option<Value<'a>> {
        if !self.starts_empty(unwrap(object))
            || self.is_guessed(object)
            || self.may_be_replaced(name)
        {
            return None;
        }
        let held = self.held_instead(object, None)?;
        if held.is_empty() {
            return None;
        }
        let method_of = |value: Node<'a>| {
            let value = unwrap(value);
            if !self.is_new_object(value, name) {
                return None;
            }
            let method = self
                .type_at(value)
                .property(name)?
                .value_declaration()
                .filter(|method| method.is(K::MethodSignature))?;
            // What `forEach` passes on is looked up by the type of the list, and there is none.
            let takes_function = method
                .parameters()
                .iter()
                .any(|parameter| self.is_function_type(self.type_at(parameter)));
            (!takes_function && self.is_standard_library(method)).then(|| Target::of(method))
        };
        let methods: Option<Vec<_>> = held.into_iter().map(method_of).collect();
        methods.map(Value::from)
    }

    /// The object that a CommonJS module exports, or that a parameter stands for in
    /// this call, if that only holds what is written there.
    pub fn fixed_object(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<FixedObject<'a>> {
        let node = unwrap(expression);
        // `exports.Eq.equals`, or `strings.Eq.equals` with `const strings = require("./strings")`.
        if is_property_or_element(node) {
            let (context, value) = self.exported_object(node)?;
            return Some(FixedObject {
                object: unwrap(value),
                context,
                env: None,
            });
        }
        let parameter = self
            .parameter_or_variable(node)
            .filter(|declaration| declaration.is(K::Parameter))?;
        let binding = env?.get(parameter)?;
        let argument = binding.argument.as_ref()?;
        let references = self.references_to(parameter);
        if !references.iter().all(|&each| self.is_only_read(each)) {
            return None;
        }
        let passed = unwrap(argument.expression);
        if passed.is(K::ObjectLiteralExpression) {
            return Some(FixedObject {
                object: passed,
                context: argument.context,
                env: argument.env.clone(),
            });
        }
        argument.context.fixed_object(passed, argument.env.as_ref())
    }

    /// `Applicative.of` for `M.of`, if this call passes `const Applicative = { of }` for the parameter `M` and nothing ever puts another function there.
    pub fn passed_member(
        self,
        expression: Node<'a>,
        name: &str,
        env: Option<&Environment<'a>>,
    ) -> Option<(Context<'a>, Node<'a>)> {
        let env = env?;
        let parameter = self
            .parameter_or_variable(unwrap(expression))
            .filter(|declaration| declaration.is(K::Parameter))?;
        let argument = env.get(parameter)?.argument.as_ref()?;
        if self.is_changed(parameter) {
            return None;
        }
        let passed = unwrap(argument.expression);
        // `strings.Eq` with `import * as strings` is a variable too.
        if !matches!(passed.kind(), K::Identifier | K::PropertyAccessExpression) {
            return None;
        }
        let from = argument
            .context
            .passed_member(passed, name, argument.env.as_ref());
        if from.is_some() {
            return from;
        }
        let variable = argument.context.symbol_of(passed)?.value_declaration()?;
        let own_name = variable.name()?;
        if !variable.is(K::VariableDeclaration) || !own_name.is(K::Identifier) {
            return None;
        }
        let own = self.context_of(variable.file);
        let value = own.property_of(own.object_literal_of(own_name)?, name)?;
        (!self.is_put_anywhere(name)).then_some((own, value))
    }

    /// `counter.add` for `const counter = createCounter(1)`, where that function returns `{ add: () => ... }`.
    pub fn member_of_result(
        self,
        expression: Node<'a>,
        name: &str,
        env: Option<&Environment<'a>>,
    ) -> Option<Value<'a>> {
        let node = unwrap(expression);
        let call = match self.parameter_or_variable(node) {
            Some(variable) => {
                let is_fixed = variable.is(K::VariableDeclaration)
                    && variable.name()?.is(K::Identifier)
                    && !is_loop_variable(variable)
                    && self.keeps_initial_value(variable);
                unwrap(variable.initializer().filter(|_| is_fixed)?)
            }
            None => node,
        };
        if !call.is(K::CallExpression) || is_indirect(call) || self.is_put_anywhere(name) {
            return None;
        }
        let own = self.context_of(call.file);
        let value = own.evaluate_result(call, env.filter(|_| own == self), Some(name));
        let is_known = !value.targets.is_empty()
            && value
                .targets
                .iter()
                .all(|target| target.function().is_some());
        is_known.then_some(value)
    }

    /// Whether anything in the program may put a function under this name in an object that can have it, after that object was made.
    fn is_put_anywhere(self, name: &str) -> bool {
        let known = &self.data().callees.held.put_anywhere;
        known.get(name.into(), || {
            let writes = self.unclear_writes();
            let is_function = |write: &ReplacingWrite<'a>| {
                write.value.is_none_or(|value| self.may_be_function(value))
            };
            let may_have_at = |expression: Node<'a>| may_have(self.type_at(expression), name);
            let is_unnamed = |write: &ReplacingWrite<'a>| {
                is_function(write)
                    && write.target.is_none_or(|target| {
                        self.may_be_key(target.argument_expression(), name)
                            && may_have_at(target.expression())
                    })
            };
            let same = writes.by_name.get(name);
            same.is_some_and(|writes| writes.iter().any(is_function))
                || writes.unnamed.iter().any(is_unnamed)
                || writes
                    .copies
                    .iter()
                    .any(|copy| match (&copy.names, copy.target) {
                        (Some(names), _) => names.contains(&name),
                        (None, None) => true,
                        (None, Some(target)) => {
                            may_have_at(target)
                                && copy.sources.as_ref().is_none_or(|sources| {
                                    sources
                                        .iter()
                                        .any(|&source| self.may_bring_function(source, name))
                                })
                        }
                    })
        })
    }

    /// The object that a function without parameters creates, also if that is what a
    /// module exports: `module.exports = createTypes()`. Only for objects of which the
    /// functions cannot change them, and if nothing sets the property with this name.
    pub fn object_made_by(
        self,
        expression: Node<'a>,
        name: &str,
    ) -> Option<(Context<'a>, Node<'a>)> {
        let file = expression.file;
        if !is_javascript(file) {
            return None;
        }
        let (context, object) = self.object_from(expression, name, &[])?;
        let is_rewritten = self.is_rewritten(file, name) || context.is_rewritten(object.file, name);
        (!is_rewritten).then_some((context, object))
    }

    /// The function that such an object has under this name.
    pub fn method_made_by(self, object: Node<'a>, name: &str) -> Option<Value<'a>> {
        let (context, object) = self.object_made_by(object, name)?;
        let method = context.property_of(object, name)?;
        Some(context.evaluate(method, None))
    }
}
