//! Whether an object is inside of something that a function gets.

use pure_typescript::{Node, SyntaxKind as K, modifier_flags};

use super::required::outer_function;
use crate::context::Context;
use crate::syntax::{is_class_like, is_const, is_property_or_element, root_of, unwrap};

/// The parameter or variable that a name is declared with. `None` if a part of it has a default.
fn definition_of(variable: Node) -> Option<Node> {
    for node in variable.ancestors() {
        match node.kind() {
            K::Parameter | K::VariableDeclaration => return Some(node),
            K::BindingElement if node.initializer().is_some() => return None,
            K::BindingElement
            | K::Identifier
            | K::ObjectBindingPattern
            | K::ArrayBindingPattern => {}
            _ => return None,
        }
    }
    None
}

/// Whether `this` in this place is the one of the function.
pub fn is_this_of<'a>(node: Node<'a>, declaration: Node<'a>) -> bool {
    node.ancestors().skip(1).find(|&around| {
        around == declaration
            || (around.kind().is_function_like() && !around.is(K::ArrowFunction))
            || is_class_like(around)
    }) == Some(declaration)
}

impl<'a> Context<'a> {
    /// The parameter that this is something inside of: `item.tags`, or `item` in `for (const item of items)`.
    pub fn parameter_around(self, declaration: Node<'a>, object: Node<'a>) -> Option<Node<'a>> {
        let mut seen = vec![];
        let mut next = object;
        loop {
            let root = root_of(next);
            if !root.is(K::Identifier) {
                return None;
            }
            let variable = self.symbol_of(root)?.value_declaration()?;
            if seen.contains(&variable) {
                return None;
            }
            seen.push(variable);
            let definition = definition_of(variable)?;
            next = if definition.is(K::Parameter) {
                if definition.initializer().is_some() {
                    return None;
                }
                if definition.outer() == declaration {
                    return Some(definition);
                }
                self.list_of_callback(definition)?
            } else {
                if !is_const(definition) {
                    return None;
                }
                match definition.outer().parent() {
                    Some(statement) if statement.is(K::ForOfStatement) => statement.expression(),
                    _ => definition.initializer()?,
                }
            };
        }
    }

    /// Whether an object that a function changes is inside one of its arguments.
    pub fn is_inside_argument(self, declaration: Node<'a>, object: Node<'a>) -> bool {
        self.parameter_around(declaration, object).is_some() && self.keeps_part(declaration, object)
    }

    /// The same for `this`: `this.items` in a method, unless the method puts something in there.
    pub fn is_inside_this(self, declaration: Node<'a>, object: Node<'a>) -> bool {
        let root = root_of(object);
        root.is(K::ThisKeyword)
            && is_this_of(root, declaration)
            && !self.has_getter(object)
            && self.keeps_part(declaration, object)
    }

    /// Whether something on the way is a function that could give any object.
    fn has_getter(self, object: Node<'a>) -> bool {
        let node = unwrap(object);
        if !is_property_or_element(node) {
            return false;
        }
        let name = if node.is(K::PropertyAccessExpression) {
            node.name()
        } else {
            Some(node.argument_expression())
        };
        let symbol = name.and_then(|name| self.symbol_at(name));
        symbol.is_some_and(|symbol| {
            symbol
                .declarations()
                .iter()
                .any(|part| matches!(part.kind(), K::GetAccessor | K::SetAccessor))
        }) || self.has_getter(node.expression())
    }

    /// Whether this is a variable that always holds the same object, which was created for it, or which the browser declares.
    pub(super) fn is_made_elsewhere(self, object: Node<'a>) -> bool {
        let node = unwrap(object);
        if !node.is(K::Identifier) {
            return false;
        }
        let variable = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some(variable) = variable else {
            return false;
        };
        match variable.kind() {
            K::FunctionDeclaration | K::ClassDeclaration => return true,
            K::VariableDeclaration if self.keeps_initial_value(variable) => {}
            _ => return false,
        }
        if variable.file.is_declaration_file()
            || variable.combined_modifier_flags() & modifier_flags::AMBIENT != 0
        {
            return true;
        }
        let Some(value) = variable.initializer() else {
            return false;
        };
        let run = outer_function(variable).unwrap_or(variable.file.root());
        self.context_of(variable.file)
            .owners_of(run, value)
            .is_some_and(|owners| owners.is_empty())
    }
}
