//! Whether something really is a function of the standard library, as its type says.

use crate::ownership::{Written, is_deferred, is_pattern_target};
use std::borrow::Cow;

use pure_typescript::{Node, SignatureKind, Symbol, SyntaxKind as K, type_flags};

use super::closed::is_logical_assignment;
use super::writes::ReplacingWrite;
use super::{Target, Value, extended_by, is_name_of_property};
use crate::context::Context;
use crate::syntax::{
    find_ancestor, function_around, is_assignment_operator, is_class_like, is_function_literal,
    is_indirect, is_javascript, is_property_or_element, outermost, unwrap,
};

/// Far more than normal code needs.
const MAX_DEPTH: usize = 10;

fn is_number(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit())
}

/// The name of a method that has a symbol of the language, as in `list[Symbol.iterator]`.
pub fn symbol_name(node: Node) -> Option<String> {
    if !node.is(K::ElementAccessExpression) {
        return None;
    }
    let code = node.argument_expression().code();
    let name = code.strip_prefix("Symbol.")?;
    let is_word = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    is_word.then(|| format!("[{code}]"))
}

/// Whether a value is put in place as it is. `size += other.size` always gives a text or a number.
fn is_put(value: Node) -> bool {
    let mut part = value;
    while part.outer().is(K::ParenthesizedExpression) {
        part = part.outer();
    }
    let parent = part.outer();
    !parent.is(K::BinaryExpression)
        || matches!(
            parent.operator(),
            K::EqualsToken
                | K::BarBarEqualsToken
                | K::AmpersandAmpersandEqualsToken
                | K::QuestionQuestionEqualsToken
        )
}

