//! What a module does when it is imported.

use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};

use super::search::Search;
use super::{Circumstances, Facts, Functions, HiddenEffects};
use crate::context::Context;
use crate::modules::{ImportEffect, asset_effect, import_of, is_inert, is_node_module};
use crate::platform::is_cloudflare_module;
use crate::syntax::is_javascript;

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
        let is_run =
            |statement: &Node<'a>| !is_inert(*statement) && context.runs_on_import(*statement);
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
        let is_statement = unit.kind().is_statement();
        let imported = is_statement
            .then(|| import_of(self.context, unit))
            .flatten();
        if let Some(imported) = imported {
            self.add_import(imported.specifier, imported.has_names);
        } else if !matches!(unit.kind(), K::ImportDeclaration | K::ExportDeclaration) {
            self.visit(unit);
        }
    }

    pub fn add_import(&mut self, specifier: Node<'a>, has_names: bool) {
        let context = self.context;
        let module = context.find_module(specifier);
        let written = context
            .find_written_import(specifier, module)
            .map(|written| written.effects);
        if written.is_none() && self.is_hidden_apart() {
            let left = context.hidden_in_import(specifier).into_iter();
            self.facts.hidden.extend(left.map(|name| HiddenEffects {
                name: name.into(),
                site: specifier,
                callees: vec![],
                effects: vec![Effect::Unknown],
            }));
        }
        let described = written.or_else(|| context.find_import_effects(specifier));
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
        // Modules that come with a platform only do something when they are used.
        if is_node_module(specifier.text()) || is_cloudflare_module(specifier.text()) {
            return;
        }
        match asset_effect(specifier.text(), has_names) {
            ImportEffect::None => {}
            ImportEffect::SideEffect => self.add_effect(Effect::SideEffect, specifier),
            ImportEffect::Unknown => self.add_effect(Effect::Unknown, specifier),
        }
    }
}
