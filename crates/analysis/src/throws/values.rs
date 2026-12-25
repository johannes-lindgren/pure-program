//! Values that are written in the code.

use pure_typescript::{Node, SyntaxKind as K};

use crate::context::Context;
use crate::syntax::{is_string_literal_like, unwrap};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Undefined,
    Boolean(bool),
    Number(f64),
    Text(String),
    List(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl<'a> Context<'a> {
    /// The values of all arguments, if they are written in the code.
    pub(super) fn values_in(self, arguments: &[Node<'a>]) -> Option<Vec<Value>> {
        arguments
            .iter()
            .map(|&argument| self.value_of_literal(argument))
            .collect()
    }

    /// The value of a literal, or of a variable that always holds one.
    pub(super) fn value_of_literal(self, expression: Node<'a>) -> Option<Value> {
        self.literal_after(expression, &[])
    }

    fn literal_after(self, expression: Node<'a>, seen: &[Node<'a>]) -> Option<Value> {
        let node = unwrap(expression);
        if is_string_literal_like(node) {
            return Some(Value::Text(node.text().to_owned()));
        }
        match node.kind() {
            K::NumericLiteral => node.text().parse().ok().map(Value::Number),
            K::TrueKeyword => Some(Value::Boolean(true)),
            K::FalseKeyword => Some(Value::Boolean(false)),
            K::PrefixUnaryExpression if node.operator() == K::MinusToken => {
                match self.literal_after(node.operand(), seen)? {
                    Value::Number(value) => Some(Value::Number(-value)),
                    _ => None,
                }
            }
            K::ArrayLiteralExpression => node
                .elements()
                .iter()
                .map(|element| self.literal_after(element, seen))
                .collect::<Option<_>>()
                .map(Value::List),
            K::ObjectLiteralExpression => {
                let entry_of = |property: Node<'a>| {
                    let name = property.name().filter(|name| {
                        property.is(K::PropertyAssignment) && !name.is(K::ComputedPropertyName)
                    })?;
                    let value = self.literal_after(property.initializer()?, seen)?;
                    Some((name.text().to_owned(), value))
                };
                let entries = node.properties().iter().map(entry_of);
                entries.collect::<Option<_>>().map(Value::Object)
            }
            K::Identifier if node.text() == "undefined" => Some(Value::Undefined),
            K::Identifier => {
                let declaration =
                    self.symbol_of(node)?
                        .value_declaration()
                        .filter(|declaration| {
                            declaration.is(K::VariableDeclaration) && !seen.contains(declaration)
                        })?;
                let initializer = declaration.initializer()?;
                if !self.keeps_initial_value(declaration) {
                    return None;
                }
                let known = self.literal_after(initializer, &[seen, &[declaration]].concat())?;
                // What is in an object can change.
                Some(known).filter(|known| !matches!(known, Value::List(_) | Value::Object(_)))
            }
            _ => None,
        }
    }
}
