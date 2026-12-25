//! The conventions of React that code follows without saying so in its types.

use pure_typescript::{Node, SyntaxKind as K};

use crate::syntax::{is_function_literal, unwrap};

/// The name of a function, also for `const Todo = memo(() => ...)`.
pub fn name_node_of(declaration: Node) -> Option<Node> {
    if declaration.is(K::FunctionDeclaration) {
        return declaration.name();
    }
    if !is_function_literal(declaration) {
        return None;
    }
    let mut node = declaration;
    loop {
        let outer = node.outer();
        let is_same_value =
            outer.kind().is_expression() && (unwrap(outer) != outer || is_wrapper(outer, node));
        if !is_same_value {
            break;
        }
        node = outer;
    }
    let parent = node.outer();
    parent
        .name()
        .filter(|name| parent.is(K::VariableDeclaration) && name.is(K::Identifier))
}

fn is_wrapper<'a>(call: Node<'a>, argument: Node<'a>) -> bool {
    if !call.is(K::CallExpression) || call.arguments().first() != Some(argument) {
        return false;
    }
    let callee = unwrap(call.expression());
    let name = if callee.is(K::PropertyAccessExpression) {
        callee.name()
    } else {
        Some(callee)
    };
    name.is_some_and(|name| {
        name.is(K::Identifier) && matches!(name.text(), "forwardRef" | "memo" | "observer")
    })
}

/// Such as `useState`.
pub fn is_hook_name(name: &str) -> bool {
    name.strip_prefix("use").is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|first| first.is_ascii_uppercase() || first.is_ascii_digit())
    })
}
