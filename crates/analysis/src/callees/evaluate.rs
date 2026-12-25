//! Finds the functions that an expression can evaluate to.

use super::is_global_getter;
use crate::ownership::is_deferred;
use std::cell::{Cell, RefCell};
use std::hash::Hash;
use std::panic::{AssertUnwindSafe, catch_unwind};

use pure_typescript::{Memory, Node, SignatureKind, SyntaxKind as K, Type, type_flags};
use rustc_hash::FxHashSet;

use super::{Environment, FunctionTarget, Target, Value};
use crate::builtins::Returns;
use crate::context::Context;
use crate::syntax::{
    decorators_of, find_ancestor, is_class_like, is_function_literal, is_javascript,
    is_property_or_element, unwrap,
};

use crate::time_limit::OnDrop;

/// Far more than normal code needs. It keeps functions that return each other from taking forever.
const MAX_STEPS: usize = 1_000;

#[derive(Default)]
pub struct Evaluation<'a> {
    values: Memory<Node<'a>, Value<'a>>,
    /// The same for one call, of which the arguments are known.
    values_for: Memory<(Environment<'a>, Node<'a>), Value<'a>>,
    pub callees: Memory<Node<'a>, Value<'a>>,
    /// The answers that were cut short, although nothing else was being evaluated. Asking again gives the same.
    cut_short: Memory<Node<'a>, Value<'a>>,
    /// The expressions that are being evaluated now, to notice when that goes in circles.
    active: RefCell<FxHashSet<Node<'a>>>,
    pub active_inside: RefCell<FxHashSet<Node<'a>>>,
    /// How often something was left out to end a circle.
    pub cuts: Cell<usize>,
    /// Number of expressions since the first of the active ones.
    steps: Cell<usize>,
}

impl<'a> Evaluation<'a> {
    /// Whether nothing is being evaluated.
    pub fn is_idle(&self) -> bool {
        self.active.borrow().is_empty() && self.active_inside.borrow().is_empty()
    }

    pub fn cut(&self) {
        self.cuts.set(self.cuts.get() + 1);
    }

    /// Counts one more expression, and tells whether there are too many.
    pub fn step(&self) -> bool {
        self.steps.set(self.steps.get() + 1);
        self.steps.get() > MAX_STEPS + 1
    }

    /// Runs something about an expression, unless it is being evaluated already.
    pub fn during<T>(&self, node: Node<'a>, run: impl FnOnce() -> T) -> Option<T> {
        if !self.active.borrow_mut().insert(node) {
            self.cut();
            return None;
        }
        let _done = OnDrop(|| {
            self.active.borrow_mut().remove(&node);
        });
        Some(run())
    }

    pub fn start(&self) {
        self.steps.set(0);
    }
}

impl<'a> Context<'a> {
    /// Finds an answer about code once. It is not kept if something was left out of
    /// it, to end a circle or because of the time limit, as it can be better later.
    pub fn answer_once<Key: Eq + Hash, Answer: Clone>(
        self,
        answers: &Memory<Key, Answer>,
        key: Key,
        find: impl FnOnce() -> Answer,
    ) -> Answer {
        if let Some(known) = answers.known(&key) {
            return known;
        }
        let cuts = self.callees.evaluation.cuts.get();
        let answer = find();
        if self.callees.evaluation.cuts.get() == cuts && !self.is_out_of_time() {
            answers.know(key, answer.clone());
        }
        answer
    }

    pub fn evaluate(self, expression: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        let state = &self.callees.evaluation;
        let node = unwrap(expression);
        let known = match env {
            Some(env) => state.values_for.known(&(env.clone(), node)),
            None => state.values.known(&node),
        };
        if let Some(known) = known {
            return known;
        }
        let is_first = state.is_idle();
        if is_first {
            if let Some(cut_short) = env.map_or_else(|| state.cut_short.known(&node), |_| None) {
                state.cut();
                return cut_short;
            }
            state.start();
        }
        if state.active.borrow().contains(&node) || state.step() || self.is_out_of_time() {
            state.cut();
            return Value::unresolved();
        }
        let cuts = state.cuts.get();
        state.active.borrow_mut().insert(node);
        let value = catch_unwind(AssertUnwindSafe(|| self.evaluate_node(node, env)));
        state.active.borrow_mut().remove(&node);
        let value = value.unwrap_or_else(|_| {
            // TypeScript can fail on the JavaScript of a package. Do not stop for that.
            state.cut();
            Value::unresolved()
        });
        if state.cuts.get() == cuts {
            match env {
                Some(env) => state.values_for.know((env.clone(), node), value.clone()),
                None => state.values.know(node, value.clone()),
            }
        } else if is_first && env.is_none() && !self.is_out_of_time() {
            state.cut_short.know(node, value.clone());
        }
        value
    }

