//! What defining a class does, and creating an object with it.

use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};

use super::Circumstances;
use super::search::{Search, is_initialized_field};
use crate::callees::{RunBy, extended_by};
use crate::context::Context;
use crate::errors::{ErrorUnit, Handled};

impl<'a> Context<'a> {
    /// What `new C()` runs if neither `C` nor the classes that it extends have a
    /// constructor. `None` if there is one, or if a class is not found.
    pub(super) fn fields_without_constructor(self, expression: Node<'a>) -> Option<Vec<Node<'a>>> {
        let declaration = self.class_of(expression)?;
        let members = declaration.members();
        if declaration.file.is_declaration_file()
            || members.iter().any(|member| member.is(K::Constructor))
        {
            return None;
        }
        let mut fields = match extended_by(declaration) {
            Some(base) => self.fields_without_constructor(base)?,
            None => vec![],
        };
        fields.extend(
            members
                .iter()
                .filter(|&member| is_initialized_field(member)),
        );
        Some(fields)
    }
}

impl<'a> Search<'a, '_> {
    /// For a function, class or field that runs: a decorator can have put something else there.
    pub fn add_decorated(&mut self, node: Node<'a>) {
        if let Some(decorator) = self.context.replacing_decorator(node) {
            self.add_effect(Effect::Unknown, decorator.expression());
        }
    }

    /// What `new` does with a class of the project.
    pub fn add_creation(&mut self, created: Node<'a>) {
        let context = self.context;
        self.add_decorated(created);
        let members = created.members();
        let constructor = members
            .iter()
            .find(|member| member.is(K::Constructor) && member.body().is_some());
        if let Some(constructor) = constructor {
            let may_change = constructor
                .parameters()
                .iter()
                .all(|parameter| !context.changes(constructor, parameter));
            let id = self.functions.id_of(
                constructor,
                Circumstances {
                    may_change,
                    ..Circumstances::default()
                },
            );
            context.note_run(constructor, RunBy::Other);
            return self.add_call(id, created.name().unwrap_or(created));
        }
        for member in members
            .iter()
            .filter(|&member| is_initialized_field(member))
        {
            self.visit_field(member, false);
        }
        let Some(base) = extended_by(created) else {
            return;
        };
        let found = context
            .class_of(base)
            .filter(|found| !found.file.is_declaration_file());
        if let Some(found) = found {
            return self.add_class(found, base);
        }
        let targets = context.constructor_of(base).all();
        self.add_callees(&targets, base, &Circumstances::default(), None);
    }

    /// Creates an object with another class.
    pub fn add_class(&mut self, class: Node<'a>, site: Node<'a>) {
        let circumstances = Circumstances {
            is_creation: true,
            ..Circumstances::default()
        };
        self.add_call(self.functions.id_of(class, circumstances), site);
    }

    /// For a class without a constructor. An object can be created in more than one
    /// place, and errors may only be caught in some.
    pub fn visit_field(&mut self, field: Node<'a>, is_caught: bool) {
        let Some(value) = field.initializer() else {
            return;
        };
        if self.visited.contains(&field) || (is_caught && self.visited.contains(&value)) {
            return;
        }
        self.visited.insert(if is_caught { value } else { field });
        self.add_decorated(field);
        let own = ErrorUnit {
            node: field,
            handled: Handled {
                throws: is_caught,
                rejects: false,
            },
        };
        let outer = std::mem::replace(&mut self.errors, own);
        self.visit(value);
        self.errors = outer;
    }
}
