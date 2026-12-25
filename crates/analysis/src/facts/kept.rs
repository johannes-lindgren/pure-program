//! Smaller questions about names in the code of a function.

use pure_typescript::{Node, SyntaxKind as K};

use crate::callees::{Environment, FunctionTarget, Target};
use crate::context::Context;
use crate::react::is_hook_name;
use crate::syntax::{function_around, is_class_like, is_property_or_element, is_within, unwrap};

/// Whether a name stands for a type, so that it is not in the JavaScript.
fn is_part_of_type(name: Node) -> bool {
    let mut node = name;
    let around = name.outer();
    let is_last = match around.kind() {
        K::QualifiedName => around.right() == name,
        K::PropertyAccessExpression => around.name() == Some(name),
        _ => false,
    };
    if is_last && name.is(K::Identifier) {
        node = around;
    }
    let parent = node.outer();
    match parent.kind() {
        K::TypeQuery => false,
        // `class Box extends Base` needs the value, and `implements Shape` does not.
        K::ExpressionWithTypeArguments => {
            let clause = parent.outer();
            clause.is(K::HeritageClause)
                && !(!clause.is_implements() && is_class_like(clause.outer()))
        }
        kind => kind.is_type_node(),
    }
}

impl<'a> Context<'a> {
    /// Whether this is an object of a library that can have a `toString` or getter
    /// with an effect. A function of a library has an entry of its own.
    pub(super) fn is_hidden_left_in(self, node: Node<'a>) -> bool {
        if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression)
            || is_part_of_type(node)
        {
            return false;
        }
        let parent = node.outer();
        // Only the whole of `library.colors.red` counts.
        if parent.is(K::PropertyAccessExpression) {
            return false;
        }
        if matches!(parent.kind(), K::CallExpression | K::NewExpression)
            && parent.expression() == node
        {
            return false;
        }
        self.is_left_in(node)
    }

    fn is_left_in(self, node: Node<'a>) -> bool {
        if !self.hidden_in(node).is_empty() {
            return true;
        }
        if !node.is(K::Identifier) {
            return false;
        }
        // `const { red } = colors`
        let value = || {
            let variable = self.symbol_of(node)?.value_declaration()?;
            let definition = variable.ancestors().find(|part| {
                !matches!(
                    part.kind(),
                    K::BindingElement | K::ObjectBindingPattern | K::ArrayBindingPattern
                )
            })?;
            let is_other = definition.is(K::VariableDeclaration) && !is_within(node, definition);
            let value = unwrap(definition.initializer().filter(|_| is_other)?);
            matches!(value.kind(), K::Identifier | K::PropertyAccessExpression).then_some(value)
        };
        value().is_some_and(|value| self.is_left_in(value))
    }

    /// Whether this is a hook that is not part of the project, so that others have to make sure that it is pure.
    pub(super) fn is_foreign_hook(self, expression: Node<'a>, targets: &[Target<'a>]) -> bool {
        let node = unwrap(expression);
        let name = if node.is(K::PropertyAccessExpression) {
            node.name()
        } else {
            Some(node)
        };
        if !name.is_some_and(|name| name.is(K::Identifier) && is_hook_name(name.text())) {
            return false;
        }
        let Some(declaration) = targets.first().and_then(Target::declaration) else {
            return true;
        };
        self.effects_in(declaration).is_some()
            || declaration.file.is_declaration_file()
            || declaration.file.file_name.contains("/node_modules/")
    }

    pub(super) fn is_local_variable(self, target: Node<'a>, run: Node<'a>) -> bool {
        let node = unwrap(target);
        if !node.is(K::Identifier) {
            return false;
        }
        // What is assigned is the variable, also if it held a module: `let library = require("library")`.
        let variable = self.symbol_at(node).and_then(|symbol| {
            let mut declarations = symbol.declarations().iter().copied();
            declarations.find(|declaration| declaration.is(K::VariableDeclaration))
        });
        variable
            .or_else(|| self.symbol_of(node)?.value_declaration())
            .is_some_and(|variable| is_within(variable, run))
    }

    /// Whether a function replaces itself here by one that does the same.
    pub(super) fn is_own_replacement(self, target: Node<'a>) -> bool {
        target.is(K::Identifier)
            && self
                .symbol_of(target)
                .and_then(|symbol| symbol.value_declaration())
                .is_some_and(|declaration| {
                    matches!(
                        declaration.kind(),
                        K::VariableDeclaration | K::FunctionDeclaration
                    ) && self.later_value(declaration).is_some()
                })
    }

    /// Whether a function that was passed to the one around a closure is only called
    /// there, and not passed on, so that the calls of it tell everything.
    pub(super) fn is_only_called_by(
        self,
        closure: &FunctionTarget<'a>,
        env: &Environment<'a>,
        kept: &Target<'a>,
    ) -> bool {
        let Some(kept) = kept.declaration() else {
            return false;
        };
        let is_kept = |target: &Target<'a>| target.declaration() == Some(kept);
        let mut parameters = env.bindings().iter().filter(|(_, binding)| {
            let value = &binding.value;
            let all = value.targets.iter().chain(value.captured.iter());
            all.chain(binding.inside.iter()).any(is_kept)
        });
        let is_only_called = |parameter: Node<'a>| {
            let references = self.context_of(parameter.file).references_to(parameter);
            parameter.name().is_some_and(|name| name.is(K::Identifier))
                && references.iter().all(|&reference| {
                    reference.parent() == Some(parameter)
                        || self.is_called_in(closure.declaration, reference)
                })
        };
        parameters.clone().next().is_some()
            && parameters.all(|(&parameter, _)| is_only_called(parameter))
    }

    fn is_called_in(self, closure: Node<'a>, reference: Node<'a>) -> bool {
        // A function inside of the closure does not know what was passed.
        if function_around(reference) != Some(closure) {
            return false;
        }
        let mut node = reference;
        let parent = loop {
            let parent = node.outer();
            let is_part = parent.is(K::ParenthesizedExpression)
                || (is_property_or_element(parent) && parent.expression() == node)
                || (parent.is(K::BinaryExpression)
                    && parent.operator() == K::CommaToken
                    && parent.right() == node);
            if !is_part {
                break parent;
            }
            node = parent;
        };
        if !parent.is(K::CallExpression) {
            return false;
        }
        if parent.expression() == node {
            return true;
        }
        // `var __getOwnPropNames = Object.getOwnPropertyNames`, which bundlers write, only gives names too.
        node == reference
            && self
                .context_of(parent.file)
                .direct_callee(parent)
                .is_some_and(|callee| {
                    self.is_standard_library(callee)
                        && matches!(
                            &*self.name_of(callee),
                            "ObjectConstructor.keys" | "ObjectConstructor.getOwnPropertyNames"
                        )
                })
    }
}
