//! Lists that never change, as bundlers write them.

use crate::syntax::call_in_place;
use std::cell::RefCell;

use indexmap::IndexMap;
use pure_typescript::{Node, SyntaxKind as K, Visit, modifier_flags};
use rustc_hash::{FxBuildHasher, FxHashSet};

use super::contents::contents_of;
use super::later::created_just_before;
use crate::context::Context;
use crate::inherited::{Prototype, is_inherited};
use crate::syntax::{
    assignment_targets, is_called, is_function_literal, is_property_or_element,
    is_string_literal_like, is_within, unwrap,
};

/// Whether a function uses the `this` that it is called with. That of the functions in it is another one.
fn uses_own_this(declaration: Node) -> bool {
    if declaration.is(K::ArrowFunction) {
        return false;
    }
    let mut is_used = false;
    declaration.visit(&mut |node| {
        let is_other = node != declaration
            && node.kind().is_function_like()
            && !node.is(K::ArrowFunction)
            // The name of a method can be `[this.name]`.
            && !node.name().is_some_and(|name| name.is(K::ComputedPropertyName));
        is_used = is_used
            || matches!(node.kind(), K::ThisKeyword | K::SuperKeyword)
            || (node.is(K::Identifier) && node.text() == "eval");
        if is_used || is_other {
            Visit::Skip
        } else {
            Visit::Continue
        }
    });
    is_used
}

impl<'a> Context<'a> {
    /// Whether this is a list or an object that no other code gets hold of, and that
    /// nothing changes: `items` in `(function (items) { items[id](entry); })([...])`.
    /// Then nothing is in it but what is written there.
    pub fn is_fixed_list(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.owners.fixed_lists;
        known.get(declaration, || self.finds_fixed_list(declaration))
    }