impl<'a> Context<'a> {
    fn variable_named(self, node: Node<'a>) -> Option<Node<'a>> {
        if node.is(K::Identifier) {
            self.symbol_of(node)?.value_declaration()
        } else {
            None
        }
    }

    /// Whether a computed name such as `key` in `box[key]` can be this one.
    pub fn may_be_key(self, key: Node<'a>, name: &str) -> bool {
        match self.constant_name(key) {
            Some(known) => known == name,
            None => !self
                .type_at(key)
                .has_flags(type_flags::NUMBER_LIKE | type_flags::ES_SYMBOL_LIKE),
        }
    }

    /// For `(name = "") => name.trim()` in JavaScript, only the default tells that it is a text. It can be anything.
    pub fn is_guessed(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if !node.is(K::Identifier) || !is_javascript(node.file) {
            return false;
        }
        self.variable_named(node).is_some_and(|variable| {
            variable.initializer().is_some()
                && match variable.kind() {
                    K::Parameter => variable.type_node().is_none(),
                    K::BindingElement => true,
                    _ => false,
                }
        })
    }

    /// Whether anything in the code has a function with this name of its own.
    fn has_own_named(self, name: &str) -> bool {
        let writes = self.unclear_writes();
        writes.by_name.contains_key(name) || writes.methods.contains_key(name)
    }

    fn is_object_put(self, value: Node<'a>) -> bool {
        is_put(value) && (!self.is_primitive(value) || self.is_guessed(value))
    }

    /// What else something can be that looks like a text or a number. In JavaScript,
    /// the type of `box.items` in `const box = { items: null }` only comes from its
    /// first value, and nothing checks what is put there later. With a method, it is
    /// only about objects that can have another function with that name. `None` if
    /// that is not known.
    pub fn held_instead(self, expression: Node<'a>, method: Option<&str>) -> Option<Vec<Node<'a>>> {
        let node = unwrap(expression);
        if !is_javascript(node.file) || !(self.is_primitive(node) || self.starts_empty(node)) {
            return Some(vec![]);
        }
        let is_object = |value: &Node<'a>| self.is_object_put(*value);
        if node.is(K::Identifier) {
            let variable = self.variable_named(node).filter(|variable| {
                matches!(
                    variable.kind(),
                    K::VariableDeclaration | K::Parameter | K::BindingElement
                )
            });
            let Some(variable) = variable else {
                return Some(vec![]);
            };
            // `const first = sizes[0]`
            let is_first = |value: &Node<'a>| {
                let value = unwrap(*value);
                is_property_or_element(value) || value.is(K::CallExpression)
            };
            if method.is_none()
                && let Some(first) = variable.initializer().filter(is_first)
                && self.held_instead(first, None).is_none()
            {
                return None;
            }
            let assignments = self.assignments_in(variable.file);
            let Some(assigned) = assignments.variables.get(&variable) else {
                return Some(vec![]);
            };
            if self
                .references_to(variable)
                .iter()
                .any(|&each| is_pattern_target(each))
            {
                return None;
            }
            return Some(
                assigned
                    .iter()
                    .flatten()
                    .copied()
                    .filter(is_object)
                    .collect(),
            );
        }
        if !is_property_or_element(node) {
            let is_unclear = method.is_none() && self.is_taken_from_exposed(node);
            return if is_unclear { None } else { Some(vec![]) };
        }
        if let Some(name) = self.accessed_name(node).filter(|name| !is_number(name)) {
            return self.held_under(node, name, method);
        }
        let list = unwrap(node.expression());
        if self.holds_others(list, 0) || (method.is_none() && self.is_exposed(list, 0)) {
            return None;
        }
        if list.is(K::CallExpression) {
            return Some(vec![]);
        }
        let Some(variable) = self.variable_named(list) else {
            return Some(vec![]);
        };
        let mut found = vec![];
        for &reference in self.references_to(variable).iter() {
            if let Written::These(writes) = self.written_by(reference) {
                found.extend(
                    writes
                        .iter()
                        .filter_map(|write| write.value)
                        .filter(is_object),
                );
            }
        }
        Some(found)
    }

    /// Whether a call takes a value from a list or map that can hold something else than its type
    /// says: `sizes.pop()`.
    fn is_taken_from_exposed(self, node: Node<'a>) -> bool {
        if !node.is(K::CallExpression) {
            return false;
        }
        let called = unwrap(node.expression());
        let name = match called.name() {
            Some(name) if called.is(K::PropertyAccessExpression) => name.text(),
            _ => return false,
        };
        match name {
            // The type of the result only comes from the first value.
            "reduce" | "reduceRight" => {
                let is_other = |value: Node<'a>| self.is_other(value);
                let callback = node.arguments().iter().next().map(unwrap);
                self.is_exposed(called.expression(), 0)
                    || callback.is_some_and(|callback| {
                        !is_function_literal(callback)
                            || self.returned_by(callback).iter().copied().any(is_other)
                    })
            }
            "at" | "find" | "findLast" | "get" | "pop" | "shift" => {
                self.is_exposed(called.expression(), 0)
            }
            _ => false,
        }
    }

    fn is_other(self, value: Node<'a>) -> bool {
        value.is(K::SpreadElement)
            || (!self.is_primitive(value) && !self.is_data_type(self.type_at(value)))
            || self.is_guessed(value)
    }

    /// Whether code can put anything in a list or map without a trace, because it does more with it
    /// than reading what is inside: `put(list, 0, run)`.
    fn is_exposed(self, collection: Node<'a>, depth: usize) -> bool {
        let node = unwrap(collection);
        if depth > MAX_DEPTH {
            return true;
        }
        let next = |value: Node<'a>| self.is_exposed(value, depth + 1);
        match node.kind() {
            K::CallExpression => {
                let called = unwrap(node.expression());
                called.is(K::PropertyAccessExpression)
                    && ((called
                        .name()
                        .is_some_and(|name| matches!(name.text(), "add" | "set"))
                        && node.arguments().iter().any(|value| self.is_other(value)))
                        || next(called.expression()))
            }
            K::ArrayLiteralExpression => node.elements().iter().any(|element| {
                if element.is(K::SpreadElement) {
                    next(element.expression())
                } else {
                    self.is_other(element)
                }
            }),
            K::Identifier => {
                let Some(variable) = self.variable_named(node) else {
                    return false;
                };
                let assignments = self.assignments_in(variable.file);
                let assigned = assignments.variables.get(&variable);
                (variable.is(K::VariableDeclaration) && variable.initializer().is_some_and(next))
                    || assigned
                        .into_iter()
                        .flatten()
                        .any(|value| value.is_none_or(next))
                    || self
                        .references_to(variable)
                        .iter()
                        .any(|&reference| self.exposes(reference))
            }
            _ if is_property_or_element(node) => next(node.expression()),
            _ => false,
        }
    }

    fn exposes(self, reference: Node<'a>) -> bool {
        const READS: [&str; 34] = [
            "at",
            "concat",
            "entries",
            "every",
            "filter",
            "find",
            "findIndex",
            "findLast",
            "findLastIndex",
            "flat",
            "flatMap",
            "forEach",
            "get",
            "has",
            "includes",
            "indexOf",
            "join",
            "keys",
            "lastIndexOf",
            "length",
            "map",
            "pop",
            "reduce",
            "reduceRight",
            "reverse",
            "shift",
            "size",
            "slice",
            "some",
            "sort",
            "toReversed",
            "toSorted",
            "toString",
            "values",
        ];
        let own = outermost(reference);
        let around = own.outer();
        match around.kind() {
            K::PropertyAccessExpression => {
                let Some(name) = around.name().map(|name| name.text()) else {
                    return true;
                };
                let call = outermost(around).outer();
                let is_called = call.is(K::CallExpression) && unwrap(call.expression()) == around;
                let is_put = is_called
                    && matches!(
                        name,
                        "add"
                            | "clear"
                            | "copyWithin"
                            | "delete"
                            | "fill"
                            | "push"
                            | "set"
                            | "splice"
                            | "unshift"
                    )
                    && !call.arguments().iter().any(|value| self.is_other(value));
                !(is_put
                    || READS.contains(&name) && (is_called || matches!(name, "length" | "size")))
            }
            K::ElementAccessExpression if unwrap(around.expression()) == reference => {
                let mut place = around;
                while is_property_or_element(outermost(place).outer())
                    && unwrap(outermost(place).outer().expression()) == place
                {
                    place = outermost(place).outer();
                }
                let write = outermost(place).outer();
                is_pattern_target(place)
                    || (write.is(K::BinaryExpression)
                        && unwrap(write.left()) == place
                        && is_assignment_operator(write.operator())
                        && is_put(write.right())
                        && self.is_other(write.right()))
            }
            // `other[list]`, and `list = [1]`, of which the value counts
            K::ElementAccessExpression
            | K::ForOfStatement
            | K::ForInStatement
            | K::SpreadElement
            | K::PrefixUnaryExpression
            | K::TypeOfExpression
            | K::ExpressionStatement
            | K::IfStatement => false,
            K::VariableDeclaration => around.name() != Some(reference),
            K::BinaryExpression => {
                let is_value = unwrap(around.right()) == reference;
                is_value
                    && (is_assignment_operator(around.operator())
                        || matches!(
                            around.operator(),
                            K::BarBarToken | K::AmpersandAmpersandToken | K::QuestionQuestionToken
                        ))
            }
            _ => true,
        }
    }

    /// Whether something else is put in a list than its type says. The type of `[1].concat(others)`
    /// does not tell what is in `others`.
    pub fn holds_others(self, list: Node<'a>, depth: usize) -> bool {
        let node = unwrap(list);
        if depth > MAX_DEPTH {
            return true;
        }
        if node.is(K::CallExpression) {
            let called = unwrap(node.expression());
            if !called.is(K::PropertyAccessExpression) {
                return false;
            }
            let is_adding = called.name().is_some_and(|name| {
                matches!(name.text(), "concat" | "fill" | "toSpliced" | "with")
            });
            return (is_adding && node.arguments().iter().any(|value| self.is_other(value)))
                || self.holds_others(called.expression(), depth + 1);
        }
        let Some(variable) = self.variable_named(node) else {
            return false;
        };
        let is_added = |&reference: &Node<'a>| {
            let method = outermost(reference).outer();
            let call = outermost(method).outer();
            method.is(K::PropertyAccessExpression)
                && call.is(K::CallExpression)
                && unwrap(call.expression()) == method
                && method.name().is_some_and(|name| {
                    matches!(name.text(), "fill" | "push" | "splice" | "unshift")
                })
                && call.arguments().iter().any(|value| self.is_other(value))
        };
        variable
            .initializer()
            .is_some_and(|value| self.holds_others(value, depth + 1))
            || self.references_to(variable).iter().any(is_added)
    }

