//! What happens when a module is imported.

use pure_typescript::{File, Node, SyntaxKind as K, symbol_flags};

use crate::context::Context;
use crate::syntax::{is_javascript, without_alias};

/// What an import leads to, other than a module that can be followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportEffect {
    None,
    SideEffect,
    Unknown,
}

const STYLES: [&str; 7] = ["css", "less", "pcss", "sass", "scss", "styl", "stylus"];
const ASSETS: [&str; 27] = [
    "avif", "bmp", "eot", "gif", "html", "ico", "jpg", "jpeg", "json", "json5", "md", "mp3", "mp4",
    "ogg", "otf", "pdf", "png", "svg", "ttf", "txt", "wav", "webm", "webp", "woff", "woff2",
    "yaml", "yml",
];

/// The effect of importing something that is not code. A bundler turns an asset
/// into a value. A style sheet does more if nothing is taken from it: then it is
/// there to change how the page looks.
pub fn asset_effect(specifier: &str, has_names: bool) -> ImportEffect {
    let mut parts = specifier.split('?');
    let path = parts.next().unwrap_or_default();
    let is_value = |part: &str| {
        ["inline", "raw", "url"].iter().any(|kind| {
            part.strip_prefix(kind).is_some_and(|rest| {
                !rest.starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_')
            })
        })
    };
    if parts
        .next()
        .is_some_and(|query| query.split('&').any(is_value))
    {
        return ImportEffect::None;
    }
    let extension = path.rsplit_once('.').map_or("", |(_, extension)| extension);
    if STYLES.contains(&extension) {
        return if has_names {
            ImportEffect::None
        } else {
            ImportEffect::SideEffect
        };
    }
    if ASSETS.contains(&extension) {
        ImportEffect::None
    } else {
        ImportEffect::Unknown
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Import<'a> {
    pub specifier: Node<'a>,
    /// Whether it takes something from the module.
    pub has_names: bool,
}

/// What an import or export takes.
enum Names<'a> {
    All,
    None,
    /// It is marked as only types.
    Types,
    Some(Vec<Node<'a>>),
}

/// The import that a statement makes, unless it is left out of the JavaScript.
pub fn import_of<'a>(context: Context<'a>, statement: Node<'a>) -> Option<Import<'a>> {
    if statement.is(K::ImportEqualsDeclaration) {
        let reference = statement.module_reference();
        if statement.is_type_only() || !reference.is(K::ExternalModuleReference) {
            return None;
        }
        let specifier = reference.expression();
        return specifier.is(K::StringLiteral).then_some(Import {
            specifier,
            has_names: true,
        });
    }
    if !matches!(
        statement.kind(),
        K::ImportDeclaration | K::ExportDeclaration
    ) {
        return None;
    }
    let specifier = statement
        .module_specifier()
        .filter(|specifier| specifier.is(K::StringLiteral))?;
    let has_names = match names_in(statement) {
        Names::All => true,
        Names::None => false,
        Names::Types => return None,
        Names::Some(names) => {
            let is_kept = context.program.options()["verbatimModuleSyntax"] == true
                || is_javascript(statement.file)
                || names.iter().any(|&name| is_value(context, name));
            if !is_kept {
                return None;
            }
            true
        }
    };
    Some(Import {
        specifier,
        has_names,
    })
}

/// What the statements of a file import, without anything that only takes types. The file does not have
/// to be a part of a program, so a name can turn out to be that of a type.
pub fn imports_in(file: &File) -> Vec<&str> {
    fn of<'t>(statement: Node<'t>, file: &File) -> Option<&'t str> {
        let specifier = if statement.is(K::ImportEqualsDeclaration) {
            let reference = statement.module_reference();
            let is_module = !statement.is_type_only() && reference.is(K::ExternalModuleReference);
            is_module.then(|| reference.expression())?
        } else if matches!(
            statement.kind(),
            K::ImportDeclaration | K::ExportDeclaration
        ) {
            statement.module_specifier()?
        } else {
            return None;
        };
        let is_kept = statement.is(K::ImportEqualsDeclaration)
            || match names_in(statement) {
                Names::Types => false,
                Names::Some(names) => !names.is_empty() || is_javascript(file),
                Names::All | Names::None => true,
            };
        (is_kept && specifier.is(K::StringLiteral)).then(|| specifier.text())
    }
    let statements = file.root().statements().iter();
    statements
        .filter_map(|statement| of(statement, file))
        .collect()
}

/// The names that an import or export takes.
fn names_in(statement: Node) -> Names {
    if statement.is(K::ExportDeclaration) {
        if statement.is_type_only() {
            return Names::Types;
        }
        return match statement.export_clause() {
            Some(clause) if !clause.is(K::NamespaceExport) => Names::Some(value_names(clause)),
            _ => Names::All,
        };
    }
    let Some(clause) = statement.import_clause() else {
        return Names::None;
    };
    if clause.is_type_only() {
        return Names::Types;
    }
    let bindings = clause.named_bindings();
    if bindings.is_some_and(|bindings| bindings.is(K::NamespaceImport)) {
        return Names::All;
    }
    let named = bindings.map(value_names).unwrap_or_default();
    Names::Some(clause.name().into_iter().chain(named).collect())
}

fn value_names(clause: Node) -> Vec<Node> {
    clause
        .elements()
        .iter()
        .filter(|element| !element.is_type_only())
        .filter_map(Node::name)
        .collect()
}

fn is_value<'a>(context: Context<'a>, name: Node<'a>) -> bool {
    // Something that cannot be found could be a value.
    context
        .symbol_at(name)
        .map(without_alias)
        .is_none_or(|target| target.has_flags(symbol_flags::VALUE))
}

/// Whether nothing happens where a statement stands: it defines a function, or only exists for the type checker.
pub fn is_inert(statement: Node) -> bool {
    matches!(
        statement.kind(),
        K::FunctionDeclaration | K::InterfaceDeclaration | K::TypeAliasDeclaration
    ) || (statement.kind().can_have_modifiers()
        && statement
            .modifiers()
            .iter()
            .any(|modifier| modifier.is(K::DeclareKeyword)))
}

/// The statement at the top level of a file that a node is in.
pub fn top_level_statement(node: Node) -> Option<Node> {
    node.ancestors()
        .find(|each| each.parent().is_some_and(|parent| parent.is(K::SourceFile)))
}

/// Modules that come with Node.js, without those that nobody should use.
const NODE_MODULES: &[&str] = &[
    "assert",
    "assert/strict",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "dns/promises",
    "domain",
    "events",
    "fs",
    "fs/promises",
    "http",
    "http2",
    "https",
    "inspector",
    "inspector/promises",
    "module",
    "net",
    "os",
    "path",
    "path/posix",
    "path/win32",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "readline/promises",
    "repl",
    "stream",
    "stream/consumers",
    "stream/promises",
    "stream/web",
    "string_decoder",
    "sys",
    "timers",
    "timers/promises",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "util/types",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];

/// Those that can only be imported with `node:` before the name.
const PREFIXED_MODULES: &[&str] = &["sea", "sqlite", "test", "test/reporters"];

/// Whether an import path leads to a module that comes with Node.js.
pub fn is_node_module(specifier: &str) -> bool {
    match specifier.strip_prefix("node:") {
        Some(name) => NODE_MODULES.contains(&name) || PREFIXED_MODULES.contains(&name),
        None => NODE_MODULES.contains(&specifier),
    }
}
