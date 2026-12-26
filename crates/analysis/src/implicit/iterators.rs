//! The iterators that code uses up.

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use crate::builtins::objects_at;
use crate::context::Context;
use crate::syntax::{arguments_of, optional_expression, unwrap};

pub fn iterated_in(node: Node) -> Option<Node> {
    match node.kind() {
        K::ForOfStatement | K::SpreadElement => Some(node.expression()),
        K::YieldExpression if node.asterisk_token().is_some() => optional_expression(node),
        K::VariableDeclaration
            if node
                .name()
                .is_some_and(|name| name.is(K::ArrayBindingPattern)) =>
        {
            node.initializer()
        }
        _ => None,
    }
}

/// Whether this is an iterator that gives itself to `for`, as those of JavaScript do, and not a list or another object that creates one each time.
fn finds_iterator<'a>(context: Context<'a>, r#type: Type<'a>) -> bool {
    if r#type.is_union() {
        return r#type.types().iter().any(|&part| context.is_iterator(part));
    }
    if !r#type.has_flags(type_flags::OBJECT | type_flags::INTERSECTION) {
        return false;
    }
    let has = |test: fn(&str) -> bool| {
        r#type
            .properties()
            .iter()
            .any(|property| test(property.escaped_name()))
    };
    has(|name| "next return throw".split(' ').any(|method| method == name))
        && has(|name| name.starts_with("__@iterator@") || name.starts_with("__@asyncIterator@"))
}

fn is_assignment(node: Node) -> bool {
    node.is(K::BinaryExpression) && node.operator() == K::EqualsToken
}

fn is_in_pattern(node: Node) -> bool {
    let parent = node.outer();
    match parent.kind() {
        K::ForOfStatement => parent.initializer() == Some(node),
        K::BinaryExpression => parent.left() == node && is_assignment(parent),
        K::ArrayLiteralExpression => is_in_pattern(parent),
        K::PropertyAssignment => {
            parent.initializer() == Some(node) && is_in_pattern(parent.outer())
        }
        _ => false,
    }
}

/// The types of what is in there: under a name, or in the list.
fn inside<'a>(types: Vec<Type<'a>>, key: Option<&str>) -> Vec<Type<'a>> {
    types
        .into_iter()
        .filter_map(|r#type| {
            key.and_then(|key| r#type.property(key))
                .map(|property| property.r#type())
                .or_else(|| r#type.number_index_type())
        })
        .collect()
}

impl<'a> Context<'a> {
    fn is_iterator(self, r#type: Type<'a>) -> bool {
        let known = &self.shared.implicit.iterators;
        known.get(r#type, || finds_iterator(self, r#type))
    }

    /// The iterators that this uses up. `[...items]` leaves a list as it is, but after
    /// `[...list.values()]` with an iterator that has a name, nothing is left in it.
    /// That is a change like any other: the next one to read it gets something else.
    pub fn iterators_used_in(self, node: Node<'a>) -> Vec<Node<'a>> {
        let iterated = iterated_in(node).or_else(|| {
            let is_pattern =
                node.is(K::BinaryExpression) && unwrap(node.left()).is(K::ArrayLiteralExpression);
            is_pattern.then(|| node.right())
        });
        if let Some(iterated) = iterated {
            let is_meant = self.gives_iterator(iterated);
            return if is_meant { vec![iterated] } else { vec![] };
        }
        if !matches!(node.kind(), K::CallExpression | K::NewExpression) {
            return vec![];
        }
        let mut passed = arguments_of(node);
        passed.retain(|&argument| self.gives_iterator(argument));
        let targets = self.callee_of(node, None).targets;
        let mut used = vec![];
        for declaration in targets.iter().filter_map(|target| target.declaration()) {
            // In JavaScript, there may be no telling what a parameter is, so the function that gets the iterator counts.
            if declaration.body().is_some() {
                used.extend(&passed);
                continue;
            }
            let builtin = self.builtin_in(node, declaration);
            let iterate = builtin
                .as_ref()
                .and_then(|builtin| Some((&builtin.implicit.as_ref()?.iterate, builtin.rest)));
            if let Some((places, rest)) = iterate {
                let objects = objects_at(node, places, rest).into_iter().flatten();
                used.extend(objects.filter(|&object| self.gives_iterator(object)));
            }
        }
        used
    }

    fn gives_iterator(self, object: Node<'a>) -> bool {
        let node = unwrap(object);
        // `const { items = shared } = {}` has no type in JavaScript, and `const items: Iterable<number> = shared` does not tell all.
        let given = || {
            matches!(node.kind(), K::Identifier | K::PropertyAccessExpression)
                .then(|| self.symbol_of(node)?.value_declaration())
                .flatten()
                .filter(|declaration| {
                    matches!(
                        declaration.kind(),
                        K::BindingElement
                            | K::Parameter
                            | K::VariableDeclaration
                            | K::PropertyDeclaration
                            | K::PropertyAssignment
                    )
                })?
                .initializer()
        };
        self.is_iterator(self.type_at(node))
            || given().is_some_and(|given| self.is_iterator(self.type_at(unwrap(given))))
    }

    /// The same for a list pattern that has no expression for what it takes apart:
    /// `[first]` in `const { items: [first] } = box`, or as a parameter.
    pub fn uses_up_iterator(self, node: Node<'a>) -> bool {
        if node.is(K::ArrayBindingPattern) {
            let parent = node.outer();
            let is_variable = parent.is(K::VariableDeclaration);
            return match parent.initializer() {
                Some(value) if self.is_iterator(self.type_at(value)) => !is_variable,
                Some(_) if is_variable => false,
                _ => self.is_iterator(self.type_at(node)),
            };
        }
        if !node.is(K::ArrayLiteralExpression) {
            return false;
        }
        let parent = node.outer();
        // `[first] = items` has an expression, but not if that is a default inside another pattern.
        let is_whole = parent.is(K::BinaryExpression) && parent.left() == node;
        !(is_whole && !is_in_pattern(parent))
            && self
                .taken_apart_by(node)
                .is_some_and(|types| types.into_iter().any(|part| self.is_iterator(part)))
    }

    /// The types of what a pattern in an assignment takes apart: that of `box.items`
    /// for `[first]` in `({ items: [first] } = box)`. `None` if it is no pattern.
    fn taken_apart_by(self, node: Node<'a>) -> Option<Vec<Type<'a>>> {
        let parent = node.outer();
        match parent.kind() {
            K::ForOfStatement if parent.initializer() == Some(node) => {
                Some(inside(vec![self.type_at(parent.expression())], None))
            }
            K::BinaryExpression if parent.left() == node && is_assignment(parent) => {
                let mut types = vec![self.type_at(parent.right())];
                if is_in_pattern(parent) {
                    types.extend(self.taken_apart_by(parent).into_iter().flatten());
                }
                Some(types)
            }
            K::ArrayLiteralExpression => {
                let index = parent.elements().position(node)?.to_string();
                Some(inside(self.taken_apart_by(parent)?, Some(&index)))
            }
            K::PropertyAssignment if parent.initializer() == Some(node) => {
                let name = parent
                    .name()
                    .filter(|name| !name.is(K::ComputedPropertyName));
                let name = name.map(|name| name.text());
                Some(inside(self.taken_apart_by(parent.outer())?, name))
            }
            _ => None,
        }
    }
}
