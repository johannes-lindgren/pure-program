//! Finds which import an expression comes from, and the JavaScript behind it.
//!
//! TypeScript only reads the declarations of a package. Those that are installed
//! need an effect file. But for a linked package of the repository, this creates a
//! second program that reads the JavaScript.

use pure_typescript::{File, Memory, Node, Program, Symbol, SyntaxKind as K, import_mode};

use crate::context::Context;
use crate::load::Loader;
use crate::paths::{folder_of, installed_at};
use crate::syntax::without_alias;

/// What an expression refers to in a package: `["sortBy"]`, or `["default", "sortBy"]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub specifier: String,
    pub from_file: String,
    /// Whether it is `import` or `require`, which can lead to different files.
    pub mode: u32,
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

/// Whether a file name ends in `.js`, `.cjs` or `.mjs`.
pub fn is_script_name(file_name: &str) -> bool {
    [".js", ".cjs", ".mjs"]
        .iter()
        .any(|extension| file_name.ends_with(extension))
}

impl<'a> Context<'a> {
    fn load(self, file_name: &str) -> Option<Library<'a>> {
        let shared = self.shared;
        shared.libraries.libraries.get(file_name.to_owned(), || {
            if installed_at(file_name).is_some() {
                return None;
            }
            let files = [file_name.to_owned()];
            let loader = Loader::of_linked(
                shared.store,
                &shared.session,
                &shared.effect_files.scripts,
                &shared.library_options,
            );
            let loaded = loader
                .load(&files)
                .unwrap_or_else(|error| panic!("{error}"));
            let module = loaded.modules.first().copied().flatten()?;
            Some(Library {
                program: loaded.program,
                module,
            })
        })
    }

    /// Whether an import in a file leads to a package. The program knows that of all that it could read.
    pub fn leads_to_library(self, specifier: Node<'a>) -> bool {
        match self.program.resolved_module(specifier) {
            Some(found) => found.is_external_library_import,
            None => self.is_library(specifier.text(), &specifier.file.file_name),
        }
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
        // Most names are from the same file. Finding that out is faster than remembering it.
        if !self.starts_with_alias(expression) {
            return None;
        }
        self.shared
            .libraries
            .references
            .get(expression, || self.find_reference(expression))
    }

    /// Whether an expression is an import or another alias, or something inside of one.
    fn starts_with_alias(self, expression: Node<'a>) -> bool {
        let mut first = expression;
        while first.is(K::PropertyAccessExpression) {
            first = first.expression();
        }
        first.is(K::Identifier)
            && self
                .symbol_before_alias(first)
                .is_some_and(|symbol| symbol.is_alias())
    }

    fn symbol_before_alias(self, name: Node<'a>) -> Option<Symbol<'a>> {
        let outer = name.outer();
        if outer.is(K::ShorthandPropertyAssignment) {
            self.program.shorthand_value_symbol(outer)
        } else {
            self.symbol_at(name)
        }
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
        let mut symbol = self.symbol_before_alias(expression);
        // The name can pass through other files of the project: `export { x } from "library"`.
        // In JavaScript, it can lead back to itself: `module.exports = f; module.exports.default = f`.
        let mut seen = vec![];
        while let Some(alias) = symbol.filter(|symbol| symbol.is_alias() && !seen.contains(symbol))
        {
            seen.push(alias);
            let declaration = alias.declarations().first().copied();
            if let Some((specifier, path)) = declaration.and_then(imported_by) {
                let from_file = &declaration?.file.file_name;
                if self.leads_to_library(specifier) {
                    return Some(Reference {
                        specifier: specifier.text().to_owned(),
                        from_file: from_file.clone(),
                        mode: import_mode(specifier),
                        path,
                    });
                }
            }
            symbol = alias.nearest_aliased();
        }
        None
    }

    /// The JavaScript that an import leads to.
    pub fn script_of(self, specifier: &str, from_file: &str, mode: u32) -> Option<String> {
        let scripts = &self.shared.effect_files.scripts;
        let found = scripts.resolve(specifier, from_file, Some(mode))?;
        Some(found.resolved_file_name)
    }

    /// The JavaScript that runs when a file of the project imports a package.
    pub fn library_module(self, specifier: Node<'a>) -> Option<(&'a Program<'a>, &'a File)> {
        let from_file = &specifier.file.file_name;
        let file_name = self
            .script_of(specifier.text(), from_file, import_mode(specifier))
            .filter(|name| is_script_name(name))?;
        let program = self.load(&file_name)?.program;
        Some((program, program.file(&file_name)?))
    }

    /// The same for a file that imports these modules by their names.
    pub fn exported_value(
        self,
        expression: Node<'a>,
        modules: &[(String, Symbol<'a>)],
    ) -> Option<Symbol<'a>> {
        if expression.is(K::PropertyAccessExpression) {
            let object = self.exported_value(expression.expression(), modules)?;
            let name = expression.name()?.text();
            return without_alias(object).r#type().property(name);
        }
        let import = self
            .symbol_at(expression)?
            .declarations()
            .first()
            .copied()?;
        let (specifier, path) = imported_by(import)?;
        let (_, module) = modules.iter().find(|(name, _)| name == specifier.text())?;
        member_at(*module, &path)
    }

    /// The value that an import refers to, in a program that has the files of all imports itself.
    pub fn imported_value(self, expression: Node<'a>) -> Option<Symbol<'a>> {
        let reference = self.reference_to(expression)?;
        let file_name =
            self.script_of(&reference.specifier, &reference.from_file, reference.mode)?;
        let file = self.program.file(&file_name)?;
        member_at(self.symbol_at(file.root())?, &reference.path)
    }

    /// The value in the package's JavaScript that an import refers to.
    pub fn library_value(self, reference: &Reference) -> Option<(&'a Program<'a>, Symbol<'a>)> {
        let file_name = self
            .script_of(&reference.specifier, &reference.from_file, reference.mode)
            .filter(|name| is_script_name(name))?;
        let library = self.load(&file_name)?;
        let symbol = member_at(library.module, &reference.path)?;
        Some((library.program, symbol))
    }
}

/// The import that a declaration is in, and the name that it takes from there.
fn imported_by(declaration: Node<'_>) -> Option<(Node<'_>, Vec<String>)> {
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
    let specifier = specifier.filter(|specifier| specifier.is(K::StringLiteral))?;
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
