//! What a module does when it is imported.

use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};

use super::search::Search;
use super::{Circumstances, Facts, Functions};
use crate::context::Context;
use crate::modules::{ImportEffect, asset_effect, import_of, is_inert, is_node_module};
use crate::syntax::is_javascript;
use crate::vue::is_plain_definition;

/// The module in `require("module")`, in JavaScript.
pub fn required_by(node: Node) -> Option<Node> {
    if !node.is(K::CallExpression)
        || !node.expression().is(K::Identifier)
        || node.expression().text() != "require"
    {
        return None;
    }
    node.arguments()
        .first()
        .filter(|specifier| specifier.is(K::StringLiteral) && is_javascript(node.file))
}

/// Whether this is the text in `import "text"`.
pub fn is_imported(node: Node) -> bool {
    node.is(K::StringLiteral)
        && node.parent().is_some_and(|parent| {
            matches!(
                parent.kind(),
                K::ImportDeclaration | K::ExportDeclaration | K::ExternalModuleReference
            ) || required_by(parent) == Some(node)
        })
}

impl<'a> Functions<'a> {
    pub(super) fn facts_of_module(&self, context: Context<'a>, module: Node<'a>) -> Facts<'a> {
        let is_trusted = |specifier: &str, name: &str| {
            context
                .find_written_for(specifier, name, &module.file.file_name)
                .is_some_and(|written| written.effects().is_empty())
        };
        let is_untyped = context.is_untyped(module.file);
        let is_run = |statement: &Node<'a>| {
            !is_inert(*statement)
                && !(is_untyped && is_plain_definition(*statement, &is_trusted))
                && !context.is_setup_code(*statement)
        };
        let statements = module.statements();
        let run = statements.iter().filter(is_run);
        Facts {
            calls: run
                .map(|statement| (self.id_of(statement, Circumstances::default()), statement))
                .collect(),
            ..Facts::default()
        }
    }
}

impl<'a> Search<'a, '_> {
    /// Something that is not in a function: a statement of a module, or a promise.
    pub fn visit_outside(&mut self, unit: Node<'a>) {
        let is_typed = !self.context.is_untyped(unit.file);
        let is_statement = unit.kind().is_statement();
        let imported = is_statement
            .then(|| {
                let options = self.context.program.options();
                let keeps_all = options["verbatimModuleSyntax"] == true;
                import_of(is_typed.then_some(self.context), keeps_all, unit)
            })
            .flatten();
        if let Some(imported) = imported {
            self.add_import(imported.specifier, imported.has_names);
        } else if !is_typed {
            self.add_effect(Effect::Unknown, unit);
        } else if !matches!(unit.kind(), K::ImportDeclaration | K::ExportDeclaration) {
            self.visit(unit);
        }
    }

    pub fn add_import(&mut self, specifier: Node<'a>, has_names: bool) {
        let context = self.context;
        let module = context.find_module(specifier);
        let described = context
            .find_written_import(specifier, module)
            .map(|written| written.effects)
            .or_else(|| context.find_import_effects(specifier));
        if let Some(described) = described {
            for effect in described {
                self.add_effect(effect, specifier);
            }
            return;
        }
        if let Some(module) = module {
            if !module.file_name.ends_with(".json") {
                let id = self
                    .functions
                    .id_of(module.root(), Circumstances::default());
                self.add_call(id, specifier);
            }
            return;
        }
        // Modules that come with Node.js only do something when they are used.
        if is_node_module(specifier.text()) {
            return;
        }
        match asset_effect(specifier.text(), has_names) {
            ImportEffect::None => {}
            ImportEffect::SideEffect => self.add_effect(Effect::SideEffect, specifier),
            ImportEffect::Unknown => self.add_effect(Effect::Unknown, specifier),
        }
    }
}