    /// All functions that an expression can take from such a list.
    pub fn functions_in_fixed_list(self, list: Node<'a>) -> Option<Vec<Node<'a>>> {
        let name = Some(unwrap(list)).filter(|list| list.is(K::Identifier))?;
        let declaration = self.symbol_of(name)?.value_declaration()?;
        self.functions_listed(declaration)
            .filter(|_| self.is_fixed_list(declaration))
    }

    fn finds_fixed_list(self, declaration: Node<'a>) -> bool {
        self.is_never_replaced(declaration)
            && self
                .functions_listed(declaration)
                .is_some_and(|functions| self.is_only_called(declaration, &functions))
    }

    /// The functions in such a list, if there is nothing else in there.
    fn functions_listed(self, declaration: Node<'a>) -> Option<Vec<Node<'a>>> {
        if !declaration.name()?.is(K::Identifier) {
            return None;
        }
        let value = match declaration.kind() {
            K::VariableDeclaration => {
                // Another file can import it.
                if declaration.combined_modifier_flags() & modifier_flags::EXPORT != 0 {
                    return None;
                }
                declaration.initializer()?
            }
            K::Parameter => {
                if declaration.initializer().is_some() || declaration.dot_dot_dot_token().is_some()
                {
                    return None;
                }
                let function = declaration.outer();
                let call = call_in_place(function)?;
                let index = function.parameters().position(declaration)?;
                // A function with a name can call itself with something else.
                if self.uses_arguments(function)
                    || (function.is(K::FunctionExpression) && function.name().is_some())
                    || call
                        .arguments()
                        .iter()
                        .take(index + 1)
                        .any(|each| each.is(K::SpreadElement))
                {
                    return None;
                }
                call.arguments().get(index)?
            }
            _ => return None,
        };
        let literal = unwrap(value);
        let function_in =
            |content: Node<'a>| Some(unwrap(content)).filter(|&value| is_function_literal(value));
        match literal.kind() {
            K::ArrayLiteralExpression => literal.elements().iter().map(function_in).collect(),
            K::ObjectLiteralExpression => literal
                .properties()
                .iter()
                .map(|property| {
                    let name = property.name()?;
                    let is_plain = !name.is(K::ComputedPropertyName) && !is_inherited(name.text());
                    if is_plain && property.is(K::MethodDeclaration) {
                        return Some(property);
                    }
                    let is_plain = is_plain && property.is(K::PropertyAssignment);
                    property
                        .initializer()
                        .filter(|_| is_plain)
                        .and_then(function_in)
                })
                .collect(),
            _ => None,
        }
    }

    fn is_only_called(self, declaration: Node<'a>, functions: &[Node<'a>]) -> bool {
        let is_method = !functions.iter().any(|&function| uses_own_this(function));
        self.references_to(declaration).iter().all(|&reference| {
            let access = reference.outer();
            if access == declaration || self.is_kept_unread(declaration, reference, functions) {
                return true;
            }
            if !access.is(K::ElementAccessExpression) || access.expression() != reference {
                return false;
            }
            let user = access.outer();
            match user.kind() {
                // `items[id].call(entry, a)` does not give the list to the function.
                K::PropertyAccessExpression => {
                    let call = user.outer();
                    user.name().is_some_and(|name| name.text() == "call")
                        && call.is(K::CallExpression)
                        && call.expression() == user
                }
                // `items[id](a)` does, and `id` can be the name of a method such as `push`.
                K::CallExpression => {
                    is_method
                        && user.expression() == access
                        && user
                            .arguments()
                            .iter()
                            .all(|argument| self.is_not_function(argument, user))
                }
                _ => false,
            }
        })
    }

    /// Whether a list is only kept in a property that nothing reads. Bundlers write
    /// `load.m = items` in `(function (items) { function load(id) { items[id](load); } load.m = items; })([...])`.
    /// For that, all uses of `load` have to be clear, also in the functions of the list.
    fn is_kept_unread(self, list: Node<'a>, reference: Node<'a>, functions: &[Node<'a>]) -> bool {
        let assignment = reference.outer();
        if !assignment.is(K::BinaryExpression)
            || assignment.right() != reference
            || assignment.operator() != K::EqualsToken
            || !assignment.outer().is(K::ExpressionStatement)
        {
            return false;
        }
        let place = unwrap(assignment.left());
        let holder = Some(place)
            .filter(|place| {
                place.is(K::PropertyAccessExpression) && place.expression().is(K::Identifier)
            })
            .and_then(|place| self.symbol_of(place.expression())?.value_declaration())
            .filter(|&holder| {
                holder.is(K::FunctionDeclaration)
                    && self.is_never_replaced(holder)
                    && !self.uses_arguments(holder)
            });
        let (Some(holder), Some(kept)) = (holder, place.name()) else {
            return false;
        };
        let search = HolderSearch {
            context: self,
            list,
            functions,
            holder,
            kept: kept.text(),
            values: RefCell::default(),
            called: RefCell::default(),
            seen: RefCell::new([holder].into_iter().collect()),
        };
        if !search.are_uses_clear(holder) {
            return false;
        }
        // `load.run()` gives `load` to that function as `this`.
        let values = search.values.borrow();
        search.called.borrow().iter().all(|name| {
            values.get(name).is_some_and(|values| {
                values.iter().all(|&value| {
                    is_function_literal(unwrap(value)) && !uses_own_this(unwrap(value))
                })
            })
        })
    }

    /// Whether a call passes no other function than the one that it is in: only that, or an object that was just created.
    fn is_not_function(self, argument: Node<'a>, call: Node<'a>) -> bool {
        let node = unwrap(argument);
        if self.is_primitive(node) {
            return true;
        }
        let is_access = node.is(K::PropertyAccessExpression);
        let object = if is_access {
            unwrap(node.expression())
        } else {
            node
        };
        if !object.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(object)
            .and_then(|symbol| symbol.value_declaration());
        let Some(declaration) =
            declaration.filter(|&declaration| self.is_never_replaced(declaration))
        else {
            return false;
        };
        if declaration.is(K::FunctionDeclaration) {
            return !is_access && is_within(call, declaration);
        }
        if !declaration.is(K::VariableDeclaration) {
            return false;
        }
        let Some(created) = created_just_before(declaration, argument) else {
            return false;
        };
        // Something with a function in it is still no function.
        let contents = if is_access {
            contents_of(created, node.name().map(|name| name.text()))
        } else {
            Some(vec![created])
        };
        contents.is_some_and(|contents| {
            !contents.is_empty()
                && contents.into_iter().map(unwrap).all(|content| {
                    matches!(
                        content.kind(),
                        K::ObjectLiteralExpression | K::ArrayLiteralExpression
                    )
                })
        })
    }
}

/// Follows the function that keeps a list.
struct HolderSearch<'a, 'f> {
    context: Context<'a>,
    list: Node<'a>,
    functions: &'f [Node<'a>],
    holder: Node<'a>,
    /// The property with the list.
    kept: &'a str,
    /// What is put in the properties of the function, and which of them are called.
    values: RefCell<IndexMap<&'a str, Vec<Node<'a>>, FxBuildHasher>>,
    called: RefCell<FxHashSet<&'a str>>,
    seen: RefCell<FxHashSet<Node<'a>>>,
}

impl<'a> HolderSearch<'a, '_> {
    fn are_uses_clear(&self, declaration: Node<'a>) -> bool {
        if !self.seen.borrow_mut().insert(declaration) && declaration != self.holder {
            return true;
        }
        self.context
            .references_to(declaration)
            .iter()
            .all(|&reference| self.is_clear(reference))
    }

