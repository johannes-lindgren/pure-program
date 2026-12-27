//! Questions about the code that need no types.

use pure_typescript::{Node, SyntaxKind as K, modifier_flags, node_flags};

/// What is inside of parentheses.
pub fn inside(node: Node<'_>) -> Node<'_> {
    if node.is(K::ParenthesizedExpression) {
        inside(node.expression())
    } else {
        node
    }
}

/// The node around one and its parentheses, and the outermost of the two, which is a part of the first.
pub fn around(node: Node<'_>) -> (Node<'_>, Node<'_>) {
    let mut part = node;
    loop {
        let outer = part.outer();
        if !matches!(
            outer.kind(),
            K::ParenthesizedExpression | K::ParenthesizedType
        ) {
            return (outer, part);
        }
        part = outer;
    }
}

pub fn is_access(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        K::PropertyAccessExpression | K::ElementAccessExpression
    )
}

pub fn is_call_or_new(node: Node<'_>) -> bool {
    matches!(node.kind(), K::CallExpression | K::NewExpression)
}

/// The call that a value is an argument of, and its position, as in `list.map(Number)`.
pub fn argument_position<'a>(node: Node<'a>) -> Option<(Node<'a>, usize)> {
    let (outer, part) = around(node);
    if !is_call_or_new(outer) {
        return None;
    }
    outer
        .arguments()
        .position(part)
        .map(|position| (outer, position))
}

/// A function in an expression.
pub fn is_function_value(node: Node<'_>) -> bool {
    matches!(node.kind(), K::ArrowFunction | K::FunctionExpression)
}

/// Something with code that runs when it is called.
pub fn is_function(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        K::ArrowFunction
            | K::FunctionExpression
            | K::FunctionDeclaration
            | K::MethodDeclaration
            | K::Constructor
            | K::GetAccessor
            | K::SetAccessor
    )
}

