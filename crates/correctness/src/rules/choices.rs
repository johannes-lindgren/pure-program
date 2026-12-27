//! Code that chooses by a value, and treats some values in a way that is easy to miss.

use pure_typescript::{Literal, Node, SyntaxKind as K, Type, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{inside, is_function_value, is_only_a_condition, logical_operator, shown};
use crate::types::{ANYTHING, all_parts, any_has, constrained, is_possibly_falsy};

const EXHAUSTIVE: &str = "switch-exhaustiveness-check";
const NULLISH: &str = "prefer-nullish-coalescing";

const NOTHING: u32 = type_flags::UNDEFINED | type_flags::NULL | type_flags::VOID;
/// How many missing cases to name.
const MOST_NAMED: usize = 5;

/// Whether a value of one type is always the same as one of the other. Both have only one value.
fn is_same_value<'a>(left: Type<'a>, right: Type<'a>) -> bool {
    let is_both = |flags: u32| left.has_flags(flags) && right.has_flags(flags);
    left == right
        || is_both(type_flags::UNDEFINED | type_flags::VOID)
        || is_both(type_flags::NULL)
        || left.value().is_some() && left.value() == right.value()
}

/// The values that count as false, as they are written.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Falsy(u8);

impl Falsy {
    const NONE: Self = Self(0);
    const NOTHING: Self = Self(1);
    const FALSE: Self = Self(2);
    const ZERO: Self = Self(4);
    const EMPTY_TEXT: Self = Self(8);
    const BIG_ZERO: Self = Self(16);

    fn of(r#type: Type<'_>) -> Self {
        all_parts(r#type)
            .filter(|&part| is_possibly_falsy(part))
            .map(|part| {
                [
                    (NOTHING, Self::NOTHING),
                    (type_flags::BOOLEAN_LIKE, Self::FALSE),
                    (type_flags::NUMBER_LIKE, Self::ZERO),
                    (type_flags::STRING_LIKE, Self::EMPTY_TEXT),
                    (type_flags::BIG_INT_LIKE, Self::BIG_ZERO),
                ]
                .into_iter()
                .find(|(flags, _)| part.has_flags(*flags))
                .map_or(Self::NONE, |(_, found)| found)
            })
            .fold(Self::NONE, |all, one| Self(all.0 | one.0))
    }

    /// The only value of a type, if that counts as false.
    fn of_value(r#type: Type<'_>) -> Self {
        match r#type.value() {
            Some(Literal::Boolean(false)) => Self::FALSE,
            Some(Literal::Number(0.0)) => Self::ZERO,
            Some(Literal::Text(text)) if text.is_empty() => Self::EMPTY_TEXT,
            Some(Literal::BigInt(digits)) if digits == "0" => Self::BIG_ZERO,
            _ => Self::NONE,
        }
    }

    fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    fn text(self) -> String {
        let names: Vec<_> = [
            (Self::NOTHING, "a missing value"),
            (Self::FALSE, "`false`"),
            (Self::ZERO, "`0`"),
            (Self::EMPTY_TEXT, "`\"\"`"),
            (Self::BIG_ZERO, "`0n`"),
        ]
        .into_iter()
        .filter(|(one, _)| self.has(*one))
        .map(|(_, name)| name)
        .collect();
        match &names[..] {
            [before @ .., last] if !before.is_empty() => {
                format!("{} and {last}", before.join(", "))
            }
            _ => names.concat(),
        }
    }
}

