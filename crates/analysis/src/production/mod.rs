//! Leaves out the code of a package that never runs, as bundlers do.

mod known;
mod standard;

use pure_typescript::{File, Node, SyntaxKind as K, System};
use regex::Regex;
use std::sync::LazyLock;

use crate::paths::{find_package_file, folder_of};
use crate::syntax::unwrap;
use known::{Facts, Known};

struct Edit {
    start: u32,
    end: u32,
    text: String,
}

/// Whether code sets `process.env` or `process.env.NODE_ENV` itself.
static SETS_ENV: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u:\b)process\.env(?:\.NODE_ENV)?\s*=(?:[^=]|$)").expect("it is valid")
});

static UNIVERSAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u:\b)(?:typeof exports|typeof require|module|define)(?-u:\b)")
        .expect("it is valid")
});

/// What could change `module.exports`, so that setting it throws.
static CHANGES_EXPORTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("freeze|seal|defineProperty|defineProperties|preventExtensions|setPrototypeOf|__")
        .expect("it is valid")
});

/// Code that sets it itself is left as it is.
fn is_for_production(text: &str, production_only: bool) -> bool {
    production_only && text.contains("NODE_ENV") && !SETS_ENV.is_match(text)
}

/// Leaves out what depends on the kind of module, and with `production_only`, what
/// only runs in development. All lines keep their number. `None` if everything stays.
pub fn without_dead_code(file: &File, text: &str, production_only: bool) -> Option<String> {
    let is_production = is_for_production(text, production_only);
    let is_universal = UNIVERSAL.is_match(text) && is_common_js(file);
    if !is_production && !is_universal && !standard::ASKS_FOR_STANDARD.is_match(text) {
        return None;
    }
    let mut remover = Remover {
        facts: Facts::of(file, is_production, is_universal),
        exports_are_fixed: !is_universal || CHANGES_EXPORTS.is_match(text),
        file,
        edits: vec![],
    };
    remover.visit(file.root());
    let mut edits = remover.edits;
    if edits.is_empty() {
        return None;
    }
    // Those at the same place stay in this order.
    edits.sort_by_key(|edit| (edit.start, edit.end));
    let mut found = String::with_capacity(text.len());
    let mut position = 0;
    for Edit { start, end, text } in edits {
        found.push_str(file.text.slice(position, start));
        found.push_str(&text);
        position = end;
    }
    found.push_str(file.text.slice(position, file.root().end().max(position)));
    Some(found)
}

/// In such a module, there are `exports` and `module`. A script that works everywhere looks for those.
fn is_common_js(file: &File) -> bool {
    let is_module = file.is_external_module()
        && file.root().statements().iter().any(|statement| {
            matches!(
                statement.kind(),
                K::ImportDeclaration | K::ExportDeclaration | K::ExportAssignment
            )
        });
    if is_module {
        return false;
    }
    if !file.file_name.ends_with(".js") {
        return file.file_name.ends_with(".cjs");
    }
    find_package_file(folder_of(&file.file_name)).is_some_and(|path| {
        let content = System::read_file(&path)
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
        content.is_none_or(|content| content["type"] != "module")
    })
}

struct Remover<'a> {
    facts: Facts<'a>,
    /// Whether an assignment to `module.exports` can throw, or does not matter.
    exports_are_fixed: bool,
    file: &'a File,
    edits: Vec<Edit>,
}

impl<'a> Remover<'a> {
    fn insert(&mut self, at: u32, text: &str) {
        self.edits.push(Edit {
            start: at,
            end: at,
            text: text.to_owned(),
        });
    }

    fn replace(&mut self, start: u32, end: u32, text: &str) {
        let lines = self.file.text.slice(start, end).matches('\n');
        let text = text.chars().chain(lines.map(|_| '\n')).collect();
        self.edits.push(Edit { start, end, text });
    }

    fn known(&self, node: Node<'a>) -> Option<Known> {
        self.facts.value_of(node)
    }

    /// Only the part that has the value is left.
    fn keep_only(&mut self, whole: Node<'a>, part: Node<'a>) {
        // Without a semicolon before it, `(` would call the line above.
        if whole.outer().is(K::ExpressionStatement) {
            self.insert(whole.start(), ";");
        }
        // Nothing may come between `return` and its value but spaces.
        self.insert(whole.start(), "(");
        self.replace(whole.start(), part.start(), "");
        self.replace(part.end(), whole.end(), ")");
        self.visit(part);
    }