    fn evaluate_node(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        self.written_value(node)
            .or_else(|| self.replaced_import(node, env))
            .unwrap_or_else(|| {
                if is_property_or_element(node) && self.is_of_other_this(node) {
                    Value::unresolved()
                } else {
                    self.value_in_code(node, env)
                }
            })
    }

    /// What the code says, without what a person wrote about it.
    pub fn value_in_code(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        if (is_property_or_element(node) && self.is_replaced_by_others(node))
            || self.is_of_any_key(node)
        {
            return Value::unresolved();
        }
        if let Some(described) = self.described_value(node, env) {
            return described;
        }
        if is_function_literal(node) {
            return Value::from([target_in(node, env)]);
        }
        let definitions = self.resolve_functions(node);
        if !definitions.is_empty() {
            return Value::merge(
                definitions
                    .iter()
                    .map(|&definition| self.defined_value(node, definition, env)),
            );
        }

        if let Some(branches) = self.branches_of(node) {
            let possible: Vec<_> = branches
                .into_iter()
                .filter(|&branch| !self.is_unset_export(branch))
                .collect();
            if possible.is_empty() {
                return Value::unresolved();
            }
            return Value::merge(
                possible
                    .into_iter()
                    .map(|branch| self.evaluate(branch, env)),
            );
        }
        if self.is_list(node) {
            return Value::unresolved();
        }
        let r#type = self.type_at(node);
        if node.is(K::CallExpression) {
            if is_global_getter(node.expression()) {
                return Value::unresolved();
            }
            return self
                .module_value_of(node)
                .unwrap_or_else(|| self.evaluate_result(node, env, None));
        }

        // Methods, such as those of the standard library.
        let declared = self.declarations_of(r#type, SignatureKind::Call);
        if node.is(K::PropertyAccessExpression) && declared.iter().any(Option::is_some) {
            let value = self.declared_values(node, &declared);
            if value.is_unresolved()
                && let Some(name) = node.name()
                && let Some(made) = self.method_made_by(node.expression(), name.text())
            {
                return made;
            }
            return value;
        }

        let value = if node.is(K::Identifier) {
            self.evaluate_variable(node, env)
        } else if is_property_or_element(node) {
            self.evaluate_property(node, env)
        } else {
            Value::unresolved()
        };
        if !value.is_unresolved() || self.is_reassignable(node) {
            return value;
        }

        if is_property_or_element(node) && r#type.is_any() {
            let signatures = self.type_of(node).call_signatures();
            let standard = signatures
                .first()
                .and_then(|signature| signature.declaration())
                .filter(|&declaration| self.is_standard_library(declaration));
            if let Some(standard) = standard {
                return self.standard_value(node, standard);
            }
        }
        // Covers functions without source, such as the standard library.
        self.declared_values(node, &declared)
    }

    /// Whether something in a class can be another function than the one that is
    /// written there, because a decorator gives something else for it.
    pub fn replacing_decorator(self, node: Node<'a>) -> Option<Node<'a>> {
        let gives_nothing = |target: &Target<'a>| {
            target.declaration().is_some_and(|declaration| {
                if declaration.body().is_some() {
                    self.returned_by(declaration).is_empty() && !is_deferred(declaration)
                } else {
                    self.builtin_of(declaration)
                        .is_some_and(|builtin| builtin.returns == Some(Returns::Primitive))
                }
            })
        };
        decorators_of(node).into_iter().find(|decorator| {
            let targets = self.evaluate(decorator.expression(), None).targets;
            targets.is_empty() || !targets.iter().all(gives_nothing)
        })
    }

