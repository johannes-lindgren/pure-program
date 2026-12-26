//! What the declarations of the libraries that a project uses say, although it is not true.

use std::sync::Arc;

use indexmap::IndexMap;
use pure_analysis::{
    CodePlace, Import, Location, Mismatch, ScriptResolver, folder_of, installed_at, options_for,
    relative,
};
use pure_typescript::{Node, Program, Session, SyntaxKind as K};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::cache::{Cache, DeclaredImport, NotCompared};
use crate::rule::{Details, Related};

/// The same for all threads.
#[derive(Default)]
pub struct Declarations {
    /// By the file, line and column of what is declared.
    mistakes: FxHashMap<(String, usize, usize), Arc<Mistake>>,
    /// The names that code can use to get to one of them.
    names: FxHashSet<String>,
    /// Import paths that were not compared because of `--frozen`.
    missing: FxHashSet<String>,
}

pub struct Mistake {
    /// In the order in which they were found, to report each once in a file.
    pub index: usize,
    pub message: String,
    pub details: Details,
}

/// Whether an import only gives types, so that nothing of it is there at run time.
fn is_only_type(specifier: Node) -> bool {
    let outer = specifier.outer();
    outer.is(K::LiteralType)
        || outer.is(K::ImportType)
        || (outer.is(K::ExportDeclaration) && outer.is_type_only())
        || (outer.is(K::ImportDeclaration)
            && outer
                .import_clause()
                .is_some_and(|clause| clause.is_type_only()))
}

/// A place, from the folder of the package.
fn short(place: &CodePlace) -> String {
    let CodePlace {
        file, line, column, ..
    } = place;
    let folder = installed_at(file).unwrap_or("/");
    let name = folder
        .rsplit_once("/node_modules/")
        .map_or("", |(_, name)| name);
    format!("{name}/{}:{line}:{column}", relative(folder, file))
}

fn related(place: &CodePlace, message: &str) -> Related {
    Related {
        place: Location {
            file_name: place.file.clone(),
            line: place.line,
            column: place.column,
            end_line: place.line,
            end_column: place.end_column,
        },
        message: message.to_owned(),
    }
}

impl Mistake {
    fn new(index: usize, mismatch: &Mismatch, specifier: &str, build: &str) -> Self {
        let Mismatch {
            name,
            problem,
            declared,
            code,
        } = mismatch;
        let text = format!("The declarations of {specifier} are wrong: `{name}` {problem}.");
        let places: Vec<_> = [declared, code].into_iter().flatten().map(short).collect();
        let declared = declared.as_ref();
        let code = code.as_ref();
        Self {
            index,
            message: format!("{text} {build} See {}.", places.join(" and ")),
            details: Details {
                label: None,
                text,
                related: declared
                    .map(|place| related(place, "The declaration is here."))
                    .into_iter()
                    .chain(code.map(|place| related(place, "The code is here.")))
                    .collect(),
                help: Some(build.to_owned()),
            },
        }
    }
}

fn words(name: &str) -> impl Iterator<Item = &str> {
    let is_part = |character: char| character.is_alphanumeric() || "_$".contains(character);
    name.split(move |character| !is_part(character))
        .filter(|word| !word.is_empty())
}

impl Declarations {
    /// Compares the libraries that these files import.
    pub fn of(
        program: &Program,
        session: &Session,
        cache: &Cache,
        files: &[String],
        at_once: usize,
    ) -> Self {
        let target = cache.target();
        let scripts = ScriptResolver::new(session, options_for(target), target.environments);
        let mut imports = IndexMap::new();
        for file in files.iter().filter_map(|name| program.file(name)) {
            for specifier in file.imports().filter(|&specifier| !is_only_type(specifier)) {
                let path = specifier.text();
                if path.starts_with('.') {
                    continue;
                }
                let Some(declared) = program.resolved_module(specifier) else {
                    continue;
                };
                let declared = declared.resolved_file_name;
                if installed_at(&declared).is_none() || !declared.ends_with("ts") {
                    continue;
                }
                let key = (path.to_owned(), declared);
                if imports.contains_key(&key) {
                    continue;
                }
                let script = scripts.resolve(path, &file.file_name, None);
                imports.insert(
                    key.clone(),
                    script.map(|script| DeclaredImport {
                        import: Import {
                            folder: folder_of(&file.file_name).to_owned(),
                            specifier: key.0,
                            script: script.resolved_file_name,
                        },
                        declared: key.1,
                    }),
                );
            }
        }
        let imports: Vec<_> = imports.into_values().flatten().collect();
        let build = format!(
            "This is about the {}build for the environment {}.",
            if target.production_only {
                "production "
            } else {
                ""
            },
            target.environments
        );
        let mut found = Self::default();
        let verdicts = cache.verdicts(&imports, at_once);
        for (each, verdict) in imports.iter().zip(verdicts) {
            let specifier = &each.import.specifier;
            let mismatches = match verdict {
                Ok(mismatches) => mismatches,
                Err(NotCompared::Frozen) => {
                    found.missing.insert(specifier.clone());
                    continue;
                }
                Err(NotCompared::Failed) => continue,
            };
            for mismatch in mismatches.iter() {
                let Some(CodePlace {
                    file, line, column, ..
                }) = &mismatch.declared
                else {
                    continue;
                };
                found.names.extend(words(&mismatch.name).map(str::to_owned));
                let index = found.mistakes.len();
                let key = (file.clone(), *line, *column);
                // The first is the outermost, and an import path can lead to the same declarations as another one.
                found
                    .mistakes
                    .entry(key)
                    .or_insert_with(|| Arc::new(Mistake::new(index, mismatch, specifier, &build)));
            }
        }
        found
    }

    pub fn is_empty(&self) -> bool {
        self.mistakes.is_empty()
    }

    pub fn is_missing(&self, specifier: &str) -> bool {
        self.missing.contains(specifier)
    }

    pub fn has_name(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// What is wrong about something that is declared here.
    pub fn mistake_at(&self, declaration: Node) -> Option<&Mistake> {
        let file = declaration.file;
        installed_at(&file.file_name)?;
        let (line, column) = file.line_and_column(declaration.start());
        let key = (file.file_name.clone(), line, column);
        self.mistakes.get(&key).map(Arc::as_ref)
    }
}
