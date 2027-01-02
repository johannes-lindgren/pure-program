//! Finds what an import leads to in `effects` of the config.
//!
//! What a person wrote there goes before what `pure-program generate` made. The latter
//! has to fit the code that is installed, whatever its version is. A package can also name files of its
//! own in `exports`, as it does for its types. It does not matter where the package is installed.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexSet;
use pure_core::{Effect, Outside};
use pure_typescript::{Memory, ResolvedModule, Resolver, Session, System};
use serde_json::{Map, Value, json};

use crate::digest::{Digests, package_folder_of};
use crate::effect_mistakes::parse_library_effects;
use crate::effects::{
    Completed, DeclaredEffect, EffectMemory, FORMAT, FunctionEffects, ImportEffects,
    LibraryEffects, Place, ReadFiles, Reason, Reviewed, Same, is_action, is_allowed,
};
use crate::explain::meaning_of;
use crate::library_source::{Reference, is_script_name};
use crate::paths::{folder_of, installed_at, join, relative};
use crate::resolve::{ScriptResolver, Target, package_id_of};
use crate::trust::{Declared, Libraries, Settings, Source, Versions, read_library_file};

/// The name of the package in an import such as `@scope/name/part`.
pub fn package_name_of(specifier: &str) -> Option<&str> {
    let is_path = |name: &str| name.starts_with(['/', '.']) || name.is_empty();
    let name = match specifier
        .strip_prefix('@')
        .and_then(|rest| rest.split_once('/'))
    {
        Some((scope, name)) if !scope.is_empty() && !is_path(name) => {
            let start = scope.len() + 2;
            let length = name.find('/').unwrap_or(name.len());
            &specifier[..start + length]
        }
        _ => specifier.split('/').next().unwrap_or_default(),
    };
    (!is_path(name)).then_some(name)
}

/// Whether a file belongs to the repository itself, and was not installed.
pub fn is_in_repo(file_name: &str, root: &str) -> bool {
    installed_at(file_name).is_none()
        && file_name.starts_with(&format!(
            "{}/",
            System::real_path(root).trim_end_matches('/')
        ))
}

/// Why it is not known what a function or an import does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What goes after "which".
    pub text: String,
    /// If nothing is known about anything from an import path, which one command can solve for all code that uses it.
    pub missing: Option<Missing>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The import path.
    pub library: String,
    /// What is wrong and what to do, in whole sentences.
    pub message: String,
}

impl From<String> for Problem {
    fn from(text: String) -> Self {
        Self {
            text,
            missing: None,
        }
    }
}

/// `what` goes after "which", and `todo` is what solves it.
fn missing(library: &str, what: &str, todo: &str, message: Option<String>) -> Problem {
    let message = message
        .unwrap_or_else(|| format!("The effect file of `{library}` is out of date: it {what}."));
    let (first, rest) = todo.split_at(1);
    Problem {
        text: format!("{what}: {todo}"),
        missing: Some(Missing {
            library: library.to_owned(),
            message: format!("{message} {}{rest}.", first.to_uppercase()),
        }),
    }
}

/// An entry that a person wrote. One for other code makes the function unknown.
#[derive(Clone, Debug)]
pub struct Written<Entry> {
    pub entry: Entry,
    /// What it was reviewed for, compared with what is installed, if that is something else.
    pub outdated: Option<String>,
    /// What it does not say, if that is not known either.
    pub missing: Rc<[String]>,
    /// The import path for which `pure-program generate` can find that.
    pub to_generate: Option<String>,
}

impl<Entry> Written<Entry> {
    fn of(entry: Entry) -> Self {
        Self {
            entry,
            outdated: None,
            missing: [].into(),
            to_generate: None,
        }
    }
}

/// What a declaration that was made has for an import.
#[derive(Clone)]
enum Found {
    Described {
        library: Rc<LibraryEffects>,
        /// What goes after "because" if the package names a file of its own that does not fit.
        unused: Option<String>,
    },
    Problem {
        problem: Problem,
        /// Whether the package names a file of its own that does not fit, so that its code must not count either.
        is_unusable: bool,
    },
}

impl Found {
    fn described(library: Rc<LibraryEffects>) -> Self {
        Self::Described {
            library,
            unused: None,
        }
    }
}

/// The file that a package names in its `exports`.
#[derive(Clone)]
struct Shipped {
    file: String,
    library: Rc<LibraryEffects>,
}

/// Why such a file does not count.
#[derive(Clone)]
struct Unfit {
    /// What goes after "which".
    what: String,
    /// The same as a sentence, if the file is not out of date.
    message: Option<String>,
    /// Whether the source of the package is there and changed, so that its code is not what it will be.
    is_source: bool,
}

/// Where the effects of a library come from.
pub struct Known {
    pub effects: Rc<LibraryEffects>,
    pub version: String,
    /// What was read of the library itself. If it has a file of its own, that is the only one.
    pub files: Option<ReadFiles>,
}

/// An effect of the code of a library that its own file leaves out.
#[derive(Clone, Debug, PartialEq)]
pub struct LeftOut {
    pub effect: DeclaredEffect,
    /// For an import, where that happens.
    pub reason: Option<Reason>,
}

/// Why something wants to know what the code of a library does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Purpose {
    /// Nothing else says it.
    Describe,
    /// The package names a file for that, but it does not fit.
    Replace,
    /// The package is built in the repository, and names no file.
    Own,
    /// To find out whether the file of the package is right.
    Compare,
}

