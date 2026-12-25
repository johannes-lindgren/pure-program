//! Functions that only make other functions.

use pure_typescript::{Node, SyntaxKind as K};

use super::flow::gives_operand;
use crate::context::Context;
use crate::syntax::{is_class_like, is_within, unwrap};

/// Whether this kind of code runs nothing by itself.
fn is_plain(node: Node) -> bool {
    let kind = node.kind();
    kind.is_literal_expression()
        || kind.is_token()
        || matches!(
            kind,
            K::Block
                | K::VariableStatement
                | K::VariableDeclarationList
                | K::VariableDeclaration
                | K::ExpressionStatement
                | K::ReturnStatement
                | K::IfStatement
                | K::Identifier
                | K::PropertyAccessExpression
                | K::ObjectLiteralExpression
                | K::PropertyAssignment
                | K::ShorthandPropertyAssignment
                | K::ParenthesizedExpression
                | K::ConditionalExpression
                | K::ObjectBindingPattern
                | K::BindingElement
                | K::Parameter
        )
}

impl<'a> Context<'a> {
    /// Not if this is in a function that is only returned, such as `next` in `const next = () => { ... }; next.count = 0; return next;`.
    pub(super) fn is_maybe_run(self, declaration: Node<'a>, inner: Node<'a>) -> bool {
        if inner == declaration || !is_within(inner, declaration) {
            return true;
        }
        let variable = if inner.is(K::FunctionDeclaration) {
            inner
        } else if inner.outer().is(K::VariableDeclaration) {
            inner.outer()
        } else {
            return true;
        };
        let is_used = |part: Node<'a>| {
            if !part.is(K::Identifier)
                || part.outer() == variable
                || self.variable_used(part) != Some(variable)
            {
                return false;
            }
            let parent = part.outer();
            let assignment = parent.outer();
            let is_target = parent.is(K::PropertyAccessExpression)
                && parent.expression() == part
                && assignment.is(K::BinaryExpression)
                && assignment.left() == parent
                && assignment.operator() == K::EqualsToken;
            !is_target && !parent.is(K::ReturnStatement)
        };
        declaration.walk(|part| part != inner).any(is_used)
    }

    /// Whether a function only makes functions and puts them in objects of its own, as
    /// in `const get = () => { ... }; get.raw = raw; return get;`. Then none of them
    /// runs before it is done.
    pub(super) fn calls_nothing(self, declaration: Node<'a>) -> bool {
        !declaration.is(K::Constructor)
            && declaration
                .parameters()
                .iter()
                .chain(declaration.body())
                .all(|part| self.is_quiet(declaration, part))
    }

    fn is_own_function_in(self, declaration: Node<'a>, object: Node<'a>) -> bool {
        object.is(K::Identifier)
            && self
                .variable_used(object)
                .filter(|&variable| {
                    variable.is(K::VariableDeclaration) && is_within(variable, declaration)
                })
                .and_then(|variable| variable.initializer())
                .is_some_and(|value| unwrap(value).kind().is_function_like())
    }

    fn is_quiet(self, declaration: Node<'a>, node: Node<'a>) -> bool {
        let kind = node.kind();
        if kind.is_type_node() {
            return true;
        }
        if matches!(kind, K::GetAccessor | K::SetAccessor) || is_class_like(node) {
            return false;
        }
        if kind.is_function_like() {
            return node
                .name()
                .is_none_or(|name| !name.is(K::ComputedPropertyName));
        }
        if node.is(K::BinaryExpression) {
            let (left, operator) = (node.left(), node.operator());
            let is_put = operator == K::EqualsToken
                && (left.is(K::Identifier)
                    || (left.is(K::PropertyAccessExpression)
                        && self.is_own_function_in(declaration, left.expression())));
            let is_known = is_put
                || gives_operand(operator)
                || matches!(
                    operator,
                    K::EqualsEqualsEqualsToken | K::ExclamationEqualsEqualsToken
                );
            return is_known
                && self.is_quiet(declaration, left)
                && self.is_quiet(declaration, node.right());
        }
        is_plain(node)
            && node
                .children()
                .all(|child| self.is_quiet(declaration, child))
    }
}
