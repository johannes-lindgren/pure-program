//! Built-in functions that convert values in a way that is easy to get wrong.

use pure_typescript::{Node, SyntaxKind as K, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{argument_position, around, inside, is_call_or_new};
use crate::types::{all_parts, any_part_has, constrained};

/// Functions that are not to be called, and what to do instead.
const CONSTRUCTORS: [(&str, &str); 3] = [
    (
        "Boolean",
        "`Boolean` gives `false` for `0` and `\"\"`, but `true` for `\"false\"` and `[]`. Compare the value with what you mean, such as `value !== undefined`.",
    ),
    (
        "Number",
        "`Number` gives `0` for `\"\"`, `null` and `[]`. Use `Number.parseFloat` for a text, and check the result with `Number.isNaN`.",
    ),
    (
        "String",
        "`String` accepts any value, and gives a text such as `undefined` or `[object Object]` for some. Use a template, such as `${value}`, whose values are checked.",
    ),
];

impl<'a> Check<'_, 'a> {
    /// `Number(text)`, `new Number(1)` and `list.map(Number)`
    pub fn primitive_constructor(&self, node: Node<'a>) {
        const NAME: &str = "no-primitive-constructor";
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let Some((name, message)) = CONSTRUCTORS.iter().find(|(name, _)| *name == node.text())
        else {
            return;
        };
        let (outer, part) = around(node);
        let is_called = is_call_or_new(outer) && outer.expression() == part;
        // Only a function that calls it converts something. In Vue, `{ type: Number }` does not.
        let is_callback = || {
            argument_position(node).is_some_and(|(call, position)| {
                self.types
                    .program
                    .contextual_type_of_argument(call, position)
                    .is_some_and(|expected| {
                        all_parts(expected).any(|part| !part.call_signatures().is_empty())
                    })
            })
        };
        if !(is_called || is_callback()) {
            return;
        }
        let symbol = self.types.program.symbol_at(node);
        if !symbol.is_some_and(|symbol| self.types.is_built_in(symbol)) {
            return;
        }
        // There is no other way to make a number of a `bigint`.
        let is_big = |value: Node<'a>| {
            let r#type = self.types.constrained_at(inside(value));
            let mut parts = r#type.members().into_iter();
            parts.all(|part| part.has_flags(type_flags::BIG_INT_LIKE))
        };
        if *name == "Number"
            && outer.is(K::CallExpression)
            && is_called
            && outer.arguments().first().is_some_and(is_big)
        {
            return;
        }
        if is_called && outer.is(K::NewExpression) {
            self.report(
                NAME,
                outer,
                format!(
                    "`new {name}(...)` makes an object, which always counts as true and equals no other one. Use the value itself."
                ),
            );
        } else {
            self.report(NAME, if is_called { outer } else { node }, *message);
        }
    }

    /// `numbers.sort()`, which compares texts.
    pub fn sorted_as_text(&self, node: Node<'a>) {
        const NAME: &str = "require-array-sort-compare";
        if self.is_off(const { Errors::one(NAME) }) || !node.arguments().is_empty() {
            return;
        }
        let Some((object, name)) = self.types.called_method(node) else {
            return;
        };
        if !matches!(name.as_str(), "sort" | "toSorted") {
            return;
        }
        // `undefined` always goes to the end.
        const IN_ORDER: u32 = type_flags::STRING_LIKE | type_flags::UNDEFINED | type_flags::NEVER;
        let wrong = all_parts(self.types.constrained_at(object))
            .filter(|part| part.is_tuple() || part.is_array())
            .filter_map(|list| list.number_index_type())
            .find(|&item| {
                let item = constrained(item);
                !item
                    .members()
                    .into_iter()
                    .all(|part| any_part_has(part, IN_ORDER))
            });
        if let Some(item) = wrong {
            self.report(
                NAME,
                inside(node.expression()).name().unwrap_or(node),
                format!(
                    "Without a function that compares, `{name}` compares values of the type `{}` as texts, so `10` comes before `2`. Add one, such as `(a, b) => a - b`.",
                    item.text()
                ),
            );
        }
    }
}
