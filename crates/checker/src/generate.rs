//! `pure-program generate`: writes files that say what the functions of a package do.
//!
//! Node.js reads the config and changes the files of the repository that say which packages it
//! has. This does the rest. Each library is read by a process of its own: that gives all of its
//! memory back, and if it fails, the others still get their effects.

#[cfg(not(target_os = "wasi"))]
use std::io::{Read, Write};
use std::path::Path;
#[cfg(not(target_os = "wasi"))]
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
#[cfg(not(target_os = "wasi"))]
use std::sync::{MutexGuard, PoisonError};
use std::time::Instant;

use indexmap::{IndexMap, IndexSet};
use pure_analysis::{
    Described, EffectFiles, FORMAT, Generator, Import, LibraryEffects, Platforms, Reviewed,
    Settings, Target, compare_declarations, describe_import, describe_library, describe_source,
    folder_of, join, package_id_of, package_name_of, relative,
};
use pure_typescript::{ResolvedModule, System, spawn_deep};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::cache::Cache;
use crate::effect_folder::{Entry, Folder, write_lines};
use crate::installed::{Finder, Libraries, Library};
use crate::project::{Input, read_input};

/// Milliseconds for each library. This runs once, so it can take longer than a check.
const TIME_LIMIT: f64 = 120_000.0;
/// Bytes that reading a large library can take.
const MEMORY: u64 = 1 << 31;

/// What to do, as Node.js says it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Task {
    Libraries(Libs),
    Own(Own),
    /// What this command asks itself: everything about these files of one library.
    Describe(Vec<String>),
    /// Only what importing each of these files does.
    Imports(Vec<String>),
    /// What a check asks: whether the declarations for an import path are true.
    Compare(Import),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Libs {
    root: String,
    /// The folders of the packages to look in.
    folders: Vec<String>,
    /// Libraries, or import paths.
    names: Vec<String>,
    /// Whether to renew everything else that is out of date.
    is_all: bool,
    /// Where to write.
    out: String,
    /// The path from there to the JSON Schema.
    schema: String,
}

/// A package of the repository, which names effect files in its `exports`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Own {
    /// Its folder.
    package: String,
    config_file: String,
    files: Vec<OwnFile>,
}

/// An effect file, as the `exports` of a package name it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OwnFile {
    /// Such as `.` or `./dates`.
    path: String,
    effects: String,
    /// The TypeScript file that it is about, if `exports` has that too.
    source: Option<String>,
}

impl OwnFile {
    /// Finds the TypeScript file. That is easier to follow than what a bundler makes of it. For
    /// `dist/dates/index.effects.json`, it is `src/dates/index.ts`.
    fn find_source(&self, package: &str, root: Option<&str>) -> Result<String, String> {
        let usual = join(package, "src");
        let candidates: Vec<_> = if let Some(source) = &self.source {
            vec![join(package, source)]
        } else {
            let name = self.effects.trim_start_matches("./");
            let name = name.split_once('/').map_or("", |(_, name)| name);
            let name = name.strip_suffix(".json").unwrap_or(name);
            let name = name.strip_suffix(".effects").unwrap_or(name);
            let roots: IndexSet<_> = [root.unwrap_or(&usual), &usual].into_iter().collect();
            let names = roots.into_iter().flat_map(|root| {
                [".ts", ".tsx", ".mts"].map(|extension| join(root, &format!("{name}{extension}")))
            });
            names.collect()
        };
        if let Some(found) = candidates.iter().find(|name| System::file_exists(name)) {
            return Ok(found.clone());
        }
        let names: Vec<_> = candidates
            .iter()
            .map(|name| relative(package, name))
            .collect();
        Err(format!(
            "The source for \"{}\" was not found. It is not {}. Name it in the exports of package.json: \"source\": \"./path/to/file.ts\"",
            self.path,
            names.join(" or ")
        ))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    task: Task,
    /// The version of this program.
    #[serde(default)]
    version: String,
    /// Without it, the settings say that.
    target: Option<AsJson>,
}

/// A [`Target`] as JSON.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AsJson {
    production_only: bool,
    platform: Platforms,
}

