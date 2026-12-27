//! What the use of a variable puts in its object.

use pure_typescript::{Node, SyntaxKind as K, Visit};

use crate::builtins::{Builtin, Returns};
use crate::callees::{Target, changes_list};
use crate::context::Context;
use crate::effects::Place;
use crate::syntax::{
    assignment_targets, is_class_like, is_indirect, is_property_or_element, is_string_literal_like,
    unwrap,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct Write<'a> {
    /// `None` if it can be any property.
    pub name: Option<&'a str>,
    /// `None` if that is not clear.
    pub value: Option<Node<'a>>,
    /// Whether the value is a method that is written in place.
    pub is_new_function: bool,
}

impl<'a> Write<'a> {
    pub fn of(value: Node<'a>) -> Self {
        Self {
            value: Some(value),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug)]
pub enum Written<'a> {
    Nothing,
    /// Other code can get hold of the object, and could put something in it.
    Unknown,
    These(Vec<Write<'a>>),
}

fn is_target_of<'a>(node: Node<'a>, expression: Node<'a>) -> bool {
    assignment_targets(node)
        .into_iter()
        .any(|target| unwrap(target) == unwrap(expression))
}

/// Whether destructuring assigns to an expression, as in `[box.item] = [other]`.
pub fn is_pattern_target(expression: Node) -> bool {
    let mut node = expression;
    loop {
        let Some(parent) = node.parent() else {
            return false;
        };
        let is_part = matches!(
            parent.kind(),
            K::ArrayLiteralExpression
                | K::ObjectLiteralExpression
                | K::PropertyAssignment
                | K::ShorthandPropertyAssignment
                | K::SpreadElement
                | K::SpreadAssignment
        )
            // A default, as in `[box.item = other] = []`.
            || (parent.is(K::BinaryExpression) && parent.left() == node);
        if !is_part {
            return node != expression && is_target_of(parent, expression);
        }
        if node != expression && is_target_of(parent, expression) {
            return true;
        }
        node = parent;
    }
}

/// The value in `{ value: list, enumerable: false }`, which describes a property.
fn described_value(description: Node) -> Option<Write> {
    let object = unwrap(description);
    if !object.is(K::ObjectLiteralExpression) {
        return None;
    }
    let mut found = None;
    for property in object.properties().iter() {
        let name = property.name().filter(|name| {
            name.is(K::Identifier)
                && matches!(
                    name.text(),
                    "value" | "writable" | "enumerable" | "configurable"
                )
        })?;
        match property.kind() {
            K::MethodDeclaration => {
                found = Some(Write {
                    is_new_function: true,
                    ..Write::default()
                });
            }
            K::PropertyAssignment if name.text() == "value" => {
                found = property.initializer().map(Write::of);
            }
            K::PropertyAssignment => {}
            _ => return None,
        }
    }
    found
}

/// The same for `{ items: { value: list }, size: { value: 1 } }`.
fn described_properties(descriptions: Node) -> Option<Vec<Write>> {
    let object = unwrap(descriptions);
    if !object.is(K::ObjectLiteralExpression) {
        return None;
    }
    let write_of = |property| {
        let property: Node = property;
        let name = property.name().filter(|name| {
            property.is(K::PropertyAssignment) && !name.is(K::ComputedPropertyName)
        })?;
        Some(Write {
            name: Some(name.text()),
            ..described_value(property.initializer()?)?
        })
    };
    object.properties().iter().map(write_of).collect()
}

/// Whether a method can get at the object that it is called on.
pub(super) fn uses_this(declaration: Node) -> bool {
    let mut is_used = false;
    declaration.visit(&mut |node| {
        is_used = is_used || matches!(node.kind(), K::ThisKeyword | K::SuperKeyword);
        if is_used {
            Visit::Skip
        } else {
            Visit::Continue
        }
    });
    is_used
}

