//! JavaScript that TypeScript 7 describes in another way than the analysis
//! expects: modules that use `module` and `exports`, and properties that are added
//! to functions.

use crate::ast::Node;
use crate::generated::{SyntaxKind, symbol_flags};
use crate::program::Program;
use crate::symbols::Symbol;
use crate::wire::Handle;

const EXPORT_EQUALS: &str = "export=";

fn is_access(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::PropertyAccessExpression | SyntaxKind::ElementAccessExpression
    )
}

/// For `f.go = …`, the declaration is `f.go`. For `module.exports = …`, it is all of it.
pub(crate) fn declaration_in<'a>(symbol: Symbol<'a>, declaration: Node<'a>) -> Node<'a> {
    if symbol.escaped_name() == EXPORT_EQUALS || !declaration.is(SyntaxKind::BinaryExpression) {
        return declaration;
    }
    let left = declaration.left();
    let is_added = is_access(left) && !left.expression().is(SyntaxKind::ThisKeyword);
    if is_added { left } else { declaration }
}

/// TypeScript writes `exports.run = void 0;` at the start of a module. That does not count if there is another value.
pub(crate) fn is_placeholder(declaration: Node<'_>) -> bool {
    let Some(parent) = declaration.parent() else {
        return false;
    };
    if !is_access(declaration)
        || !parent.is(SyntaxKind::BinaryExpression)
        || parent.left() != declaration
    {
        return false;
    }
    let mut value = parent.right();
    // `exports.a = exports.b = void 0;`
    while value.is(SyntaxKind::BinaryExpression)
        && value.operator_token().is(SyntaxKind::EqualsToken)
    {
        value = value.right();
    }
    value.is(SyntaxKind::VoidExpression)
}

pub(crate) fn flags_of(symbol: Symbol<'_>, flags: u32) -> u32 {
    let Some(handle) = symbol.raw_value_declaration() else {
        return flags;
    };
    let kind = Handle::parse(handle).kind;
    let is = |other: SyntaxKind| other as u32 == kind;

    // `f.go = function () {}` is a method, which matters because others can call it.
    if flags & symbol_flags::PROPERTY != 0 && is(SyntaxKind::BinaryExpression) {
        let assigned = symbol.resolve_raw(handle).map(Node::right);
        if assigned.is_some_and(|value| {
            matches!(
                value.kind(),
                SyntaxKind::FunctionExpression | SyntaxKind::ArrowFunction
            )
        }) {
            return flags & !symbol_flags::PROPERTY | symbol_flags::METHOD;
        }
    }
    // `exports.run = …` and `Object.defineProperty(exports, "run", …)` are properties of the module, and not variables.
    let exporting = [
        SyntaxKind::BinaryExpression,
        SyntaxKind::CallExpression,
        SyntaxKind::ElementAccessExpression,
        SyntaxKind::PropertyAccessExpression,
    ];
    if flags & symbol_flags::FUNCTION_SCOPED_VARIABLE != 0 && exporting.into_iter().any(is) {
        return flags & !symbol_flags::FUNCTION_SCOPED_VARIABLE
            | symbol_flags::PROPERTY
            | symbol_flags::EXPORT_VALUE;
    }
    flags
}

/// Whether TypeScript only knows it because the file is a CommonJS module.
fn is_of_module(symbol: Symbol<'_>) -> bool {
    let is_file = symbol
        .raw_value_declaration()
        .is_some_and(|handle| Handle::parse(handle).kind == SyntaxKind::SourceFile as u32);
    is_file && matches!(symbol.name(), "exports" | "module")
}

/// `require("./m.js")`, but not one that is called in another way.
fn is_required(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let is_argument = node.is(SyntaxKind::StringLiteral)
        && parent.is(SyntaxKind::CallExpression)
        && parent.arguments().first() == Some(node);
    is_argument
        && parent.expression().is(SyntaxKind::Identifier)
        && parent.expression().text() == "require"
}

impl<'a> Program<'a> {
    /// What a name, a file or another part of the code stands for.
    pub fn symbol_at(&'a self, node: Node<'a>) -> Option<Symbol<'a>> {
        self.symbols_at.get(node, || self.find_symbol_at(node))
    }

    fn find_symbol_at(&'a self, node: Node<'a>) -> Option<Symbol<'a>> {
        if node.is_made() {
            return None;
        }
        if node.is(SyntaxKind::SourceFile) {
            return self.module_of(&node.file.file_name);
        }
        let found = self.name_at(node);
        if found.is_none() && is_required(node) {
            return self.module_of(&self.resolved_module(node)?.resolved_file_name);
        }
        if !node.is(SyntaxKind::Identifier) || !found.is_some_and(is_of_module) {
            return found;
        }
        let parent = node.outer();
        let is_exports = node.text() == "exports";
        // For the first name in `exports.run = …`, this is what is exported.
        let is_assigned = is_access(parent)
            && parent.parent().is_some_and(|outer| {
                outer.is(SyntaxKind::BinaryExpression)
                    && outer.left() == parent
                    && outer.operator_token().is(SyntaxKind::EqualsToken)
            });
        if is_exports && is_assigned && !is_placeholder(parent) {
            return self.name_at(parent);
        }
        // Both names in `module.exports`, or `exports` alone.
        let is_whole = parent.is(SyntaxKind::PropertyAccessExpression)
            && (parent.name() == Some(node) || node.text() == "module");
        if is_whole {
            let module = self.module_of(&node.file.file_name);
            return module
                .and_then(|module| module.exports().get(EXPORT_EQUALS).copied())
                .or(module);
        }
        if is_exports {
            self.module_of(&node.file.file_name)
        } else {
            found
        }
    }
}