    fn held_under(
        self,
        node: Node<'a>,
        name: &'a str,
        method: Option<&str>,
    ) -> Option<Vec<Node<'a>>> {
        let property = self.type_of(node.expression()).property(name);
        let writes = self.unclear_writes();
        let written = writes.by_name.get(name).into_iter().flatten();
        let is_own = |write: &&ReplacingWrite<'a>| {
            write
                .target
                .is_some_and(|target| self.type_of(target.expression()).property(name) == property)
        };
        let (own, others): (Vec<_>, Vec<_>) = written.partition(is_own);
        // `box.run ||= run` puts it there too.
        let is_put_if_empty = |target: Node<'a>| {
            let write = outermost(target).outer();
            write.is(K::BinaryExpression)
                && is_logical_assignment(write.operator())
                && self.is_object_put(write.right())
        };
        let is_unclear = |write: &&ReplacingWrite<'a>| {
            write.value.is_none()
                && write
                    .target
                    .is_some_and(|target| is_pattern_target(target) || is_put_if_empty(target))
        };
        if own.iter().any(is_unclear) {
            return None;
        }
        // In `trim() { this.name.trim(); }`, `this` can also be an object of a subclass, or anything that something else passes.
        if method.is_none_or(|method| self.has_own_named(method)) {
            let is_other = |write: &&ReplacingWrite<'a>| {
                write.value.is_none_or(|value| self.is_object_put(value))
            };
            if others.iter().any(is_other) || self.is_put_unclearly(name) {
                return None;
            }
            let is_other_member = |&member: &Node<'a>| {
                if property.is_some_and(|property| property.declarations().contains(&member)) {
                    return false;
                }
                match member.kind() {
                    K::SetAccessor => false,
                    K::GetAccessor => self
                        .returned_by(member)
                        .iter()
                        .any(|&value| self.is_object_put(value)),
                    K::PropertyDeclaration | K::PropertyAssignment => member
                        .initializer()
                        .is_some_and(|value| self.is_object_put(value)),
                    _ => true,
                }
            };
            let members = writes.methods.get(name);
            if members.is_some_and(|members| members.iter().any(is_other_member)) {
                return None;
            }
        }
        let values = own.iter().filter_map(|write| write.value);
        Some(values.filter(|&value| self.is_object_put(value)).collect())
    }

    /// Whether an object can get under a name without that name being written there:
    /// `Object.assign(box, { name: other })` and `box[key] = other`.
    fn is_put_unclearly(self, name: &str) -> bool {
        let writes = self.unclear_writes();
        let is_unnamed = |write: &ReplacingWrite<'a>| {
            write
                .target
                .is_none_or(|target| self.may_be_key(target.argument_expression(), name))
                && write.value.is_none_or(|value| self.is_object_put(value))
        };
        if writes.unnamed.iter().any(is_unnamed) {
            return true;
        }
        !writes.copies.is_empty()
            && writes
                .members
                .get(name)
                .into_iter()
                .flatten()
                .any(|member| {
                    !member.is(K::PropertyAssignment)
                        || member
                            .initializer()
                            .is_none_or(|value| self.is_object_put(value))
                })
    }

    pub fn may_hold_object(self, expression: Node<'a>) -> bool {
        self.held_instead(expression, None)
            .is_none_or(|held| !held.is_empty())
    }

    /// A function of the standard library. For a method, that is what the type of the
    /// object says, but the object can have another one: because the program replaces
    /// it, because of a class that extends `Map`, or because TypeScript accepts any
    /// object with a `get` for `Pick<Map<string, number>, "get">`.
    pub fn standard_value(self, expression: Node<'a>, declared: Node<'a>) -> Value<'a> {
        self.standard_value_in(expression, declared, 0)
    }

    fn standard_value_in(
        self,
        expression: Node<'a>,
        declared: Node<'a>,
        depth: usize,
    ) -> Value<'a> {
        let value = || Value::of(declared);
        let node = unwrap(expression);
        let is_name = node.is(K::Identifier);
        let is_deep = depth > MAX_DEPTH;
        let next = |expression: Node<'a>| {
            self.context_of(expression.file)
                .standard_value_in(expression, declared, depth + 1)
        };
        let declaration = if is_name || node.is(K::PropertyAccessExpression) {
            self.symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
        } else {
            None
        };
        // `sizes.Box` for `import * as sizes` is a variable too.
        let variable = declaration.filter(|declaration| {
            (is_name || declaration.is(K::VariableDeclaration))
                && !declaration.file.is_declaration_file()
        });
        if let Some(variable) = variable {
            // `const bind = require("./bind")` and `import bind from "./bind"`
            let file = if is_name {
                self.required_module(node)
            } else {
                None
            };
            let exported = match file {
                Some(file) => self.only_value_in(file),
                None => variable
                    .is(K::ExportAssignment)
                    .then(|| variable.expression()),
            };
            if let Some(exported) = exported.filter(|_| !is_deep) {
                return next(exported);
            }
            if self.is_taken_from_library(variable) {
                return value();
            }
            // `const Box = boxes[0]` is what is in there.
            if variable.is(K::ClassDeclaration) {
                return match extended_by(variable).filter(|_| !is_deep) {
                    Some(base) => next(base),
                    None => Value::unresolved(),
                };
            }
            let own = self.context_of(variable.file);
            let initializer = Some(variable)
                .filter(|variable| variable.is(K::VariableDeclaration) && !is_deep)
                .and_then(|variable| variable.initializer())
                .filter(|_| {
                    self.keeps_initial_value(variable)
                        || own.is_only_replaced_by_unused_functions(variable)
                });
            return match initializer {
                Some(initializer) => next(initializer),
                None => Value::unresolved(),
            };
        }
        // `new Box()` runs the constructor of `Map` for `class Box extends Map {}`.
        if matches!(node.kind(), K::SuperKeyword | K::ClassExpression) {
            let base = find_ancestor(node, is_class_like).and_then(extended_by);
            return match base {
                Some(base) => self.standard_value_in(base, declared, depth + 1),
                None => Value::unresolved(),
            };
        }
        if let Some(branches) = self.branches_of(node).or_else(|| self.results_of(node)) {
            let kind = if declared.is(K::ConstructSignature) {
                SignatureKind::Construct
            } else {
                SignatureKind::Call
            };
            let of_branch = |branch: Node<'a>| {
                let signatures = self.type_of(branch).signatures(kind);
                let own = signatures
                    .first()
                    .and_then(|signature| signature.declaration());
                self.standard_value_in(branch, own.unwrap_or(declared), depth + 1)
            };
            return Value::merge(
                branches
                    .into_iter()
                    .filter(|&branch| self.may_be_function(branch))
                    .map(of_branch),
            );
        }
        let name = if is_property_or_element(node) {
            symbol_name(node)
                .map(Cow::Owned)
                .or_else(|| self.accessed_name(node).map(Cow::Borrowed))
        } else {
            None
        };
        let Some(name) = name.filter(|name| !is_number(name)) else {
            // `Math[name]()`, but not `list[0]()`, which can be anything with the same type.
            let is_of_library = node.is(K::ElementAccessExpression)
                && self
                    .checked_symbol(node.expression())
                    .is_some_and(|holder| self.is_of_library(holder));
            return if is_name || is_of_library {
                value()
            } else {
                Value::unresolved()
            };
        };
        let object = unwrap(node.expression());
        // Changing `Math` or `Array.prototype` is an effect of its own.
        if self.is_shared(object) || self.is_new_object(object, &name) {
            return value();
        }
        let Some(held) = self.held_instead(object, Some(&name)) else {
            return Value::unresolved();
        };
        let is_known = |other: Node<'a>| {
            if self.is_guessed(other) {
                !self.has_own_named(&name)
            } else {
                self.is_primitive(other) || self.is_data(other)
            }
        };
        if (self.is_guessed(object) && !is_known(object))
            || !held.into_iter().all(is_known)
            || (self.is_outdated(object) && self.has_own_named(&name))
        {
            return Value::unresolved();
        }
        let starts_as_other = object.is(K::Identifier)
            && self
                .symbol_of(object)
                .and_then(|symbol| symbol.value_declaration())
                .is_some_and(|variable| self.starts_as_other(variable, &name, 0));
        if starts_as_other {
            return Value::unresolved();
        }
        let r#type = self.type_of(object).non_nullable();
        if r#type.has_flags(
            type_flags::STRING_LIKE
                | type_flags::NUMBER_LIKE
                | type_flags::BIG_INT_LIKE
                | type_flags::BOOLEAN_LIKE
                | type_flags::ES_SYMBOL_LIKE
                | type_flags::ANY
                | type_flags::UNKNOWN,
        ) {
            return value();
        }
        let Some(others) = self.stand_ins_for(r#type, &name) else {
            return Value::unresolved();
        };
        if self.is_standard_replaced(node) {
            return Value::unresolved();
        }
        if others.is_empty() || self.is_made_in_place(object, &name) {
            return value();
        }
        Value::from(
            std::iter::once(declared)
                .chain(others.iter().copied())
                .map(Target::of)
                .collect::<Vec<_>>(),
        )
    }

    /// `const { floor } = Math`
    fn is_taken_from_library(self, variable: Node<'a>) -> bool {
        if !variable.is(K::BindingElement)
            || variable.dot_dot_dot_token().is_some()
            || variable.initializer().is_some()
            || self.is_assigned_variable(variable)
        {
            return false;
        }
        let pattern = variable.outer();
        let holder = Some(pattern.outer())
            .filter(|holder| {
                pattern.is(K::ObjectBindingPattern) && holder.is(K::VariableDeclaration)
            })
            .and_then(|holder| holder.initializer())
            .and_then(|from| self.checked_symbol(from));
        holder.is_some_and(|holder| holder.name() == "globalThis" || self.is_of_library(holder))
    }

    /// Whether only functions that nothing in the program calls assign to a variable, as in `export const setType = (type) => { Type = type; }`.
    fn is_only_replaced_by_unused_functions(self, variable: Node<'a>) -> bool {
        let is_unused = |&value: &Option<Node<'a>>| {
            let maker = value
                .and_then(function_around)
                .filter(|maker| maker.is(K::FunctionDeclaration));
            let Some((maker, own)) = maker.and_then(|maker| Some((maker, maker.name()?))) else {
                return false;
            };
            let names = self.unclear_writes().names.get(own.text());
            names.into_iter().flatten().all(|&name| {
                let parent = name.outer();
                name == own
                    || (parent.is(K::ExportSpecifier) && parent.property_name().is_none())
                    || (!is_name_of_property(name) && self.variable_named(name) != Some(maker))
            })
        };
        self.assignments_in(variable.file)
            .variables
            .get(&variable)
            .is_none_or(|values| values.iter().all(is_unused))
    }

    /// What a call can give, if that can be read.
    pub fn results_of(self, node: Node<'a>) -> Option<Vec<Node<'a>>> {
        if !node.is(K::CallExpression) {
            return None;
        }
        let callee = self.callee_of(node, None);
        if !callee.captured.is_empty() {
            return None;
        }
        let mut results = vec![];
        for target in callee.targets.iter() {
            let declaration = target
                .declaration()
                .filter(|&each| each.body().is_some() && !is_deferred(each))?;
            results.extend_from_slice(&self.returned_by(declaration));
        }
        (!results.is_empty()).then_some(results)
    }

    /// The same, with the arguments of this call for what the function returns of those.
    pub fn results_given_by(self, call: Node<'a>) -> Option<Vec<Node<'a>>> {
        let arguments = call.arguments();
        if is_indirect(call) || arguments.iter().any(|each| each.is(K::SpreadElement)) {
            return None;
        }
        let given = |result: Node<'a>| {
            let parameter = self
                .variable_named(unwrap(result))
                .filter(|each| each.is(K::Parameter));
            let Some(parameter) = parameter else {
                return Some(result);
            };
            let function = parameter.outer();
            let is_plain = parameter.name().is_some_and(|name| name.is(K::Identifier))
                && parameter.dot_dot_dot_token().is_none()
                && parameter.initializer().is_none()
                && !self.is_assigned_variable(parameter)
                && !self.uses_arguments(function)
                && self.returned_by(function).contains(&result);
            if !is_plain {
                return None;
            }
            arguments.get(function.parameters().position(parameter)?)
        };
        self.results_of(call)?.into_iter().map(given).collect()
    }

    /// Whether this is something like `Math`, `Map` or `Array.prototype`, which all code shares.
    pub fn is_shared(self, object: Node<'a>) -> bool {
        let is_prototype = object.is(K::PropertyAccessExpression)
            && object.name().is_some_and(|name| name.text() == "prototype");
        let node = if is_prototype {
            unwrap(object.expression())
        } else {
            object
        };
        self.variable_named(node)
            .is_some_and(|declaration| self.is_standard_library(declaration))
    }

    pub fn checked_symbol(self, expression: Node<'a>) -> Option<Symbol<'a>> {
        let r#type = self.type_at(expression);
        if r#type.is_array_like() {
            None
        } else {
            r#type.symbol()
        }
    }

    pub fn is_of_library(self, symbol: Symbol<'a>) -> bool {
        let mut declarations = symbol.declarations().iter();
        declarations.any(|&declaration| self.is_standard_library(declaration))
    }

    /// Whether an expression makes an object that has no methods but those of the language: `[]`, `{}` or `new Map()`.
    pub fn is_new_object(self, node: Node<'a>, name: &str) -> bool {
        match node.kind() {
            K::NewExpression => {
                let class = node.expression();
                class.is(K::Identifier)
                    && self.class_of(class).is_none()
                    && !self.is_reassignable(class)
                    && self
                        .variable_named(class)
                        .is_some_and(|declaration| declaration.file.is_declaration_file())
            }
            K::ObjectLiteralExpression => node.properties().iter().all(|property| {
                property.name().is_some_and(|own| {
                    !own.is(K::ComputedPropertyName)
                        && own.text() != "__proto__"
                        && own.text() != name
                })
            }),
            K::ArrayLiteralExpression | K::RegularExpressionLiteral => true,
            _ => is_function_literal(node),
        }
    }
}
