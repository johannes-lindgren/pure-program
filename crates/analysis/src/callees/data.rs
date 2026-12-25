//! Whether a value is a text, a number or a list of those, of which all methods are built in.

use crate::ownership::is_deferred;
use std::cell::RefCell;

use indexmap::IndexSet;
use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};
use rustc_hash::FxBuildHasher;

use super::{Environment, Target, is_loop_variable, is_run_in_place};
use crate::context::Context;
use crate::syntax::{
    find_ancestor, function_around, is_function_literal, is_property_or_element,
    is_string_literal_like, unwrap,
};

/// The parameters for which it is up to what is passed.
pub type Needs<'a> = RefCell<IndexSet<Node<'a>, FxBuildHasher>>;

/// When a method of texts, numbers and lists gives such a value again. What it does is in the catalog.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GivesData {
    Always,
    IfPassedData,
    IfCallbacksGiveData,
}

fn data_method(name: &str) -> Option<GivesData> {
    match name {
        "at" | "charAt" | "charCodeAt" | "codePointAt" | "endsWith" | "every" | "filter"
        | "find" | "findIndex" | "findLast" | "findLastIndex" | "includes" | "indexOf" | "join"
        | "lastIndexOf" | "localeCompare" | "match" | "normalize" | "pop" | "repeat"
        | "replace" | "replaceAll" | "reverse" | "search" | "shift" | "slice" | "some" | "sort"
        | "split" | "startsWith" | "substr" | "substring" | "toExponential" | "toFixed"
        | "toLowerCase" | "toPrecision" | "toReversed" | "toSorted" | "toString"
        | "toUpperCase" | "trim" | "trimEnd" | "trimLeft" | "trimRight" | "trimStart" => {
            Some(GivesData::Always)
        }
        "concat" | "fill" | "padEnd" | "padStart" | "push" | "splice" | "toSpliced" | "unshift"
        | "with" => Some(GivesData::IfPassedData),
        "flatMap" | "map" | "reduce" | "reduceRight" => Some(GivesData::IfCallbacksGiveData),
        _ => None,
    }
}

/// Whether it gives such a value again, in some cases.
pub fn may_give_data(name: &str) -> bool {
    data_method(name).is_some()
}

pub fn is_data_method(name: &str) -> bool {
    may_give_data(name) || name == "forEach"
}

/// Whether such a method gives a new list.
pub fn gives_new(name: &str) -> bool {
    matches!(
        name,
        "concat"
            | "filter"
            | "flatMap"
            | "map"
            | "match"
            | "slice"
            | "split"
            | "toReversed"
            | "toSorted"
            | "toSpliced"
            | "with"
    )
}

/// Whether such a method gives the list itself.
pub fn gives_itself(name: &str) -> bool {
    matches!(name, "fill" | "reverse" | "sort")
}

/// Whether such a method changes the list.
pub fn changes_list(name: &str) -> bool {
    matches!(
        name,
        "fill" | "pop" | "push" | "reverse" | "shift" | "sort" | "splice" | "unshift"
    )
}

/// The list that such a method changes.
pub fn list_changed_by(call: Node) -> Option<Node> {
    let method = Some(call)
        .filter(|call| call.is(K::CallExpression))
        .map(|call| unwrap(call.expression()))
        .filter(|method| method.is(K::PropertyAccessExpression))?;
    changes_list(method.name()?.text()).then(|| method.expression())
}

/// The parts of `a, b, c`.
fn comma_parts(expression: Node) -> Vec<Node> {
    let node = unwrap(expression);
    if node.is(K::BinaryExpression) && node.operator() == K::CommaToken {
        [comma_parts(node.left()), comma_parts(node.right())].concat()
    } else {
        vec![node]
    }
}

fn is_assignment(node: Node) -> bool {
    node.is(K::BinaryExpression) && node.operator() == K::EqualsToken
}

/// The call that a function is written in as an argument, and that argument.
pub fn call_with(callback: Node) -> Option<(Node, Node)> {
    if !is_function_literal(callback) {
        return None;
    }
    let mut argument = callback;
    while argument.outer().is(K::ParenthesizedExpression) {
        argument = argument.outer();
    }
    let call = argument.outer();
    call.is(K::CallExpression).then_some((call, argument))
}

impl<'a> Context<'a> {
    /// Whether the types only tell about functions of the standard library, with names that pass a test.
    pub fn calls_standard(self, call: Node<'a>, is_meant: impl Fn(&str) -> bool) -> bool {
        self.declarations_called(call).into_iter().all(|declared| {
            declared.is_some_and(|declared| {
                self.is_standard_library(declared) && is_meant(&self.name_of(declared))
            })
        })
    }