impl From<AsJson> for Target {
    fn from(target: AsJson) -> Self {
        Self {
            production_only: target.production_only,
            platforms: target.platform,
        }
    }
}

/// What Node.js has to know about it.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    /// Whether the file has any effects.
    has_entries: bool,
    has_changed: bool,
    /// The libraries for which there are no new effects.
    failed: IndexSet<String>,
}

/// What stands before the effects in each file.
fn made_with(version: &str, target: Target) -> [(String, Value); 4] {
    [
        ("checker", version.into()),
        ("format", FORMAT.into()),
        ("productionOnly", target.production_only.into()),
        ("platform", json!(target.platforms)),
    ]
    .map(|(name, value)| (name.to_owned(), value))
}

fn is_reviewed(entry: &Value) -> bool {
    entry.get("reviewed").is_some()
}

/// What an entry was about before, and what it is about now.
struct Renewed {
    old: LibraryEffects,
    /// Whether the code that the old one was about is still what is installed.
    is_same_code: bool,
    digest: Option<String>,
}

impl Renewed {
    fn of(
        files: &EffectFiles,
        old: &Value,
        module: &ResolvedModule,
        made: &Map<String, Value>,
    ) -> Self {
        // One of another format says what it was about in the same way.
        let origin = |entry: &dyn Fn(&str) -> Value| {
            let names = ["package", "version", "dependencies", "files"];
            let fields = names.map(|name| (name.to_owned(), entry(name)));
            let known = fields.into_iter().filter(|(_, value)| !value.is_null());
            LibraryEffects::deserialize(Value::Object(known.collect())).unwrap_or_default()
        };
        let old = origin(&|name| old[name].clone());
        let made = origin(&|name| made.get(name).cloned().unwrap_or_default());
        Self {
            is_same_code: old.digest().is_some() && files.changes(&old, module).is_none(),
            digest: made.digest(),
            old,
        }
    }

    /// Names the code that a person looked at, since the entry can be about other code now.
    fn reviewed(&self, reviewed: &Value) -> Value {
        let Ok(known) = Reviewed::deserialize(reviewed) else {
            return reviewed.clone();
        };
        let before = self.old.digest();
        let (version, digest) = match known {
            Reviewed::Version(version) if self.old.version.as_ref() == Some(&version) => {
                (version, before.clone())
            }
            Reviewed::Version(_) => return reviewed.clone(),
            Reviewed::Code { version, digest } => (version, Some(digest)),
        };
        // The files that are read can be others, although all of them are the same as before.
        let is_current = self.is_same_code && digest == before;
        let digest = if is_current { &self.digest } else { &digest };
        match digest {
            Some(digest) => json!({ "version": version, "digest": digest }),
            None => reviewed.clone(),
        }
    }
}

/// Keeps what a person wrote, next to what was found, which is for what they left out.
fn with_reviewed(made: &mut Map<String, Value>, old: &Value, renewed: &Renewed) {
    if is_reviewed(&old["import"]) {
        let mut own = old["import"].clone();
        own["reviewed"] = renewed.reviewed(&own["reviewed"]);
        made["import"] = own;
    }
    let functions = made["functions"].as_object_mut().expect("it is an object");
    for (name, entry) in old["functions"].as_object().into_iter().flatten() {
        let Value::Object(entry) = entry else {
            continue;
        };
        let Some(reviewed) = entry.get("reviewed") else {
            continue;
        };
        let mut own = entry.clone();
        own.insert("reviewed".to_owned(), renewed.reviewed(reviewed));
        own.shift_remove("generated");
        if let Some(generated) = functions.get(name) {
            own.insert("generated".to_owned(), generated.clone());
        }
        functions.insert(name.clone(), own.into());
    }
    functions.sort_keys();
}

/// Whether nothing is known about a function, if a person changed the entry or not.
fn is_unknown(entry: &Value) -> bool {
    let generated = if is_reviewed(entry) {
        &entry["generated"]
    } else {
        entry
    };
    let effects = generated["effects"].as_array();
    effects.is_some_and(|effects| effects.iter().any(|effect| effect == "unknown"))
}