/// Whether a path fits a key, where `*` stands for any text.
pub fn fits(key: &str, specifier: &str) -> bool {
    let mut parts = key.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = specifier.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<_> = parts.collect();
    let Some(last) = parts.pop() else {
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(index) => rest = &rest[index + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

fn without_node(specifier: &str) -> &str {
    specifier.strip_prefix("node:").unwrap_or(specifier)
}

/// The declarations in the settings.
struct Declarations {
    /// With the ones that count most first.
    layers: Vec<Libraries>,
    listed: Memory<String, Rc<[Versions]>>,
    /// The files of the project and of packages, with whether there is something about them.
    has: Memory<String, bool>,
    /// What is in files of their own, by path, or what is wrong with those.
    read: Memory<String, Result<Rc<LibraryEffects>, String>>,
}

impl Declarations {
    fn is_empty(&self) -> bool {
        self.layers.iter().all(|layer| layer.0.is_empty())
    }

    fn find<'l>(
        &'l self,
        keys_in: impl Fn(&'l Libraries) -> Vec<&'l Option<Declared>>,
    ) -> impl Iterator<Item = Result<Versions, String>> {
        let found = self.layers.iter().flat_map(keys_in);
        found
            .map_while(Option::as_ref)
            .map(|declared| self.read(declared))
    }

    fn read(&self, declared: &Declared) -> Result<Versions, String> {
        let sources = match declared {
            Declared::Here(versions) => return Ok(versions.clone()),
            Declared::InFiles(sources) => sources,
        };
        let versions = sources.iter().map(|source| match source {
            Source::Here(library) => Ok(library.clone()),
            Source::File(file) => {
                let read = || read_library_file(file).map(Rc::new);
                self.read.get(file.clone(), read)
            }
        });
        versions.collect()
    }

    /// Those for an import path. One that has a mistake is left out, and [`Self::mistake_in`] tells about it.
    fn of(&self, specifier: &str) -> Rc<[Versions]> {
        self.listed.get(specifier.to_owned(), || {
            self.all_of(specifier).filter_map(Result::ok).collect()
        })
    }

    fn mistake_in(&self, specifier: &str) -> Option<String> {
        self.all_of(specifier).find_map(Result::err)
    }

    fn all_of(&self, specifier: &str) -> impl Iterator<Item = Result<Versions, String>> {
        let name = without_node(specifier);
        self.find(move |layer| {
            let exact = layer
                .0
                .iter()
                .rev()
                .find(|(key, _)| without_node(key) == name && !name.contains('*'));
            let patterns = layer
                .0
                .iter()
                .rev()
                .filter(|(key, _)| key.contains('*') && fits(key, specifier));
            exact
                .into_iter()
                .chain(patterns)
                .map(|(_, library)| library)
                .collect()
        })
    }

    /// Those for a file of the project.
    fn of_file(&self, file_name: &str) -> Rc<[Versions]> {
        self.find(|layer| layer.0.get(file_name).into_iter().collect())
            .filter_map(Result::ok)
            .collect()
    }

    /// Whether there are any for a file or its package.
    fn has(&self, file_name: &str, package_name: Option<&str>) -> bool {
        self.has.get(file_name.to_owned(), || {
            !self.of_file(file_name).is_empty()
                || package_name.is_some_and(|package_name| {
                    !self.of(package_name).is_empty() || !self.paths_of(package_name).is_empty()
                })
        })
    }

    /// The other import paths of a package that have one.
    fn paths_of(&self, package_name: &str) -> IndexSet<String> {
        let start = format!("{package_name}/");
        self.layers
            .iter()
            .flat_map(|layer| layer.0.keys())
            .filter(|key| !key.contains('*') && key.starts_with(&start))
            .cloned()
            .collect()
    }
}

/// Works out the effects of a library for which no file fits.
pub trait Generator: Send + Sync {
    /// `library` is the JavaScript that the import leads to. If there are no effects, this tells why.
    fn effects_of(
        &self,
        files: &EffectFiles,
        specifier: &str,
        library: &ResolvedModule,
        purpose: Purpose,
    ) -> Result<LibraryEffects, NotGenerated>;
}

/// Why there are no effects, as text to go after "which", and what solves that if it is not to run `generate`.
pub struct NotGenerated {
    pub reason: Option<String>,
    pub todo: Option<String>,
}

pub struct EffectFiles {
    root: String,
    target: Target,
    declarations: Declarations,
    /// Finds the JavaScript of packages.
    pub scripts: ScriptResolver,
    /// The same with the condition `effects`.
    with_effects: ScriptResolver,
    digests: Digests,
    /// Without it, a library that has no file is an error.
    generator: Option<Arc<dyn Generator>>,
    /// Finds what TypeScript reads for an import, which is together with the generator.
    main: Option<Resolver>,
    found: Memory<(String, String), Option<Found>>,
    /// What packages say about themselves. `None` if they name no file.
    shipped: Memory<(String, String), Option<Result<Shipped, Unfit>>>,
    /// The code of packages that do, to compare it.
    compared: Memory<(String, String), Option<Rc<LibraryEffects>>>,
    /// What [`changes`](EffectFiles::changes) says about declarations in the settings.
    changed: Memory<(Same<LibraryEffects>, String), Option<String>>,
    unknown: Rc<FunctionEffects>,
    pub entries: EffectMemory,
}

impl EffectFiles {
    /// `options` are those for the JavaScript of packages.
    pub fn new(session: &Session, options: &Value, settings: &Settings, target: Target) -> Self {
        let mut with_effects = options.clone();
        with_effects["resolveJsonModule"] = true.into();
        if let Some(conditions) = with_effects["customConditions"].as_array_mut() {
            conditions.push("effects".into());
        }
        let scripts = ScriptResolver::new(session, options.clone(), target.platforms);
        Self {
            root: settings.root.clone(),
            target,
            declarations: Declarations {
                layers: settings.effects.iter().rev().cloned().collect(),
                listed: Memory::default(),
                has: Memory::default(),
                read: Memory::default(),
            },
            with_effects: scripts.with_options(with_effects),
            scripts,
            digests: Digests::default(),
            generator: None,
            main: None,
            found: Memory::default(),
            shipped: Memory::default(),
            compared: Memory::default(),
            changed: Memory::default(),
            unknown: Rc::new(FunctionEffects::unknown()),
            entries: EffectMemory::default(),
        }
    }

    /// The same, but with something that works out what is missing. `main` finds what TypeScript reads for an import.
    pub fn with_generator(self, generator: Option<Arc<dyn Generator>>, main: Resolver) -> Self {
        Self {
            generator,
            main: Some(main),
            ..self
        }
    }

    /// The JavaScript that an import leads to.
    pub fn find_library(&self, specifier: &str, from_file: &str) -> Option<ResolvedModule> {
        self.scripts.resolve(specifier, from_file, None)
    }

    /// The declarations that the settings have for an import path. `None` if its files have a mistake, which is reported where it is used.
    pub fn versions_in(&self, declared: &Declared) -> Option<Versions> {
        self.declarations.read(declared).ok()
    }

    /// The declaration for the code that is installed. If there is none, it is the one for
    /// that version, or the first.
    pub fn installed(
        &self,
        versions: &Versions,
        specifier: &str,
        from_file: &str,
    ) -> Rc<LibraryEffects> {
        let first = versions[0].clone();
        if versions.len() == 1 {
            return first;
        }
        let Some(library) = self.find_library(specifier, from_file) else {
            return first;
        };
        let fits = |one: &&Rc<LibraryEffects>| {
            one.is_made()
                && self.other_way(one).is_none()
                && self.changes_in(one, &library).is_none()
        };
        let installed = package_id_of(&library).version;
        let is_same = |one: &&Rc<LibraryEffects>| one.version.as_ref() == Some(&installed);
        let found = versions.iter().find(fits);
        found
            .or_else(|| versions.iter().find(is_same))
            .cloned()
            .unwrap_or(first)
    }

    /// The same as [`changes`](Self::changes), for a declaration in the settings.
    fn changes_in(&self, made: &Rc<LibraryEffects>, library: &ResolvedModule) -> Option<String> {
        let key = (Same(made.clone()), library.resolved_file_name.clone());
        self.changed.get(key, || self.changes(made, library))
    }

    /// Why an entry does not count, or nothing if it does. The outer `None` is for one that no person wrote.
    fn review(
        &self,
        library: &Rc<LibraryEffects>,
        reviewed: Option<&Reviewed>,
        specifier: &str,
        from_file: &str,
    ) -> Option<Option<String>> {
        let own;
        let reviewed = match reviewed {
            Some(reviewed) if *reviewed != Reviewed::Version(String::new()) => reviewed,
            _ if library.is_made() => return None,
            _ => {
                let version = library.version.as_deref().unwrap_or("*");
                own = Reviewed::Version(version.to_owned());
                &own
            }
        };
        if *reviewed == Reviewed::Version("*".to_owned()) {
            return Some(None);
        }
        let found = self.find_library(specifier, from_file);
        let installed = found
            .as_ref()
            .map(|found| package_id_of(found).version)
            .filter(|version| !version.is_empty())
            .unwrap_or("none".to_owned());
        let is_about_this = match reviewed {
            Reviewed::Version(version) => {
                *version == installed
                    || (library.is_made() && library.version.as_ref() == Some(version))
            }
            Reviewed::Code { digest, .. } => library.digest().as_ref() == Some(digest),
        };
        if !is_about_this && matches!(reviewed, Reviewed::Version(_)) {
            return Some(Some(format!("another version than {installed}")));
        }
        // Without the files that were read, there is only the version.
        let is_same_code = !library.is_made()
            || found.is_some_and(|found| self.changes_in(library, &found).is_none());
        let other = || format!("other code than that of {installed}, which is installed");
        Some((!is_about_this || !is_same_code).then(other))
    }

    /// What people wrote about a function, with what counts most first. The next one tells what that leaves out.
    fn written_function(
        &self,
        libraries: &[Versions],
        names: &[&str],
        specifier: &str,
        from_file: &str,
    ) -> Vec<Written<Rc<FunctionEffects>>> {
        let find = |versions: &Versions| {
            let library = &self.installed(versions, specifier, from_file);
            names.iter().chain(&["*"]).find_map(|name| {
                let entry = library.function(name)?;
                let outdated =
                    self.review(library, entry.reviewed.as_ref(), specifier, from_file)?;
                let entry = if outdated.is_some() {
                    self.unknown.clone()
                } else {
                    entry
                };
                Some(Written {
                    outdated,
                    ..Written::of(entry)
                })
            })
        };
        libraries.iter().filter_map(find).collect()
    }

    /// Why a declaration that was made does not fit what is installed. `None` if it does.
    pub fn staleness(&self, made: &LibraryEffects, library: &ResolvedModule) -> Option<String> {
        if let Some(other) = self.other_way(made) {
            return Some(other);
        }
        self.changes(made, library)
            .map(|change| format!("was described {change}"))
    }

    /// What is different from when a declaration was made, in the code of the library and of what it
    /// uses. Their versions do not matter, but tell people what changed.
    pub fn changes(&self, made: &LibraryEffects, library: &ResolvedModule) -> Option<String> {
        let (name, package) = (
            package_id_of(library).name,
            made.package.as_deref().unwrap_or_default(),
        );
        if name != package {
            return Some(format!("for `{package}` instead of `{name}`"));
        }
        self.changed_code(made, library, &name)
    }

    fn changed_code(
        &self,
        made: &LibraryEffects,
        library: &ResolvedModule,
        name: &str,
    ) -> Option<String> {
        let version_at = |path: &str| {
            let found = self.follow(library, path);
            found.map(|found| package_id_of(&found).version)
        };
        let or_none = |version: Option<String>| {
            let known = version.filter(|version| !version.is_empty());
            known.unwrap_or("none".to_owned())
        };
        for (path, version) in &made.dependencies {
            // If none of its files were read, only its version can tell that something changed.
            if made.files.contains_key(path) {
                continue;
            }
            let installed = version_at(path);
            if installed.as_ref() != Some(version) {
                let installed = or_none(installed);
                return Some(format!("with `{path}` {version} instead of {installed}"));
            }
        }
        for (path, files) in &made.files {
            let found = self.follow(library, path);
            let digest =
                found.and_then(|found| self.digests.of(&found.resolved_file_name, &files.names));
            if digest.as_ref() == Some(&files.digest) {
                continue;
            }
            let (name, version) = if path == "." {
                (name, made.version.as_ref())
            } else {
                (path.as_str(), made.dependencies.get(path))
            };
            let version = version.map_or("", String::as_str);
            return Some(match version_at(path) {
                None => format!("with `{name}` {version} instead of none"),
                Some(installed) if installed != version => format!(
                    "with the code of `{name}` {version}, which is not the same in {}",
                    or_none(Some(installed))
                ),
                Some(_) => {
                    format!("with other files of `{name}` than those that are installed")
                }
            });
        }
        None
    }

    /// What tells later whether these files are still the same, as JSON. They have full paths, by
    /// the import that leads to their package.
    pub fn digest(
        &self,
        library: &ResolvedModule,
        files: &BTreeMap<String, Vec<String>>,
    ) -> Result<Value, String> {
        let digest = |(path, file_names): (&String, &Vec<String>)| {
            let entry = self
                .follow(library, path)
                .ok_or_else(|| format!("`{path}` was not found"))?
                .resolved_file_name;
            let folder = package_folder_of(&entry);
            let names = file_names.iter().map(|name| relative(&folder, name));
            let mut names: Vec<_> = names.collect();
            names.sort();
            let digest = self.digests.of(&entry, &names).ok_or_else(|| {
                let own = package_id_of(library).name;
                let name = if path == "." { &own } else { path };
                format!("the files of `{name}` changed while they were read")
            })?;
            Ok((path.clone(), json!({ "digest": digest, "names": names })))
        };
        let all: Result<Map<_, _>, String> = files.iter().map(digest).collect();
        all.map(Value::Object)
    }

    /// Goes from a library to a package that it uses, such as `"other > package"`.
    fn follow(&self, library: &ResolvedModule, path: &str) -> Option<ResolvedModule> {
        if path == "." {
            return Some(library.clone());
        }
        path.split(" > ")
            .try_fold(library.clone(), |found, specifier| {
                self.find_library(specifier, &found.resolved_file_name)
            })
    }

    /// Why the way a declaration was made does not fit. `None` if it does.
    fn other_way(&self, made: &LibraryEffects) -> Option<String> {
        if made.format != Some(FORMAT) {
            return Some(OTHER_FORMAT.to_owned());
        }
        if made.production_only != Some(self.target.production_only) {
            let own = made
                .production_only
                .map_or("undefined".to_owned(), |own| own.to_string());
            return Some(format!("was described with `productionOnly: {own}`"));
        }
        if made.platform != Some(self.target.platforms) {
            let own = made
                .platform
                .map_or("undefined".to_owned(), |own| own.to_string());
            return Some(format!("was described for the platform {own}"));
        }
        None
    }

    fn find(&self, specifier: &str, from_file: &str) -> Option<Found> {
        package_name_of(specifier)?;
        let library = self.find_library(specifier, from_file);
        if let Some(library) = &library {
            // It can be code of the project, such as a path alias.
            if !library.is_external_library_import {
                return None;
            }
        }
        let shipped = library
            .as_ref()
            .and_then(|library| self.shipped(specifier, from_file, library));
        if shipped.is_none()
            && let Some(library) = &library
            && is_in_repo(&library.resolved_file_name, &self.root)
        {
            return self.find_built(specifier, from_file, library);
        }
        let problem = |problem| {
            Some(Found::Problem {
                problem,
                is_unusable: shipped.is_some(),
            })
        };
        if let Some(mistake) = self.declarations.mistake_in(specifier) {
            return Some(Found::Problem {
                problem: format!("has an effect file with a mistake: {mistake}").into(),
                is_unusable: true,
            });
        }
        let made = self.made_in_settings(specifier, from_file);
        let stale = made
            .as_ref()
            .zip(library.as_ref())
            .and_then(|(made, library)| self.staleness(made, library));
        if let Some(made) = made
            .as_ref()
            .filter(|_| library.is_some() && stale.is_none())
        {
            return Some(Found::described(made.clone()));
        }
        let mut command = format!("run `pure-program generate {specifier}`");
        let unfit = match &shipped {
            Some(Ok(shipped)) => return Some(Found::described(shipped.library.clone())),
            Some(Err(unfit)) => Some(unfit),
            None => None,
        };
        let build = || {
            let package = package_name_of(specifier).unwrap_or(specifier);
            let is_outdated = unfit.is_some_and(|unfit| unfit.message.is_none());
            format!(
                "build `{package}`{}",
                if is_outdated { " again" } else { " first" }
            )
        };
        if let Some(unfit) = unfit.filter(|unfit| unfit.is_source) {
            return problem(missing(specifier, &unfit.what, &build(), None));
        }
        if let Some((generator, library)) = self.generator.as_ref().zip(library.as_ref())
            && is_script_name(&library.resolved_file_name)
        {
            let purpose = if unfit.is_some() {
                Purpose::Replace
            } else {
                Purpose::Describe
            };
            match generator.effects_of(self, specifier, library, purpose) {
                Ok(made) => {
                    return Some(Found::Described {
                        library: Rc::new(made),
                        unused: unfit.map(|unfit| format!("it {}: {}", unfit.what, build())),
                    });
                }
                Err(NotGenerated { reason, todo }) => {
                    command = todo.unwrap_or(command);
                    if let Some(reason) = reason {
                        let what = format!("could not be described: {reason}");
                        let message = format!("`{specifier}` {what}.");
                        return problem(missing(specifier, &what, &command, Some(message)));
                    }
                }
            }
        }
        if let Some(unfit) = unfit {
            let todo = format!("{}, or {command}", build());
            return problem(missing(
                specifier,
                &unfit.what,
                &todo,
                unfit.message.clone(),
            ));
        }
        if made.is_none() {
            let version = library
                .as_ref()
                .map(|library| package_id_of(library).version)
                .filter(|version| !version.is_empty())
                .map(|version| format!(" {version}"))
                .unwrap_or_default();
            let message = format!("No effects are known for `{specifier}`{version}.");
            return problem(missing(
                specifier,
                "is not in `effects` of the config",
                &command,
                Some(message),
            ));
        }
        let Some(stale) = stale else {
            // Without the JavaScript, there is no telling which version this is.
            let what = "is in `effects` of the config, but its JavaScript cannot be found";
            let message = format!("`{specifier}` {what}.");
            return problem(missing(specifier, what, &command, Some(message)));
        };
        problem(missing(specifier, &stale, &command, None))
    }

    /// What a package of the repository does that names no file, if it is built. Nothing has to be
    /// done if that is not known: its code is then followed like that of the project, as its source always is.
    fn find_built(
        &self,
        specifier: &str,
        from_file: &str,
        library: &ResolvedModule,
    ) -> Option<Found> {
        let generator = self.generator.as_ref()?;
        let folder = folder_of(from_file);
        let read = self.main.as_ref()?.resolve(specifier, folder, None);
        // The types can lead to the source, which says more than what was built from it, and is newer.
        let is_source = read.is_some_and(|read| {
            let name = &read.resolved_file_name;
            !is_script_name(name) && !name.ends_with(".json") && !is_declaration_name(name)
        });
        if is_source || !is_script_name(&library.resolved_file_name) {
            return None;
        }
        let made = generator.effects_of(self, specifier, library, Purpose::Own);
        Some(Found::described(Rc::new(made.ok()?)))
    }

    /// The declaration in the settings that `pure-program generate` made, whether it fits or not.
    fn made_in_settings(&self, specifier: &str, from_file: &str) -> Option<Rc<LibraryEffects>> {
        let declared = self.declarations.of(specifier);
        declared
            .iter()
            .map(|versions| self.installed(versions, specifier, from_file))
            .find(|library| library.is_made())
    }

    /// The file that a package names in `exports`, or why it does not count. `None` if it names none.
    fn shipped(
        &self,
        specifier: &str,
        from_file: &str,
        library: &ResolvedModule,
    ) -> Option<Result<Shipped, Unfit>> {
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        self.shipped
            .get(key, || self.find_shipped(specifier, from_file, library))
    }

    fn find_shipped(
        &self,
        specifier: &str,
        from_file: &str,
        library: &ResolvedModule,
    ) -> Option<Result<Shipped, Unfit>> {
        let script = &library.resolved_file_name;
        if !is_script_name(script) {
            return None;
        }
        let file = self
            .with_effects
            .resolve(specifier, from_file, None)
            .map(|found| found.resolved_file_name)
            .filter(|file| file.ends_with(".json") && file != script);
        let other = |what: &str| Unfit {
            what: what.to_owned(),
            message: Some(format!("`{specifier}` {what}.")),
            is_source: false,
        };
        let Some(file) = file else {
            // Without the file, TypeScript goes on to the next condition.
            let package = read_json(&join(&package_folder_of(script), "package.json"));
            let is_named = package.is_ok_and(|package| has_key(&package["exports"], "effects"));
            return is_named.then(|| Err(other("has no effect file yet")));
        };
        let made = read_json(&file).and_then(|content| {
            // Another version can have fields that are not known here.
            if content["format"] != json!(FORMAT) {
                return Ok(Err(OTHER_FORMAT.to_owned()));
            }
            let mut all = json!({ "package": "", "version": "", "dependencies": {}, "files": {} });
            if let (Value::Object(all), Value::Object(own)) = (&mut all, content) {
                all.extend(own);
                // An editor uses it.
                all.shift_remove("$schema");
            }
            parse_library_effects(&all, &file).map(Ok)
        });
        let made = match made {
            Ok(Ok(made)) => made,
            Ok(Err(what)) => {
                return Some(Err(Unfit {
                    what,
                    message: None,
                    is_source: false,
                }));
            }
            Err(error) => {
                return Some(Err(other(&format!(
                    "has an effect file with a mistake: {error}"
                ))));
            }
        };
        Some(match self.outdated(&made, &file, library) {
            Some(unfit) => Err(unfit),
            None => Ok(Shipped {
                file,
                library: Rc::new(made),
            }),
        })
    }

    /// Why the file of a package does not fit. `None` if it does.
    fn outdated(
        &self,
        made: &LibraryEffects,
        effect_file: &str,
        library: &ResolvedModule,
    ) -> Option<Unfit> {
        let unfit = |what, is_source| Unfit {
            what,
            message: None,
            is_source,
        };
        if let Some(other) = self.other_way(made) {
            return Some(unfit(other, false));
        }
        let mut others = made.clone();
        let Some(own) = others.files.shift_remove(".") else {
            return Some(unfit(
                "does not say what it was made from".to_owned(),
                false,
            ));
        };
        // Packages on npm often leave out their source. Nobody can change it then either.
        let folder = package_folder_of(effect_file);
        let mut names = own.names.iter().filter(|name| !name.starts_with("../"));
        let has_source = names.any(|name| System::file_exists(&join(&folder, name)));
        if has_source && self.digests.of(effect_file, &own.names) != Some(own.digest) {
            return Some(unfit("was made from other source files".to_owned(), true));
        }
        self.changed_code(&others, library, "")
            .map(|change| unfit(format!("was described {change}"), false))
    }

    /// Whether a package names a file of its own that fits.
    pub fn is_shipped(&self, specifier: &str, from_file: &str, library: &ResolvedModule) -> bool {
        matches!(self.shipped(specifier, from_file, library), Some(Ok(_)))
    }

    /// The file of a package itself, if that is what counts for an import.
    fn shipped_for(&self, specifier: &str, from_file: &str) -> Option<(Shipped, ResolvedModule)> {
        package_name_of(specifier)?;
        let library = self.find_library(specifier, from_file)?;
        if !library.is_external_library_import {
            return None;
        }
        let shipped = self.shipped(specifier, from_file, &library)?.ok()?;
        let made = self.made_in_settings(specifier, from_file);
        let is_replaced = made.is_some_and(|made| self.staleness(&made, &library).is_none());
        (!is_replaced).then_some((shipped, library))
    }

    /// Whether what counts for an import is what the package says about itself.
    pub fn uses_shipped(&self, specifier: &str, from_file: &str) -> bool {
        self.shipped_for(specifier, from_file).is_some()
    }

    /// What the code of a package does, if its own file says what counts for an import. Together with that.
    fn compared(
        &self,
        specifier: &str,
        from_file: &str,
    ) -> Option<(Rc<LibraryEffects>, Rc<LibraryEffects>)> {
        let (shipped, library) = self.shipped_for(specifier, from_file)?;
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        let code = self.compared.get(key, || {
            let generator = self.generator.as_ref()?;
            let made = generator.effects_of(self, specifier, &library, Purpose::Compare);
            made.ok().map(Rc::new)
        })?;
        Some((shipped.library, code))
    }

    /// The effects of a function in the code of a package, or without a path of an import, that the
    /// file of the package leaves out.
    pub fn left_out(
        &self,
        specifier: &str,
        from_file: &str,
        path: Option<&[String]>,
    ) -> Vec<LeftOut> {
        let Some((shipped, code)) = self.compared(specifier, from_file) else {
            return vec![];
        };
        let Some(path) = path else {
            let (said, done) = (import_effects(&shipped), import_effects(&code));
            let reasons = code
                .import
                .as_ref()
                .map_or(&[][..], |import| &import.reasons);
            return besides(&said, done)
                .map(|effect| LeftOut {
                    reason: reasons
                        .iter()
                        .find(|reason| reason.effect == effect)
                        .cloned(),
                    effect: DeclaredEffect::Named(effect),
                })
                .collect();
        };
        let entries = self
            .entry_in(&shipped, path)
            .zip(self.entry_in(&code, path));
        let Some((said, done)) = entries else {
            return vec![];
        };
        let names = said.names();
        let changes = done.effects().iter().filter(|effect| {
            matches!(effect, DeclaredEffect::Mutates(_))
                && !names.contains(&Effect::Unknown)
                && !said.effects().iter().any(|other| {
                    other == *effect || *other == DeclaredEffect::Mutates(Place::Every)
                })
        });
        besides(&names, done.names())
            .map(DeclaredEffect::Named)
            .chain(changes.cloned())
            .map(|effect| LeftOut {
                effect,
                reason: None,
            })
            .collect()
    }

    /// The effects of a library, if something needed them.
    pub fn known(&self, specifier: &str, from_file: &str) -> Option<Known> {
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        let Found::Described { library, .. } = self.found.known(&key)?? else {
            return None;
        };
        let installed = self.find_library(specifier, from_file)?;
        let version = package_id_of(&installed).version;
        let Some((shipped, _)) = self.shipped_for(specifier, from_file) else {
            return Some(Known {
                files: library.files.get(".").cloned(),
                effects: library,
                version,
            });
        };
        let entry = &installed.resolved_file_name;
        let names = vec![relative(&package_folder_of(entry), &shipped.file)];
        let digest = self.digests.of(entry, &names)?;
        Some(Known {
            effects: library,
            version,
            files: Some(ReadFiles { digest, names }),
        })
    }

    fn look_up(&self, specifier: &str, from_file: &str) -> Option<Found> {
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        self.found.get(key, || self.find(specifier, from_file))
    }

    fn described(&self, specifier: &str, from_file: &str) -> Option<Rc<LibraryEffects>> {
        match self.look_up(specifier, from_file)? {
            Found::Described { library, .. } => Some(library),
            Found::Problem { .. } => None,
        }
    }

    /// What people wrote about a function that is imported, by one of these names, with what counts most first.
    pub fn written_for(
        &self,
        reference: &Reference,
        names: &[&str],
    ) -> Vec<Written<Rc<FunctionEffects>>> {
        if self.declarations.is_empty() {
            return vec![];
        }
        let Reference {
            specifier,
            from_file,
            ..
        } = reference;
        let libraries = self.declarations.of(specifier);
        self.written_function(&libraries, names, specifier, from_file)
    }

    /// Whether people wrote anything about a file of the project, or about a package.
    pub fn describes(&self, file_name: &str, package_name: Option<&str>) -> bool {
        self.declarations.has(file_name, package_name)
    }

    /// The same by where a function is declared: in a file of the project, or in a
    /// package. For another import path than that of the package itself, `is_in` has
    /// to tell whether the function comes from there.
    pub fn written_at(
        &self,
        file_name: &str,
        package_name: Option<&str>,
        names: &[&str],
        from_file: &str,
        is_in: impl Fn(&str) -> bool,
    ) -> Vec<Written<Rc<FunctionEffects>>> {
        if self.declarations.is_empty() {
            return vec![];
        }
        let own = self.declarations.of_file(file_name);
        let own = self.written_function(&own, names, file_name, from_file);
        let Some(package_name) = package_name.filter(|_| own.is_empty()) else {
            return own;
        };
        let find =
            |path: &str| self.written_function(&self.declarations.of(path), names, path, from_file);
        let direct = find(package_name);
        if !direct.is_empty() {
            return direct;
        }
        let others = self.declarations.paths_of(package_name);
        others
            .iter()
            .find_map(|path| Some(find(path)).filter(|written| !written.is_empty() && is_in(path)))
            .unwrap_or_default()
    }

    /// What a person wrote about an import, which leads to this file if it is one of the project.
    pub fn written_for_import(
        &self,
        specifier: &str,
        from_file: &str,
        file_name: Option<&str>,
    ) -> Option<Written<ImportEffects>> {
        let of_file = file_name.map(|file_name| self.declarations.of_file(file_name));
        let libraries = self.declarations.of(specifier);
        libraries
            .iter()
            .chain(of_file.iter().flat_map(|libraries| libraries.iter()))
            .find_map(|versions| {
                let library = self.installed(versions, specifier, from_file);
                let entry = library.import.as_ref()?;
                let outdated =
                    self.review(&library, entry.reviewed.as_ref(), specifier, from_file)?;
                let entry = if outdated.is_some() {
                    ImportEffects::unknown()
                } else {
                    entry.clone()
                };
                Some(Written {
                    outdated,
                    ..Written::of(entry)
                })
            })
    }

    /// What was made for a function that is imported.
    pub fn find_function(&self, reference: &Reference) -> Option<Rc<FunctionEffects>> {
        let library = self.described(&reference.specifier, &reference.from_file)?;
        self.entry_in(&library, &reference.path)
    }

    /// What was made for an import.
    pub fn find_import(&self, specifier: &str, from_file: &str) -> Option<Vec<Effect>> {
        let library = self.described(specifier, from_file)?;
        Some(import_effects(&library))
    }

    /// Why an import has one of its effects.
    pub fn find_import_reason(
        &self,
        specifier: &str,
        from_file: &str,
        effect: &Effect,
    ) -> Option<Reason> {
        let library = self.described(specifier, from_file)?;
        let reasons = &library.import.as_ref()?.reasons;
        reasons
            .iter()
            .find(|reason| reason.effect == *effect)
            .cloned()
    }

    /// The hidden functions with an effect in what an import creates.
    pub fn hidden_in(&self, specifier: &str, from_file: &str) -> Vec<String> {
        self.described(specifier, from_file)
            .map(|library| hidden_of(&library).to_vec())
            .unwrap_or_default()
    }

    /// What was made for all import paths of a package.
    pub fn entry_points_of(
        &self,
        package_name: &str,
        from_file: &str,
    ) -> Vec<(String, Rc<LibraryEffects>)> {
        // An internal package has a file for each entry point, and only the main one is looked at.
        let others = self.declarations.paths_of(package_name);
        std::iter::once(package_name.to_owned())
            .chain(others)
            .filter_map(|specifier| {
                let library = self.described(&specifier, from_file)?;
                Some((specifier, library))
            })
            .collect()
    }

    /// Why it is not known what is behind an import, or for a path, a function in it.
    pub fn problem_of(
        &self,
        specifier: &str,
        from_file: &str,
        path: Option<&[String]>,
    ) -> Option<Problem> {
        let (library, unused) = match self.look_up(specifier, from_file)? {
            Found::Problem { problem, .. } => return Some(problem),
            Found::Described { library, unused } => (library, unused),
        };
        let effects = match path {
            None => import_effects(&library),
            Some(path) => {
                let entry = self.entry_in(&library, path);
                let hidden = hidden_of(&library);
                match entry {
                    None if !hidden.is_empty() => {
                        let names: Vec<_> = hidden.iter().map(|name| format!("`{name}`")).collect();
                        let names = names.join(", ");
                        return Some(format!("can run {names} in `{specifier}`, which has an effect or is unknown").into());
                    }
                    None => {
                        return Some(
                            format!(
                                "is not among the functions of `{specifier}` in its effect file"
                            )
                            .into(),
                        );
                    }
                    Some(entry) => entry.names(),
                }
            }
        };
        let acts = effects
            .iter()
            .any(|effect| *effect != Effect::Unknown && is_action(effect));
        if path.is_none() && acts {
            return Some(
                format!("has side effects, according to the effect file of `{specifier}`").into(),
            );
        }
        effects
            .contains(&Effect::Unknown)
            .then(|| match unused {
                None => format!("is marked as unknown in the effect file of `{specifier}`"),
                Some(unused) => format!(
                    "is unknown from the code of `{specifier}`, whose own effect file is not used, because {unused}"
                ),
            })
            .map(Problem::from)
    }

    /// Whether the effect file of a package is needed but cannot be used: its build did not create it, or it does not fit.
    pub fn is_unusable(&self, specifier: &str, from_file: &str) -> bool {
        matches!(
            self.look_up(specifier, from_file),
            Some(Found::Problem {
                is_unusable: true,
                ..
            })
        )
    }

    /// The entry for a function among those that were made.
    pub fn entry_in(
        &self,
        library: &LibraryEffects,
        path: &[String],
    ) -> Option<Rc<FunctionEffects>> {
        let whole = if path.is_empty() {
            "default".to_owned()
        } else {
            path.join(".")
        };
        let without_default =
            (library.common_js == Some(true) && path.len() > 1 && path[0] == "default")
                .then(|| path[1..].join("."));
        let entry = std::iter::once(whole)
            .chain(without_default)
            .filter(|name| name != "*")
            .find_map(|name| library.function(&name))?;
        // One that a person changed can leave something out.
        if entry.reviewed.is_none() {
            return Some(entry);
        }
        let Completed { entry, .. } = self.entries.complete(&entry, entry.generated.as_ref());
        Some(entry)
    }
}

fn hidden_of(library: &LibraryEffects) -> &[String] {
    library.import.as_ref().map_or(&[], |import| &import.hidden)
}

fn import_effects(library: &LibraryEffects) -> Vec<Effect> {
    library
        .import
        .as_ref()
        .map_or(vec![Effect::Unknown], |import| import.effects.clone())
}

/// The effects that are not among those that a package says. Types are missing in the code of a library, so
/// this leaves out what is less certain without them: that it throws, and that it changes something
/// without a name.
fn besides(said: &[Effect], done: Vec<Effect>) -> impl Iterator<Item = Effect> {
    let is_variable = |effect: &Effect| matches!(effect, Effect::Mutates(Outside::Variable { .. }));
    // A name that the config of the package gives to an effect can stand for any other.
    let has_own_name = said
        .iter()
        .any(|effect| matches!(effect, Effect::Named(name) if meaning_of(name).is_none()));
    let is_known = !said.contains(&Effect::Unknown) && !has_own_name;
    // A build can move variables to another file, or give them other names.
    let changes_variables = said.iter().any(is_variable);
    done.into_iter().filter(move |effect| {
        is_known
            && match effect {
                Effect::Named(_) | Effect::Mutates(_) => {
                    !is_allowed(said, effect) && !(changes_variables && is_variable(effect))
                }
                _ => false,
            }
    })
}

fn is_declaration_name(file_name: &str) -> bool {
    [".d.ts", ".d.mts", ".d.cts"]
        .iter()
        .any(|extension| file_name.ends_with(extension))
}

const OTHER_FORMAT: &str = "was described by another version of pure-program";

fn read_json(file_name: &str) -> Result<Value, String> {
    let text = System::read_file(file_name).unwrap_or_default();
    serde_json::from_str(&text).map_err(|error| format!("{file_name} cannot be read: {error}"))
}

fn has_key(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(fields) => fields
            .iter()
            .any(|(key, value)| key == name || has_key(value, name)),
        Value::Array(items) => items.iter().any(|item| has_key(item, name)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_patterns() {
        assert!(fits("*.css", "./a.css"));
        assert!(fits("a/*/b*", "a/x/y/bc"));
        assert!(!fits("a/*/b", "a/x/c"));
        assert!(!fits("a*a", "a"));
        assert!(fits("a", "a"));
        assert!(!fits("a", "ab"));
    }

    #[test]
    fn finds_names_of_packages() {
        assert_eq!(package_name_of("@a/b/c"), Some("@a/b"));
        assert_eq!(package_name_of("b/c"), Some("b"));
        assert_eq!(package_name_of("./b"), None);
        assert_eq!(package_name_of("/b"), None);
    }
}
