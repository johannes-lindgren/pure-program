//! Finds which import an expression comes from, and the JavaScript behind it.
//!
//! TypeScript only reads the declarations of a package. Those that are installed
//! need an effect file. But for a linked package of the repository, this creates a
//! second program that reads the JavaScript.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use pure_typescript::{
    File, Memory, Node, Program, Resolution, ResolutionResult, Session, Store, Symbol,
    SyntaxKind as K, System, import_mode,
};
use serde_json::Value;

use crate::context::Context;
use crate::paths::{folder_of, installed_at};
use crate::resolve::{ScriptResolver, is_empty_module};
use crate::syntax::without_alias;

/// What an expression refers to in a package: `["sortBy"]`, or `["default", "sortBy"]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub specifier: String,
    pub from_file: String,
    pub path: Vec<String>,
}

/// A program that reads the JavaScript of a package instead of its declarations.
#[derive(Clone, Copy)]
pub struct Library<'a> {
    pub program: &'a Program<'a>,
    /// What its first file exports.
    module: Symbol<'a>,
}

#[derive(Default)]
pub struct LibraryMemory<'a> {
    libraries: Memory<String, Option<Library<'a>>>,
    is_library: Memory<(String, String), bool>,
    references: Memory<Node<'a>, Option<Reference>>,
}

/// What some browsers have, but TypeScript does not know.
const MORE_OF_BROWSER: &str = "
interface NavigatorUABrandVersion { readonly brand: string; readonly version: string }
interface NavigatorUAData { readonly brands: readonly NavigatorUABrandVersion[]; readonly mobile: boolean; readonly platform: string }
interface Navigator { readonly userAgentData?: NavigatorUAData }
";

/// Whether a file name ends in `.js`, `.cjs` or `.mjs`.
pub fn is_script_name(file_name: &str) -> bool {
    [".js", ".cjs", ".mjs"]
        .iter()
        .any(|extension| file_name.ends_with(extension))
}

/// Finds where all imports lead, starting with some files. Those to installed packages lead nowhere.
fn resolutions_from<'a>(
    store: &'a Store<'a>,
    session: &Session,
    scripts: &ScriptResolver,
    texts: &mut BTreeMap<String, String>,
) -> Result<Vec<Resolution>, String> {
    let mut queue: Vec<String> = texts.keys().cloned().collect();
    let mut found = IndexMap::<(String, String), IndexMap<u32, Option<String>>>::new();
    let mut position = 0;
    while let Some(name) = queue.get(position).cloned() {
        position += 1;
        let own = texts.get(&name).cloned();
        if name.ends_with(".json") && own.is_none() {
            continue;
        }
        let Some(text) = own.or_else(|| System::read_file(&name)) else {
            continue;
        };
        let file = session.parse(store, &name, &text, None)?;
        for specifier in file.imports() {
            let mode = import_mode(specifier);
            let to = scripts
                .resolve(specifier.text(), &name, Some(mode))
                .map(|module| module.resolved_file_name)
                .filter(|to| installed_at(to).is_none());
            if let Some(to) = to.as_ref().filter(|to| !queue.contains(to)) {
                if is_empty_module(to) {
                    texts.insert(to.clone(), "module.exports = {};".to_owned());
                }
                queue.push(to.clone());
            }
            let place = (folder_of(&name).to_owned(), specifier.text().to_owned());
            found.entry(place).or_default().insert(mode, to);
        }
    }
    let resolutions = found.into_iter().flat_map(|((folder, name), modes)| {
        let entry = move |mode: Option<u32>, to: Option<String>| Resolution {
            module_name: name.clone(),
            containing_directory: folder.clone(),
            resolution_mode: mode,
            result: ResolutionResult {
                resolved_file_name: to,
            },
        };
        // TypeScript only gets a mode where that matters.
        let is_same = modes.values().all(|to| Some(to) == modes.values().next());
        let modes: Vec<_> = modes.into_iter().collect();
        let count = if is_same { 1 } else { modes.len() };
        modes
            .into_iter()
            .take(count)
            .map(move |(mode, to)| entry((!is_same).then_some(mode), to))
    });
    Ok(resolutions.collect())
}

/// Reads the JavaScript of a package, starting with this file.
fn load<'a>(
    store: &'a Store<'a>,
    session: &Session,
    scripts: &ScriptResolver,
    options: &Value,
    file_name: &str,
) -> Result<Option<Library<'a>>, String> {
    let entry = format!("{file_name}.entry.js");
    let browser = format!("{file_name}.browser.d.ts");
    // TypeScript gives access to a CommonJS module only through an import.
    let import = format!("import * as module0 from {};\n", Value::from(file_name));
    let mut texts = BTreeMap::from([
        (entry.clone(), import),
        (browser.clone(), MORE_OF_BROWSER.to_owned()),
    ]);
    let resolutions = resolutions_from(store, session, scripts, &mut texts)?;
    let roots = [entry.clone(), browser];
    let program = Program::of_files(store, session, &roots, options, &resolutions, texts)?;
    let module = program
        .file(&entry)
        .and_then(|file| file.root().statements().first()?.module_specifier())
        .and_then(|specifier| program.symbol_at(specifier));
    Ok(module.map(|module| Library { program, module }))
}