/// Everything that is written about one import path, without what a person wrote.
pub fn content_of(
    files: &EffectFiles,
    (specifier, module): (&str, &ResolvedModule),
    answer: &Described,
    made: Map<String, Value>,
    (version, target): (&str, Target),
) -> Result<Map<String, Value>, String> {
    let id = package_id_of(module);
    let name = if id.name.is_empty() {
        package_name_of(specifier).unwrap_or(specifier)
    } else {
        &id.name
    };
    let mut content = Map::new();
    content.insert("package".to_owned(), name.into());
    content.insert("version".to_owned(), id.version.as_str().into());
    content.extend(made_with(version, target));
    content.insert("dependencies".to_owned(), json!(answer.dependencies));
    let digests = files.digest(module, &answer.files)?;
    content.insert("files".to_owned(), digests);
    content.extend(made);
    Ok(content)
}

/// Lets another process read these files of a library.
pub fn read_apart(
    input: &Value,
    files: &[&String],
    processes: Option<&Processes>,
) -> Result<Described, String> {
    ask_apart(input, json!({ "describe": files }), processes)
}

/// Lets another process do a task, which answers in JSON.
pub fn ask_apart<Answer: DeserializeOwned>(
    input: &Value,
    task: Value,
    processes: Option<&Processes>,
) -> Result<Answer, String> {
    let mut input = input.clone();
    input["generate"]["task"] = task;
    let output = generate_apart(&input.to_string(), processes)?;
    let stopped = |_| "reading it stopped too early".to_owned();
    let answer: Value = serde_json::from_slice(&output).map_err(stopped)?;
    match answer.get("error").and_then(Value::as_str) {
        Some(error) => Err(error.to_owned()),
        None => serde_json::from_value(answer).map_err(|error| error.to_string()),
    }
}

/// Processes that stop when nobody needs their answers any more.
#[derive(Default)]
pub struct Processes(#[cfg(not(target_os = "wasi"))] Mutex<Running>);

#[cfg(not(target_os = "wasi"))]
#[derive(Default)]
struct Running {
    all: Vec<Arc<Mutex<Child>>>,
    is_over: bool,
}

#[cfg(not(target_os = "wasi"))]
impl Processes {
    fn add(&self, process: &Arc<Mutex<Child>>) {
        let mut running = lock(&self.0);
        if running.is_over {
            let _ = lock(process).kill();
        } else {
            running.all.push(process.clone());
        }
    }

    fn remove(&self, process: &Arc<Mutex<Child>>) {
        let all = &mut lock(&self.0).all;
        all.retain(|other| !Arc::ptr_eq(other, process));
    }

    pub fn stop(&self) {
        let mut running = lock(&self.0);
        running.is_over = true;
        for process in running.all.drain(..) {
            // It can be done already.
            let _ = lock(&process).kill();
        }
    }
}

#[cfg(target_os = "wasi")]
impl Processes {
    pub fn stop(&self) {}
}

#[cfg(not(target_os = "wasi"))]
fn lock<Content>(mutex: &Mutex<Content>) -> MutexGuard<'_, Content> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(target_os = "wasi")]
fn generate_apart(input: &str, _processes: Option<&Processes>) -> Result<Vec<u8>, String> {
    Ok(pure_typescript::generate_apart(input).unwrap_or_default())
}

/// What this program prints with `--generate` and this input.
#[cfg(not(target_os = "wasi"))]
fn generate_apart(input: &str, processes: Option<&Processes>) -> Result<Vec<u8>, String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut process = Command::new(program)
        .arg("--generate")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut stdin = process.stdin.take().expect("it was asked for");
    let mut stdout = process.stdout.take().expect("it was asked for");
    let process = Arc::new(Mutex::new(process));
    if let Some(processes) = processes {
        processes.add(&process);
    }
    // If it stopped before it read this, what it answers says why.
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    let mut output = vec![];
    // This ends when the process does. Until then, nothing has the lock, so that it can be stopped.
    let read = stdout.read_to_end(&mut output);
    if let Some(processes) = processes {
        processes.remove(&process);
    }
    let status = lock(&process).wait().map_err(|error| error.to_string())?;
    read.map_err(|error| error.to_string())?;
    if output.is_empty() {
        return Err(format!("reading it stopped too early ({status})"));
    }
    Ok(output)
}

