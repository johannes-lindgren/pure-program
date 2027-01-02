//! Finds what an import leads to in `effects` of the config.
//!
//! What a person wrote there goes before what `pure-program generate` made. The latter
//! has to fit the code that is installed, whatever its version is. A package of the repository that has a
//! build step names its own files in `exports`.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexSet;
use pure_core::Effect;
use pure_typescript::{Memory, ResolvedModule, Session, System};
use serde_json::{Map, Value, json};

use crate::digest::{Digests, package_folder_of};
use crate::effect_mistakes::parse_library_effects;
use crate::effects::{
    Completed, EffectMemory, FORMAT, FunctionEffects, ImportEffects, LibraryEffects, Reason,
    Reviewed, Same, is_action,
};
use crate::library_source::{Reference, is_script_name};
use crate::paths::{find_package_file, folder_of, installed_at, relative};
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
    Described(Rc<LibraryEffects>),
    Problem {
        problem: Problem,
        /// Whether a package of the repository was not built, or its file has a mistake.
        is_unusable: bool,
    },
}

/// Where the effects of a library come from.
pub enum Known {
    /// The file of another package in the repository.
    Own(String),
    /// What was found in a package from npm, and its version.
    Installed(Rc<LibraryEffects>, String),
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
    found: Memory<(String, String), Option<Found>>,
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
            found: Memory::default(),
            changed: Memory::default(),
            unknown: Rc::new(FunctionEffects::unknown()),
            entries: EffectMemory::default(),
        }
    }

    /// The same, but with something that works out what is missing.
    pub fn with_generator(self, generator: Option<Arc<dyn Generator>>) -> Self {
        Self { generator, ..self }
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
            return Some("was described by another version of pure-program".to_owned());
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

    fn find(&self, specifier: &str, from_file: &str) -> Result<Option<Found>, String> {
        if package_name_of(specifier).is_none() {
            return Ok(None);
        }
        let library = self.find_library(specifier, from_file);
        if let Some(library) = &library {
            // It can be code of the project, such as a path alias.
            if !library.is_external_library_import {
                return Ok(None);
            }
            if is_in_repo(&library.resolved_file_name, &self.root) {
                return self.find_in_exports(specifier, from_file, library);
            }
        }
        let problem = |problem| {
            Ok(Some(Found::Problem {
                problem,
                is_unusable: false,
            }))
        };
        if let Some(mistake) = self.declarations.mistake_in(specifier) {
            return Err(mistake);
        }
        let declared = self.declarations.of(specifier);
        let made = declared
            .iter()
            .map(|versions| self.installed(versions, specifier, from_file))
            .find(|library| library.is_made());
        let stale = made
            .as_ref()
            .zip(library.as_ref())
            .and_then(|(made, library)| self.staleness(made, library));
        if let Some(made) = made
            .as_ref()
            .filter(|_| library.is_some() && stale.is_none())
        {
            return Ok(Some(Found::Described(made.clone())));
        }
        let mut command = format!("run `pure-program generate {specifier}`");
        if let Some((generator, library)) = self.generator.as_ref().zip(library.as_ref())
            && is_script_name(&library.resolved_file_name)
        {
            match generator.effects_of(self, specifier, library) {
                Ok(made) => return Ok(Some(Found::Described(Rc::new(made)))),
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

    /// Why a package of the repository has to be built again. `None` if it does not.
    fn outdated(
        &self,
        made: &LibraryEffects,
        effect_file: &str,
        library: &ResolvedModule,
    ) -> Option<String> {
        if let Some(other) = self.other_way(made) {
            return Some(other);
        }
        let mut others = made.clone();
        let own = others.files.shift_remove(".");
        if own.is_none_or(|own| self.digests.of(effect_file, &own.names) != Some(own.digest)) {
            return Some("was made from other source files".to_owned());
        }
        self.changed_code(&others, library, "")
            .map(|change| format!("was described {change}"))
    }

    /// The effects of a library, if something needed them.
    pub fn known(&self, specifier: &str, from_file: &str) -> Option<Known> {
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        let Found::Described(effects) = self.found.known(&key)?? else {
            return None;
        };
        let library = self.find_library(specifier, from_file)?;
        let is_own = is_in_repo(&library.resolved_file_name, &self.root);
        let file = is_own
            .then(|| self.with_effects.resolve(specifier, from_file, None))
            .flatten();
        Some(match file {
            Some(file) => Known::Own(file.resolved_file_name),
            None => Known::Installed(effects, package_id_of(&library).version),
        })
    }

    fn find_in_exports(
        &self,
        specifier: &str,
        from_file: &str,
        library: &ResolvedModule,
    ) -> Result<Option<Found>, String> {
        let unbuilt = |what: &str, todo: String, message: Option<String>| {
            Ok(Some(Found::Problem {
                problem: missing(specifier, what, &todo, message),
                is_unusable: true,
            }))
        };
        let package = package_name_of(specifier).unwrap_or(specifier);
        let script = &library.resolved_file_name;
        let file = self
            .with_effects
            .resolve(specifier, from_file, None)
            .map(|found| found.resolved_file_name);
        if let Some(file) = file.filter(|file| file.ends_with(".json") && file != script) {
            let mut all = json!({ "package": "", "version": "", "dependencies": {}, "files": {} });
            if let (Value::Object(all), Value::Object(own)) = (&mut all, read_json(&file)?) {
                all.extend(own);
            }
            let made = parse_library_effects(&all, &file)?;
            return match self.outdated(&made, &file, library) {
                Some(what) => unbuilt(&what, format!("build `{package}` again"), None),
                None => Ok(Some(Found::Described(Rc::new(made)))),
            };
        }
        // Without the file, TypeScript goes on to the next condition.
        let exports = match find_package_file(folder_of(script)) {
            Some(file) => read_json(&file)?["exports"].take(),
            None => Value::Null,
        };
        let is_script = [".js", ".cjs", ".mjs"]
            .iter()
            .any(|extension| script.ends_with(extension));
        if !is_script || !has_key(&exports, "effects") {
            return Ok(None);
        }
        let message = format!("`{specifier}` has no effect file yet.");
        unbuilt(
            "has no effect file yet",
            format!("build `{package}` first"),
            Some(message),
        )
    }

    fn look_up(&self, specifier: &str, from_file: &str) -> Option<Found> {
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        self.found.get(key, || {
            // A mistake in a file is reported where it is used.
            self.find(specifier, from_file).unwrap_or_else(|error| {
                Some(Found::Problem {
                    problem: format!("has an effect file with a mistake: {error}").into(),
                    is_unusable: true,
                })
            })
        })
    }

    fn described(&self, specifier: &str, from_file: &str) -> Option<Rc<LibraryEffects>> {
        match self.look_up(specifier, from_file)? {
            Found::Described(library) => Some(library),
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
        let library = match self.look_up(specifier, from_file)? {
            Found::Problem { problem, .. } => return Some(problem),
            Found::Described(library) => library,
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
            .then(|| format!("is marked as unknown in the effect file of `{specifier}`").into())
    }

    /// Whether the effect file of a package is needed but cannot be used: its build did not create it, or it has a mistake.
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
