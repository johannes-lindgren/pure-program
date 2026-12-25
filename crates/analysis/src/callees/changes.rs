//! What a file writes to the properties of objects, and whether an object can
//! get other functions after it was created.

use crate::ownership::{Written};
use std::cell::OnceCell;
use std::rc::Rc;

use pure_typescript::{Memory, Node, SyntaxKind as K, Visit, modifier_flags};
use rustc_hash::{FxHashMap, FxHashSet};

use super::writes::ByName;
use super::{added_by, is_only_asked};
use crate::context::Context;
use crate::syntax::{
    add_to, assignment_targets, is_function_literal, is_property_or_element,
    is_string_literal_like, outermost, unwrap,
};

pub struct PropertyWrite<'a> {
    pub object: Node<'a>,
    pub value: Option<Node<'a>>,
}

#[derive(Default)]
pub struct PropertyWrites<'a> {
    /// The values that are assigned to a property of any object, by its name. `None` if the value is not simply written there.
    pub by_name: ByName<'a, Option<Node<'a>>>,
    /// The same if the name is not known, and for lists.
    pub others: Vec<Node<'a>>,
    /// All of these, with the object that gets the value.
    pub all: Vec<PropertyWrite<'a>>,
}

impl<'a> PropertyWrites<'a> {
    fn add(&mut self, object: Node<'a>, name: &'a str, value: Option<Node<'a>>) {
        add_to(&mut self.by_name, name, value);
        self.all.push(PropertyWrite { object, value });
    }

    fn add_others(&mut self, object: Node<'a>, values: impl IntoIterator<Item = Node<'a>>) {
        for value in values {
            self.others.push(value);
            self.all.push(PropertyWrite {
                object,
                value: Some(value),
            });
        }
    }
}

#[derive(Default)]
pub struct ChangeMemory<'a> {
    writes: Memory<Node<'a>, Rc<PropertyWrites<'a>>>,
    /// The names of properties that get another function somewhere in the project.
    rewritten: OnceCell<FxHashSet<&'a str>>,
    untouched: Memory<Node<'a>, bool>,
    /// Whether functions can be added to a variable. `None` as long as that is being asked.
    gets_functions: std::cell::RefCell<FxHashMap<Node<'a>, Option<bool>>>,
}

impl<'a> Context<'a> {
    pub fn property_writes(self, file: &'a pure_typescript::File) -> Rc<PropertyWrites<'a>> {
        self.data().callees.changes.writes.get(file.root(), || {
            let mut found = PropertyWrites::default();
            file.root().visit(&mut |node| {
                self.add_writes(node, &mut found);
                Visit::Continue
            });
            Rc::new(found)
        })
    }

    fn add_writes(self, node: Node<'a>, found: &mut PropertyWrites<'a>) {
        if node.is(K::DeleteExpression) {
            return;
        }
        for target in assignment_targets(node) {
            let target = unwrap(target);
            if !is_property_or_element(target) {
                continue;
            }
            let value = (node.is(K::BinaryExpression) && unwrap(node.left()) == target)
                .then(|| node.right());
            let name = if target.is(K::PropertyAccessExpression) {
                target.name().map(|name| name.text())
            } else {
                self.constant_name(target.argument_expression())
            };
            match name {
                Some(name) => found.add(target.expression(), name, value),
                None => found.add_others(target.expression(), value),
            }
        }
        if !node.is(K::CallExpression) || !node.expression().is(K::PropertyAccessExpression) {
            return;
        }
        let Some(method) = node.expression().name().map(|name| name.text()) else {
            return;
        };
        let arguments = node.arguments();
        let first = arguments.first();
        if matches!(
            method,
            "push" | "unshift" | "splice" | "fill" | "set" | "add"
        ) {
            found.add_others(node.expression().expression(), arguments.iter());
        }
        if matches!(method, "defineProperty" | "set")
            && let (Some(first), Some(second)) = (first, arguments.get(1))
            && is_string_literal_like(second)
        {
            found.add(first, second.text(), None);
        }
        if method == "assign"
            && let Some(first) = first
        {
            for source in arguments.iter().skip(1).map(unwrap) {
                if source.is(K::ObjectLiteralExpression) {
                    for name in source.properties().iter().filter_map(|each| each.name()) {
                        found.add(first, name.code(), None);
                    }
                }
            }
        }
    }

    /// Whether some code may assign another function to a property with this name.
    pub fn is_rewritten(self, file: &'a pure_typescript::File, name: &str) -> bool {
        let is_other = |name: &str, value: &Option<Node<'a>>| {
            value.is_none_or(|value| {
                self.may_be_function(value) && !self.is_bound_to_itself(value, name)
            })
        };
        let is_named = if file.file_name.contains("/node_modules/") {
            let writes = self.property_writes(file);
            let values = writes.by_name.get(name);
            values.is_some_and(|values| values.iter().any(|value| is_other(name, value)))
        } else {
            let rewritten = self.data().callees.changes.rewritten.get_or_init(|| {
                let mut found = FxHashSet::default();
                for file in self.own_files() {
                    for (&name, values) in &self.property_writes(file.file).by_name {
                        if !found.contains(name) && values.iter().any(|value| is_other(name, value))
                        {
                            found.insert(name);
                        }
                    }
                }
                found
            });
            rewritten.contains(name)
        };
        is_named
            || self
                .property_writes(file)
                .others
                .iter()
                .any(|&value| self.is_callable(value))
    }

