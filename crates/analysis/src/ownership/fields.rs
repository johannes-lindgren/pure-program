//! Whose object a property is.

use pure_typescript::{Node, SyntaxKind as K, Visit};

use super::{Key, Owners, Question};
use crate::context::Context;
use crate::inherited::is_inherited;
use crate::syntax::{assignment_targets, function_around, is_string_literal_like, unwrap};

/// The function that a node is in, or else the module.
pub fn run_around(node: Node) -> Node {
    function_around(node).unwrap_or_else(|| node.file.root())
}

/// Whether a value has a name, by which more than one instance could get it.
fn is_shared(value: Node) -> bool {
    let node = unwrap(value);
    !matches!(
        node.kind(),
        K::ArrayLiteralExpression | K::ObjectLiteralExpression | K::NewExpression
    ) && !node.kind().is_literal_expression()
}

impl<'a> Question<'a, '_> {
    pub fn owners_of_property(&self, node: Node<'a>) -> Owners<'a> {
        if let Some(given) = self.owners_of_given(node) {
            return Some(given);
        }
        let object = node.expression();
        if node.is(K::ElementAccessExpression) {
            let key = node.argument_expression();
            let key = if is_string_literal_like(key) {
                Key::Name(key.text())
            } else {
                Key::Computed(key)
            };
            return self.owners_inside(object, node, Some(key));
        }
        let name = node.name()?;
        if name.is(K::PrivateIdentifier) {
            return if self.context.holds_own_object(name) {
                self.owners(object)
            } else {
                None
            };
        }
        self.owners_inside(object, node, Some(Key::Name(name.text())))
            .or_else(|| {
                if self.context.always_holds_own_object(node) {
                    self.owners(object)
                } else {
                    None
                }
            })
    }
}

impl<'a> Context<'a> {
    /// Whether a field such as `#items` always holds an object that was created for
    /// it, so that it belongs to whoever has the instance. No code outside the class
    /// can assign to it.
    fn holds_own_object(self, name: Node<'a>) -> bool {
        let field = self
            .symbol_at(name)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|field| field.is(K::PropertyDeclaration));
        let Some(field) = field else {
            return false;
        };
        let is_new = |value: Node<'a>, at: Node<'a>| {
            (self.is_primitive(value) || self.is_created_by(run_around(at), value))
                && !is_shared(value)
        };
        if field
            .initializer()
            .is_some_and(|initializer| !is_new(initializer, field))
        {
            return false;
        }
        let mut is_always_new = true;
        field.outer().visit(&mut |node| {
            for target in assignment_targets(node).into_iter().map(unwrap) {
                let is_field = target.is(K::PropertyAccessExpression)
                    && target.name().is_some_and(|own| {
                        own.is(K::PrivateIdentifier) && own.text() == name.text()
                    });
                is_always_new = is_always_new
                    && (!is_field
                        || (node.is(K::BinaryExpression)
                            && unwrap(node.left()) == target
                            && is_new(node.right(), node)));
            }
            if is_always_new {
                Visit::Continue
            } else {
                Visit::Skip
            }
        });
        is_always_new
    }

    /// The same for a property that everything can use, such as `items` in
    /// `class Registry { items = []; add(item) { this.items.push(item); } }`. For
    /// that, every object with an `items` has to get a new one, in the whole program.
    fn always_holds_own_object(self, node: Node<'a>) -> bool {
        let Some(name) = node.name() else {
            return false;
        };
        let is_known = |declaration: &Node<'a>| {
            !declaration.file.is_declaration_file()
                && matches!(
                    declaration.kind(),
                    K::PropertyDeclaration
                        | K::PropertyAssignment
                        | K::PropertyAccessExpression
                        | K::BinaryExpression
                )
        };
        let property = self.symbol_at(name).filter(|property| {
            let declarations = property.declarations();
            !declarations.is_empty() && declarations.iter().all(is_known)
        });
        let Some(property) = property.filter(|_| !is_inherited(name.text())) else {
            return false;
        };
        let own_objects = &self.shared.owners.own_objects;
        own_objects.get(property, || self.finds_own_object(name.text()))
    }

    fn finds_own_object(self, name: &str) -> bool {
        self.values_under(name).is_some_and(|values| {
            !values.is_empty()
                && values.iter().all(|&value| {
                    self.is_primitive(value)
                        || (!is_shared(value)
                            && self
                                .context_of(value.file)
                                .is_created_by(run_around(value), value))
                })
        })
    }
}
