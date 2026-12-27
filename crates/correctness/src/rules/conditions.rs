//! Code that does nothing: conditions that are always the same, defaults that are never used, and values that nothing uses.

use std::cmp::Ordering;

use pure_typescript::{
    Literal, Node, Symbol, SyntaxKind as K, Type, element_flags, node_flags, symbol_flags,
    type_flags,
};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{
    around, binary_operator, declared_name, function_around, inside, is_access, is_comparison,
    is_function_value, is_only_a_condition, logical_operator, parameters,
};
use crate::types::{
    ANYTHING, all_parts, any_has, constrained, is_possibly_falsy, is_possibly_truthy, is_rest,
    literal_names,
};

const NAME: &str = "no-unnecessary-condition";
const NOTHING: u32 = type_flags::UNDEFINED | type_flags::NULL | type_flags::VOID;
/// Types that say nothing about whether a value is there.
const OPEN: u32 = ANYTHING | type_flags::TYPE_VARIABLE | type_flags::CONDITIONAL;

fn is_nullable(r#type: Type<'_>) -> bool {
    any_has(r#type, NOTHING | ANYTHING)
}

/// The only value that a type has.
#[derive(Clone, Copy, PartialEq)]
enum Only<'a> {
    Undefined,
    Null,
    Literal(&'a Literal),
}

fn only_value(r#type: Type<'_>) -> Option<Only<'_>> {
    if r#type.has_flags(type_flags::UNDEFINED) {
        Some(Only::Undefined)
    } else if r#type.has_flags(type_flags::NULL) {
        Some(Only::Null)
    } else {
        r#type.value().map(Only::Literal)
    }
}

/// What a comparison always gives, if that is easy to say.
fn compare(left: Only<'_>, operator: K, right: Only<'_>) -> Option<bool> {
    let is_same = left == right;
    let order = || match (left, right) {
        (Only::Literal(Literal::Number(left)), Only::Literal(Literal::Number(right))) => {
            left.partial_cmp(right)
        }
        (Only::Literal(Literal::Text(left)), Only::Literal(Literal::Text(right))) => {
            Some(left.encode_utf16().cmp(right.encode_utf16()))
        }
        _ => None,
    };
    match operator {
        K::EqualsEqualsEqualsToken => Some(is_same),
        K::ExclamationEqualsEqualsToken => Some(!is_same),
        K::EqualsEqualsToken if is_same => Some(true),
        K::ExclamationEqualsToken if is_same => Some(false),
        K::LessThanToken => order().map(Ordering::is_lt),
        K::LessThanEqualsToken => order().map(Ordering::is_le),
        K::GreaterThanToken => order().map(Ordering::is_gt),
        K::GreaterThanEqualsToken => order().map(Ordering::is_ge),
        _ => None,
    }
}

/// Whether it is a part of a chain such as `a?.b.c`, in which the start can be missing.
fn is_in_chain(node: Node<'_>) -> bool {
    node.has_flags(node_flags::OPTIONAL_CHAIN)
}