/// What one thread needs to describe libraries.
struct Describer<'t> {
    finder: Finder<'t>,
    effects: &'t Folder,
    task: &'t Libs,
    version: &'t str,
    target: Target,
    /// What to pass on to the processes that read libraries.
    input: &'t Value,
}

/// What was found for all versions of a library.
#[derive(Default)]
struct Group {
    entries: IndexMap<String, Vec<Entry>>,
    lines: Vec<String>,
    has_failed: bool,
}

/// An entry, and what it says.
type Made = (Entry, LibraryEffects);

/// An import path for which there is no entry that fits.
struct Outdated<'l> {
    specifier: &'l str,
    module: &'l ResolvedModule,
    old: Option<Entry>,
}

impl Describer<'_> {
    fn describe_group(&self, libraries: &[Library]) -> Group {
        let mut group = Group::default();
        let mut known = IndexMap::new();
        for library in libraries {
            match self.add_library(library, &mut group, &mut known) {
                Ok(()) => {}
                Err(error) => {
                    group.has_failed = true;
                    group.lines.push(format!("{}: {error}", library.name));
                }
            }
        }
        if group.has_failed {
            // If a version of a library failed, the file that it already has stays.
            for (specifier, made) in &mut group.entries {
                let others = self.effects.others(specifier, made);
                made.extend(others);
            }
        }
        group
    }

    /// Adds the entries for a library. Those that are up to date stay as they are. `known` is what
    /// other places where the library is installed got.
    fn add_library<'l>(
        &self,
        library: &'l Library,
        group: &mut Group,
        known: &mut IndexMap<&'l str, Vec<LibraryEffects>>,
    ) -> Result<(), String> {
        let is_forced = self
            .task
            .names
            .iter()
            .any(|name| package_name_of(name) == Some(&library.name));
        let mut added = vec![];
        let mut outdated = vec![];
        for (specifier, module) in &library.modules {
            let fits = |entry: &LibraryEffects| {
                entry.checker.as_deref() == Some(self.version)
                    && self.finder.files.staleness(entry, module).is_none()
            };
            let mut old = self.effects.entries(specifier)?;
            if known
                .get(&**specifier)
                .is_some_and(|known| known.iter().any(fits))
            {
                continue;
            }
            let current = old.iter().position(|(_, library)| fits(library));
            if let Some(current) = current.filter(|_| !is_forced) {
                added.push((&**specifier, old.swap_remove(current)));
                continue;
            }
            // What a person wrote about other code is kept, but it does not count until they look again.
            let version = package_id_of(module).version;
            let has_same_code = |(_, old): &Made| self.finder.files.changes(old, module).is_none();
            let is_same = |(_, old): &Made| old.version.as_ref() == Some(&version);
            let position = old.iter().position(has_same_code);
            let position = position.or_else(|| old.iter().position(is_same));
            let position = position.unwrap_or(0);
            outdated.push(Outdated {
                specifier,
                module,
                old: (!old.is_empty()).then(|| old.swap_remove(position).0),
            });
        }
        if !outdated.is_empty() {
            added.extend(self.describe(&outdated, &mut group.lines)?);
        }
        for (specifier, (entry, library)) in added {
            let all = group.entries.entry(specifier.to_owned()).or_default();
            all.push(entry);
            known.entry(specifier).or_default().push(library);
        }
        Ok(())
    }

    fn describe<'l>(
        &self,
        outdated: &[Outdated<'l>],
        lines: &mut Vec<String>,
    ) -> Result<Vec<(&'l str, Made)>, String> {
        let start = Instant::now();
        let files = outdated.iter().map(|each| &each.module.resolved_file_name);
        let mut answer = read_apart(self.input, &files.collect::<Vec<_>>(), None)?;
        let id = package_id_of(outdated[0].module);
        let mut entries = vec![];
        for (made, each) in std::mem::take(&mut answer.entry_points)
            .into_iter()
            .zip(outdated)
        {
            let files = &self.finder.files;
            let mut content = content_of(
                files,
                (each.specifier, each.module),
                &answer,
                made,
                (self.version, self.target),
            )?;
            if let Some(old) = &each.old {
                let renewed = Renewed::of(files, &old.content, each.module, &content);
                with_reviewed(&mut content, &old.content, &renewed);
            }
            entries.push((each.specifier, content));
        }

        let functions = entries
            .iter()
            .flat_map(|(_, content)| content["functions"].as_object());
        let functions: Vec<_> = functions.flatten().collect();
        let unknown = functions.iter().filter(|(_, entry)| is_unknown(entry));
        let paths: Vec<_> = outdated.iter().map(|each| each.specifier).collect();
        lines.push(format!(
            "{}: {} {}, {} functions, of which {} unknown ({:.1} s)",
            relative(&self.task.root, &self.task.out),
            paths.join(", "),
            id.version,
            functions.len(),
            unknown.count(),
            start.elapsed().as_secs_f64()
        ));
        if !answer.is_complete {
            lines.push(
                "  This takes too much time or memory, so the functions that were left are marked as unknown."
                    .to_owned(),
            );
        }
        let mut expired = vec![];
        for (specifier, content) in &entries {
            let whole = Value::Object(content.clone());
            let digest = pure_analysis::parse_library_effects(&whole, specifier)?.digest();
            let is_expired = |entry: &Value| match Reviewed::deserialize(&entry["reviewed"]) {
                Ok(Reviewed::Version(version)) => version != "*" && version != id.version,
                Ok(Reviewed::Code { digest: own, .. }) => Some(own) != digest,
                Err(_) => false,
            };
            if is_expired(&content["import"]) {
                expired.push("import");
            }
            let functions = content["functions"].as_object().into_iter().flatten();
            let functions = functions.filter(|(_, entry)| is_expired(entry));
            expired.extend(functions.map(|(name, _)| name.as_str()));
        }
        if !expired.is_empty() {
            lines.push(format!(
                "  Written by hand for other code, so check these, and then set \"reviewed\" to \"{}\": {}",
                id.version,
                expired.join(", ")
            ));
        }
        let entry = |(specifier, content): (&'l str, Map<String, Value>)| {
            let content = Value::Object(content);
            let library = pure_analysis::parse_library_effects(&content, specifier)?;
            let content = content.into();
            let is_new = true;
            Ok((specifier, (Entry { content, is_new }, library)))
        };
        entries.into_iter().map(entry).collect()
    }
}

