//! Finds the functions that an expression can evaluate to.

use super::{is_global_getter, is_name_of_property};
use crate::ownership::is_deferred;
use std::panic::{AssertUnwindSafe, catch_unwind};

use pure_typescript::{Memory, Node, SignatureKind, SyntaxKind as K, Type, Visit, type_flags};

use rustc_hash::FxHashSet;

use super::{Environment, FunctionTarget, Target, Value};
use crate::builtins::Returns;
use crate::context::Context;
use crate::syntax::{
    decorators_of, find_ancestor, is_class_like, is_function_literal, is_javascript,
    is_property_or_element, is_string_literal_like, unwrap,
};

#[derive(Default)]
pub struct Evaluation<'a> {
    values: Memory<Node<'a>, Value<'a>>,
    /// The same for one call, of which the arguments are known.
    values_for: Memory<(Environment<'a>, Node<'a>), Value<'a>>,
    pub callees: Memory<Node<'a>, Value<'a>>,
}

impl<'a> Context<'a> {
    pub fn evaluate(self, expression: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        let state = self.evaluation();
        let node = unwrap(expression);
        let find = || {
            if env.is_some() {
                self.shared.time_limit.count_value();
            }
            if self.is_out_of_time() {
                return Value::unresolved();
            }
            // TypeScript can fail on the JavaScript of a package. Do not stop for that.
            catch_unwind(AssertUnwindSafe(|| self.evaluate_node(node, env)))
                .unwrap_or_else(|_| Value::unresolved())
        };
        match env {
            Some(env) => {
                let key = (env.clone(), node);
                state.values_for.get_or(key, Value::unresolved, find)
            }
            None => state.values.get_or(node, Value::unresolved, find),
        }
    }

    /// What is known about values. While looking for everything that a value can be, other answers count.
    pub(super) fn evaluation(self) -> &'a Evaluation<'a> {
        let callees = &self.data().callees;
        if callees.closed.is_searching() {
            &callees.open_evaluation
        } else {
            &callees.evaluation
        }
    }

    fn evaluate_node(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        let value = self.evaluate_open(node, env);
        if !self.is_closed() || self.is_searching() {
            return value;
        }
        let may_be_replaced = self.may_be_replaced_in_made(node, &value);
        if !may_be_replaced && !value.targets.iter().any(Target::is_unresolved) {
            return value;
        }
        let Some(named) = self.followed(node) else {
            return if may_be_replaced {
                Value::unresolved()
            } else {
                value
            };
        };
        // What is known is a part of that, unless it comes with what it keeps.
        let is_known = |target: &&Target<'a>| !target.is_unresolved();
        let known = Value::new(
            value
                .targets
                .iter()
                .filter(is_known)
                .cloned()
                .collect::<Vec<_>>(),
            value.captured,
        );
        Value::merge([known, named])
    }

    /// The same, without following values through all code that runs.
    pub fn evaluate_open(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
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
            || self.is_replaced_part(node)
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
        if is_inside {
            return false;
        }
        // No object has something like this from the start, unlike `__proto__` and `toString`.
        let is_helper = node
            .name()
            .is_some_and(|name| name.text().starts_with("__") && !name.text().ends_with("__"));
        if is_helper && is_first_to_run(node) {
            return true;
        }
        if self.shares_exports(node.file) {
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
        if !self.bound_functions().may_have(declared) {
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

/// Whether nothing but definitions of functions ran in the module before this, so that its exports are still empty.
/// Compilers write their helpers like that at the start of a file.
fn is_first_to_run(node: Node) -> bool {
    let is_statement = |node: &Node| node.outer().is(K::SourceFile);
    let Some(statement) = node.ancestors().find(is_statement) else {
        return false;
    };
    let defined: FxHashSet<_> = node
        .file
        .root()
        .statements()
        .iter()
        .filter(|each| each.is(K::FunctionDeclaration))
        .filter_map(|function| Some(function.name()?.text()))
        .collect();
    for each in node.file.root().statements().iter() {
        let is_prologue =
            each.is(K::ExpressionStatement) && is_string_literal_like(each.expression());
        let is_definition = || {
            each.is(K::VariableStatement)
                && each
                    .declaration_list()
                    .declarations()
                    .iter()
                    .all(only_defines)
                && !uses_exports(each, &defined)
        };
        if !is_prologue && !is_definition() {
            return false;
        }
        if each == statement {
            return true;
        }
    }
    false
}

fn only_defines(variable: Node) -> bool {
    variable.name().is_some_and(|name| name.is(K::Identifier))
        && variable.initializer().is_none_or(only_gives_function)
}

/// Whether this runs no code but that of `(function () { ... })()`.
fn only_gives_function(value: Node) -> bool {
    let node = unwrap(value);
    match node.kind() {
        K::BinaryExpression => {
            matches!(
                node.operator(),
                K::AmpersandAmpersandToken | K::BarBarToken | K::QuestionQuestionToken
            ) && only_gives_function(node.left())
                && only_gives_function(node.right())
        }
        K::ConditionalExpression => [node.condition(), node.when_true(), node.when_false()]
            .into_iter()
            .all(only_gives_function),
        K::PropertyAccessExpression => {
            let object = unwrap(node.expression());
            object.is(K::ThisKeyword) || (object.is(K::Identifier) && object.text() == "Object")
        }
        K::CallExpression => {
            is_function_literal(unwrap(node.expression())) && node.arguments().is_empty()
        }
        K::ThisKeyword => true,
        _ => is_function_literal(node),
    }
}

/// Whether code could get at the exports of its module, by itself or with a function that is defined elsewhere in the module.
fn uses_exports(code: Node, defined: &FxHashSet<&str>) -> bool {
    let mut is_used = false;
    code.visit(&mut |node| {
        is_used = is_used
            || (node.is(K::Identifier)
                && !is_name_of_property(node)
                && (matches!(
                    node.text(),
                    "exports" | "module" | "require" | "arguments" | "eval"
                ) || defined.contains(node.text()))
                && !is_parameter(node))
            // In an arrow function, that is still the exports.
            || (node.is(K::ThisKeyword)
                && node.ancestors().any(|outer| outer.is(K::ArrowFunction)));
        if is_used {
            Visit::Skip
        } else {
            Visit::Continue
        }
    });
    is_used
}

/// Whether a function around this has a parameter with this name.
fn is_parameter(name: Node) -> bool {
    name.ancestors()
        .filter(|outer| outer.kind().is_function_like())
        .any(|function| {
            function.parameters().iter().any(|parameter| {
                parameter
                    .name()
                    .is_some_and(|own| own.is(K::Identifier) && own.text() == name.text())
            })
        })
}