    /// Whether a method that is called on a text, number or list of those gives such a value too.
    pub fn gives_data(
        self,
        call: Node<'a>,
        env: Option<&Environment<'a>>,
        needs: &Needs<'a>,
    ) -> bool {
        let method = unwrap(call.expression());
        if !method.is(K::PropertyAccessExpression) {
            return false;
        }
        let is_passed_data = |argument: Node<'a>| self.is_data_for(argument, env, Some(needs));
        match method.name().and_then(|name| data_method(name.text())) {
            None => false,
            Some(GivesData::Always) => true,
            Some(GivesData::IfPassedData) => call.arguments().iter().all(is_passed_data),
            Some(GivesData::IfCallbacksGiveData) => {
                let Some(callback) = call.arguments().first().map(unwrap) else {
                    return false;
                };
                is_function_literal(callback)
                    && !is_deferred(callback)
                    && self
                        .returned_by(callback)
                        .iter()
                        .all(|&value| is_passed_data(value))
                    && call.arguments().iter().skip(1).all(is_passed_data)
            }
        }
    }

    /// Whether a value is a text, a number or the like, or a list of only those.
    pub fn is_data(self, expression: Node<'a>) -> bool {
        self.is_data_for(expression, None, None)
    }

    pub fn is_data_in(self, expression: Node<'a>, env: Option<&Environment<'a>>) -> bool {
        self.is_data_for(expression, env, None)
    }

    /// If that is up to what is passed for some parameters, those are added to `needs`.
    pub fn is_data_for(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
        needs: Option<&Needs<'a>>,
    ) -> bool {
        self.is_data_after(expression, env, needs, &[])
    }

    fn is_data_after(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
        needs: Option<&Needs<'a>>,
        seen: &[Node<'a>],
    ) -> bool {
        let node = if expression.is(K::SpreadElement) {
            unwrap(expression.expression())
        } else {
            unwrap(expression)
        };
        if seen.contains(&node) || seen.len() > 20 {
            return false;
        }
        let seen = [seen, &[node]].concat();
        let inside = |part: Node<'a>| self.is_data_after(part, env, needs, &seen);
        if self
            .methods_given_by(node)
            .is_some_and(|methods| !methods.is_empty())
        {
            return false;
        }
        let r#type = self.type_at(node);
        let has_type = !r#type.is_any() && self.is_data_type(r#type);
        if has_type || (self.starts_empty(node) && !self.is_guessed(node)) {
            return self.held_instead(node, None).is_some_and(|held| {
                held.into_iter()
                    .all(|value| self.is_guessed(value) || inside(value))
            });
        }
        if node.is(K::ArrayLiteralExpression) {
            return node.elements().iter().all(inside);
        }
        if !r#type.is_any() {
            return false;
        }
        if let Some(branches) = self.branches_of(node) {
            return branches.into_iter().all(inside);
        }
        // `+` gives a text or a number, whatever it gets.
        if node.is(K::BinaryExpression) {
            return node.operator() == K::PlusToken;
        }
        if node.is(K::CallExpression) {
            return self.gives_only_data(node, env, needs);
        }
        if let Some(set) = self.set_on_this_before(node) {
            return inside(set);
        }
        if is_property_or_element(node) {
            let is_meant = if node.is(K::ElementAccessExpression) {
                let index = node.argument_expression();
                self.is_primitive(index) && !is_string_literal_like(index)
            } else {
                node.name().is_some_and(|name| name.text() == "length")
            };
            return is_meant && inside(node.expression());
        }
        if !node.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| {
                declaration
                    .name()
                    .is_some_and(|name| name.is(K::Identifier))
            });
        let Some(declaration) = declaration else {
            return false;
        };
        if declaration.is(K::Parameter) {
            return self.is_data_passed_for(declaration, env, needs, &seen);
        }
        declaration.is(K::VariableDeclaration)
            && !is_loop_variable(declaration)
            && self.keeps_initial_value(declaration)
            && !self.gets_functions(declaration)
            && declaration.initializer().is_some_and(inside)
    }

    /// Whether a call without a type gives such a value.
    fn gives_only_data(
        self,
        call: Node<'a>,
        env: Option<&Environment<'a>>,
        needs: Option<&Needs<'a>>,
    ) -> bool {
        let value = self.evaluate(call, env);
        if value.targets.is_empty() || !value.captured.is_empty() {
            return false;
        }
        value.targets.iter().all(|target| match (target, needs) {
            (Target::Data, _) => true,
            (Target::Parameter(target), Some(needs)) if target.is_from_result => {
                needs.borrow_mut().insert(target.declaration);
                true
            }
            _ => false,
        })
    }

    fn is_data_passed_for(
        self,
        parameter: Node<'a>,
        env: Option<&Environment<'a>>,
        needs: Option<&Needs<'a>>,
        seen: &[Node<'a>],
    ) -> bool {
        if parameter.dot_dot_dot_token().is_some()
            || parameter.initializer().is_some()
            || self.is_changed(parameter)
        {
            return false;
        }
        let function = parameter.outer();
        if self.is_replace_callback(function) {
            return true;
        }
        if let Some(binding) = env.and_then(|env| env.get(parameter)) {
            return binding.argument.as_ref().is_some_and(|argument| {
                argument.context.is_data_after(
                    argument.expression,
                    argument.env.as_ref(),
                    needs,
                    seen,
                )
            });
        }
        let list = self
            .list_of_callback(parameter)
            .or_else(|| self.untyped_source_of(parameter));
        if let Some(list) = list {
            return self.is_data_after(list, env, needs, seen);
        }
        // Of a callback, it is not known what it gets.
        match needs {
            Some(needs) if !is_run_in_place(function) => {
                needs.borrow_mut().insert(parameter);
                true
            }
            _ => false,
        }
    }

    /// The value in `this.name = name; this.isLong = this.name.startsWith("long");`, if nothing runs in between.
    pub fn set_on_this_before(self, node: Node<'a>) -> Option<Node<'a>> {
        let is_name_on_this = |node: Node<'a>| {
            node.is(K::PropertyAccessExpression)
                && node.expression().is(K::ThisKeyword)
                && node.name().is_some_and(|name| name.is(K::Identifier))
        };
        if !is_name_on_this(node) {
            return None;
        }
        let name = node.name()?.text();
        let statement = find_ancestor(node, |node| node.kind().is_statement())?;
        let block = statement.parent().filter(|block| block.is(K::Block))?;
        let function = block.parent().filter(|function| {
            function.kind().is_function_like() && !function.is(K::ArrowFunction)
        })?;
        if function_around(node) != Some(function) {
            return None;
        }
        let is_plain_target = |target: Node<'a>| {
            is_name_on_this(target)
                && target
                    .name()
                    .is_some_and(|name| self.is_plain_property(name.text()))
        };
        if !is_first(statement, node, &is_plain_target) {
            return None;
        }
        let statements: Vec<_> = block
            .statements()
            .iter()
            .take_while(|&each| each != statement)
            .collect();
        for before in statements.into_iter().rev() {
            if !before.is(K::ExpressionStatement) {
                return None;
            }
            for part in comma_parts(before.expression()).into_iter().rev() {
                if !is_assignment(part) || !is_plain_target(unwrap(part.left())) {
                    return None;
                }
                let value = unwrap(part.right());
                if unwrap(part.left()).name()?.text() == name {
                    return Some(value);
                }
                if !is_simple(value) && !is_function_literal(value) {
                    return None;
                }
            }
        }
        None
    }

    /// `(match, group) => ...` in `text.replace(pattern, (match, group) => ...)` only gets texts, and the place where they are.
    fn is_replace_callback(self, callback: Node<'a>) -> bool {
        call_with(callback).is_some_and(|(call, argument)| {
            call.arguments().get(1) == Some(argument)
                && self.calls_standard(call, |name| {
                    matches!(name, "String.replace" | "String.replaceAll")
                })
        })
    }

    /// Whether a value of this type has no functions or objects with methods of their own. A type
    /// can contain itself, as in `type Data = string | Data[]`.
    pub fn is_data_type(self, r#type: Type<'a>) -> bool {
        is_data_inside(r#type, &mut vec![])
    }
}

