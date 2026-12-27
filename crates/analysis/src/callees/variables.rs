//! What a variable or a property holds.

use crate::syntax::call_in_place;
use pure_typescript::{Node, SyntaxKind as K, Visit, modifier_flags};

use super::homes::method_around;
use super::is_generic;
use super::standard::symbol_name;
use super::writes::ReplacingWrite;
use super::{
    Environment, ParameterTarget, Target, Value, changes_list, extended_by, is_data_method,
    is_loop_variable,
};
use crate::context::Context;
use crate::syntax::{
    assignment_targets, find_ancestor, function_around, is_class_like, is_function_literal,
    is_javascript, is_within, unwrap,
};

/// Whether a function uses `arguments`, `this` or the variables of another one around it.
fn uses_outside<'a>(context: Context<'a>, inner: Node<'a>, outer: Node<'a>) -> bool {
    let mut is_used = false;
    inner.visit(&mut |node| {
        if is_used {
            return Visit::Skip;
        }
        let is_name = node.is(K::Identifier);
        if node.is(K::ThisKeyword) || (is_name && node.text() == "arguments") {
            is_used = inner.is(K::ArrowFunction);
            return Visit::Skip;
        }
        if is_name {
            is_used = context
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                .is_some_and(|declaration| {
                    is_within(declaration, outer) && !is_within(declaration, inner)
                });
        }
        Visit::Continue
    });
    is_used
}

impl<'a> Context<'a> {
    pub fn evaluate_variable(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some(declaration) = declaration else {
            return Value::unresolved();
        };
        let value = self.value_of_variable(node, declaration, env);
        // `(random = Math.random) => random()`: a call can leave it out.
        match declaration.initializer() {
            Some(initializer) if declaration.is(K::Parameter) => {
                Value::merge([value, self.evaluate(initializer, env)])
            }
            _ => value,
        }
    }

    fn value_of_variable(
        self,
        node: Node<'a>,
        declaration: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Value<'a> {
        match declaration.kind() {
            K::Parameter => {
                let given = self.value_of_parameter(node, declaration, env);
                Value::merge(std::iter::once(given).chain(self.values_put_in(declaration, env)))
            }
            K::VariableDeclaration => {
                if is_loop_variable(declaration) {
                    return self.inside(node, env);
                }
                if let Some(value) = self.assigned_before(node, declaration) {
                    return self.evaluate(value, env);
                }
                let value = self.later_value(declaration).or_else(|| {
                    declaration
                        .initializer()
                        .filter(|_| self.keeps_function(declaration))
                });
                match value {
                    Some(value) => self.evaluate(value, env),
                    None => Value::unresolved(),
                }
            }
            K::BindingElement if !self.is_changed(declaration) => {
                let value = self.inside(node, env);
                match declaration.initializer() {
                    Some(initializer) => Value::merge([value, self.evaluate(initializer, env)]),
                    None => value,
                }
            }
            K::ExportAssignment => self.evaluate(declaration.expression(), env),
            _ => Value::unresolved(),
        }
    }