    fn visit_if(&mut self, node: Node<'a>, condition: &Known) {
        let (then, other) = (Some(node.then_statement()), node.else_statement());
        let (live, dead) = if condition.value.is_true() {
            (then, other)
        } else {
            (other, then)
        };
        if condition.is_only {
            match live {
                None => self.replace(node.start(), node.end(), "{}"),
                Some(live) => {
                    self.replace(node.start(), live.start(), "");
                    self.replace(live.end(), node.end(), "");
                }
            }
        } else {
            self.visit(node.expression());
            if let Some(dead) = dead {
                self.replace(dead.start(), dead.end(), "{}");
            }
        }
        if let Some(live) = live {
            self.visit(live);
        }
    }

    fn visit(&mut self, node: Node<'a>) {
        match node.kind() {
            K::IfStatement => {
                if let Some(condition) = self.known(node.expression()) {
                    return self.visit_if(node, &condition);
                }
            }
            K::ConditionalExpression => {
                let condition = self.known(node.condition());
                if let Some(condition) = condition.filter(|condition| condition.is_only) {
                    let part = if condition.value.is_true() {
                        node.when_true()
                    } else {
                        node.when_false()
                    };
                    return self.keep_only(node, part);
                }
            }
            K::BinaryExpression if known::is_logical(node) => {
                if let Some(left) = self.known(node.left()) {
                    let value = left.value.is_true();
                    if value == node.operator_token().is(K::BarBarToken) {
                        self.visit(node.left());
                        // The value is that of the left side, so what is on the right does not matter.
                        let right = node.right();
                        return self.replace(right.start(), right.end(), &value.to_string());
                    }
                    if left.is_only {
                        return self.keep_only(node, node.right());
                    }
                }
            }
            K::Block | K::SourceFile => return self.visit_statements(node),
            K::TryStatement => {
                let clause = node.catch_clause();
                let statements = node.try_block().statements();
                if let Some(clause) = clause
                    && !statements.is_empty()
                    && statements.iter().all(|statement| self.is_export(statement))
                {
                    let block = clause.block();
                    self.replace(block.start(), block.end(), "{}");
                    self.visit(node.try_block());
                    if let Some(finally) = node.finally_block() {
                        self.visit(finally);
                    }
                    return;
                }
            }
            _ => {}
        }
        for child in node.children() {
            self.visit(child);
        }
    }

    fn visit_statements(&mut self, block: Node<'a>) {
        let mut is_over = false;
        for statement in block.statements().iter() {
            if is_over && !statement.is(K::FunctionDeclaration) {
                self.replace(statement.start(), statement.end(), ";");
                continue;
            }
            self.visit(statement);
            is_over = is_over || (statement.is(K::IfStatement) && self.is_end(statement));
        }
    }

    /// Whether this is `module.exports = run`, which never throws.
    fn is_export(&self, statement: Node<'a>) -> bool {
        if self.exports_are_fixed || !statement.is(K::ExpressionStatement) {
            return false;
        }
        let assignment = unwrap(statement.expression());
        if !assignment.is(K::BinaryExpression) || !assignment.operator_token().is(K::EqualsToken) {
            return false;
        }
        let value = unwrap(assignment.right());
        let is_function = value.is(K::FunctionExpression)
            || (value.is(K::Identifier) && self.facts.is_always_there(value.text()));
        let target = unwrap(assignment.left());
        is_function
            && known::name_of_property(target) == Some("exports")
            && self.facts.is_untouched_module(unwrap(target.expression()))
    }

    /// Whether the code after this never runs.
    fn is_end(&self, node: Node<'a>) -> bool {
        match node.kind() {
            K::ReturnStatement | K::ThrowStatement => true,
            K::Block => {
                let last = node.statements().iter().last();
                last.is_some_and(|last| self.is_end(last))
            }
            K::IfStatement => self.known(node.expression()).is_some_and(|condition| {
                let live = if condition.value.is_true() {
                    Some(node.then_statement())
                } else {
                    node.else_statement()
                };
                live.is_some_and(|live| self.is_end(live))
            }),
            _ => false,
        }
    }
}