    /// Whether this is `items[key]`, or `const { [key]: item } = items`, and the key
    /// can be that of a method that every list has, such as `push`.
    pub fn is_of_any_key(self, node: Node<'a>) -> bool {
        if node.is(K::ElementAccessExpression) {
            return self.accessed_name(node).is_none()
                && self
                    .may_be_inherited(self.type_of(node.expression()), node.argument_expression());
        }
        if !node.is(K::Identifier) {
            return false;
        }
        let variable = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|variable| variable.is(K::BindingElement));
        let Some(variable) = variable else {
            return false;
        };
        variable
            .property_name()
            .filter(|name| name.is(K::ComputedPropertyName))
            .is_some_and(|name| {
                self.constant_name(name.expression()).is_none()
                    && self.may_be_inherited(self.type_at(variable.outer()), name.expression())
            })
    }

    /// Whether this is `this.__importStar` where `this` is what a CommonJS module
    /// exports, and that never gets such a property. TypeScript writes this to share
    /// its helpers.
    pub fn is_unset_export(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if node.is(K::BinaryExpression) && node.operator() == K::AmpersandAmpersandToken {
            return unwrap(node.left()).is(K::ThisKeyword) && self.is_unset_export(node.right());
        }
        if !node.is(K::PropertyAccessExpression)
            || !unwrap(node.expression()).is(K::ThisKeyword)
            || !is_javascript(node.file)
        {
            return false;
        }
        let is_inside = node.ancestors().any(|outer| {
            (outer.kind().is_function_like() && !outer.is(K::ArrowFunction)) || is_class_like(outer)
        });
        if is_inside || self.shares_exports(node.file) {
            return false;
        }
        // Something could set it under a name that is not clear, but only if it has the object.
        let writes = self.property_writes(node.file);
        node.name()
            .is_some_and(|name| !writes.by_name.contains_key(name.text()))
    }

    /// The type of an expression, also for `Object[PROTOTYPE]` in JavaScript, where TypeScript takes any text for the name.
    pub fn type_of(self, expression: Node<'a>) -> Type<'a> {
        let node = unwrap(expression);
        let r#type = self.type_at(node);
        if !r#type.is_any() || !is_property_or_element(node) {
            return r#type;
        }
        self.accessed_name(node)
            .and_then(|name| self.type_of(node.expression()).apparent().property(name))
            .map_or(r#type, |property| property.type_at(node))
    }

    /// Whether this can be a method that was bound to one object, by `this.run = this.run.bind(this)`, and then copied to another.
    fn may_be_bound_copy(self, node: Node<'a>) -> bool {
        let Some(name) = self.accessed_name(node) else {
            return false;
        };
        let writes = self.unclear_writes();
        let is_bound = writes.by_name.get(name).is_some_and(|writes| {
            writes.iter().any(|write| {
                write
                    .value
                    .is_some_and(|value| self.is_bound_to_itself(value, name))
            })
        });
        let may_have = |&source: &Node<'a>| {
            let r#type = self.type_at(source);
            is_open(r#type) || r#type.property(name).is_some()
        };
        is_bound
            && writes.copies.iter().any(|copy| {
                copy.names.is_none()
                    && copy
                        .sources
                        .as_ref()
                        .is_none_or(|sources| sources.iter().any(may_have))
            })
    }

    /// Whether a function can be `run.bind(box)`, which has the same type as `run`,
    /// but changes another object than the one it is called on.
    fn may_be_bound(self, expression: Node<'a>, declared: Node<'a>) -> bool {
        if declared.is(K::Constructor) {
            return false;
        }
        let types = self.types_in_program();
        if !types.binds_any && !types.bound.contains(&declared) {
            return false;
        }
        let node = unwrap(expression);
        let symbol = if matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
            self.symbol_of(node)
        } else {
            None
        };
        symbol.is_none_or(|symbol| !symbol.declarations().contains(&declared))
    }

    pub fn declared_values(self, expression: Node<'a>, all: &[Option<Node<'a>>]) -> Value<'a> {
        let values: Vec<_> = all
            .iter()
            .map(|&declared| self.declared_value(expression, declared))
            .collect();
        if values.iter().any(Value::is_unknown) {
            Value::unresolved()
        } else {
            Value::merge(values)
        }
    }

    fn declared_value(self, expression: Node<'a>, declared: Option<Node<'a>>) -> Value<'a> {
        if let Some(declared) = declared {
            if self.is_standard_library(declared) {
                return self.standard_value(expression, declared);
            }
            if declared.body().is_some() {
                // A function that another one returns can hold any callback, which its type does not tell.
                let is_inside = declared
                    .parent()
                    .and_then(|parent| find_ancestor(parent, |node| node.kind().is_function_like()))
                    .is_some();
                if is_inside {
                    return Value::unresolved();
                }
                let value = self.defined_value(unwrap(expression), declared, None);
                return if self.may_be_bound(expression, declared) {
                    value.bound()
                } else {
                    value
                };
            }
        }
        if let Some(described) = self.find_effects(expression) {
            let method = unwrap(expression);
            let overrides = match declared {
                Some(declared) if method.is(K::PropertyAccessExpression) => {
                    self.overrides_from(declared, self.class_declaration_of(method.expression()))
                }
                _ => vec![],
            };
            let itself = self.declaration_for(&described, expression.file);
            let all = std::iter::once(itself).chain(overrides);
            return Value::from(all.map(Target::of).collect::<Vec<_>>());
        }
        match (self.from_library(expression), declared) {
            (Some(value), _) => value,
            (None, Some(declared)) => Value::of(declared),
            (None, None) => Value::unresolved(),
        }
    }

    /// The value of an expression for which TypeScript finds the definition of a function.
    pub fn defined_value(
        self,
        node: Node<'a>,
        definition: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Value<'a> {
        let own = self.context_of(definition.file);
        let holder = definition.outer();
        if self.is_replaceable(node, definition)
            || self.is_replaced_elsewhere(node, definition)
            || self.keeps_arguments(node, definition)
            || self.has_unclear_override(definition)
        {
            return Value::unresolved();
        }
        let is_exact = is_property_or_element(node) && self.is_exactly(node.expression(), holder);
        let mut targets = vec![target_in(definition, env)];
        let overrides = if is_exact {
            self.inherited_overrides(definition)
        } else {
            self.overrides_of(definition)
        };
        targets.extend(overrides.into_iter().map(|each| target_in(each, env)));
        if !is_exact
            && definition.is(K::MethodDeclaration)
            && let Some(name) = definition.name()
        {
            let alike = self.lookalikes_of(holder, name.code());
            if alike.is_unclear {
                return Value::unresolved();
            }
            targets.extend(alike.functions.iter().map(|&each| target_in(each, env)));
        }
        if holder.is(K::ClassDeclaration) && own.is_assigned_variable(holder) {
            return Value::unresolved();
        }
        if definition.is(K::FunctionDeclaration)
            && let Some(later) = own.later_value(definition)
        {
            return own.evaluate(later, None);
        }
        let mut value = Value::from(targets);
        if is_property_or_element(node) && self.may_be_bound_copy(node) {
            value = value.bound();
        }
        Value::merge([vec![value], self.assigned_later(node, definition)].concat())
    }

    /// What `run = ...` puts in place of `function run() { ... }`, which JavaScript allows.
    fn assigned_later(self, node: Node<'a>, definition: Node<'a>) -> Vec<Value<'a>> {
        if !definition.is(K::FunctionDeclaration) {
            return vec![];
        }
        let own = self.context_of(definition.file);
        let assignments = own.assignments_in(definition.file);
        let values = assignments
            .variables
            .get(&definition)
            .map(Vec::as_slice)
            .unwrap_or_default();
        // `function f() { ... } var f = ...`
        if values.is_empty() && own.is_assigned_variable(definition) {
            return vec![Value::unresolved()];
        }
        let value_of = |&value: &Option<Node<'a>>| {
            let Some(value) = value else {
                return Value::unresolved();
            };
            if !own.may_be_function(value) {
                return Value::nothing();
            }
            let found = own.evaluate(value, None);
            // Inside of another function, the value can depend on what that was called with.
            let is_fixed = find_ancestor(value, |node| node.kind().is_function_like()).is_none()
                || found.targets.iter().all(|target| match target {
                    Target::Parameter(_) => false,
                    Target::Function(function) => !own.keeps_arguments(node, function.declaration),
                    _ => true,
                });
            if is_fixed { found } else { Value::unresolved() }
        };
        values.iter().map(value_of).collect()
    }

    /// Whether a method can be another function than the one in its class or object, because something is assigned to it.
    fn is_replaceable(self, node: Node<'a>, definition: Node<'a>) -> bool {
        definition.is(K::MethodDeclaration)
            && node.is(K::PropertyAccessExpression)
            && !is_javascript(definition.file)
            && node
                .name()
                .is_some_and(|name| self.is_rewritten(node.file, name.text()))
    }
}

fn target_in<'a>(declaration: Node<'a>, env: Option<&Environment<'a>>) -> Target<'a> {
    Target::Function(FunctionTarget {
        declaration,
        is_created: false,
        is_bound: false,
        env: env.cloned(),
    })
}

/// Whether nothing is known about the properties of a value of this type.
pub fn is_open(r#type: Type) -> bool {
    r#type.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::TYPE_PARAMETER)
}
