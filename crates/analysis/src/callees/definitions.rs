//! The functions that names stand for, and the names of functions.

use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Node, Symbol, SyntaxKind as K};
use rustc_hash::FxBuildHasher;

use super::{Value, is_accessor};
use crate::context::Context;
use crate::syntax::{is_class_like, is_function_literal, is_javascript, unwrap};

impl<'a> Context<'a> {
    /// What a person wrote in the settings goes before the code of a function.
    pub fn written_value(self, expression: Node<'a>) -> Option<Value<'a>> {
        let entry = self.find_written(expression)?;
        let node = unwrap(expression);
        let value = Value::of(self.declaration_for(&entry, expression.file));
        if !node.is(K::PropertyAccessExpression) {
            return Some(value);
        }
        let name = node.name()?.text();
        if self.is_rewritten(expression.file, name) {
            return Some(Value::unresolved());
        }
        let method = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|method| method.is(K::MethodDeclaration));
        let overrides = method.map_or_else(Vec::new, |method| {
            self.overrides_from(method, self.class_declaration_of(node.expression()))
        });
        Some(Value::merge(
            std::iter::once(value).chain(overrides.into_iter().map(Value::of)),
        ))
    }

    /// Replaces a declaration without source by the JavaScript of the package.
    pub fn from_library(self, expression: Node<'a>) -> Option<Value<'a>> {
        let (own, symbol) = self.find_in_library(expression)?;
        let definitions = own.functions_of_symbol(symbol);
        if !definitions.is_empty() {
            return Some(Value::merge(definitions.into_iter().map(Value::of)));
        }
        // What the package exports can be the result of a call: `export const parse = array(parseItem)`.
        // It can also be there more than once, such as for development and for production.
        let values: Vec<_> = symbol
            .declarations()
            .iter()
            .filter_map(|&declaration| own.initial_value(declaration))
            .collect();
        let evaluate = |value: Node<'a>| own.evaluate(value, None);
        (!values.is_empty()).then(|| Value::merge(values.into_iter().map(evaluate)))
    }

    /// Finds the functions with a body that an expression evaluates to.
    pub fn resolve_functions(self, expression: Node<'a>) -> Vec<Node<'a>> {
        self.resolve_after(expression, &[])
    }

    fn resolve_after(self, expression: Node<'a>, seen: &[Symbol<'a>]) -> Vec<Node<'a>> {
        let node = unwrap(expression);
        if is_function_literal(node) {
            return vec![node];
        }
        if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
            return vec![];
        }
        self.symbol_of(node)
            .map_or_else(Vec::new, |symbol| self.functions_after(symbol, seen))
    }

    /// The functions that a name can stand for. There are none if one of them is not known.
    pub fn functions_of_symbol(self, symbol: Symbol<'a>) -> Vec<Node<'a>> {
        self.functions_after(symbol, &[])
    }

    fn functions_after(self, symbol: Symbol<'a>, seen: &[Symbol<'a>]) -> Vec<Node<'a>> {
        // Variables can be defined in terms of each other while code is being edited.
        if seen.contains(&symbol) {
            return vec![];
        }
        let mut found: IndexSet<Node<'a>, FxBuildHasher> = IndexSet::default();
        // In JavaScript, `exports.f = ...` can be there more than once, such as for development and for production.
        let declarations = symbol.declarations();
        for &declaration in declarations {
            // A getter gives a function, but is not that function.
            if is_accessor(declaration) {
                return vec![];
            }
            if declaration.kind().is_function_like() && declaration.body().is_some() {
                found.insert(declaration);
                continue;
            }
            if is_class_like(declaration) {
                let members = declaration.members().iter();
                return members
                    .filter(|member| member.is(K::Constructor) && member.body().is_some())
                    .collect();
            }
            let Some(value) = self.initial_value(declaration) else {
                continue;
            };
            // `this.run = this.run.bind(this)` gives the method that is there already.
            if declarations.len() > 1 && self.is_bound_to_itself(value, symbol.name()) {
                continue;
            }
            let definitions = self.resolve_after(value, &[seen, &[symbol]].concat());
            if definitions.is_empty() {
                return vec![];
            }
            found.extend(definitions);
        }
        found.into_iter().collect()
    }

    pub fn function_of_symbol(self, symbol: Symbol<'a>) -> Option<Node<'a>> {
        match self.functions_of_symbol(symbol)[..] {
            [function] => Some(function),
            _ => None,
        }
    }

    /// The value that a declaration gives to a name, if the name cannot get another.
    pub fn initial_value(self, declaration: Node<'a>) -> Option<Node<'a>> {
        match declaration.kind() {
            K::VariableDeclaration => {
                let initializer = declaration.initializer()?;
                // `function f() { ... } var f = ...`
                let is_function_too = || {
                    let symbol = declaration.name().and_then(|name| self.symbol_at(name));
                    symbol.is_some_and(|symbol| {
                        let mut declarations = symbol.declarations().iter();
                        declarations.any(|each| each.is(K::FunctionDeclaration))
                    })
                };
                (is_function_too() || self.keeps_initial_value(declaration))
                    .then(|| unwrap(initializer))
            }
            K::ExportAssignment => Some(unwrap(declaration.expression())),
            K::SourceFile => None,
            // `module.exports = { f }` in JavaScript.
            K::PropertyAssignment | K::ShorthandPropertyAssignment => {
                let object = declaration.outer();
                let exported = object.outer();
                let is_exported = exported.is(K::BinaryExpression)
                    && exported.right() == object
                    && self.is_exports(exported.left());
                if !is_exported {
                    None
                } else if declaration.is(K::PropertyAssignment) {
                    declaration.initializer().map(unwrap)
                } else {
                    declaration.name()
                }
            }
            // `exports.f = ...` and `module.exports = ...` in JavaScript.
            _ => {
                let assignment = if declaration.is(K::BinaryExpression) {
                    declaration
                } else {
                    declaration.parent()?
                };
                let is_assignment = assignment.is(K::BinaryExpression)
                    && assignment.operator() == K::EqualsToken
                    && is_javascript(declaration.file);
                is_assignment.then(|| unwrap(assignment.right()))
            }
        }
    }

    pub fn name_of(self, declaration: Node<'a>) -> Rc<str> {
        self.shared
            .callees
            .names
            .get(declaration, || self.find_name(declaration).into())
    }

    fn find_name(self, declaration: Node<'a>) -> &'a str {
        // Node.js declares its globals in `declare global`, browsers do not.
        let full_name = |symbol: Symbol<'a>| {
            let name = symbol.qualified_name();
            name.strip_prefix("global.").unwrap_or(name)
        };
        if let Some(symbol) = self.symbol_at(declaration.name().unwrap_or(declaration)) {
            return full_name(symbol);
        }
        // Constructors and call signatures have no name; use the type they belong to.
        let parent = declaration.outer();
        let name = match parent.kind() {
            // `declare var URL: { new (url: string): URL }`
            K::TypeLiteral if parent.outer().is(K::VariableDeclaration) => parent
                .outer()
                .name()
                .and_then(|name| self.symbol_at(name))
                .map_or("", full_name),
            K::InterfaceDeclaration | K::ClassDeclaration => {
                parent.name().map_or("", |name| name.text())
            }
            _ => return "",
        };
        if matches!(declaration.kind(), K::ConstructSignature | K::Constructor) {
            self.shared.text(&format!("new {name}"))
        } else {
            name
        }
    }
}
