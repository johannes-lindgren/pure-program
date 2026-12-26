//! Uses of what a library declares although it is not true. The error belongs to `correctness`.

use pure_correctness::WRONG_DECLARATION;
use pure_typescript::{Node, Symbol, SyntaxKind as K};
use rustc_hash::FxHashSet;

use crate::declarations::Mistake;
use crate::rule::FileContext;

pub fn check(context: &FileContext) {
    let declarations = context.declarations;
    for specifier in context.file.imports() {
        let name = specifier.text();
        if declarations.is_missing(name) {
            let message = format!(
                "The declarations of `{name}` were not compared with its code. Run `pure-program check` without `--frozen`, and commit what it writes."
            );
            context.report_library(WRONG_DECLARATION, specifier, message, name);
        }
    }
    if declarations.is_empty() {
        return;
    }
    let renamed = renamed_in(context);
    let mut reported = FxHashSet::default();
    for node in context.file.root().walk(|node| !is_about_types(node)) {
        if !node.is(K::Identifier)
            || !(declarations.has_name(node.text()) || renamed.contains(node.text()))
        {
            continue;
        }
        let Some(symbol) = symbol_of(node, context) else {
            continue;
        };
        if let Some(mistake) = mistake_in(symbol, context) {
            // One is enough to find the others.
            if reported.insert(mistake.index) {
                let (message, details) = (mistake.message.clone(), mistake.details.clone());
                context.report_details(WRONG_DECLARATION, node, message, details);
            }
        }
    }
}

/// Imports, types and what else is gone at run time.
fn is_about_types(node: Node) -> bool {
    node.kind().is_type_node() && !node.is(K::ExpressionWithTypeArguments)
        || matches!(
            node.kind(),
            K::ImportDeclaration
                | K::ExportDeclaration
                | K::InterfaceDeclaration
                | K::TypeAliasDeclaration
                | K::TypeParameter
        )
        || (node.is(K::HeritageClause) && node.is_implements())
}

/// The names that a file gives to what it imports, where those are other ones.
fn renamed_in<'a>(context: &FileContext<'_, 'a>) -> FxHashSet<&'a str> {
    let mut names = FxHashSet::default();
    for statement in context.file.root().statements().iter() {
        if statement.is(K::ImportEqualsDeclaration) {
            names.extend(statement.name().map(Node::text));
        }
        if !statement.is(K::ImportDeclaration) {
            continue;
        }
        let Some(clause) = statement.import_clause() else {
            continue;
        };
        names.extend(clause.name().map(Node::text));
        for node in clause.walk(|_| true) {
            if node.is(K::ImportSpecifier) && node.property_name().is_some() {
                names.extend(node.name().map(Node::text));
            }
        }
    }
    names
}

fn symbol_of<'a>(name: Node<'a>, context: &FileContext<'_, 'a>) -> Option<Symbol<'a>> {
    let outer = name.outer();
    if outer.is(K::BindingElement) && outer.outer().is(K::ObjectBindingPattern) {
        // In `const { size: width } = box`, `size` belongs to the object.
        let key = outer.property_name().or(outer.name());
        return (key == Some(name))
            .then(|| context.program.type_at(outer.outer()).property(name.text()))
            .flatten();
    }
    context.program.symbol_at(name)
}

/// Follows an import to where something is declared. A mistake can also be about an export on the way.
fn mistake_in<'c>(symbol: Symbol, context: &FileContext<'c, '_>) -> Option<&'c Mistake> {
    let mut symbol = symbol;
    // Far more than libraries have.
    for _ in 0..50 {
        let mut declarations = symbol.declarations().iter();
        let found = declarations.find_map(|&node| context.declarations.mistake_at(node));
        if found.is_some() || !symbol.is_alias() {
            return found;
        }
        symbol = symbol.nearest_aliased().filter(|next| *next != symbol)?;
    }
    None
}
