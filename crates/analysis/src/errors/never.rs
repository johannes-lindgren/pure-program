//! Code that cannot run, because it has a value that cannot exist.

use pure_typescript::{Node, SyntaxKind as K, type_flags};

use crate::context::Context;
use crate::syntax::{arguments_of, is_property_or_element, unwrap};

/// What a constant holds.
pub fn initializer_of<'a>(context: Context<'a>, node: Node<'a>) -> Option<Node<'a>> {
    let variable = context.symbol_of(node)?.value_declaration()?;
    let is_plain = variable.is(K::VariableDeclaration)
        && variable.name().is_some_and(|name| name.is(K::Identifier));
    variable
        .initializer()
        .filter(|_| is_plain && context.keeps_initial_value(variable))
}

impl<'a> Context<'a> {
    /// Whether code cannot run, because it has a value that cannot exist. For
    /// `assertNever(shape)`, that is so if every kind of shape was handled before.
    /// A cast does not prove anything, and neither does a parameter: that is up to
    /// the callers.
    pub fn cannot_run(self, node: Node<'a>) -> bool {
        if !node.is(K::ThrowStatement) {
            return arguments_of(node)
                .into_iter()
                .any(|argument| self.is_proven_never(argument));
        }
        if self.has_proof(node) {
            return true;
        }
        // `const missing: never = shape; throw new Error();`
        let parent = node.outer();
        matches!(parent.kind(), K::Block | K::CaseClause | K::DefaultClause)
            && parent
                .statements()
                .iter()
                .take_while(|&statement| statement != node)
                .any(|statement| statement.is(K::VariableStatement) && self.has_proof(statement))
    }

    fn has_proof(self, node: Node<'a>) -> bool {
        let kind = node.kind();
        if kind.is_function_like() || kind.is_type_node() {
            return false;
        }
        // Only one side of these runs.
        if node.is(K::ConditionalExpression) {
            return self.has_proof(node.condition());
        }
        if node.is(K::BinaryExpression)
            && matches!(
                node.operator(),
                K::AmpersandAmpersandToken
                    | K::BarBarToken
                    | K::QuestionQuestionToken
                    | K::AmpersandAmpersandEqualsToken
                    | K::BarBarEqualsToken
                    | K::QuestionQuestionEqualsToken
            )
        {
            return self.has_proof(node.left());
        }
        (kind.is_expression() && self.is_proven_never(node))
            || node.children().any(|child| self.has_proof(child))
    }

    fn is_proven_never(self, expression: Node<'a>) -> bool {
        let node = if matches!(
            expression.kind(),
            K::ParenthesizedExpression | K::SatisfiesExpression
        ) {
            unwrap(expression)
        } else {
            expression
        };
        if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression)
            || !self.type_at(node).has_flags(type_flags::NEVER)
        {
            return false;
        }
        // The root was narrowed, or its type already said that it cannot exist.
        let mut root = node;
        while is_property_or_element(root) {
            root = root.expression();
        }
        if !root.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(root)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| {
                matches!(
                    declaration.kind(),
                    K::VariableDeclaration | K::Parameter | K::BindingElement
                )
            });
        let Some(declaration) = declaration else {
            return false;
        };
        let symbol = declaration
            .name()
            .and_then(|name| self.symbol_at(name))
            .or_else(|| self.symbol_at(root));
        let is_declared_never =
            symbol.is_none_or(|symbol| symbol.r#type().has_flags(type_flags::NEVER));
        if !is_declared_never {
            return true;
        }
        declaration.is(K::VariableDeclaration)
            && declaration
                .initializer()
                .is_some_and(|value| self.is_proven_never(value))
    }
}
