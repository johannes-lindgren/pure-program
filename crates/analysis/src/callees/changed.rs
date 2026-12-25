//! The variables that code changes, or whose object it changes.

use std::rc::Rc;

use pure_typescript::{File, Memory, Node, SyntaxKind as K, Visit};
use rustc_hash::FxHashSet;

use crate::context::Context;
use crate::syntax::{assignment_targets, function_around, is_mutator_name, root_of};

#[derive(Default)]
pub struct Changed<'a> {
    /// Changed in another function than the one that declares them.
    pub later: FxHashSet<Node<'a>>,
    all: FxHashSet<Node<'a>>,
}

/// By file.
pub type ChangedMemory<'a> = Memory<Node<'a>, Rc<Changed<'a>>>;

impl<'a> Context<'a> {
    /// Variables in a file that some function changes, or whose object it changes.
    /// Changes next to the declaration do not count: those are part of setting it up.
    pub fn changed_in(self, file: &'a File) -> Rc<Changed<'a>> {
        let known = &self.shared.callees.changed;
        known.get(file.root(), || {
            Rc::new(self.find_changes(file, &|_| true))
        })
    }

    /// The variables of other files that the code of this one changes.
    pub fn changed_elsewhere(self, file: &'a File) -> Vec<Node<'a>> {
        let is_meant = |root: Node<'a>| root.is(K::Identifier) && !self.is_of_file(root);
        self.find_changes(file, &is_meant)
            .all
            .into_iter()
            .filter(|declaration| !std::ptr::eq(declaration.file, file))
            .collect()
    }

    /// Whether a variable or its object is changed anywhere in its file after it was declared.
    pub fn is_changed(self, declaration: Node<'a>) -> bool {
        self.changed_in(declaration.file).all.contains(&declaration)
    }

    /// The variable that a name stands for. For `settings` with `import * as settings`, that is the one after it.
    fn variable_of(self, name: Node<'a>) -> Option<Node<'a>> {
        let declaration = self.symbol_of(name)?.value_declaration()?;
        let parent = name.outer();
        let is_module = declaration.is(K::SourceFile)
            && parent.is(K::PropertyAccessExpression)
            && parent.expression() == name;
        if is_module {
            self.symbol_of(parent)?.value_declaration()
        } else {
            Some(declaration)
        }
    }

    /// Only for variables with names that are meant.
    fn find_changes(self, file: &'a File, is_meant: &dyn Fn(Node<'a>) -> bool) -> Changed<'a> {
        let mut changed = Changed::default();
        file.root().visit(&mut |node| {
            // Either can be the one that is changed. This does not need types yet.
            let may_change = node.is(K::CallExpression)
                && is_mutator_name(node)
                && std::iter::once(node.expression())
                    .chain(node.arguments().first())
                    .any(|part| is_meant(root_of(part)));
            let mutated = if may_change {
                self.changed_object(node)
            } else {
                None
            };
            let targets: Vec<_> = assignment_targets(node)
                .into_iter()
                .chain(mutated)
                .filter(|&target| is_meant(root_of(target)))
                .collect();
            // What a method of the project changes can be found out better than by its name.
            let is_own_method = mutated.is_some()
                && !targets.is_empty()
                && Some(node.expression())
                    .filter(|method| method.is(K::PropertyAccessExpression))
                    .and_then(|method| self.symbol_at(method.name()?)?.value_declaration())
                    .is_some_and(|method| !method.file.is_declaration_file());
            for target in targets {
                let root = root_of(target);
                if !root.is(K::Identifier) {
                    continue;
                }
                let Some(declaration) = self.variable_of(root) else {
                    continue;
                };
                changed.all.insert(declaration);
                let is_later = function_around(node) != function_around(declaration);
                if is_later && !(is_own_method && Some(target) == mutated) {
                    changed.later.insert(declaration);
                }
            }
            Visit::Continue
        });
        changed
    }
}