/// How many libraries to read at once.
pub fn workers_for(memory: u64, libraries: usize) -> usize {
    let cores = System::processors();
    let most = usize::try_from(memory / MEMORY).unwrap_or(cores);
    cores.min(most).min(libraries).max(1)
}

/// Which libraries to describe, and import paths that are described but not installed. Libraries that are up to date are among the first ones.
fn find_libraries(
    finder: &Finder,
    effects: &Folder,
    task: &Libs,
) -> Result<(Vec<Vec<Library>>, Vec<String>), String> {
    let mut unused = vec![];
    let mut libraries = Libraries::default();
    for specifier in &task.names {
        let found = finder.installed(specifier);
        if found.is_empty() {
            return Err(format!(
                "The JavaScript of {specifier} was not found. Is it installed?"
            ));
        }
        for module in found {
            libraries.add(specifier, module);
        }
    }
    if !task.is_all {
        return Ok((libraries.by_name(), unused));
    }
    let used = finder.used(&task.folders)?;
    for (specifier, modules) in &used {
        for module in modules {
            libraries.add(specifier, module.clone());
        }
    }
    for specifier in effects.described() {
        let found = finder.installed(specifier);
        if found.is_empty() {
            unused.push(specifier.to_owned());
        }
        // A version that was asked for by name can be for tests, which do not count as use.
        let entries = effects.entries(specifier)?;
        for module in found {
            let version = Some(package_id_of(&module).version);
            let is_described = entries.iter().any(|(_, library)| {
                library.version == version || finder.files.staleness(library, &module).is_none()
            });
            if is_described || !used.contains_key(specifier) {
                libraries.add(specifier, module);
            }
        }
    }
    Ok((libraries.by_name(), unused))
}