/// `around` are the lists that it is in.
fn is_data_inside<'a>(r#type: Type<'a>, around: &mut Vec<Type<'a>>) -> bool {
    const DATA: u32 = type_flags::STRING_LIKE
        | type_flags::NUMBER_LIKE
        | type_flags::BIG_INT_LIKE
        | type_flags::BOOLEAN_LIKE
        | type_flags::UNDEFINED
        | type_flags::NULL;
    if r#type.is_union() {
        let mut parts = r#type.types().iter();
        return parts.all(|&part| is_data_inside(part, around));
    }
    if r#type.has_flags(DATA) || around.contains(&r#type) {
        return true;
    }
    // Some types never end, as in `type Lists<T> = T | Lists<T[]>[]`.
    if !(r#type.is_array() || r#type.is_tuple()) || around.len() > 8 {
        return false;
    }
    around.push(r#type);
    let mut parts = r#type.arguments().iter();
    let is_data = parts.all(|&part| is_data_inside(part, around));
    around.pop();
    is_data
}

/// Whether this runs nothing.
fn is_simple(node: Node) -> bool {
    node.is(K::Identifier) || node.kind().is_token() || node.kind().is_literal_expression()
}

/// Whether nothing of a statement runs before a node in it. The target of an assignment is only written after.
fn is_first<'a>(
    part: Node<'a>,
    node: Node<'a>,
    is_plain_target: &impl Fn(Node<'a>) -> bool,
) -> bool {
    if part == node {
        return true;
    }
    if part.end() <= node.pos() {
        return is_simple(part);
    }
    if is_assignment(part) {
        let target = unwrap(part.left());
        return (is_plain_target(target) || target.is(K::Identifier))
            && is_first(part.right(), node, is_plain_target);
    }
    part.children()
        .filter(|child| child.pos() < node.end())
        .all(|child| is_first(child, node, is_plain_target))
}