    /// Whether a variable holds an object that is written in place, that never gets
    /// another function, and that no other code gets hold of. Then it does not matter
    /// what is written to other objects.
    pub fn is_untouched(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if !node.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| std::ptr::eq(declaration.file, node.file));
        let Some(declaration) = declaration else {
            return false;
        };
        let known = &self.data().callees.changes.untouched;
        if let Some(known) = known.known(&declaration) {
            return known;
        }
        known.know(declaration, false);
        let is_untouched = self.finds_no_touch(declaration);
        known.know(declaration, is_untouched);
        is_untouched
    }

    fn finds_no_touch(self, declaration: Node<'a>) -> bool {
        let is_named = declaration
            .name()
            .is_some_and(|name| name.is(K::Identifier));
        if !is_named {
            return false;
        }
        let value = match declaration.kind() {
            K::VariableDeclaration => self.initial_value(declaration),
            K::Parameter
                if !self.is_assigned_variable(declaration)
                    && !self.uses_arguments(declaration.outer()) =>
            {
                self.argument_in_place(declaration)
            }
            _ => None,
        };
        let is_plain_object = value.map(unwrap).is_some_and(|object| {
            object.is(K::ObjectLiteralExpression) && is_without_this_inside(object)
        });
        if !is_plain_object {
            return false;
        }
        let is_exported = declaration.combined_modifier_flags() & modifier_flags::EXPORT != 0;
        if is_exported && self.is_imported_anywhere(declaration.file.root()) {
            return false;
        }
        let is_plain = |&reference: &Node<'a>| {
            let outer = outermost(reference);
            let parent = outer.outer();
            match parent.kind() {
                K::Parameter => return parent.name() == Some(reference),
                K::ExportSpecifier => {
                    return !self.is_imported_anywhere(reference.file.root());
                }
                // None of its functions uses `this`, so a call does not give the object away.
                K::PropertyAccessExpression | K::ElementAccessExpression
                    if parent.expression() == outer
                        && parent.outer().is(K::CallExpression)
                        && parent.outer().expression() == parent =>
                {
                    return true;
                }
                _ => {}
            }
            match self.written_by(reference) {
                Written::Nothing => true,
                Written::Unknown => false,
                Written::These(writes) => writes
                    .iter()
                    .all(|write| write.value.is_some_and(|value| self.is_primitive(value))),
            }
        };
        self.references_to(declaration).iter().all(is_plain)
    }

    /// Whether functions can be added to the object or list in a variable after it was created.
    pub fn gets_functions(self, declaration: Node<'a>) -> bool {
        let known = &self.data().callees.changes.gets_functions;
        let answer = known.borrow().get(&declaration).copied();
        match answer {
            Some(Some(answer)) => return answer,
            Some(None) => {
                self.callees.evaluation.cut();
                return true;
            }
            None => {}
        }
        // If the answer depends on itself, assume that they can be.
        known.borrow_mut().insert(declaration, None);
        let answer = self.finds_added_functions(declaration);
        known.borrow_mut().insert(declaration, Some(answer));
        answer
    }

    fn finds_added_functions(self, declaration: Node<'a>) -> bool {
        let may_hold = |value: Node<'a>| {
            self.is_callable(value) || self.holds_functions(self.type_at(value), true)
        };
        let mut is_shared = false;
        let holds_data = declaration.is(K::VariableDeclaration)
            && declaration
                .initializer()
                .is_some_and(|value| self.evaluate(value, None).is_data_or_result());
        for &reference in self.references_to(declaration).iter() {
            // `const first = text.trim(); first.charAt(0) + first.slice(1)`
            if holds_data && is_only_asked(reference) {
                continue;
            }
            let added = if holds_data {
                added_by(reference)
            } else {
                None
            };
            match added.unwrap_or_else(|| self.written_by(reference)) {
                Written::Nothing => {}
                Written::Unknown if holds_data => return true,
                Written::Unknown => is_shared = true,
                Written::These(writes) => {
                    if writes
                        .iter()
                        .any(|write| write.value.is_none_or(may_hold))
                    {
                        return true;
                    }
                }
            }
        }
        if !is_shared {
            return false;
        }
        // Then it can have another name, so look at everything that the file writes.
        let writes = self.property_writes(declaration.file);
        let mut named = writes.by_name.values().flatten();
        named.any(|value| value.is_none_or(|value| self.is_callable(value)))
            || writes.others.iter().any(|&value| self.is_callable(value))
    }
}

/// Whether everything in an object is a value or a function that is written there, without `this`.
fn is_without_this_inside(object: Node) -> bool {
    let uses_this = |node: Node| {
        let mut is_used = false;
        node.visit(&mut |node| {
            is_used |= matches!(node.kind(), K::ThisKeyword | K::SuperKeyword);
            if is_used { Visit::Skip } else { Visit::Continue }
        });
        is_used
    };
    object.properties().iter().all(|property| {
        let is_named = property
            .name()
            .is_some_and(|name| !name.is(K::ComputedPropertyName) && name.code() != "__proto__");
        if !is_named {
            return false;
        }
        if property.is(K::MethodDeclaration) {
            return !uses_this(property);
        }
        let value = Some(property)
            .filter(|property| property.is(K::PropertyAssignment))
            .and_then(|property| property.initializer())
            .map(unwrap);
        value.is_some_and(|value| {
            value.kind().is_literal_expression()
                || (is_function_literal(value)
                    && (value.is(K::ArrowFunction) || !uses_this(value)))
        })
    })
}