    /// The functions that are assigned to a parameter: `callback = log`.
    fn values_put_in(self, parameter: Node<'a>, env: Option<&Environment<'a>>) -> Vec<Value<'a>> {
        let assignments = self.assignments_in(parameter.file);
        let assigned = assignments.variables.get(&parameter);
        let values = assigned.into_iter().flatten().copied().flatten();
        values
            .filter(|&value| self.is_callable(value))
            .map(|value| self.evaluate(value, env))
            .collect()
    }

    fn value_of_parameter(
        self,
        node: Node<'a>,
        parameter: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Value<'a> {
        if let Some(bound) = env.and_then(|env| env.get(parameter)) {
            return bound.value.clone();
        }
        if let Some(always) = self.argument_in_place(parameter) {
            return self.evaluate(always, env);
        }
        if let Some(list) = self.list_of_callback(parameter) {
            let mut targets = self.functions_inside(list, env).to_vec();
            for target in &mut targets {
                if let Target::Parameter(target) = target {
                    target.is_element = true;
                }
            }
            return if targets.is_empty() {
                Value::unresolved()
            } else {
                Value::from(targets)
            };
        }
        // What a standard function passes to a callback can be anything, as in `promise.then((f) => f())`.
        if self.is_given_by_library(parameter) {
            return Value::unresolved();
        }
        // JavaScript does not tell what is a function.
        let can_be_called = self.is_callable(node)
            || is_generic(self.type_at(node))
            || (is_javascript(node.file) && self.may_be_function(node));
        if can_be_called {
            Value::from([ParameterTarget::of(parameter, false).into()])
        } else {
            Value::unresolved()
        }
    }

    /// What a function is that replaces itself when it is first called, and then calls
    /// the new one: `let f = function (a) { f = Object.is || ...; return f(a); }`. It
    /// never does anything else than the new one, if that does not depend on the call.
    pub fn later_value(self, declaration: Node<'a>) -> Option<Node<'a>> {
        if declaration.is(K::FunctionDeclaration) {
            return self.replaced_by(declaration, declaration);
        }
        let initializer = unwrap(declaration.initializer()?);
        // `(this && this.__assign) || function () { ... }`
        let branches = self
            .branches_of(initializer)
            .unwrap_or_else(|| vec![initializer]);
        let mut branches = branches
            .into_iter()
            .filter(|&branch| !self.is_unset_export(branch))
            .map(unwrap);
        let literal = branches.next()?;
        let is_function = branches.next().is_none()
            && literal.is(K::FunctionExpression)
            && declaration.name()?.is(K::Identifier);
        if is_function {
            self.replaced_by(declaration, literal)
        } else {
            None
        }
    }

    /// What a function gives to its own variable, if it does nothing else than that and calling it.
    fn replaced_by(self, declaration: Node<'a>, literal: Node<'a>) -> Option<Node<'a>> {
        let parameters = literal.parameters();
        let body = literal.body()?;
        let is_plain = |parameter: Node<'a>| {
            parameter.name().is_some_and(|name| name.is(K::Identifier))
                && parameter.initializer().is_none()
                && parameter.dot_dot_dot_token().is_none()
        };
        if literal.asterisk_token().is_some()
            || literal.combined_modifier_flags() & modifier_flags::ASYNC != 0
            || !parameters.iter().all(is_plain)
        {
            return None;
        }
        // Most functions have another number of statements.
        let count = body.statements().len();
        if !(1..=2).contains(&count) {
            return None;
        }
        let mut steps = vec![];
        for (index, statement) in body.statements().iter().enumerate() {
            let is_last = index + 1 == count;
            if statement.is(K::ExpressionStatement) && !is_last {
                steps.push(unwrap(statement.expression()));
            } else if statement.is(K::ReturnStatement) && is_last {
                let returned = unwrap(crate::syntax::optional_expression(statement)?);
                // `return f = ..., f(a)`
                if returned.is(K::BinaryExpression) && returned.operator() == K::CommaToken {
                    steps.extend([unwrap(returned.left()), unwrap(returned.right())]);
                } else {
                    steps.push(returned);
                }
            } else {
                return None;
            }
        }
        let [assignment, call] = steps[..] else {
            return None;
        };
        let is_itself = |node: Node<'a>| {
            node.is(K::Identifier)
                && self
                    .symbol_of(node)
                    .and_then(|symbol| symbol.value_declaration())
                    == Some(declaration)
        };
        let is_assignment = assignment.is(K::BinaryExpression)
            && assignment.operator() == K::EqualsToken
            && is_itself(assignment.left());
        if !is_assignment || !call.is(K::CallExpression) {
            return None;
        }
        let callee = call.expression();
        let arguments = call.arguments();
        let passes_all = is_itself(callee)
            && arguments.len() == parameters.len()
            && arguments
                .iter()
                .zip(parameters.iter())
                .all(|(argument, parameter)| {
                    argument.is(K::Identifier)
                        && parameter
                            .name()
                            .is_some_and(|name| name.text() == argument.text())
                });
        // `return f.apply(this, arguments)`
        let is_applied = callee.is(K::PropertyAccessExpression)
            && is_itself(callee.expression())
            && callee.name()?.text() == "apply"
            && matches!(
                arguments.iter().map(|each| each.code()).collect::<Vec<_>>()[..],
                ["this" | "null", "arguments"]
            );
        if !passes_all && !is_applied {
            return None;
        }
        let is_assigned_elsewhere = self.references_to(declaration).iter().any(|&reference| {
            reference != assignment.left()
                && assignment_targets(reference.outer())
                    .into_iter()
                    .any(|target| unwrap(target) == reference)
        });
        let value = assignment.right();
        (!is_assigned_elsewhere && self.is_fixed_outside(value, literal)).then_some(value)
    }

    /// Whether a value depends on nothing of a call of the function that it is in. A new function may use its own parameters.
    fn is_fixed_outside(self, value: Node<'a>, function: Node<'a>) -> bool {
        let mut is_fixed = true;
        value.visit(&mut |node| {
            if !is_fixed {
                return Visit::Skip;
            }
            if node.kind().is_function_like() {
                is_fixed = !uses_outside(self, node, function);
                return Visit::Skip;
            }
            if node.is(K::Identifier) {
                let parent = node.outer();
                let is_key = parent.is(K::PropertyAssignment) && parent.name() == Some(node);
                is_fixed = is_key
                    || !self
                        .symbol_of(node)
                        .and_then(|symbol| symbol.value_declaration())
                        .is_some_and(|declaration| is_within(declaration, function));
                return Visit::Skip;
            }
            let is_plain_bind = || {
                node.arguments().is_empty()
                    && node.expression().is(K::PropertyAccessExpression)
                    && node
                        .expression()
                        .name()
                        .is_some_and(|name| name.text() == "bind")
            };
            is_fixed = match node.kind() {
                K::CallExpression => is_plain_bind(),
                K::NewExpression | K::ThisKeyword => false,
                _ => true,
            };
            Visit::Continue
        });
        is_fixed
    }

    /// What a parameter always is, because its function is only called where it is written: `(function (Base) { ... })(Box)`.
    pub fn argument_in_place(self, parameter: Node<'a>) -> Option<Node<'a>> {
        let function = parameter.outer();
        let call = call_in_place(function)?;
        // A function with a name can call itself.
        let can_call_itself = function.is(K::FunctionExpression) && function.name().is_some();
        if can_call_itself
            || parameter.initializer().is_some()
            || parameter.dot_dot_dot_token().is_some()
            || !parameter.name()?.is(K::Identifier)
            || self.is_changed(parameter)
        {
            return None;
        }
        let index = function.parameters().position(parameter)?;
        let arguments = call.arguments();
        let is_unclear = arguments
            .iter()
            .take(index + 1)
            .any(|each| each.is(K::SpreadElement));
        if is_unclear {
            None
        } else {
            arguments.get(index)
        }
    }

    /// The function in `reset = () => { ... }` in a class, if the objects of that class cannot have another one there.
    fn function_in_field(self, holder: Node<'a>, name: &str) -> Option<Node<'a>> {
        let writes = self.unclear_writes();
        let mut members = holder.members().iter().filter(|member| {
            member.name().is_some_and(|own| {
                matches!(own.kind(), K::Identifier | K::PrivateIdentifier) && own.text() == name
            })
        });
        let (Some(field), None) = (members.next(), members.next()) else {
            return None;
        };
        let is_static = field.combined_modifier_flags() & modifier_flags::STATIC != 0;
        if !field.is(K::PropertyDeclaration) || is_static || writes.by_name.contains_key(name) {
            return None;
        }
        let value = unwrap(field.initializer()?);
        let mut others = writes.methods.get(name).into_iter().flatten();
        let is_in_other_class = others.any(|&member| {
            member != field
                && is_class_like(member.outer())
                && extended_by(member.outer()).is_some()
        });
        (is_function_literal(value) && !is_in_other_class).then_some(value)
    }

    /// The function that `this.name` is in `{ name: function () { ... }, run: function () { this.name(); } }`.
    fn own_function(self, node: Node<'a>, name: &str) -> Option<Node<'a>> {
        if !is_javascript(node.file) || !self.is_this(node.expression()) {
            return None;
        }
        let holder = find_ancestor(node, |outer| {
            is_class_like(outer)
                || (outer.kind().is_function_like()
                    && !outer.is(K::ArrowFunction)
                    && !is_class_like(outer.outer()))
        });
        if let Some(class) = holder.filter(|&holder| is_class_like(holder)) {
            return self.function_in_field(class, name);
        }
        let around = method_around(node)?.declaration;
        let container = if is_function_literal(around) {
            around.outer().outer()
        } else {
            around.outer()
        };
        if !container.is(K::ObjectLiteralExpression) {
            return None;
        }
        let property = self.property_of(container, name)?;
        let value = unwrap(property);
        // The type has to say the same, because that is used to find what replaces it.
        let key = if node.is(K::PropertyAccessExpression) {
            node.name()?
        } else {
            node.argument_expression()
        };
        let declared = self.symbol_at(key)?.value_declaration();
        (is_function_literal(value) && declared == property.parent()).then_some(value)
    }

    /// What `this.run` can be in `this.run = this.run.bind(this)`, in a function with
    /// `Box.prototype.run = function () { ... }`: any function that the program has
    /// under that name, if all of those are written in place.
    fn methods_bound_here(self, node: Node<'a>, name: &str) -> Option<Vec<Node<'a>>> {
        let assignment = find_ancestor(node, |outer| outer.is(K::BinaryExpression))?;
        if assignment.operator() != K::EqualsToken
            || !self.is_bound_to_itself(assignment.right(), name)
        {
            return None;
        }
        let run = find_ancestor(node, |outer| {
            outer.kind().is_function_like() && !outer.is(K::ArrowFunction)
        });
        let writes = self.unclear_writes();
        let mut found = indexmap::IndexSet::new();
        let mut is_on_prototype = false;
        /// Whether this is a function that is written in place, or none at all.
        fn add<'a>(
            context: Context<'a>,
            name: &str,
            value: Option<Node<'a>>,
            found: &mut indexmap::IndexSet<Node<'a>>,
        ) -> bool {
            let Some(written) = value.map(unwrap) else {
                return false;
            };
            if is_function_literal(written) {
                found.insert(written);
                return true;
            }
            context.is_bound_to_itself(written, name) || context.is_primitive(written)
        }
        for write in writes.by_name.get(name).into_iter().flatten() {
            let target = write.target?;
            if !add(self, name, write.value, &mut found) {
                return None;
            }
            let holder = unwrap(target.expression());
            let is_function = write
                .value
                .is_some_and(|value| is_function_literal(unwrap(value)));
            if is_function && self.is_prototype(holder) {
                let owner = unwrap(holder.expression());
                let declaration = Some(owner)
                    .filter(|owner| owner.is(K::Identifier))
                    .and_then(|owner| self.symbol_of(owner))
                    .and_then(|symbol| symbol.value_declaration());
                is_on_prototype |= owner.is(K::Identifier) && declaration == run;
            }
        }
        if !is_on_prototype {
            return None;
        }
        for &member in writes.methods.get(name).into_iter().flatten() {
            match member.kind() {
                K::MethodDeclaration if member.body().is_some() => {
                    found.insert(member);
                }
                K::PropertyAssignment | K::PropertyDeclaration
                    if add(self, name, member.initializer(), &mut found) => {}
                _ => return None,
            }
        }
        // `Object.assign(box, other)` and `box[key] = other[key]` give the functions of `other` the name that they had.
        let keeps_name = |write: &ReplacingWrite<'a>| {
            let key = write
                .target
                .filter(|target| target.is(K::ElementAccessExpression))
                .map(|target| unwrap(target.argument_expression()));
            let from = write
                .value
                .map(unwrap)
                .filter(|from| from.is(K::ElementAccessExpression))
                .map(|from| unwrap(from.argument_expression()));
            matches!((key, from), (Some(key), Some(from))
                if key.is(K::Identifier)
                    && from.is(K::Identifier)
                    && self.symbol_of(key) == self.symbol_of(from))
        };
        let is_other = |write: &ReplacingWrite<'a>| {
            !keeps_name(write)
                && write.value.is_none_or(|value| self.may_be_function(value))
                && write
                    .target
                    .is_none_or(|target| self.may_be_key(target.argument_expression(), name))
        };
        let is_copied = writes.copies.iter().any(|copy| match &copy.names {
            Some(names) => names.contains(&name),
            None => copy.sources.is_none(),
        });
        if is_copied || writes.unnamed.iter().any(is_other) {
            return None;
        }
        Some(found.into_iter().collect())
    }

    pub fn evaluate_property(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        if let Some(passed) = self.parameters_in_arguments(node) {
            return Value::merge(
                passed
                    .into_iter()
                    .filter_map(|parameter| parameter.name())
                    .map(|name| self.evaluate(name, env)),
            );
        }
        let object = node.expression();
        let Some(name) = self.accessed_name(node) else {
            let private = Some(node)
                .filter(|node| node.is(K::PropertyAccessExpression))
                .and_then(|node| node.name())
                .filter(|name| name.is(K::PrivateIdentifier))
                .and_then(|name| self.private_function(name));
            if let Some(own) = private {
                return Value::of(own);
            }
            let value = self.inside(object, env);
            return match symbol_name(node) {
                Some(symbol) => value.with_name(self.shared.text(&symbol)),
                None => value,
            };
        };
        if let Some(exported) = self.exports_of(object, name) {
            return exported;
        }
        if let Some(fixed) = self.fixed_object(object, env) {
            return match fixed.context.property_of(fixed.object, name) {
                Some(property) => fixed.context.evaluate(property, fixed.env.as_ref()),
                None => Value::unresolved(),
            };
        }
        if let Some((context, value)) = self.passed_member(object, name, env) {
            return context.evaluate(value, None);
        }
        let property = self
            .object_literal_of(object)
            .and_then(|literal| self.property_of(literal, name));
        if let Some(property) = property {
            return if self.is_rewritten(node.file, name) && !self.is_untouched(object) {
                Value::unresolved()
            } else {
                self.evaluate(property, env)
            };
        }
        // `((box) => box.run())({ run: () => 1 })`
        let always = Some(object)
            .filter(|object| object.is(K::Identifier))
            .and_then(|object| self.symbol_of(object))
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&parameter| parameter.is(K::Parameter) && self.is_untouched(object))
            .and_then(|parameter| self.argument_in_place(parameter));
        if let Some(own) = always.and_then(|always| self.property_of(unwrap(always), name)) {
            return self.evaluate(own, env);
        }
        if let Some(method) = self.own_function(node, name) {
            return self.defined_value(node, method, env);
        }
        if let Some(methods) = self.methods_bound_here(node, name) {
            return Value::from(methods.into_iter().map(Target::of).collect::<Vec<_>>());
        }
        if let Some(bind) = self.bind_of_method(object, name) {
            return Value::of(bind);
        }
        if let Some(field) = self.field_of(object, name) {
            return self.context_of(field.file).evaluate(field, None);
        }
        let made = self
            .method_made_by(object, name)
            .or_else(|| self.member_of_namespace(object, name))
            .or_else(|| self.member_of_result(object, name, env));
        if let Some(made) = made {
            return made;
        }
        // Another property than this one may well do something, so do not blame this one.
        let receiver = unwrap(object);
        let holding = Some(receiver)
            .filter(|receiver| receiver.is(K::PropertyAccessExpression))
            .and_then(|receiver| self.set_on_this_before(receiver))
            .unwrap_or(receiver);
        let functions = self.functions_inside(holding, env);
        if functions.is_empty() && is_data_method(name) && self.is_data_in(holding, env) {
            return Value::data();
        }
        if let Some(started) = self.method_of_held(object, name) {
            return started;
        }
        let is_passed =
            !functions.is_empty() && functions.iter().all(|target| target.parameter().is_some());
        if !is_passed {
            return Value::unresolved();
        }
        let holder = Some(holding)
            .filter(|holding| holding.is(K::Identifier))
            .and_then(|holding| self.symbol_of(holding))
            .and_then(|symbol| symbol.value_declaration());
        let of_name = |target: &Target<'a>| {
            let Target::Parameter(target) = target else {
                return target.clone();
            };
            let own = if target.is_new && changes_list(name) {
                self.shared.text(&format!("{name} of a new list"))
            } else {
                name
            };
            Target::Parameter(ParameterTarget {
                name: Some(own),
                is_direct: Some(target.declaration) == holder
                    && !self.is_changed(target.declaration),
                ..*target
            })
        };
        Value::from(functions.iter().map(of_name).collect::<Vec<_>>())
    }

    /// The `bind` of a method that is bound here.
    fn bind_of_method(self, object: Node<'a>, name: &str) -> Option<Node<'a>> {
        let method = unwrap(object);
        if name != "bind" || !method.is(K::PropertyAccessExpression) {
            return None;
        }
        let bound = self.methods_bound_here(method, method.name()?.text())?;
        let bind = self
            .type_at(*bound.first()?)
            .property(name)?
            .value_declaration()?;
        (bind.is(K::MethodSignature) && self.is_standard_library(bind)).then_some(bind)
    }

    /// The operands of an expression that evaluates to one of them.
    pub fn branches_of(self, node: Node<'a>) -> Option<Vec<Node<'a>>> {
        if node.is(K::ConditionalExpression) {
            return Some(if self.is_always_there(node.condition()) {
                vec![node.when_true()]
            } else {
                vec![node.when_true(), node.when_false()]
            });
        }
        if !node.is(K::BinaryExpression) {
            return None;
        }
        match node.operator() {
            // Bundlers write `(0, f)(x)`. And if the left side of `&&` is the value, it is false or empty.
            K::CommaToken | K::AmpersandAmpersandToken | K::EqualsToken => Some(vec![node.right()]),
            K::BarBarToken | K::QuestionQuestionToken => {
                Some(if self.is_always_there(node.left()) {
                    vec![node.left()]
                } else {
                    vec![node.left(), node.right()]
                })
            }
            _ => None,
        }
    }

    /// Whether this is a function that all versions of JavaScript that are in use have, such as `Object.assign` in `Object.assign || copy`.
    fn is_always_there(self, expression: Node<'a>) -> bool {
        self.is_there(expression, 8)
    }

    /// The same, for as many steps, because two modules can import each other.
    fn is_there(self, expression: Node<'a>, steps: usize) -> bool {
        let Some(steps) = steps.checked_sub(1) else {
            return false;
        };
        let node = unwrap(expression);
        if node.is(K::BinaryExpression) && node.operator() == K::BarBarToken {
            return self.is_there(node.left(), steps) || self.is_there(node.right(), steps);
        }
        // `typeof Reflect !== "undefined" && Reflect && Reflect.apply`
        if node.is(K::BinaryExpression) && node.operator() == K::AmpersandAmpersandToken {
            return [node.left(), node.right()]
                .into_iter()
                .all(|part| self.is_there(part, steps) || self.is_defined_global(unwrap(part)));
        }
        if node.is(K::Identifier) {
            return self
                .value_before(node)
                .is_some_and(|value| self.is_there(value, steps));
        }
        // Without this value, the exports of a module are an object, which is there as well.
        if node.is(K::CallExpression) {
            let value = self
                .required_module(node)
                .and_then(|module| self.only_value_in(module));
            return value.is_some_and(|value| {
                !value.is(K::CallExpression) && self.context_of(value.file).is_there(value, steps)
            });
        }
        if !node.is(K::PropertyAccessExpression) || !node.expression().is(K::Identifier) {
            return false;
        }
        // Of a variable of this program, there is no telling whether it has them.
        let is_global = self.symbol_at(node.expression()).is_some_and(|symbol| {
            let mut declarations = symbol.declarations().iter();
            declarations.all(|declaration| declaration.file.is_declaration_file())
        });
        let is_old = |declaration: &Node<'a>| {
            (declaration.is(K::MethodSignature) || declaration.is(K::FunctionDeclaration))
                && declaration.question_token().is_none()
                && is_old_library(&declaration.file.file_name)
        };
        is_global
            && self.symbol_of(node).is_some_and(|symbol| {
                !symbol.declarations().is_empty() && symbol.declarations().iter().all(is_old)
            })
    }

    /// Whether this is a global object of all versions in use, or `typeof` finds that it is there.
    fn is_defined_global(self, node: Node<'a>) -> bool {
        if node.is(K::BinaryExpression) {
            let [left, right] = [unwrap(node.left()), unwrap(node.right())];
            return matches!(
                node.operator(),
                K::ExclamationEqualsEqualsToken | K::ExclamationEqualsToken
            ) && left.is(K::TypeOfExpression)
                && right.is(K::StringLiteral)
                && right.text() == "undefined"
                && self.is_defined_global(unwrap(left.expression()));
        }
        let is_old = |declaration: &Node<'a>| {
            matches!(
                declaration.kind(),
                K::VariableDeclaration | K::ModuleDeclaration | K::InterfaceDeclaration
            ) && declaration.file.is_declaration_file()
        };
        node.is(K::Identifier)
            && self.symbol_at(node).is_some_and(|symbol| {
                let declarations = symbol.declarations();
                declarations.iter().all(is_old)
                    && declarations.iter().any(|declaration| {
                        !declaration.is(K::InterfaceDeclaration)
                            && is_old_library(&declaration.file.file_name)
                    })
            })
    }

    /// The value of a variable that got it before this place, and gets no other one.
    fn value_before(self, name: Node<'a>) -> Option<Node<'a>> {
        let [declaration] = self.symbol_at(name)?.declarations()[..] else {
            return None;
        };
        if !declaration.is(K::VariableDeclaration)
            || !declaration.name()?.is(K::Identifier)
            || self.has_assignments(declaration)
        {
            return None;
        }
        let statement = declaration.outer().outer();
        let block = statement.outer();
        let is_before = statement.is(K::VariableStatement)
            && (block.is(K::SourceFile) || block.is(K::Block))
            && statement.end() <= name.start()
            && is_within(name, block)
            && function_around(name) == function_around(statement);
        declaration.initializer().filter(|_| is_before)
    }
}

/// Whether this is a file such as `lib.es5.d.ts` or `lib.es2015.core.d.ts`.
fn is_old_library(file_name: &str) -> bool {
    let name = crate::syntax::file_name_in(file_name);
    let version = name
        .strip_prefix("lib.es")
        .and_then(|name| name.strip_suffix(".d.ts"));
    version
        .is_some_and(|version| version == "5" || version == "2015" || version.starts_with("2015."))
}

impl<'a> Value<'a> {
    /// The same, for a method with this name of what a parameter gets.
    fn with_name(mut self, name: &'a str) -> Self {
        self.targets = self
            .targets
            .iter()
            .map(|target| match target {
                Target::Parameter(target) => Target::Parameter(ParameterTarget {
                    name: Some(name),
                    ..*target
                }),
                other => other.clone(),
            })
            .collect();
        self
    }
}
