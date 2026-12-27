//! Where the methods of an object are written, and whether other objects can get those too.

use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K, type_flags};
use rustc_hash::FxHashSet;

use super::evaluate::is_open;
use super::writes::ReplacingWrite;
use super::{extended_by, is_accessor};
use crate::context::Context;
use crate::syntax::{
    assignment_targets, find_ancestor, is_call_of, is_class_like, is_function_literal,
    is_object_element, is_property_or_element, is_string_literal_like, is_test_operator, outermost,
    unwrap,
};
use crate::trust::name_of_declaration;

/// A function that has a name in an object or class.
pub struct Method<'a> {
    pub declaration: Node<'a>,
    pub name: &'a str,
    /// What it is put in, as in `Box.prototype.run = ...`, if it is not written in a class or an object itself.
    pub target: Option<Node<'a>>,
}

pub fn is_defining(call: Node) -> bool {
    is_call_of(
        call,
        &[
            "Object.defineProperty",
            "Object.defineProperties",
            "Reflect.defineProperty",
            "Reflect.defineProperties",
        ],
    )
}

/// Whether a function, a field or a static block has its own `this`.
pub fn has_own_this(node: Node) -> bool {
    (node.kind().is_function_like() && !node.is(K::ArrowFunction))
        || matches!(
            node.kind(),
            K::PropertyDeclaration | K::ClassStaticBlockDeclaration
        )
}

/// The function that `this` belongs to, and the name that it has in its object or class.
pub fn method_around(node: Node) -> Option<Method> {
    let declaration = find_ancestor(node, has_own_this)?;
    if !declaration.kind().is_function_like() {
        return None;
    }
    let mut value = declaration;
    while let Some(parent) = value.parent()
        && parent.is(K::ParenthesizedExpression)
    {
        value = parent;
    }
    let holder = if is_function_literal(declaration) {
        value.outer()
    } else {
        declaration
    };
    if holder.is(K::BinaryExpression) && holder.right() == value {
        let target = unwrap(holder.left());
        if !target.is(K::PropertyAccessExpression) {
            return None;
        }
        return Some(Method {
            declaration,
            name: target.name()?.text(),
            target: Some(target.expression()),
        });
    }
    // `Object.defineProperty(Box.prototype, "size", { get: function () { ... } })`
    if is_object_element(holder) {
        let described = holder.outer();
        let call = described
            .parent()
            .filter(|&call| is_defining(call) && call.arguments().get(2) == Some(described));
        if let Some(call) = call {
            let key = unwrap(call.arguments().get(1)?);
            return is_string_literal_like(key).then(|| Method {
                declaration,
                name: key.text(),
                target: call.arguments().first(),
            });
        }
    }
    let name = holder
        .name()
        .filter(|&name| name.is(K::Identifier) || is_string_literal_like(name))?;
    Some(Method {
        declaration,
        name: name.text(),
        target: None,
    })
}

pub type Homes<'a> = FxHashSet<Option<Node<'a>>>;

/// Whether one of them can be this one.
pub fn may_include<'a>(homes: &Homes<'a>, home: Option<Node<'a>>) -> bool {
    homes.contains(&home) || homes.contains(&None) || (home.is_none() && !homes.is_empty())
}

impl<'a> Context<'a> {
    /// Whether a node is `this`, or a variable for that: `const self = this`.
    pub fn is_this(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if node.is(K::ThisKeyword) {
            return true;
        }
        node.is(K::Identifier)
            && self
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                .filter(|variable| variable.is(K::VariableDeclaration))
                .and_then(|variable| variable.initializer())
                .is_some_and(|value| unwrap(value).is(K::ThisKeyword))
    }

    fn has_property(self, object: Node<'a>, name: &str) -> bool {
        self.type_at(object).property(name).is_some()
    }

    /// Whether this is `...box`, for something with a property of this name.
    fn is_copy_with(self, property: Node<'a>, name: &str) -> bool {
        property.is(K::SpreadAssignment) && self.has_property(property.expression(), name)
    }