impl<'a> Context<'a> {
    fn load(self, file_name: &str) -> Option<Library<'a>> {
        let shared = self.shared;
        shared.libraries.libraries.get(file_name.to_owned(), || {
            if installed_at(file_name).is_some() {
                return None;
            }
            load(
                shared.store,
                &shared.session,
                &shared.effect_files.scripts,
                &shared.library_options,
                file_name,
            )
            .unwrap_or_else(|error| panic!("{error}"))
        })
    }

    /// Whether an import leads to a package.
    pub fn is_library(self, specifier: &str, from_file: &str) -> bool {
        let folder = folder_of(from_file);
        let key = (folder.to_owned(), specifier.to_owned());
        self.shared.libraries.is_library.get(key, || {
            self.shared
                .resolver
                .resolve(specifier, folder, None)
                .is_some_and(|found| found.is_external_library_import)
        })
    }

    /// Finds out which import an expression comes from. It can be in a file of the project or of a package.
    pub fn reference_to(self, expression: Node<'a>) -> Option<Reference> {
        self.shared
            .libraries
            .references
            .get(expression, || self.find_reference(expression))
    }

    fn find_reference(self, expression: Node<'a>) -> Option<Reference> {
        if expression.is(K::PropertyAccessExpression) {
            let mut object = self.find_reference(expression.expression())?;
            object.path.push(expression.name()?.text().to_owned());
            return Some(object);
        }
        if !expression.is(K::Identifier) {
            return None;
        }
        let outer = expression.outer();
        let mut symbol = if outer.is(K::ShorthandPropertyAssignment) {
            self.program.shorthand_value_symbol(outer)
        } else {
            self.symbol_at(expression)
        };
        // The name can pass through other files of the project: `export { x } from "library"`.
        // In JavaScript, it can lead back to itself: `module.exports = f; module.exports.default = f`.
        let mut seen = vec![];
        while let Some(alias) = symbol.filter(|symbol| symbol.is_alias() && !seen.contains(symbol))
        {
            seen.push(alias);
            let declaration = alias.declarations().first().copied();
            if let Some((specifier, path)) = declaration.and_then(imported_by) {
                let from_file = &declaration?.file.file_name;
                if self.is_library(specifier, from_file) {
                    return Some(Reference {
                        specifier: specifier.to_owned(),
                        from_file: from_file.clone(),
                        path,
                    });
                }
            }
            symbol = alias.nearest_aliased();
        }
        None
    }

    /// The JavaScript that an import leads to.
    pub fn script_of(self, specifier: &str, from_file: &str) -> Option<String> {
        let scripts = &self.shared.effect_files.scripts;
        let found = scripts.resolve(specifier, from_file, None)?;
        Some(found.resolved_file_name)
    }

    /// The JavaScript that runs when a file of the project imports a package.
    pub fn library_module(
        self,
        specifier: &str,
        from_file: &str,
    ) -> Option<(&'a Program<'a>, &'a File)> {
        let file_name = self
            .script_of(specifier, from_file)
            .filter(|name| is_script_name(name))?;
        let program = self.load(&file_name)?.program;
        Some((program, program.file(&file_name)?))
    }

    /// The value in the package's JavaScript that an import refers to.
    pub fn library_value(self, reference: &Reference) -> Option<(&'a Program<'a>, Symbol<'a>)> {
        let file_name = self
            .script_of(&reference.specifier, &reference.from_file)
            .filter(|name| is_script_name(name))?;
        let library = self.load(&file_name)?;
        let symbol = member_at(library.module, &reference.path)?;
        Some((library.program, symbol))
    }
}

/// The import that a declaration is in, and the name that it takes from there.
fn imported_by(declaration: Node<'_>) -> Option<(&str, Vec<String>)> {
    let statement = declaration.ancestors().find(|node| {
        matches!(
            node.kind(),
            K::ImportDeclaration | K::ExportDeclaration | K::ImportEqualsDeclaration
        )
    })?;
    let specifier = if statement.is(K::ImportEqualsDeclaration) {
        let reference = statement.module_reference();
        reference
            .is(K::ExternalModuleReference)
            .then(|| reference.expression())
    } else {
        statement.module_specifier()
    };
    let specifier = specifier
        .filter(|specifier| specifier.is(K::StringLiteral))?
        .text();
    let path = match declaration.kind() {
        K::ImportClause => vec!["default".to_owned()],
        K::ImportSpecifier | K::ExportSpecifier => {
            let name = declaration.property_name().or(declaration.name())?;
            vec![name.text().to_owned()]
        }
        // `import * as x` and `import x = require()`.
        _ => vec![],
    };
    Some((specifier, path))
}

fn member_at<'a>(module: Symbol<'a>, path: &[String]) -> Option<Symbol<'a>> {
    let Some((first, rest)) = path.split_first() else {
        return Some(module);
    };
    let exported = module
        .module_exports()
        .iter()
        .copied()
        .find(|symbol| symbol.name() == first)
        .or_else(|| {
            // For CommonJS, the default import is what `module.exports` is set to.
            (first == "default")
                .then(|| module.exports().get("export=").copied())
                .flatten()
        })
        .map(without_alias);
    rest.iter().fold(exported, |symbol, name| {
        without_alias(symbol?).r#type().property(name)
    })
}