/// Whether a function does not return a result that anyone should use.
fn returns_nothing(r#type: Type<'_>) -> bool {
    any_has(r#type, type_flags::VOID)
}

/// Whether a statement with only this expression does nothing.
fn does_nothing(node: Node<'_>) -> bool {
    let node = inside(node);
    match node.kind() {
        K::BinaryExpression => {
            if logical_operator(node).is_some() {
                return does_nothing(node.right());
            }
            let operator = node.operator_token().kind();
            if operator == K::CommaToken {
                return does_nothing(node.left()) || does_nothing(node.right());
            }
            !crate::syntax::is_assignment(operator)
        }
        K::ConditionalExpression => {
            does_nothing(node.when_true()) || does_nothing(node.when_false())
        }
        K::PrefixUnaryExpression => {
            !matches!(node.operator(), K::PlusPlusToken | K::MinusMinusToken)
        }
        K::AsExpression
        | K::SatisfiesExpression
        | K::TypeAssertionExpression
        | K::NonNullExpression
        | K::ExpressionWithTypeArguments => does_nothing(node.expression()),
        K::ArrayLiteralExpression
        | K::ArrowFunction
        | K::BigIntLiteral
        | K::ClassExpression
        | K::ElementAccessExpression
        | K::FalseKeyword
        | K::FunctionExpression
        | K::Identifier
        | K::JsxElement
        | K::JsxFragment
        | K::JsxSelfClosingElement
        | K::MetaProperty
        | K::NoSubstitutionTemplateLiteral
        | K::NullKeyword
        | K::NumericLiteral
        | K::ObjectLiteralExpression
        | K::PropertyAccessExpression
        | K::RegularExpressionLiteral
        | K::StringLiteral
        | K::TemplateExpression
        | K::ThisKeyword
        | K::TrueKeyword
        | K::TypeOfExpression => true,
        _ => false,
    }
}

/// Whether this is a statement such as `"use strict"` at the start of a file or a function.
fn is_directive(statement: Node<'_>) -> bool {
    let is_text =
        |node: Node<'_>| node.is(K::ExpressionStatement) && node.expression().is(K::StringLiteral);
    let block = statement.outer();
    let can_have = block.is(K::SourceFile)
        || block.is(K::ModuleBlock)
        || block.is(K::Block) && block.outer().kind().is_function_like();
    can_have
        && block
            .statements()
            .iter()
            .take_while(|&each| is_text(each))
            .any(|each| each == statement)
}

impl<'a> Check<'_, 'a> {
    /// The condition of `if (...)` or `... ? a : b`.
    pub fn condition(&self, node: Node<'a>) {
        self.promise_as_condition(node, true);
        self.loose_condition(node);
        self.always_same(inside(node));
    }

    pub fn loop_condition(&self, node: Node<'a>) {
        self.promise_as_condition(node, true);
        let node = inside(node);
        let is_meant = matches!(node.kind(), K::TrueKeyword | K::FalseKeyword)
            || node.is(K::NumericLiteral) && matches!(node.text(), "0" | "1");
        if !is_meant {
            self.loose_condition(node);
            self.always_same(node);
        }
    }

    /// `left && right`, `left ?? right` and `left ??= right`
    pub fn logical(&self, node: Node<'a>, operator: K) {
        // The names on both sides can be from somebody, and the operator from a content mapper.
        let written = self.file.written.as_ref();
        if written.is_some_and(|written| {
            !written.has_written(&self.file.text, node.operator_token().range())
        }) {
            return;
        }
        match operator {
            K::AmpersandAmpersandToken | K::BarBarToken => {
                self.promise_as_condition(node, false);
                self.always_same(inside(node.left()));
            }
            K::QuestionQuestionToken => {
                self.promise_as_condition(node, false);
                self.always_there(inside(node.left()));
            }
            K::AmpersandAmpersandEqualsToken | K::BarBarEqualsToken => {
                self.always_same(inside(node.left()));
            }
            K::QuestionQuestionEqualsToken => self.always_there(inside(node.left())),
            _ => {}
        }
    }

    fn always_same(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        if self.options.has_strict_null_checks {
            self.always_same_as_part(node, false, node);
        }
    }

    /// `reported` can have some `!` in front of the expression.
    fn always_same_as_part(&self, node: Node<'a>, is_negated: bool, reported: Node<'a>) {
        if node.is(K::PrefixUnaryExpression) && node.operator() == K::ExclamationToken {
            return self.always_same_as_part(inside(node.operand()), !is_negated, reported);
        }
        if !self.options.checks_indexes && !is_in_chain(node) && self.is_index_of_list(node) {
            return;
        }
        if logical_operator(node).is_some_and(|operator| operator != K::QuestionQuestionToken) {
            // The left side is checked where it is.
            if is_only_a_condition(node) {
                self.always_same(inside(node.right()));
            }
            return;
        }
        let r#type = self.types.constrained_at(node);
        if any_has(r#type, OPEN) {
            return;
        }
        if r#type.has_flags(type_flags::NEVER) {
            self.report(
                NAME,
                reported,
                "This has the type `never`, so the code never gets here.",
            );
            return;
        }
        let is_always = if !is_possibly_truthy(r#type) {
            is_negated
        } else if !is_possibly_falsy(r#type) {
            !is_negated
        } else {
            return;
        };
        self.report(
            NAME,
            reported,
            format!("This condition is always {is_always}."),
        );
    }

    /// `value ?? other` for a value that is always there.
    fn always_there(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        if !self.options.has_strict_null_checks {
            return;
        }
        let r#type = self.types.constrained_at(node);
        if any_has(r#type, OPEN) {
            return;
        }
        let message = if r#type.has_flags(type_flags::NEVER) {
            "This has the type `never`, so the code never gets here."
        } else if !any_has(r#type, NOTHING) {
            let is_unsure = !self.options.checks_indexes && self.may_be_outside_of_list(node)
                || is_access(node) && !is_in_chain(node) && self.is_optional_property(node);
            if is_unsure {
                return;
            }
            "This is never `null` or `undefined`, so the other side is never used."
        } else if r#type
            .members()
            .iter()
            .all(|part| part.has_flags(type_flags::NULL | type_flags::UNDEFINED))
            && !self.has_property_with_value(node)
        {
            "This is always `null` or `undefined`, so the other side is always used."
        } else {
            return;
        };
        self.report(NAME, node, message);
    }

    fn may_be_outside_of_list(&self, node: Node<'a>) -> bool {
        if is_in_chain(node) {
            self.has_index_of_list_in_chain(node)
        } else {
            self.is_index_of_list(node)
        }
    }

    /// `list[index]`, whose type does not say that it can be missing.
    fn is_index_of_list(&self, node: Node<'a>) -> bool {
        if !node.is(K::ElementAccessExpression) {
            return false;
        }
        let parts = self
            .types
            .constrained_at(inside(node.expression()))
            .members();
        let key = inside(node.argument_expression());
        let is_written = matches!(
            key.kind(),
            K::NumericLiteral | K::StringLiteral | K::BigIntLiteral
        );
        parts
            .iter()
            .any(|part| part.has_flags(type_flags::OBJECT) && !part.is_tuple() && part.is_array())
            || !is_written && parts.iter().any(|part| part.is_tuple())
    }

    fn has_index_of_list_in_chain(&self, node: Node<'a>) -> bool {
        if !(is_access(node) || node.is(K::CallExpression)) {
            return false;
        }
        let left = node.expression();
        node.question_dot_token().is_some() && self.is_index_of_list(left)
            || self.has_index_of_list_in_chain(left)
    }

    fn is_optional_property(&self, node: Node<'a>) -> bool {
        let object = self.types.at(inside(node.expression()));
        if node.is(K::ElementAccessExpression) {
            let key = self.types.at(inside(node.argument_expression()));
            // The type says it already if indexes are checked.
            return !self.options.checks_indexes && can_lack(object, key);
        }
        let Some(name) = node.name() else {
            return false;
        };
        let property = if name.is(K::PrivateIdentifier) {
            self.types.program.symbol_at(name)
        } else {
            object.property(name.text())
        };
        property.is_some_and(|property| property.has_flags(symbol_flags::OPTIONAL))
    }

    /// For `object[key]`, whether one of the properties can have a value, even if TypeScript says that they have none here.
    fn has_property_with_value(&self, node: Node<'a>) -> bool {
        if !node.is(K::ElementAccessExpression) || is_in_chain(node) {
            return false;
        }
        let object = self.types.constrained_at(inside(node.expression()));
        let key = self
            .types
            .constrained_at(inside(node.argument_expression()));
        let found: Option<Vec<Symbol<'a>>> = literal_names(key)
            .and_then(|names| names.iter().map(|name| object.property(name)).collect());
        found.is_some_and(|properties| {
            properties.into_iter().any(|property| {
                property
                    .r#type()
                    .members()
                    .iter()
                    .any(|part| !part.has_flags(NOTHING))
            })
        })
    }

    /// `left === right`
    pub fn compared(&self, node: Node<'a>, operator: K) {
        if is_comparison(operator) {
            self.compared_sides(node, [node.left(), node.right()], operator);
        }
    }

    pub fn compared_case(&self, node: Node<'a>) {
        let value = inside(node.expression());
        let switched = node.outer().outer().expression();
        self.compared_sides(value, [switched, value], K::EqualsEqualsEqualsToken);
    }

    fn compared_sides(&self, reported: Node<'a>, sides: [Node<'a>; 2], operator: K) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        if !self.options.has_strict_null_checks {
            return;
        }
        let [left, right] = sides.map(|side| self.types.constrained_at(inside(side)));
        if let (Some(first), Some(second)) = (only_value(left), only_value(right)) {
            let result = match compare(first, operator, second) {
                Some(result) => format!("is always {result}"),
                None => "always gives the same".into(),
            };
            self.report(
                NAME,
                reported,
                format!(
                    "This compares `{}` with `{}`, which {result}.",
                    left.text(),
                    right.text()
                ),
            );
            return;
        }
        let is_loose = matches!(operator, K::EqualsEqualsToken | K::ExclamationEqualsToken);
        let is_impossible = |nothing: Type<'a>, other: Type<'a>| {
            let same = if is_loose {
                NOTHING
            } else if nothing.has_flags(type_flags::UNDEFINED) {
                type_flags::UNDEFINED | type_flags::VOID
            } else if nothing.has_flags(type_flags::NULL) {
                type_flags::NULL
            } else {
                return false;
            };
            nothing.has_flags(type_flags::NULLABLE) && !any_has(other, same | OPEN)
        };
        for (nothing, other) in [(left, right), (right, left)] {
            if is_impossible(nothing, other) {
                self.report(
                    NAME,
                    reported,
                    format!(
                        "A `{}` is never `{}`, so this always gives the same.",
                        other.text(),
                        nothing.text()
                    ),
                );
                return;
            }
        }
    }

    /// `list.filter(() => true)`
    pub fn unnecessary_condition_in_call(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let Some(callback) = node.arguments().first().map(inside) else {
            return;
        };
        if !self.options.has_strict_null_checks || !self.types.is_search_in_array(node) {
            return;
        }
        if is_function_value(callback)
            && let Some(body) = callback.body()
        {
            if !body.is(K::Block) {
                return self.always_same(inside(body));
            }
            let statements = body.statements();
            let only = statements
                .first()
                .filter(|statement| statements.len() == 1 && statement.is(K::ReturnStatement));
            if let Some(value) = only.and_then(Node::try_expression) {
                return self.always_same(inside(value));
            }
        }
        let mut results = self
            .types
            .constrained_at(callback)
            .call_signatures()
            .iter()
            .map(|signature| signature.return_type())
            .peekable();
        if results.peek().is_none() {
            return;
        }
        let (mut can_be_true, mut can_be_false) = (false, false);
        for result in results {
            let known = if result.is_type_parameter() {
                result.constraint()
            } else {
                Some(result)
            };
            let Some(known) = known.filter(|known| !known.has_flags(ANYTHING)) else {
                return;
            };
            can_be_true |= is_possibly_truthy(known);
            can_be_false |= is_possibly_falsy(known);
        }
        if !(can_be_true && can_be_false) {
            self.report(
                NAME,
                callback,
                format!("The result of this function is always like {can_be_true}."),
            );
        }
    }

    /// `value?.name` for a value that is always there.
    pub fn unnecessary_optional_chain(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let Some(token) = node.question_dot_token() else {
            return;
        };
        if !self.options.has_strict_null_checks
            || !self.options.checks_indexes && self.has_index_of_list_in_chain(node)
            || self.can_be_missing(node.expression())
        {
            return;
        }
        self.report(
            NAME,
            token,
            "This is never `null` or `undefined`, so `?.` does the same as without `?`.",
        );
    }

    fn can_be_missing(&self, node: Node<'a>) -> bool {
        let r#type = self.types.constrained_at(inside(node));
        any_has(r#type, OPEN) || is_nullable(r#type) && !self.is_only_missing_before(node)
    }

    /// In `a?.b.c`, whether `b` is only missing if `a` is. Then `?.` after it is not needed.
    fn is_only_missing_before(&self, node: Node<'a>) -> bool {
        if !(is_access(node) || node.is(K::CallExpression)) {
            return false;
        }
        let before = self.types.constrained_at(node.expression());
        if !before.is_union() || !is_nullable(before) {
            return false;
        }
        let checks_indexes = self.options.checks_indexes;
        let gives_nothing = |part: &Type<'a>| {
            if node.is(K::CallExpression) {
                return part
                    .call_signatures()
                    .iter()
                    .any(|signature| is_nullable(signature.return_type()));
            }
            if part.has_flags(NOTHING) {
                return false;
            }
            if node.is(K::ElementAccessExpression) {
                let key = inside(node.argument_expression());
                return !key.is(K::Identifier) || can_lack(*part, self.types.constrained_at(key));
            }
            let name = node.name().map(Node::text).unwrap_or_default();
            match part.property(name) {
                Some(property) => is_nullable(property.r#type()),
                None => part
                    .index_infos()
                    .iter()
                    .any(|info| is_text(info.key) && (checks_indexes || is_nullable(info.value))),
            }
        };
        !before.types().iter().any(gives_nothing)
    }

    /// `function run(size = 1)` where callers always give a size, and `const { size = 1 } = box`.
    pub fn default_value(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-useless-default-assignment") }) {
            return;
        }
        let Some(value) = node.initializer() else {
            return;
        };
        let is_undefined = value.is(K::Identifier) && value.text() == "undefined";
        if is_undefined || !self.options.has_strict_null_checks {
            return;
        }
        let is_never_used = if node.is(K::Parameter) {
            self.is_always_given(node)
        } else if node.outer().is(K::ObjectBindingPattern) {
            self.is_property_always_there(node)
        } else {
            self.is_element_always_there(node)
        };
        if is_never_used {
            self.report(
                "no-useless-default-assignment",
                inside(value),
                "This default is never used, because the value is never `undefined`.",
            );
        }
    }

    fn is_always_given(&self, parameter: Node<'a>) -> bool {
        let function = parameter.outer();
        let position = parameters(function).position(|each| each == parameter);
        let Some(position) = position.filter(|_| is_function_value(function)) else {
            return false;
        };
        let expected = self.types.program.contextual_type(function);
        let signatures = expected.map(Type::call_signatures).unwrap_or_default();
        !signatures.is_empty()
            && signatures[0].declaration() != Some(function)
            && signatures.iter().all(|signature| {
                signature
                    .parameters()
                    .get(position)
                    .is_some_and(|&expected| {
                        let r#type = expected.r#type();
                        !is_rest(expected)
                            && !expected.has_flags(symbol_flags::OPTIONAL)
                            && !r#type.is_type_parameter()
                            && !can_be_undefined(r#type)
                    })
            })
    }

    fn is_property_always_there(&self, element: Node<'a>) -> bool {
        let Some(names) = self.names_in_pattern(element) else {
            return false;
        };
        let Some(source) = self.source_of(element.outer()) else {
            return false;
        };
        names
            .iter()
            .all(|name| required_property(source, name).is_some_and(|each| !can_be_undefined(each)))
    }

    fn names_in_pattern(&self, element: Node<'a>) -> Option<Vec<String>> {
        let key = element.property_name().or_else(|| element.name())?;
        if let Some(name) = declared_name(key) {
            return Some(vec![name.to_owned()]);
        }
        let key = key.is(K::ComputedPropertyName).then(|| key.expression())?;
        literal_names(self.types.constrained_at(inside(key)))
    }

    fn is_element_always_there(&self, element: Node<'a>) -> bool {
        let pattern = element.outer();
        let (Some(position), Some(source)) = (
            pattern.elements().position(element),
            self.source_of(pattern).filter(|source| source.is_tuple()),
        ) else {
            return false;
        };
        let (flags, parts) = (source.element_flags(), source.arguments());
        const NEEDED: u32 = element_flags::REQUIRED | element_flags::VARIADIC;
        let needed = flags.iter().filter(|&&flag| flag & NEEDED != 0).count();
        let fixed = flags
            .iter()
            .position(|flag| flag & element_flags::VARIABLE != 0)
            .unwrap_or(flags.len());
        if position >= needed || position >= parts.len() {
            return false;
        }
        let possible = if position < fixed {
            &parts[position..=position]
        } else {
            &parts[fixed..]
        };
        !possible.iter().any(|&part| can_be_undefined(part))
    }

    /// The type of what a pattern takes apart.
    fn source_of(&self, pattern: Node<'a>) -> Option<Type<'a>> {
        let outer = pattern.outer();
        match outer.kind() {
            K::VariableDeclaration => outer
                .initializer()
                .map(|value| self.types.at(inside(value))),
            K::Parameter => Some(self.types.at(outer)),
            K::BindingElement => {
                let around = outer.outer();
                let source = self.source_of(around)?;
                if around.is(K::ObjectBindingPattern) {
                    let names = self.names_in_pattern(outer)?;
                    let [name] = &names[..] else { return None };
                    return required_property(source, name);
                }
                let position = around.elements().position(outer)?;
                let part = source.arguments().get(position).copied();
                part.filter(|_| source.is_tuple())
                    .or_else(|| source.number_index_type())
            }
            _ => None,
        }
    }

    /// `value;` or `a === b;`
    pub fn unused_expression(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-unused-expressions") }) {
            return;
        }
        if does_nothing(node.expression()) && !is_directive(node) {
            self.report(
                "no-unused-expressions",
                node,
                "Nothing uses this value. Is a `return`, an assignment or a call missing?",
            );
        }
    }

    /// `const result = list.forEach(run)`
    pub fn void_expression(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-confusing-void-expression") }) {
            return;
        }
        let Some(user) = user_of(node) else { return };
        // `@save="log()"` in Vue becomes a function with a `return` that nobody wrote.
        let written = self.file.written.as_ref();
        if written.is_some_and(|written| !written.is_written(user)) {
            return;
        }
        if !self
            .types
            .constrained_at(node)
            .has_flags(type_flags::VOID_LIKE)
        {
            return;
        }
        let is_result_of_nothing = user.is(K::ReturnStatement)
            && function_around(user).is_some_and(|function| self.is_void_function(function));
        if !is_result_of_nothing {
            self.report(
                "no-confusing-void-expression",
                node,
                "This gives no value, but something uses it as one. Put it on a line of its own.",
            );
        }
    }

    fn is_void_function(&self, function: Node<'a>) -> bool {
        if let Some(result) = function.type_node() {
            return returns_nothing(self.types.at(result));
        }
        is_function_value(function)
            && self
                .types
                .program
                .contextual_type(function)
                .is_some_and(|expected| {
                    expected
                        .members()
                        .into_iter()
                        .flat_map(Type::call_signatures)
                        .any(|signature| returns_nothing(signature.return_type()))
                })
    }
}