fn generate_libraries(
    own: &Input,
    version: &str,
    target: Target,
    task: &Libs,
    input: &Value,
    print: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let mut effects = Folder::read(&task.out)?;
    // What is installed can be different for each folder.
    let folders: IndexSet<_> = [&own.folder].into_iter().chain(&task.folders).collect();
    let folders: Vec<_> = folders.into_iter().cloned().collect();
    let (groups, unused) = {
        let session = own.start_typescript()?;
        let finder = Finder::new(&session, &task.root, &folders, target);
        find_libraries(&finder, &effects, task)?
    };
    let mut outcome = Outcome::default();
    if groups.is_empty() {
        print("Your code imports no libraries from npm that are listed in dependencies.");
        return Ok(outcome);
    }
    // If nothing is installed, that says nothing about what is used.
    for specifier in &unused {
        if effects.remove(specifier)? {
            outcome.has_changed = true;
            print(&format!(
                "{specifier} is not installed any more, so its files were deleted"
            ));
        } else {
            print(&format!(
                "{specifier} is not installed any more, but its files have changes by hand. Delete them yourself if you do not need those"
            ));
        }
    }

    let next = AtomicUsize::new(0);
    // What is read from it cannot be shared.
    let text = input.to_string();
    let (sender, receiver) = mpsc::channel();
    let before = effects.clone();
    let first_error = Mutex::new(None);
    std::thread::scope(|scope| {
        let count = workers_for(own.memory, groups.len());
        for _ in 0..count {
            let sender = sender.clone();
            let work = || {
                let sender = sender;
                let session = read_input(&text)?.start_typescript()?;
                let describer = Describer {
                    finder: Finder::new(&session, &task.root, &folders, target),
                    effects: &before,
                    task,
                    version,
                    target,
                    input,
                };
                while let Some(group) = {
                    let position = next.fetch_add(1, Ordering::Relaxed);
                    groups.get(position).map(|group| (position, group))
                } {
                    let (position, libraries) = group;
                    // Without a reader, there was an error while writing.
                    if sender
                        .send((position, describer.describe_group(libraries)))
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(())
            };
            let run = || {
                if let Err(error) = work() {
                    let mut first = first_error.lock().expect("no thread stops while it has it");
                    first.get_or_insert(error);
                }
            };
            spawn_deep(scope, run).map_err(|error| error.to_string())?;
        }
        drop(sender);
        // Each library can take long, so what is done is written before the others are.
        let mut waiting = IndexMap::new();
        let mut written = 0;
        for (position, group) in receiver {
            waiting.insert(position, group);
            while let Some(group) = waiting.swap_remove(&written) {
                for line in &group.lines {
                    print(line);
                }
                if group.has_failed {
                    outcome.failed.insert(groups[written][0].name.clone());
                }
                let all = || group.entries.values().flatten();
                outcome.has_entries |= all().next().is_some();
                outcome.has_changed |= all().any(|entry| entry.is_new);
                outcome.has_changed |= effects.write(&task.schema, group.entries)?;
                written += 1;
            }
        }
        Ok::<_, String>(())
    })?;
    match first_error.into_inner() {
        Ok(Some(error)) => Err(error),
        _ => Ok(outcome),
    }
}

/// Writes the files that a package of the repository names itself.
fn generate_own(
    own: &Input,
    version: &str,
    target: Target,
    task: &Own,
    print: &mut dyn FnMut(&str),
) -> Result<Outcome, String> {
    let session = own.start_typescript()?;
    let settings: Settings = own.config.settings.clone();
    // A project that the setting `platform` says nothing about gets the default.
    let settings = settings
        .clone()
        .for_project(&task.config_file)
        .unwrap_or(settings);
    let mut sources = vec![];
    let find_files = |root: Option<&str>| {
        let files = task.files.iter();
        let files = files.map(|file| file.find_source(&task.package, root));
        sources = files.collect::<Result<_, _>>()?;
        Ok(sources.clone())
    };
    let config_file = &task.config_file;
    let cache = Cache::of(own, target).map(|cache| Arc::new(cache) as Arc<dyn Generator>);
    let (found, read) = describe_source(
        &session,
        config_file,
        find_files,
        settings,
        cache,
        TIME_LIMIT,
    )?;
    for ((file, source), entry) in task.files.iter().zip(&sources).zip(found.entry_points) {
        let made = made_with(version, target);
        let file_name = join(&task.package, &file.effects);
        let read = read.digest(&file_name)?;
        let content: Map<_, _> = made.into_iter().chain(read).chain(entry).collect();
        std::fs::create_dir_all(Path::new(folder_of(&file_name)))
            .and_then(|()| std::fs::write(&file_name, write_lines(&content) + "\n"))
            .map_err(|error| format!("{file_name} cannot be written: {error}"))?;
        print(&format!(
            "Wrote {}, from {}",
            file.effects,
            relative(&task.package, source)
        ));
    }
    if !found.is_complete {
        print(
            "This takes too much time or memory, so the functions that were left are marked as unknown.",
        );
    }
    Ok(Outcome::default())
}

fn describe(own: &Input, target: Target, files: &[String]) -> Result<Value, String> {
    let found = describe_library(&own.start_typescript()?, files, target, TIME_LIMIT)?;
    serde_json::to_value(found).map_err(|error| error.to_string())
}

fn describe_imports(input: &str, target: Target, files: &[String]) -> Result<Value, String> {
    let next = AtomicUsize::new(0);
    let found = Mutex::new(vec![Ok(Value::Null); files.len()]);
    let work = || {
        let session = read_input(input).and_then(|own| own.start_typescript());
        while let Some((position, file)) = {
            let position = next.fetch_add(1, Ordering::Relaxed);
            files.get(position).map(|file| (position, file))
        } {
            let answer = session.as_ref().map_err(Clone::clone);
            let answer =
                answer.and_then(|session| describe_import(session, file, target, TIME_LIMIT));
            found.lock().expect("no thread stops while it has it")[position] = answer;
        }
    };
    let memory = read_input(input)?.memory;
    std::thread::scope(|scope| {
        for _ in 0..workers_for(memory, files.len()) {
            spawn_deep(scope, work).map_err(|error| error.to_string())?;
        }
        Ok::<_, String>(())
    })?;
    let found = found.into_inner().map_err(|error| error.to_string())?;
    found.into_iter().collect()
}

fn answer(input: &str, print: &mut dyn FnMut(&str)) -> Result<Outcome, String> {
    let own = read_input(input)?;
    let content: Value = serde_json::from_str(input).map_err(|error| error.to_string())?;
    let question = Question::deserialize(&content["generate"])
        .map_err(|error| format!("the input has a mistake: {error}"))?;
    let target = match (question.target, &question.task) {
        (Some(target), _) => target.into(),
        (None, Task::Own(task)) => {
            let settings = own.config.settings.clone();
            settings.for_project(&task.config_file)?.target()
        }
        (None, _) => own.config.settings.target(),
    };
    match &question.task {
        Task::Libraries(task) => {
            // Settings of the project do not go into the files.
            let mut input = content.clone();
            input["config"] = json!({});
            generate_libraries(&own, &question.version, target, task, &input, print)
        }
        Task::Own(task) => generate_own(&own, &question.version, target, task, print),
        Task::Compare(import) => {
            let compared = own
                .start_typescript()
                .and_then(|session| compare_declarations(&session, import, target));
            let answer = compared.map(|compared| json!(compared));
            print(
                &answer
                    .unwrap_or_else(|error| json!({ "error": error }))
                    .to_string(),
            );
            Ok(Outcome::default())
        }
        Task::Describe(files) | Task::Imports(files) => {
            let answer = if matches!(question.task, Task::Describe(_)) {
                describe(&own, target, files)
            } else {
                describe_imports(input, target, files)
            };
            let answer = answer.unwrap_or_else(|error| json!({ "error": error }));
            print(&answer.to_string());
            Ok(Outcome::default())
        }
    }
}

/// Runs the command. Returns the exit code, and what Node.js has to know, as JSON.
pub fn generate(input: &str, print: &mut dyn FnMut(&str)) -> (i32, String) {
    crate::command::keep_panics_quiet();
    match answer(input, print) {
        Ok(outcome) => (0, json!(outcome).to_string()),
        Err(error) => (1, json!({ "error": error }).to_string()),
    }
}
