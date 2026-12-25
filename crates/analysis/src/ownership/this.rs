//! What `this` is, and which object a method is called on.

use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K, modifier_flags};

use super::nodes::is_named;
use super::{Owners, created};
use crate::callees::extended_by;
use crate::context::Context;
use crate::syntax::{
    arguments_of, callee_of, find_ancestor, is_indirect, is_javascript, is_property_or_element,
    is_within, unwrap,
};

/// The object that a method is called on.
pub fn receiver_of(call: Node) -> Option<Node> {
    if call.is(K::NewExpression) {
        return None;
    }
    let method = unwrap(callee_of(call));
    is_property_or_element(method).then(|| method.expression())
}

/// What `this` is in the function that is called: also `object` in `f.call(object)`.
pub fn object_of_call(call: Node) -> Option<Node> {
    if !is_indirect(call) {
        return receiver_of(call);
    }
    arguments_of(call)
        .first()
        .copied()
        .filter(|first| !first.is(K::SpreadElement))
}

/// Whether a function goes on after the run that called it has ended.
pub fn is_deferred(function: Node) -> bool {
    if function.combined_modifier_flags() & modifier_flags::ASYNC != 0
        || function.asterisk_token().is_some()
    {
        return true;
    }
    // The callbacks of a promise.
    let Some(call) = function.parent().filter(|call| call.is(K::CallExpression)) else {
        return false;
    };
    let method = unwrap(call.expression());
    method.is(K::PropertyAccessExpression)
        && method
            .name()
            .is_some_and(|name| matches!(name.text(), "then" | "catch" | "finally"))
}

impl<'a> Context<'a> {
    /// Whether `this` can be an object that was there already, as with `class Base { constructor(box) { return box; } }`.
    pub fn may_replace_this(self, class: Node<'a>) -> bool {
        self.replaces_this_after(class, &[])
    }

    fn replaces_this_after(self, class: Node<'a>, seen: &[Node<'a>]) -> bool {
        let Some(base) = extended_by(class).filter(|_| !seen.contains(&class)) else {
            return false;
        };
        let known = &self.shared.owners.replaces_this;
        if let Some(known) = known.known(&class) {
            return known;
        }
        let gives_other = |declaration: Node<'a>| {
            declaration.body().is_some()
                && self
                    .returned_by(declaration)
                    .iter()
                    .any(|&value| !unwrap(value).is(K::ThisKeyword) && !self.is_primitive(value))
        };
        let is_replaced = self
            .constructor_of(base)
            .targets
            .iter()
            .filter_map(|target| target.declaration())
            .any(gives_other)
            || self.class_of(base).is_some_and(|parent| {
                self.context_of(parent.file)
                    .replaces_this_after(parent, &[seen, &[class]].concat())
            });
        if seen.is_empty() {
            known.know(class, is_replaced);
        }
        is_replaced
    }

    pub(super) fn owners_of_this(self, node: Node<'a>, run: Node<'a>) -> Owners<'a> {
        let one = |source: Node<'a>| Some(Rc::new([source].into_iter().collect()));
        let container = find_ancestor(node, |ancestor| {
            matches!(
                ancestor.kind(),
                K::ClassStaticBlockDeclaration | K::PropertyDeclaration
            ) || (ancestor.kind().is_function_like() && !ancestor.is(K::ArrowFunction))
        })?;
        // `reset = () => { this.items = []; }` changes the object that it is called on, if no other object can get it.
        if container.is(K::PropertyDeclaration) {
            let value = unwrap(container.initializer()?);
            let is_method = value.is(K::ArrowFunction)
                && is_within(value, run)
                && self.is_only_in_its_object(container);
            return if is_method { one(value) } else { None };
        }
        if !is_within(container, run) {
            return None;
        }
        match container.kind() {
            // In a static block, `this` is the class that is being created.
            K::ClassStaticBlockDeclaration => created(),
            K::Constructor if self.may_replace_this(container.outer()) => None,
            K::Constructor => created(),
            _ => one(container),
        }
    }

    /// Whether this is `exports` or `module.exports`, in JavaScript.
    pub fn is_exports(self, node: Node<'a>) -> bool {
        is_javascript(node.file)
            && ((is_named(node, "exports") && self.is_of_module(node))
                || self.is_module_exports(node))
    }

    pub fn is_module_exports(self, node: Node<'a>) -> bool {
        node.is(K::PropertyAccessExpression)
            && is_named(node.expression(), "module")
            && node.name().is_some_and(|name| name.text() == "exports")
            && self.is_of_module(node.expression())
    }
}

pub(super) fn is_in_generator(node: Node) -> bool {
    find_ancestor(node, |node| node.kind().is_function_like())
        .is_some_and(|container| container.asterisk_token().is_some())
}