/// What uses the value of a call, if anything does.
fn user_of(node: Node<'_>) -> Option<Node<'_>> {
    let (outer, part) = around(node);
    match outer.kind() {
        K::ExpressionStatement | K::ArrowFunction | K::VoidExpression => None,
        K::ForStatement if outer.try_condition() != Some(part) => None,
        K::BinaryExpression => {
            let is_last = outer.right() == part;
            if outer.operator_token().is(K::CommaToken) {
                let is_before_another = binary_operator(around(outer).0) == Some(K::CommaToken);
                return if !is_last {
                    None
                } else if is_before_another {
                    user_of(outer)
                } else {
                    Some(outer)
                };
            }
            if logical_operator(outer).is_some() && is_last {
                user_of(outer)
            } else {
                Some(outer)
            }
        }
        K::ConditionalExpression if outer.condition() != part => user_of(outer),
        _ => Some(outer),
    }
}

/// Whether `object[key]` can be missing, though its type does not say so.
fn can_lack<'a>(object: Type<'a>, key: Type<'a>) -> bool {
    if key.is_union() {
        return key.types().iter().any(|&part| can_lack(object, part));
    }
    if let Some(names) = literal_names(key)
        && let Some(property) = object.property(&names[0])
    {
        return is_nullable(property.r#type());
    }
    let kind = |r#type: Type<'a>| constrained(r#type).text();
    let is_text_key = is_text(key);
    object.index_infos().iter().any(|info| {
        is_text_key && is_text(info.key) || kind(info.key) == kind(key.base_of_literal())
    })
}

/// Also for a pattern such as `Lowercase<string>`, and for a text with a brand.
fn is_text(r#type: Type<'_>) -> bool {
    all_parts(constrained(r#type)).any(|part| part.has_flags(type_flags::STRING_LIKE))
}

fn can_be_undefined(r#type: Type<'_>) -> bool {
    any_has(r#type, ANYTHING | type_flags::UNDEFINED)
}

/// The type of a property that an object always has.
fn required_property<'a>(object: Type<'a>, name: &str) -> Option<Type<'a>> {
    object
        .property(name)
        .filter(|property| !property.has_flags(symbol_flags::OPTIONAL))
        .map(Symbol::r#type)
}
