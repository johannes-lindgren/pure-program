//! Uses of a value with the type `any`, which can come from a library:
//! `JSON.parse(text).name`. Only having such a value is fine, and so is passing it
//! to where any value is accepted.

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::shown;

const NAME: &str = "no-unsafe-any";

/// What is used here: the object of a property, or the function of a call.
fn used_in(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        K::PropertyAccessExpression
        | K::ElementAccessExpression
        | K::CallExpression
        | K::NewExpression => Some(node.expression()),
        K::TaggedTemplateExpression => Some(node.tag()),
        _ => None,
    }
}

fn unwrap(node: Node<'_>) -> Node<'_> {
    if matches!(
        node.kind(),
        K::ParenthesizedExpression | K::NonNullExpression
    ) {
        unwrap(node.expression())
    } else {
        node
    }
}

/// Not the name of something that is declared, imported or accessed.
fn is_value(node: Node<'_>) -> bool {
    let parent = node.outer();
    match parent.kind() {
        K::CallExpression | K::NewExpression => parent.expression() != node,
        K::PropertyAccessExpression => false,
        K::BinaryExpression => parent.right() == node,
        K::VariableDeclaration | K::PropertyAssignment | K::PropertyDeclaration | K::Parameter => {
            parent.initializer() == Some(node)
        }
        K::ShorthandPropertyAssignment => parent.name() == Some(node),
        K::ReturnStatement
        | K::ArrowFunction
        | K::ParenthesizedExpression
        | K::ConditionalExpression
        | K::ArrayLiteralExpression
        | K::SpreadElement
        | K::SpreadAssignment
        | K::JsxExpression
        | K::JsxSpreadAttribute
        | K::YieldExpression
        | K::AwaitExpression => true,
        _ => false,
    }
}

fn arguments_of(r#type: Type<'_>) -> &[Type<'_>] {
    if r#type.is_reference() {
        r#type.arguments()
    } else {
        &[]
    }
}

fn has_any(r#type: Type<'_>, depth: u32) -> bool {
    r#type.is_any()
        || depth < 3
            && arguments_of(r#type)
                .iter()
                .any(|&part| has_any(part, depth + 1))
}

/// Whether a value gets a more exact type than it has. For `any[]`, the type of what is inside counts too.
fn loses<'a>(from: Type<'a>, to: Type<'a>, depth: u32) -> bool {
    if to.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::TYPE_PARAMETER) {
        return false;
    }
    if from.is_any() {
        return true;
    }
    if depth > 3 {
        return false;
    }
    let targets = to.members();
    if targets
        .iter()
        .any(|target| target.has_flags(type_flags::UNKNOWN))
    {
        return false;
    }
    let parts = arguments_of(from);
    let mut same = targets
        .into_iter()
        .filter(|target| {
            arguments_of(*target).len() == parts.len() && target.target() == from.target()
        })
        .map(arguments_of)
        .peekable();
    same.peek().is_some()
        && same.all(|others| {
            parts
                .iter()
                .zip(others)
                .any(|(&part, &other)| loses(part, other, depth + 1))
        })
}

/// Where a promise may be given instead of its value, such as after `return` in an
/// async function, the value of the promise counts.
fn loses_inside_promise<'a>(from: Type<'a>, to: Type<'a>) -> bool {
    let is_named = |r#type: Type<'a>, names: &[&str]| {
        r#type
            .symbol()
            .is_some_and(|symbol| names.contains(&symbol.name()))
    };
    let ([value], true) = (
        arguments_of(from),
        is_named(from, &["Promise", "PromiseLike"]),
    ) else {
        return false;
    };
    let members = to.members();
    !members
        .iter()
        .any(|member| member.target() == from.target())
        && members
            .iter()
            .filter(|member| is_named(**member, &["PromiseLike"]))
            .any(|member| {
                arguments_of(*member)
                    .first()
                    .is_some_and(|&expected| loses(*value, expected, 0))
            })
}