impl<'a> Check<'_, 'a> {
    /// A `switch` without a `case` for each part of a union.
    pub fn missing_cases(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(EXHAUSTIVE) }) {
            return;
        }
        let clauses = node.case_block().clauses();
        if clauses.iter().any(|clause| clause.is(K::DefaultClause)) {
            return;
        }
        let value = inside(node.expression());
        let r#type = self.types.constrained_at(value);
        if !r#type.is_union() {
            return;
        }
        let covered: Vec<Type<'a>> = clauses
            .iter()
            .map(|clause| self.types.constrained_at(inside(clause.expression())))
            .collect();
        // `number` and other types with countless values need no case.
        let missing: Vec<&str> = r#type
            .types()
            .iter()
            .filter(|&&part| {
                let mut values = all_parts(part).filter(|each| {
                    each.value().is_some()
                        || each.has_flags(
                            NOTHING | type_flags::ENUM_LITERAL | type_flags::UNIQUE_ES_SYMBOL,
                        )
                });
                values
                    .next()
                    .is_some_and(|each| !covered.iter().any(|&case| is_same_value(case, each)))
            })
            .map(|part| part.text())
            .collect();
        if missing.is_empty() {
            return;
        }
        let named = &missing[..missing.len().min(MOST_NAMED)];
        let mut names = format!("`{}`", named.join("`, `"));
        if missing.len() > named.len() {
            names = format!("{names}, and {} more", missing.len() - named.len());
        }
        self.report(
            EXHAUSTIVE,
            value,
            format!(
                "This `switch` does nothing for {names}. Add a `case` for each, or a `default`."
            ),
        );
    }

    /// `count || 10`, which also replaces `0`.
    pub fn replaced_values(&self, node: Node<'a>, operator: K) {
        if self.is_off(const { Errors::one(NULLISH) })
            || !matches!(operator, K::BarBarToken | K::BarBarEqualsToken)
            || !self.options.has_strict_null_checks
        {
            return;
        }
        // What `a && b || c` replaces can come from the condition `a`.
        let left = inside(node.left());
        if logical_operator(left) == Some(K::AmpersandAmpersandToken) || is_only_a_condition(node) {
            return;
        }
        let r#type = self.types.constrained_at(left);
        if any_has(r#type, ANYTHING) || !any_has(r#type, NOTHING) {
            return;
        }
        let other = self.types.constrained_at(inside(node.right()));
        // `name || ""` gives the same as `name ?? ""`.
        let mut replaced = Falsy::of(r#type)
            .without(Falsy::NOTHING)
            .without(Falsy::of_value(other));
        // `isOpen || isNew` is no default, but `isOpen || true` is one.
        let is_boolean = other
            .members()
            .iter()
            .all(|part| part.has_flags(type_flags::BOOLEAN_LIKE));
        if is_boolean && other.value() != Some(&Literal::Boolean(true)) {
            replaced = replaced.without(Falsy::FALSE);
        }
        if replaced == Falsy::NONE {
            return;
        }
        let (old, new) = if operator == K::BarBarToken {
            ("||", "??")
        } else {
            ("||=", "??=")
        };
        self.report(
            NULLISH,
            node.operator_token(),
            format!(
                "`{old}` also replaces {}. Use `{new}` to replace only `null` and `undefined`.",
                replaced.text()
            ),
        );
    }

    /// A condition that is false for more than one reason, or for a value such as `0`.
    pub fn loose_condition(&self, node: Node<'a>) {
        const NAME: &str = "strict-boolean-expressions";
        if self.is_off(const { Errors::one(NAME) }) || !self.options.has_strict_null_checks {
            return;
        }
        let node = inside(node);
        // The left side is checked where it is.
        if logical_operator(node).is_some_and(|operator| operator != K::QuestionQuestionToken) {
            return self.loose_condition(node.right());
        }
        if let Some(reason) = why_loose(self.types.constrained_at(node)) {
            self.report(
                NAME,
                node,
                format!("{} {reason}. Compare it with what you mean.", shown(node)),
            );
        }
    }

    /// `list.filter((item) => item.count)`
    pub fn loose_condition_in_call(&self, node: Node<'a>) {
        const NAME: &str = "strict-boolean-expressions";
        if self.is_off(const { Errors::one(NAME) }) || !self.options.has_strict_null_checks {
            return;
        }
        let Some(callback) = node.arguments().first().map(inside) else {
            return;
        };
        if !self.types.is_search_in_array(node) {
            return;
        }
        if is_function_value(callback)
            && let Some(body) = callback.body().filter(|body| !body.is(K::Block))
        {
            return self.loose_condition(body);
        }
        let signatures = self.types.constrained_at(callback).call_signatures();
        let reason = signatures
            .iter()
            .find_map(|signature| why_loose(constrained(signature.return_type())));
        if let Some(reason) = reason {
            self.report(
                NAME,
                callback,
                format!("The result of this function {reason}. Return a boolean."),
            );
        }
    }
}

fn why_loose(r#type: Type<'_>) -> Option<String> {
    // Without a constraint, a type parameter can be anything.
    if any_has(r#type, ANYTHING | type_flags::TYPE_VARIABLE) {
        return Some("can be anything, and many values count as false".into());
    }
    let falsy = Falsy::of(r#type);
    if [Falsy::NONE, Falsy::NOTHING, Falsy::FALSE].contains(&falsy) {
        return None;
    }
    Some(format!("counts as false for {}", falsy.text()))
}
