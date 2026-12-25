//! Names of the methods that JavaScript calls by itself.

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use crate::context::Context;
use crate::syntax::{is_const, is_string_literal_like, unwrap};

/// The names of methods that the language calls by itself. The ones with a symbol are found by that.
const HIDDEN_METHODS: [&str; 8] = [
    "next",
    "return",
    "then",
    "throw",
    "toJSON",
    "toLocaleString",
    "toString",
    "valueOf",
];

fn is_hidden_method(name: &str) -> bool {
    HIDDEN_METHODS.contains(&name)
}

/// Whether this is `key` in `{ [key]: value }`, `box[key]` or `put(key)`.
fn is_computed(name: Node) -> bool {
    let parent = name.outer();
    matches!(parent.kind(), K::ComputedPropertyName | K::CallExpression)
        || (parent.is(K::ElementAccessExpression) && parent.argument_expression() == name)
}

/// The expression in `[expression]`, or the name itself.
pub fn key_of(name: Node) -> Node {
    if name.is(K::ComputedPropertyName) {
        name.expression()
    } else {
        name
    }
}

impl<'a> Context<'a> {
    /// The name of a property. For `[Symbol.iterator]`, that is `@iterator`. `None` if it is not known.
    pub fn hidden_name_of(self, name: Node<'a>) -> Option<&'a str> {
        let node = key_of(name);
        if node.is(K::PrivateIdentifier) {
            return None;
        }
        if node.is(K::Identifier) && !is_computed(node) {
            return Some(node.text());
        }
        if !node.kind().is_expression() {
            return None;
        }
        self.constant_name(node)
            .or_else(|| self.symbol_name_of(node))
    }

    pub fn symbol_name_of(self, node: Node<'a>) -> Option<&'a str> {
        let r#type = self.type_at(node);
        let key = r#type.property_key()?.strip_prefix("__")?;
        let end = key[1..].find('@')?;
        Some(&key[..=end])
    }

    /// The name if this stands for one that JavaScript calls by itself: `"toString"` or `Symbol.iterator`.
    pub(super) fn hidden_name_in(self, expression: Node<'a>) -> Option<&'a str> {
        let node = unwrap(expression);
        if self.is_own_symbol(node) {
            return None;
        }
        self.constant_name(node)
            .or_else(|| self.symbol_name_of(node))
            .filter(|name| name.starts_with('@') || is_hidden_method(name))
    }

    pub(super) fn is_hidden_name(self, name: Node<'a>) -> bool {
        if name.is(K::PrivateIdentifier) {
            return false;
        }
        let is_written = (name.is(K::Identifier) && !is_computed(name))
            || is_string_literal_like(name)
            || name.is(K::NumericLiteral);
        if is_written {
            return is_hidden_method(name.text());
        }
        if name.kind().is_expression() {
            if let Some(constant) = self.constant_name(name) {
                return is_hidden_method(constant);
            }
            if self.is_other_name(name) {
                return false;
            }
        }
        // A name that is not known can be one of those.
        fn is_other(part: Type) -> bool {
            if part.is_union() {
                part.types().iter().all(|&each| is_other(each))
            } else if part.is_string_literal() {
                part.text_value()
                    .is_some_and(|text| !is_hidden_method(text))
            } else {
                part.has_flags(type_flags::NUMBER_LIKE)
            }
        }
        !is_other(self.type_at(name))
    }

    /// Whether it is a symbol that was made with `Symbol("name")`, which JavaScript itself never looks for.
    fn is_own_symbol(self, expression: Node<'a>) -> bool {
        let r#type = self.type_at(expression);
        let made = r#type
            .symbol()
            .filter(|_| r#type.has_flags(type_flags::UNIQUE_ES_SYMBOL))
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| declaration.is(K::VariableDeclaration))
            .and_then(|declaration| declaration.initializer())
            .map(unwrap)
            .filter(|made| made.is(K::CallExpression));
        let signature = made
            .and_then(|made| self.program.resolved_signature(made).declaration())
            .filter(|signature| !signature.is(K::JSDocSignature));
        signature.is_some_and(|signature| {
            matches!(
                &*self.name_of(signature),
                "SymbolConstructor" | "SymbolConstructor.for"
            )
        })
    }

    /// Whether a name that is put together or that comes from a list can only be
    /// another one: `${name}At`, or `name` in `for (const name of ["is", "equals"])`.
    fn is_other_name(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if self.is_own_symbol(node) {
            return true;
        }
        if node.is(K::TemplateExpression) {
            let start = node.head().text();
            let last = node.template_spans().iter().last();
            let end = last.map_or("", |span| span.literal().text());
            return !HIDDEN_METHODS.iter().any(|name| {
                name.starts_with(start)
                    && name.ends_with(end)
                    && name.len() >= start.len() + end.len()
            });
        }
        if !node.is(K::Identifier) {
            return false;
        }
        let list = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&variable| variable.is(K::VariableDeclaration) && is_const(variable))
            .map(|variable| variable.outer().outer())
            .filter(|statement| statement.is(K::ForOfStatement))
            .map(|statement| unwrap(statement.expression()))
            .filter(|list| list.is(K::ArrayLiteralExpression));
        list.is_some_and(|list| {
            list.elements()
                .iter()
                .all(|each| is_string_literal_like(each) && !is_hidden_method(each.text()))
        })
    }
}