/// Whether `await` gets this value. Then the result of the `await` is looked at instead.
fn is_awaited(node: Node<'_>) -> bool {
    let parent = node.outer();
    match parent.kind() {
        K::AwaitExpression => true,
        K::ParenthesizedExpression => is_awaited(parent),
        K::ConditionalExpression => parent.condition() != node && is_awaited(parent),
        _ => false,
    }
}

impl<'a> Check<'_, 'a> {
    fn is_any(&self, node: Node<'a>) -> bool {
        self.types.at(node).is_any()
    }

    /// In `data.user.name`, only the first use is reported.
    fn is_reported(&self, node: Node<'a>) -> bool {
        used_in(unwrap(node)).is_some_and(|used| self.is_any(used) || self.is_reported(used))
    }

    pub fn any_use(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let Some(used) = used_in(node) else { return };
        if matches!(used.kind(), K::ImportKeyword | K::SuperKeyword)
            || !self.is_any(used)
            || self.is_reported(used)
        {
            return;
        }
        let action = match node.kind() {
            K::PropertyAccessExpression | K::ElementAccessExpression => "reading a property of it",
            K::NewExpression => "creating an object with it",
            _ => "calling it",
        };
        self.report(
            NAME,
            used,
            format!(
                "{} has the type `any`, so nothing checks that {action} works.",
                shown(used)
            ),
        );
    }

    pub fn any_value(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        // For `await JSON.parse(text)`, that is already reported at `JSON.parse(text)`.
        if !is_value(node) || node.is(K::AwaitExpression) && self.is_any(node.expression()) {
            return;
        }
        let r#type = self.types.at(node);
        if !has_any(r#type, 0) {
            return;
        }
        let Some(expected) = self.expected_at(node) else {
            return;
        };
        let is_lost = loses(r#type, expected, 0)
            || !is_awaited(node) && loses_inside_promise(r#type, expected);
        if !is_lost || self.is_reported(node) || self.is_empty_collection(node, r#type) {
            return;
        }
        self.report(
            NAME,
            node,
            format!(
                "{} has the type `{}`, so nothing checks that it is a `{}`.",
                shown(node),
                // The type `any` of an import that is not found has the name of that import.
                if r#type.is_any() {
                    "any"
                } else {
                    r#type.text()
                },
                expected.text()
            ),
        );
    }

    /// `new Map()` has the type `Map<any, any>`, but nothing is in it.
    fn is_empty_collection(&self, node: Node<'a>, r#type: Type<'a>) -> bool {
        let node = unwrap(node);
        node.is(K::NewExpression)
            && node.arguments().is_empty()
            && self
                .types
                .is_built_in_named(r#type, &["Map", "Set", "WeakMap", "WeakSet"])
    }

    fn expected_at(&self, node: Node<'a>) -> Option<Type<'a>> {
        let parent = node.outer();
        let is_assigned =
            parent.is(K::BinaryExpression) && parent.operator_token().is(K::EqualsToken);
        if is_assigned {
            return Some(self.types.at(parent.left()));
        }
        // Without a type, a variable just gets the one of the value.
        if matches!(
            parent.kind(),
            K::VariableDeclaration | K::PropertyDeclaration
        ) && parent.type_node().is_none()
        {
            return None;
        }
        self.types.program.contextual_type(node)
    }

    /// `const { name } = JSON.parse(text)`
    pub fn any_pattern(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let Some(name) = node.name() else { return };
        let takes_nothing = name.is(K::ObjectBindingPattern) && name.elements().is_empty();
        if name.is(K::Identifier) || takes_nothing {
            return;
        }
        let value = node.initializer();
        let source = value.filter(|_| node.type_node().is_none()).unwrap_or(name);
        if self.is_any(source) && !value.is_some_and(|value| self.is_reported(value)) {
            self.report(
                NAME,
                source,
                "This has the type `any`, so nothing checks that taking it apart works.",
            );
        }
    }
}