    /// The objects in the program with such a copy in them.
    fn objects_that_copy(self, name: &str) -> Rc<[Node<'a>]> {
        let known = &self.data().callees.whole.copying;
        known.get(name.into(), || {
            let has_copy = |literal: &Node<'a>| {
                let mut properties = literal.properties().iter();
                properties.any(|property| self.is_copy_with(property, name))
            };
            let literals = self.unclear_writes().spreads.iter().copied();
            literals.filter(has_copy).collect()
        })
    }

    /// Whether `this.name` can be a method of another object than the one that the
    /// function around it is written in: `box.run.call(other)`, or `run: box.run` in
    /// another object. That only matters if something else has such a method.
    pub fn is_of_other_this(self, node: Node<'a>) -> bool {
        if !self.is_this(node.expression()) {
            return false;
        }
        let Some(name) = self.accessed_name(node) else {
            return false;
        };
        let Some(around) = method_around(node) else {
            return false;
        };
        let writes = self.unclear_writes();
        let container = if is_function_literal(around.declaration) {
            around.declaration.outer().outer()
        } else {
            around.declaration.outer()
        };
        let is_mixed = self.objects_that_copy(around.name).iter().any(|literal| {
            literal.properties().iter().any(|property| {
                if property.is(K::SpreadAssignment) {
                    !self.is_copy_with(property, around.name)
                        && self.has_property(property.expression(), name)
                } else {
                    property.name().is_some_and(|own| own.code() == name)
                }
            })
        });
        if is_mixed {
            return true;
        }
        let may_hold = |member: Node<'a>| {
            !matches!(
                member.kind(),
                K::PropertyAssignment | K::PropertyDeclaration
            ) || member
                .initializer()
                .is_some_and(|value| self.may_be_function(value) || self.may_describe(value))
        };
        let written = around.target;
        let is_other_write = |write: &ReplacingWrite<'a>| {
            write.value.is_none_or(|value| self.may_be_function(value))
                && !written.is_some_and(|written| {
                    write
                        .target
                        .is_some_and(|target| target.expression().code() == written.code())
                })
        };
        let others: Vec<_> = writes
            .methods
            .get(name)
            .into_iter()
            .flatten()
            .copied()
            .filter(|&member| member.parent() != Some(container) && may_hold(member))
            .collect();
        let is_elsewhere = !others.is_empty()
            || writes
                .by_name
                .get(name)
                .is_some_and(|writes| writes.iter().any(is_other_write));
        let uses = writes.taken.get(around.name);
        let uses = uses.map(Vec::as_slice).unwrap_or_default();
        if is_elsewhere {
            if !uses.is_empty() {
                return true;
            }
            // `(one, other) => ({ ...one, ...other })`
            let has_unknown = |literal: &Node<'a>| {
                literal.properties().len() > 1
                    && literal.properties().iter().any(|property| {
                        property.is(K::SpreadAssignment)
                            && is_open(self.type_at(property.expression()))
                    })
            };
            if container.is(K::ObjectLiteralExpression) && writes.spreads.iter().any(has_unknown) {
                return true;
            }
            let declaration = around.declaration;
            let is_function = declaration.is(K::FunctionDeclaration)
                || declaration.outer().is(K::VariableDeclaration);
            let home =
                self.home_of(written.unwrap_or(if is_function { declaration } else { container }));
            let is_override = |member: Node<'a>| {
                let holder = member.outer();
                is_class_like(holder) && extended_by(holder).is_some()
            };
            // What a class has instead of the method of another class is found by its type, except for a getter.
            if may_include(&writes.parents, home)
                && others.iter().any(|&member| {
                    is_override(member) && (!is_class_like(container) || is_accessor(member))
                })
            {
                return true;
            }
            if may_include(&writes.bases, home)
                || (writes.has_unknown_prototype && self.is_passed_as_value(home))
            {
                return true;
            }
            // The prototype of a class or function has to be written somewhere to get into such a list, so that is one of the bases.
            if home.is_none_or(|home| home.is(K::ObjectLiteralExpression))
                && may_include(&writes.lists, home)
            {
                return true;
            }
        }
        uses.iter()
            .filter_map(|taken| taken.receiver)
            .any(|receiver| {
                if self.is_this(receiver) {
                    return false;
                }
                let r#type = self.type_at(receiver);
                r#type.has_flags(type_flags::ANY | type_flags::UNKNOWN)
                    || (self.has_property(receiver, name)
                        // It is the object that is written there, or made from the class that is.
                        && r#type.symbol().and_then(|symbol| symbol.value_declaration())
                            != Some(container))
            })
    }

    pub fn is_place_in_list(self, key: Node<'a>) -> bool {
        self.type_at(key).has_flags(type_flags::NUMBER_LIKE)
    }

    /// The objects in an expression of which another object can get all methods.
    pub fn bases_in(self, node: Node<'a>) -> Vec<Node<'a>> {
        if node.is(K::PropertyAssignment)
            && let (Some(name), Some(value)) = (node.name(), node.initializer())
            && name.code().trim_matches(['"', '\'']) == "__proto__"
        {
            return vec![value];
        }
        if node.is(K::BinaryExpression) && node.operator() == K::EqualsToken {
            let target = unwrap(node.left());
            let name = if is_property_or_element(target) {
                self.accessed_name(target)
            } else {
                None
            };
            let is_base = match name {
                Some("__proto__") => true,
                Some("prototype") => unwrap(node.right()).is(K::NewExpression),
                _ => false,
            };
            return if is_base { vec![node.right()] } else { vec![] };
        }
        if self.gives_methods(node) {
            vec![node]
        } else {
            vec![]
        }
    }

    /// Whether this is something like `Box.prototype`, used as a value and not only to read or write one method.
    fn gives_methods(self, node: Node<'a>) -> bool {
        if !node.kind().is_expression() || !self.is_prototype(node) {
            return false;
        }
        let value = outermost(node);
        let Some(parent) = value.parent() else {
            return true;
        };
        if is_property_or_element(parent) && parent.expression() == value {
            return self.accessed_name(parent).is_none()
                && assignment_targets(parent.outer())
                    .into_iter()
                    .all(|target| unwrap(target) != parent);
        }
        if is_defining(parent) && parent.arguments().first() == Some(value) {
            return false;
        }
        !(parent.is(K::BinaryExpression)
            && (parent.left() == value || is_test_operator(parent.operator())))
    }

    pub fn is_prototype(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        is_property_or_element(node) && self.accessed_name(node) == Some("prototype")
    }

    pub fn may_have_methods(self, expression: Node<'a>) -> bool {
        self.type_at(expression)
            .has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::OBJECT)
    }

    /// The methods in an expression such as `Box.prototype`, if it is clear what `Box` is.
    pub fn methods_of_prototype(self, node: Node<'a>) -> Option<Vec<Node<'a>>> {
        use pure_typescript::modifier_flags::STATIC;

        if !self.is_prototype(node) {
            return None;
        }
        let home = self.home_of(node)?;
        if home.file.is_declaration_file() {
            return None;
        }
        let mut found = vec![];
        if is_class_like(home) {
            found.extend(home.members().iter().filter(|&member| {
                (member.is(K::MethodDeclaration) || is_accessor(member))
                    && member.combined_modifier_flags() & STATIC == 0
            }));
        } else if home.is(K::ObjectLiteralExpression) {
            found.push(home);
        }
        let written = self.unclear_writes().on_prototypes.get(&home);
        found.extend(written.into_iter().flatten());
        Some(found)
    }

    /// The methods that an expression such as `Box.prototype` gives to another object, if it is clear what `Box` is.
    pub fn methods_given_by(self, node: Node<'a>) -> Option<Vec<Node<'a>>> {
        if self.gives_methods(node) {
            self.methods_of_prototype(node)
        } else {
            None
        }
    }

    /// The class of which this expression gives the methods to another object, as in `Object.create(Box.prototype)`.
    pub fn class_given_by(self, node: Node<'a>) -> Option<Node<'a>> {
        if !self.gives_methods(node) {
            return None;
        }
        self.home_of(node)
            .filter(|&home| is_class_like(home) && !home.file.is_declaration_file())
    }

    /// The class, function or object that the methods of an object are written in, if that is clear.
    pub fn home_of(self, node: Node<'a>) -> Option<Node<'a>> {
        self.home_from(node, 0)
    }

    fn home_from(self, node: Node<'a>, depth: usize) -> Option<Node<'a>> {
        if depth > 10 {
            return None;
        }
        let next = |node: Node<'a>| self.home_from(node, depth + 1);
        if is_class_like(node) || node.kind().is_function_like() {
            return Some(node);
        }
        if node.is(K::ObjectLiteralExpression) {
            let parent = node.outer();
            return if parent.is(K::BinaryExpression) && self.is_prototype(parent.left()) {
                next(parent.left())
            } else {
                Some(node)
            };
        }
        if !node.kind().is_expression() {
            return None;
        }
        let value = unwrap(node);
        if self.is_prototype(value) || value.is(K::NewExpression) {
            return next(value.expression());
        }
        if value != node {
            return next(value);
        }
        // The object can also be of a class that extends this one, but that has its own methods, and what it extends is looked up as well.
        if value.is(K::ThisKeyword) {
            return self
                .type_at(value)
                .symbol()?
                .value_declaration()
                .filter(|&declaration| is_class_like(declaration));
        }
        if is_call_of(value, &["Object.getPrototypeOf"])
            && let Some(object) = value.arguments().first()
        {
            return next(object);
        }
        if !value.is(K::Identifier) {
            return None;
        }
        let declaration = self.symbol_of(value)?.value_declaration()?;
        if declaration.is(K::FunctionDeclaration)
            || is_class_like(declaration)
            || declaration.file.is_declaration_file()
        {
            return Some(declaration);
        }
        if !declaration.is(K::VariableDeclaration) || !self.keeps_initial_value(declaration) {
            return None;
        }
        let initial = unwrap(declaration.initializer()?);
        if is_function_literal(initial) {
            Some(initial)
        } else {
            next(initial)
        }
    }

    /// Whether a class or function can get to code that does not mention it by its name.
    pub fn is_passed_as_value(self, home: Option<Node<'a>>) -> bool {
        let Some(home) = home else {
            return true;
        };
        let is_in_variable = matches!(home.kind(), K::FunctionExpression | K::ClassExpression)
            && home.outer().is(K::VariableDeclaration);
        let declaration = if is_in_variable { home.outer() } else { home };
        let Some(name) = name_of_declaration(declaration).filter(|name| name.is(K::Identifier))
        else {
            return true;
        };
        let is_passed = |&node: &Node<'a>| {
            let parent = node.outer();
            let is_export = parent.is(K::ExportSpecifier);
            if node == name || is_export || parent.is(K::ImportSpecifier) {
                return is_export && parent.property_name().is_some();
            }
            if matches!(
                parent.kind(),
                K::NewExpression | K::PropertyAccessExpression
            ) && parent.expression() == node
            {
                return false;
            }
            let is_binary = parent.is(K::BinaryExpression);
            if is_binary && (parent.left() == node || parent.operator() == K::InstanceOfKeyword) {
                return false;
            }
            // `exports.Box = Box` and `module.exports = { Box: Box }`: whoever takes it from there has to use that name.
            let is_shorthand = parent.is(K::ShorthandPropertyAssignment);
            let target = if parent.is(K::PropertyAssignment) || is_shorthand {
                parent.name()
            } else if is_binary && parent.left().is(K::PropertyAccessExpression) {
                parent.left().name()
            } else {
                None
            };
            if target == Some(node) && !is_shorthand {
                return false;
            }
            let holder = if is_binary {
                parent
            } else {
                parent.outer().outer()
            };
            let is_exported = target.is_some_and(|target| target.code() == name.text())
                && holder.is(K::BinaryExpression)
                && self.is_exports(
                    if is_binary && holder.left().is(K::PropertyAccessExpression) {
                        holder.left().expression()
                    } else {
                        holder.left()
                    },
                );
            !is_exported
        };
        self.unclear_writes()
            .names
            .get(name.text())
            .is_some_and(|names| names.iter().any(is_passed))
    }

    /// Whether this can be the description of a property in `Object.defineProperties(box, { run: { value: ... } })`.
    pub fn may_describe(self, value: Node<'a>) -> bool {
        self.has_property(value, "value") || self.has_property(value, "get")
    }
}

/// Goes to each `this` in a function that is the `this` of that function.
pub fn walk_own_this<'a>(declaration: Node<'a>, visit: &mut impl FnMut(Node<'a>)) {
    use pure_typescript::Visit;

    declaration.visit(&mut |node| {
        let is_other = node != declaration
            && ((node.kind().is_function_like() && !node.is(K::ArrowFunction))
                || is_class_like(node));
        if is_other {
            return Visit::Skip;
        }
        if node.is(K::ThisKeyword) {
            visit(node);
        }
        Visit::Continue
    });
}
