//! Compares what the declarations of a package say with its JavaScript.
//!
//! TypeScript believes a `.d.ts` file. This reads the code too, and reports what cannot be true:
//! something that does not exist, or that is always another kind of value. What the code
//! does not tell is no mistake.

mod compare;
mod complete;
mod kinds;

use std::collections::{BTreeMap, BTreeSet};

use pure_typescript::{
    Node, Program, Session, Store, Symbol, SyntaxKind as K, System, symbol_flags, type_flags,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::effect_files::package_name_of;
use crate::exported::options_for;
use crate::library_source::is_script_name;
use crate::load::{ANY_TYPE, Loader};
use crate::paths::installed_at;
use crate::resolve::{ScriptResolver, Target};
use crate::syntax::without_alias;
use compare::Comparison;

/// A place in a file, on one line.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CodePlace {
    pub file: String,
    pub line: usize,
    pub column: usize,
    pub end_column: usize,
}

impl CodePlace {
    fn of(node: Node) -> Self {
        let (line, column) = node.file.line_and_column(node.start());
        let start = node.start() - (u32::try_from(column).unwrap_or(1) - 1);
        // What the loader wrote into this line is not in the file.
        let added = node.file.text.slice(start, node.start());
        let column = column - added.matches(ANY_TYPE).count() * ANY_TYPE.len();
        let text = node.file.text.slice(node.start(), node.end());
        let first_line = text.lines().next().unwrap_or_default().trim_end();
        let length = first_line.replace(ANY_TYPE, "").encode_utf16().count();
        Self {
            file: node.file.file_name.clone(),
            line,
            column,
            end_column: column + length,
        }
    }
}

/// Something that the declarations say and that is not true.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Mismatch {
    /// What it is about, such as `Store.open()`.
    pub name: String,
    pub problem: String,
    pub declared: Option<CodePlace>,
    /// Where the code shows it.
    pub code: Option<CodePlace>,
}

/// What was found about one import path.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Compared {
    /// None if there is nothing to compare, such as for a library without declarations.
    pub mismatches: Vec<Mismatch>,
    /// All files that were read, with their full paths. The answer is the same as long as these are.
    pub files: BTreeSet<String>,
}

/// An import path as code in `folder` uses it, and the JavaScript that it leads to.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Import {
    pub folder: String,
    pub specifier: String,
    pub script: String,
}

/// The options for reading declarations as a project with a bundler does.
fn declared_options(target: Target) -> Value {
    let mut options = json!({
        "target": "esnext",
        "module": "esnext",
        "moduleResolution": "bundler",
        "strict": true,
        "noEmit": true,
        "skipLibCheck": true,
        "types": [],
    });
    options["customConditions"] = options_for(target)["customConditions"].clone();
    options
}

/// What an import path gives, according to the declarations.
fn declared_module<'a>(
    store: &'a Store<'a>,
    session: &Session,
    import: &Import,
    target: Target,
) -> Result<Option<(&'a Program<'a>, Symbol<'a>)>, String> {
    let config = format!("{}/tsconfig.pure-program.json", import.folder);
    let entry = format!("{}/pure-program.entry.ts", import.folder);
    let content = json!({ "compilerOptions": declared_options(target), "files": [entry] });
    let specifier = Value::from(import.specifier.as_str());
    let texts = BTreeMap::from([
        (config.clone(), content.to_string()),
        (
            entry.clone(),
            format!("import * as module from {specifier};\nexport {{ module }};\n"),
        ),
    ]);
    let program = Program::open(store, session, &config, texts)?;
    let file = program.file(&entry).ok_or("the entry was not read")?;
    let specifier = file.imports().next().ok_or("the import was not read")?;
    let is_declared = program
        .resolved_module(specifier)
        .is_some_and(|found| !is_script_name(&found.resolved_file_name));
    let module = program.symbol_at(specifier).filter(|_| is_declared);
    Ok(module.map(|module| (program, module)))
}

/// Compares the declarations of an installed package with its code.
pub fn compare_declarations(
    session: &Session,
    import: &Import,
    target: Target,
) -> Result<Compared, String> {
    let mut compared = Compared::default();
    if !is_script_name(&import.script) {
        return Ok(compared);
    }
    let mut read = |program: &Program| {
        let names = program.own_file_names().map(str::to_owned);
        // Without those that only the loader made.
        let names = names.filter(|name| installed_at(name).is_some() && System::file_exists(name));
        compared.files.extend(names);
    };
    let declared_store = Store::default();
    let Some((declared_program, declared)) =
        declared_module(&declared_store, session, import, target)?
    else {
        return Ok(compared);
    };
    read(declared_program);

    let store = Store::default();
    let options = options_for(target);
    let scripts = ScriptResolver::new(session, options.clone(), target.environments);
    let loader = Loader::of_installed(&store, session, &scripts, &options, target.production_only)
        .without_unchecked_types();
    let loaded = loader.load(std::slice::from_ref(&import.script))?;
    read(loaded.program);
    let Some(code) = loaded.modules.first().copied().flatten() else {
        return Ok(compared);
    };
    let file = code.declarations().first().map(|node| node.file.root());
    if file.is_some_and(|file| file.statements().iter().any(always_throws)) {
        return Ok(compared);
    }
    let package = package_name_of(&import.specifier).unwrap_or(&import.specifier);
    let mut comparison = Comparison::new(loaded.program, package.to_owned());
    comparison.compare_modules(code, declared);
    compared.mismatches = comparison.finish();
    Ok(compared)
}

/// Whether a statement of a file throws an error, also in a function around the whole file.
fn always_throws(statement: Node) -> bool {
    if statement.is(K::ThrowStatement) {
        return true;
    }
    if !statement.is(K::ExpressionStatement) {
        return false;
    }
    let mut callee = statement.expression();
    if !callee.is(K::CallExpression) {
        return false;
    }
    callee = callee.expression();
    while callee.is(K::ParenthesizedExpression) {
        callee = callee.expression();
    }
    callee.kind().is_function_like()
        && callee
            .body()
            .filter(|body| body.is(K::Block))
            .is_some_and(|body| {
                let mut statements = body.statements().iter();
                statements.any(|statement| statement.is(K::ThrowStatement))
            })
}

/// Whether code can use something while it runs. A `const enum` does not have to exist, and a `unique symbol` is often only
/// there to mark a type.
fn is_value(symbol: Symbol) -> bool {
    if symbol.has_flags(symbol_flags::VALUE_MODULE) {
        let others = symbol_flags::VALUE & !symbol_flags::VALUE_MODULE;
        // A namespace can have only types.
        return symbol.has_flags(others)
            || symbol
                .module_exports()
                .iter()
                .any(|&each| each != symbol && is_value(without_alias(each)));
    }
    symbol.has_flags(symbol_flags::VALUE & !symbol_flags::CONST_ENUM)
        && !symbol.r#type().has_flags(type_flags::UNIQUE_ES_SYMBOL)
}