/// Whether a use of a variable cannot change its object, or give it to others.
fn is_harmless<'a>(node: Node<'a>, parent: Node<'a>) -> bool {
    let is_name = || parent.name() == Some(node);
    match parent.kind() {
        // Its own declaration, and assignments, of which the values are known.
        K::VariableDeclaration => is_name(),
        K::BinaryExpression => match parent.operator() {
            K::EqualsToken => parent.left() == node && parent.outer().is(K::ExpressionStatement),
            K::EqualsEqualsToken
            | K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::ExclamationEqualsEqualsToken
            | K::InstanceOfKeyword
            | K::InKeyword => true,
            _ => false,
        },
        K::TypeOfExpression
        | K::PrefixUnaryExpression
        | K::SpreadAssignment
        | K::SpreadElement
        | K::ForOfStatement
        | K::ForInStatement => true,
        K::CallExpression | K::NewExpression => parent.expression() == node,
        _ if parent
            .parent()
            .is_some_and(|outer| outer.is(K::HeritageClause)) =>
        {
            true
        }
        kind => (kind.is_function_like() || is_class_like(parent)) && is_name(),
    }
}

impl<'a> Context<'a> {
    /// What the use of a variable puts in its object.
    pub fn written_by(self, reference: Node<'a>) -> Written<'a> {
        let mut node = reference;
        while node.outer().kind().is_expression() && unwrap(node.outer()) == reference {
            node = node.outer();
        }
        let parent = node.outer();
        if is_property_or_element(parent) && parent.expression() == node {
            return self.written_through(parent);
        }
        if parent.is(K::CallExpression)
            && let Some(index) = parent.arguments().position(node)
        {
            return self.written_by_call(parent, index);
        }
        if is_harmless(node, parent) {
            Written::Nothing
        } else {
            Written::Unknown
        }
    }

    /// The same for something that is done with a property.
    fn written_through(self, access: Node<'a>) -> Written<'a> {
        let name = if access.is(K::PropertyAccessExpression) {
            access.name().map(|name| name.text())
        } else {
            Some(access.argument_expression())
                .filter(|&key| is_string_literal_like(key))
                .map(|key| key.text())
        };
        let named = Write {
            name,
            ..Write::default()
        };
        let mut outer = access;
        while outer.outer().kind().is_expression() && unwrap(outer.outer()) == access {
            outer = outer.outer();
        }
        if is_pattern_target(outer) {
            return Written::These(vec![named]);
        }
        let user = outer.outer();
        if is_target_of(user, access) {
            if user.is(K::BinaryExpression) && user.left() == outer {
                return Written::These(vec![Write {
                    value: Some(user.right()),
                    ..named
                }]);
            }
            return if user.is(K::DeleteExpression) {
                Written::Nothing
            } else {
                Written::These(vec![named])
            };
        }
        if user.is(K::TaggedTemplateExpression) && user.tag() == outer {
            return Written::Unknown;
        }
        if !user.is(K::CallExpression) || user.expression() != outer {
            return Written::Nothing;
        }
        self.written_by_method(user, name)
    }

    /// The same for a method of the object that is called.
    fn written_by_method(self, call: Node<'a>, name: Option<&'a str>) -> Written<'a> {
        let callee = self.direct_callee(call);
        if callee.is_some_and(|callee| callee.body().is_some() && !uses_this(callee)) {
            return Written::Nothing;
        }
        let builtin = callee.and_then(|callee| self.builtin_in(call, callee));
        // A method of a text or list of those, of which TypeScript does not know that it is one.
        let targets = self.callee_of(call, None).targets;
        let is_without_this = |target: &Target<'a>| {
            target.has_body()
                && target
                    .declaration()
                    .is_some_and(|declaration| !uses_this(declaration))
        };
        if targets.len() > 1 && targets.iter().all(is_without_this) {
            return Written::Nothing;
        }
        let arguments = call.arguments();
        let is_statement = call.outer().is(K::ExpressionStatement);
        let has_spread = arguments.iter().any(|each| each.is(K::SpreadElement));
        let is_data = |target: &Target<'a>| match target {
            Target::Data => true,
            Target::Parameter(target) => target.is_from_result,
            _ => false,
        };
        if let Some(name) = name.filter(|_| !targets.is_empty() && targets.iter().all(is_data)) {
            if !changes_list(name) {
                return Written::Nothing;
            }
            return if !is_statement {
                Written::Unknown
            } else if has_spread {
                Written::These(vec![Write::default()])
            } else {
                Written::These(arguments.iter().map(Write::of).collect())
            };
        }
        let builtin = builtin.filter(|builtin| builtin.described.is_none() && !is_indirect(call));
        let Some(builtin) = builtin else {
            return Written::Unknown;
        };
        // `const same = list.sort()` is another name for the list.
        if builtin.returns == Some(Returns::Place(Place::This)) && !is_statement {
            return Written::Unknown;
        }
        let gives_list = arguments.iter().any(|argument| {
            builtin.is_callback_at(call, argument) && self.gets_list(&builtin, argument)
        });
        if gives_list {
            return Written::Unknown;
        }
        if builtin.stores.is_empty() {
            return Written::Nothing;
        }
        if has_spread {
            return Written::These(vec![Write::default()]);
        }
        let stored = arguments
            .iter()
            .enumerate()
            .filter(|&(index, _)| builtin.is_at(index, &builtin.stores));
        Written::These(stored.map(|(_, value)| Write::of(value)).collect())
    }

    /// The same for a function that gets the object as an argument.
    fn written_by_call(self, call: Node<'a>, index: usize) -> Written<'a> {
        let called = self.direct_callee(call).filter(|_| !is_indirect(call));
        // The child keeps its own prototype, which gets another parent.
        if index == 0
            && called.is_some_and(|called| self.is_inherits(called))
            && let Some(parent) = call.arguments().get(1)
            && !parent.is(K::SpreadElement)
        {
            return Written::These(vec![Write {
                name: Some("super_"),
                ..Write::of(parent)
            }]);
        }
        let builtin = self
            .direct_callee(call)
            .and_then(|callee| self.builtin_in(call, callee))
            .filter(|builtin| {
                builtin.described.is_none()
                    && !is_indirect(call)
                    && !builtin.name.starts_with("Reflect.")
            });
        let Some(builtin) = builtin else {
            return Written::Unknown;
        };
        let is_at = |places: &[Place]| builtin.is_at(index, places);
        // `const same = Object.defineProperty(object, ...)` is another name for the object.
        let is_kept = builtin.returns == Some(Returns::Place(Place::At(index)))
            && !call.outer().is(K::ExpressionStatement);
        if is_at(&builtin.mutates) && !builtin.stores.is_empty() && !is_kept {
            let arguments = call.arguments();
            let any = vec![Write::default()];
            let Some(property) = arguments.get(1) else {
                return Written::These(any);
            };
            return Written::These(match &*builtin.name {
                "ObjectConstructor.defineProperties" => {
                    described_properties(property).unwrap_or(any)
                }
                "ObjectConstructor.defineProperty" => {
                    let described = arguments.get(2).and_then(described_value);
                    vec![Write {
                        name: is_string_literal_like(property).then(|| property.text()),
                        ..described.unwrap_or_default()
                    }]
                }
                _ => any,
            });
        }
        if is_kept {
            return Written::Unknown;
        }
        // The list has what is inside the object, not the object itself.
        if matches!(
            &*builtin.name,
            "ObjectConstructor.entries" | "ObjectConstructor.values"
        ) {
            return Written::Nothing;
        }
        // `new Map(list)` takes what is in the list, but `[].concat(list)` and `lists.push(list)` can keep the list.
        let is_taken_apart = builtin
            .implicit
            .as_ref()
            .is_some_and(|implicit| is_at(&implicit.iterate) || is_at(&implicit.getters));
        if !is_taken_apart && (is_at(&builtin.stores) || is_at(&builtin.shares)) {
            return Written::Unknown;
        }
        // The object that a callback gets as `this`.
        let is_this = builtin
            .calls
            .iter()
            .any(|place| matches!(place, Place::At(place) if *place < index));
        if is_this {
            Written::Unknown
        } else {
            Written::Nothing
        }
    }

    /// Whether a callback gets the list itself too, as in `list.map((item, index, list) => ...)`.
    fn gets_list(self, builtin: &Builtin, callback: Node<'a>) -> bool {
        let is_reduce = builtin.name.ends_with(".reduce") || builtin.name.ends_with(".reduceRight");
        let position = if is_reduce { 3 } else { 2 };
        let signatures = self.type_at(callback).call_signatures();
        signatures.is_empty()
            || signatures.iter().any(|signature| {
                signature.parameters().len() > position
                    || signature.declaration().is_some_and(|declaration| {
                        declaration.parameters().iter().any(|parameter| {
                            parameter.is(K::Parameter) && parameter.dot_dot_dot_token().is_some()
                        })
                    })
            })
    }
}
