//! The name that a function goes by, also for `const Todo = memo(() => ...)`.

use pure_typescript::{Node, SyntaxKind as K};

pub fn is_function_node(node: Node) -> bool {
    matches!(
        node.kind(),
        K::FunctionDeclaration
            | K::FunctionExpression
            | K::ArrowFunction
            | K::MethodDeclaration
            | K::GetAccessor
            | K::SetAccessor
            | K::Constructor
    )
}

/// Whether this only stands around a value.
pub fn is_around(node: Node) -> bool {
    matches!(
        node.kind(),
        K::ParenthesizedExpression
            | K::AsExpression
            | K::NonNullExpression
            | K::SatisfiesExpression
    )
}

pub fn name_of(node: Node<'_>) -> Option<Node<'_>> {
    if let Some(name) = Some(node)
        .filter(|&node| is_function_node(node) && !node.is(K::ArrowFunction))
        .and_then(Node::name)
    {
        return Some(name);
    }
    let parent = node.parent()?;
    let is_value = || parent.initializer() == Some(node);
    match parent.kind() {
        K::VariableDeclaration => parent
            .name()
            .filter(|name| is_value() && name.is(K::Identifier)),
        K::PropertyAssignment | K::PropertyDeclaration => parent.name().filter(|_| is_value()),
        // The callback in `const total = list.reduce(...)` is not called `total`, but nothing else has that name either.
        K::CallExpression => (parent.arguments().first() == Some(node))
            .then(|| name_of(parent))
            .flatten(),
        _ if is_around(parent) => name_of(parent),
        _ => None,
    }
}