/// The function whose result a place in its code can give.
pub fn function_around(node: Node<'_>) -> Option<Node<'_>> {
    node.ancestors().skip(1).find(|&outer| is_function(outer))
}

pub fn has_modifier(node: Node<'_>, flags: u32) -> bool {
    node.modifier_flags() & flags != 0
}

pub fn is_async(node: Node<'_>) -> bool {
    has_modifier(node, modifier_flags::ASYNC)
}

pub fn is_ambient(node: Node<'_>) -> bool {
    node.has_flags(node_flags::AMBIENT)
}

/// The operator of `left && right`, if it is one that does not always look at the right side.
pub fn logical_operator(node: Node<'_>) -> Option<K> {
    let operator = binary_operator(node)?;
    matches!(
        operator,
        K::AmpersandAmpersandToken | K::BarBarToken | K::QuestionQuestionToken
    )
    .then_some(operator)
}

pub fn binary_operator(node: Node<'_>) -> Option<K> {
    node.is(K::BinaryExpression)
        .then(|| node.operator_token().kind())
}

/// `=`, `&&=`, `||=` and `??=`, which keep a value as it is.
pub fn is_plain_assignment(operator: K) -> bool {
    matches!(
        operator,
        K::EqualsToken
            | K::AmpersandAmpersandEqualsToken
            | K::BarBarEqualsToken
            | K::QuestionQuestionEqualsToken
    )
}

/// `+=` and others, which compute a new value.
pub fn is_computing_assignment(operator: K) -> bool {
    matches!(
        operator,
        K::PlusEqualsToken
            | K::MinusEqualsToken
            | K::AsteriskEqualsToken
            | K::AsteriskAsteriskEqualsToken
            | K::SlashEqualsToken
            | K::PercentEqualsToken
            | K::LessThanLessThanEqualsToken
            | K::GreaterThanGreaterThanEqualsToken
            | K::GreaterThanGreaterThanGreaterThanEqualsToken
            | K::AmpersandEqualsToken
            | K::BarEqualsToken
            | K::CaretEqualsToken
    )
}

/// `&=`, `|=` and `^=`.
pub fn is_bitwise_assignment(operator: K) -> bool {
    matches!(
        operator,
        K::AmpersandEqualsToken | K::BarEqualsToken | K::CaretEqualsToken
    )
}

/// `==`, `===`, `!=`, `!==`, `<`, `<=`, `>` and `>=`.
pub fn is_comparison(operator: K) -> bool {
    matches!(
        operator,
        K::EqualsEqualsToken
            | K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::ExclamationEqualsEqualsToken
            | K::LessThanToken
            | K::LessThanEqualsToken
            | K::GreaterThanToken
            | K::GreaterThanEqualsToken
    )
}

/// Whether `[a, b]` or `{ a }` is what something is assigned to, and not a value.
pub fn is_pattern(literal: Node<'_>) -> bool {
    let mut node = literal;
    loop {
        let (outer, part) = around(node);
        match outer.kind() {
            K::BinaryExpression => {
                return outer.operator_token().is(K::EqualsToken) && outer.left() == part;
            }
            K::ForOfStatement | K::ForInStatement => return outer.initializer() == Some(part),
            K::PropertyAssignment if outer.initializer() == Some(part) => node = outer.outer(),
            K::SpreadAssignment => node = outer.outer(),
            K::SpreadElement => node = outer,
            K::ArrayLiteralExpression => node = outer,
            _ => return false,
        }
    }
}

/// The value of a text or a number that is written in the code.
pub fn written_name(node: Node<'_>) -> Option<&str> {
    matches!(
        node.kind(),
        K::StringLiteral | K::NoSubstitutionTemplateLiteral | K::NumericLiteral
    )
    .then(|| node.text())
}

/// The name of a property or a member, unless it is computed.
pub fn declared_name(name: Node<'_>) -> Option<&str> {
    match name.kind() {
        K::Identifier | K::PrivateIdentifier => Some(name.text()),
        K::ComputedPropertyName => written_name(inside(name.expression())),
        _ => written_name(name),
    }
}

/// The condition of a statement or of `a ? b : c`.
pub fn condition_of(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        K::IfStatement | K::WhileStatement | K::DoStatement => Some(node.expression()),
        K::ConditionalExpression => Some(node.condition()),
        K::ForStatement => node.try_condition(),
        _ => None,
    }
}

/// Whether only the value being like `true` or like `false` matters here.
pub fn is_only_a_condition(node: Node<'_>) -> bool {
    let (outer, part) = around(node);
    if let Some(operator) = logical_operator(outer) {
        return (operator == K::AmpersandAmpersandToken && outer.left() == part)
            || is_only_a_condition(outer);
    }
    if outer.is(K::PrefixUnaryExpression) {
        return outer.operator() == K::ExclamationToken;
    }
    condition_of(outer) == Some(part)
}

/// The types that a class or an interface extends and implements.
pub fn heritage<'a>(node: Node<'a>) -> impl Iterator<Item = Node<'a>> {
    node.heritage_clauses()
        .iter()
        .flat_map(|clause| clause.types().iter())
}

/// Whether a parameter has a type in the code, and not only the one that is expected.
pub fn has_written_parameter(function: Node<'_>) -> bool {
    parameters(function).any(|parameter| parameter.type_node().is_some())
}

/// The parameters without `this`, which only has a type.
pub fn parameters<'a>(function: Node<'a>) -> impl Iterator<Item = Node<'a>> {
    function
        .parameters()
        .iter()
        .filter(|parameter| !is_this_parameter(*parameter))
}

pub fn is_this_parameter(parameter: Node<'_>) -> bool {
    parameter
        .name()
        .is_some_and(|name| name.is(K::Identifier) && name.text() == "this")
}

/// A value for a message, or "This" if it is long.
pub fn shown(node: Node<'_>) -> String {
    let code = node.written_code();
    if code.chars().count() > 40 || code.contains('\n') {
        "This".into()
    } else {
        format!("`{code}`")
    }
}

pub fn is_assignment(operator: K) -> bool {
    is_plain_assignment(operator) || is_computing_assignment(operator)
}