    fn is_clear(&self, used: Node<'a>) -> bool {
        let parent = used.outer();
        if (parent == self.holder || parent.is(K::Parameter)) && parent.name() == Some(used) {
            return true;
        }
        if matches!(parent.kind(), K::CallExpression | K::NewExpression)
            && parent.expression() == used
        {
            return true;
        }
        if parent.is(K::CallExpression) {
            return parent
                .arguments()
                .position(used)
                .is_some_and(|index| self.is_given_to_list(parent, index));
        }
        if !is_property_or_element(parent) || parent.expression() != used {
            return false;
        }
        let name = if parent.is(K::PropertyAccessExpression) {
            parent.name().map(|name| name.text())
        } else {
            Some(parent.argument_expression())
                .filter(|&key| is_string_literal_like(key))
                .map(|key| key.text())
        };
        let Some(name) = name else {
            return false;
        };
        let user = parent.outer();
        if user.is(K::BinaryExpression)
            && user.left() == parent
            && user.operator() == K::EqualsToken
        {
            let mut values = self.values.borrow_mut();
            values.entry(name).or_default().push(user.right());
            return true;
        }
        let is_target = || {
            assignment_targets(user)
                .into_iter()
                .any(|target| unwrap(target) == parent)
        };
        // Those of every object give the function itself, or something that has it.
        if name == self.kept || is_target() || Prototype::Object.has(name) {
            return false;
        }
        if is_called(parent) && !matches!(name, "apply" | "bind" | "call") {
            self.called.borrow_mut().insert(name);
        }
        true
    }

    /// `items[id](load)` and `items[id].call(entry, load)`
    fn is_given_to_list(&self, call: Node<'a>, index: usize) -> bool {
        let callee = unwrap(call.expression());
        let is_call = callee.is(K::PropertyAccessExpression)
            && callee.name().is_some_and(|name| name.text() == "call");
        let item = if is_call {
            unwrap(callee.expression())
        } else {
            callee
        };
        let is_of_list = item.is(K::ElementAccessExpression)
            && item.expression().is(K::Identifier)
            && self
                .context
                .symbol_of(item.expression())
                .and_then(|symbol| symbol.value_declaration())
                == Some(self.list);
        let has_spread = call
            .arguments()
            .iter()
            .any(|each| each.is(K::SpreadElement));
        let Some(position) = index.checked_sub(usize::from(is_call)) else {
            return false;
        };
        is_of_list
            && !has_spread
            && self.functions.iter().all(|&function| {
                let parameters = function.parameters();
                !self.context.uses_arguments(function)
                    && !parameters
                        .iter()
                        .any(|parameter| parameter.dot_dot_dot_token().is_some())
                    && parameters.get(position).is_none_or(|parameter| {
                        parameter.name().is_some_and(|name| name.is(K::Identifier))
                            && parameter.initializer().is_none()
                            && self.are_uses_clear(parameter)
                    })
            })
    }
}
