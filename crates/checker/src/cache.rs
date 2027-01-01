//! Works out the effects of libraries during a check, and keeps them in a folder.
//!
//! Each import path has a file there. It counts as long as the files of the library, and of
//! everything that this uses, are the same. Only what the check has to know gets one.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use indexmap::IndexMap;
use pure_analysis::{
    Compared, EffectFiles, Generator, Import, LibraryEffects, Mismatch, NotGenerated, Platform,
    Platforms, Purpose, Settings, Target, digest_of, folder_of, installed_at, is_script_name, join,
    options_for, package_id_of, parse_library_effects, relative,
};
use pure_typescript::{ResolvedModule, System, forget, give_up, is_recording, spawn_deep};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::ahead::Ahead;
use crate::effect_folder::write_lines;
use crate::generate::{ask_apart, content_of, read_apart, workers_for};
use crate::project::{Input, read_input};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheOptions {
    pub folder: String,
    /// The same, for what is never under version control.
    pub own_folder: String,
    /// The version of this program.
    pub version: String,
    /// Whether the config names the folder. Then its files can be under version control.
    pub is_chosen: bool,
}

/// The content of the file, or why there is none.
type Answer = Result<Arc<Value>, Option<String>>;

/// By import path, and by the file that it leads to, since a library can be installed more than once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Question {
    specifier: String,
    script: String,
    purpose: Purpose,
}

impl Question {
    fn new(specifier: &str, library: &ResolvedModule, purpose: Purpose) -> Self {
        Self {
            specifier: specifier.to_owned(),
            script: library.resolved_file_name.clone(),
            purpose,
        }
    }
}

type Known = HashMap<Question, Entry>;

struct Entry {
    /// The project that asked first.
    project: usize,
    answer: Arc<OnceLock<Answer>>,
}

pub struct Cache {
    options: CacheOptions,
    target: Target,
    is_frozen: bool,
    /// What the processes get that read libraries.
    input: Value,
    known: Mutex<Known>,
    /// Goes up with each project that is checked.
    project: AtomicUsize,
    /// If there is one, what is missing goes in there, and is not read yet.
    plan: Mutex<Option<Plan>>,
    /// If there is one, it reads the libraries.
    ahead: Mutex<Option<Arc<Ahead>>>,
    /// Whether the declarations of libraries are true. Projects of a repository mostly use the same libraries.
    compared: Mutex<HashMap<(String, String), (usize, Verdict)>>,
}

/// What the declarations say that is not true, or why that is not known.
pub type Verdict = Result<Arc<Vec<Mismatch>>, NotCompared>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCompared {
    /// Because of `--frozen`, and nobody committed that.
    Frozen,
    Failed,
}

/// A library as a file uses it.
pub struct DeclaredImport {
    pub import: Import,
    /// The file with the declarations.
    pub declared: String,
}

impl DeclaredImport {
    fn key(&self) -> (String, String) {
        (self.import.script.clone(), self.declared.clone())
    }
}

/// Import paths, with the JavaScript that they lead to. The order does not depend on threads.
pub type Plan = IndexMap<Question, ResolvedModule>;

/// What a thread leaves behind if it stops still counts, since each change is complete.
fn lock<Content>(mutex: &Mutex<Content>) -> MutexGuard<'_, Content> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Such as `react-dom+client.json`, or `cloudflare/react-dom+client.json`. No name can lead out of the folder.
fn file_name_of(specifier: &str, platforms: Platforms) -> String {
    let mut name = if platforms == Platforms::from(Platform::Browser) {
        String::new()
    } else {
        platforms.names().collect::<Vec<_>>().join("+") + "/"
    };
    for byte in specifier.bytes() {
        match byte {
            b'/' => name.push('+'),
            b'@' | b'-' | b'_' | b'.' => name.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => name.push(byte.into()),
            _ => name += &format!("%{byte:02X}"),
        }
    }
    name + ".json"
}

/// Two checks can run at once, and none may read a part of a file.
pub fn write(folder: &str, name: &str, text: &str) -> std::io::Result<()> {
    let path = join(folder, name);
    forget(&path);
    std::fs::create_dir_all(folder_of(&path))?;
    let part = format!("{path}.{}.part", System::process_id());
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, &path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
}

impl Cache {
    /// For the projects with this target. `None` if the one who asks does not want this.
    pub fn of(input: &Input, target: Target) -> Option<Self> {
        let options = input.cache.clone()?;
        // Settings of the project do not go into the files.
        let own = json!({
            "folder": input.folder,
            "typescript": input.typescript,
            "memory": input.memory,
            "usesOfficial": input.uses_official,
            "generate": {
                "version": options.version,
                "target": {
                    "productionOnly": target.production_only,
                    "platform": target.platforms,
                },
            },
        });
        Some(Self {
            options,
            target,
            is_frozen: input.is_frozen,
            input: own,
            known: Mutex::default(),
            project: AtomicUsize::new(0),
            plan: Mutex::default(),
            ahead: Mutex::default(),
            compared: Mutex::default(),
        })
    }

    /// What follows is about another project, and its result depends on the libraries too that are already known.
    pub fn start_project(&self) {
        self.project.fetch_add(1, Ordering::Relaxed);
    }

    /// From now on, libraries that are missing are only remembered. For the check, they are unknown.
    pub fn start_plan(&self) {
        if !self.is_frozen {
            *lock(&self.plan) = Some(Plan::new());
        }
    }

    /// Ends the plan, and returns what was missing.
    pub fn take_plan(&self) -> Plan {
        lock(&self.plan).take().unwrap_or_default()
    }

    /// Reads the code of these libraries, so many at once at the most. Each thread reads the `input` itself.
    pub fn read_all(&self, input: &str, plan: &Plan, at_once: usize) -> Result<(), String> {
        let memory = read_input(input)?.memory;
        let next = AtomicUsize::new(0);
        let work = || {
            let session = read_input(input)?.start_typescript()?;
            let settings = Settings::for_libraries(self.target);
            let options = options_for(self.target);
            let files = EffectFiles::new(&session, &options, &settings, self.target);
            while let Some((question, library)) =
                plan.get_index(next.fetch_add(1, Ordering::Relaxed))
            {
                // If that fails, the check asks again, and tells why.
                let _ = self.answer_for(&files, question, library);
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let count = workers_for(memory, plan.len()).min(at_once);
            let threads = (0..count).map(|_| spawn_deep(scope, work));
            let threads: Vec<_> = threads
                .collect::<Result<_, _>>()
                .map_err(|error| format!("a thread did not start: {error}"))?;
            threads
                .into_iter()
                .try_for_each(|thread| thread.join().map_err(|_| "a thread stopped")?)
        })
    }

    /// Reads libraries that are missing until the check is done, so many at once at the most.
    /// `imports` are the import paths of the project, each with a file that has it.
    pub fn read_ahead(
        &self,
        ahead: &Arc<Ahead>,
        input: &str,
        imports: &IndexMap<&str, &str>,
        at_once: usize,
    ) {
        // If something goes wrong here, the threads of the check read the libraries themselves.
        let _ending = ahead.ending();
        if !ahead.wait_until_needed() {
            return;
        }
        std::thread::scope(|scope| {
            let memory = self.input["memory"].as_u64().unwrap_or(0);
            let count = workers_for(memory, imports.len()).min(at_once);
            let work = || ahead.work(&self.input);
            let threads = (0..count).map(|_| std::thread::Builder::new().spawn_scoped(scope, work));
            if threads.filter(Result::is_ok).count() == 0 {
                return;
            }
            let session = read_input(input).and_then(|input| input.start_typescript());
            let Ok(session) = session else { return };
            let settings = Settings::for_libraries(self.target);
            let files =
                EffectFiles::new(&session, &options_for(self.target), &settings, self.target);
            for (&specifier, from_file) in imports {
                let is_missing = |library: &ResolvedModule| {
                    let question = Question::new(specifier, library, Purpose::Describe);
                    library.is_external_library_import
                        && is_script_name(&library.resolved_file_name)
                        && installed_at(&library.resolved_file_name).is_some()
                        && !files.is_shipped(specifier, from_file, library)
                        && self.read(&files, &question, library).is_none()
                };
                let library = files.find_library(specifier, from_file);
                if let Some(library) = library.filter(is_missing) {
                    ahead.expect(&library.resolved_file_name);
                }
            }
        });
    }

    /// From now on, this reads the libraries that are missing.
    pub fn read_with(&self, ahead: Option<&Arc<Ahead>>) {
        *lock(&self.ahead) = ahead.cloned();
    }

    fn answer_for(
        &self,
        files: &EffectFiles,
        question: &Question,
        library: &ResolvedModule,
    ) -> Answer {
        let project = self.project.load(Ordering::Relaxed);
        let mut known = lock(&self.known);
        let new = || Entry {
            project,
            answer: Arc::default(),
        };
        let entry = known.entry(question.clone()).or_insert_with(new);
        let mut earlier = None;
        if entry.project != project && is_recording() {
            earlier = entry.answer.get().cloned();
            *entry = new();
        }
        let cell = Arc::clone(&entry.answer);
        drop(known);
        // Other threads that need the same library wait here, and the rest goes on.
        let find = || match earlier {
            Some(answer) => self.confirm(files, question, library, answer),
            None => self.find(files, question, library).map(Arc::new),
        };
        cell.get_or_init(find).clone()
    }

    /// Asks the disk for what another project already knows, so that it is recorded for this one too.
    fn confirm(
        &self,
        files: &EffectFiles,
        question: &Question,
        library: &ResolvedModule,
        earlier: Answer,
    ) -> Answer {
        match self.read(files, question, library) {
            Some(content) => Ok(Arc::new(content)),
            None => {
                // This cannot be written, or it failed. It takes too long to do that for each project.
                if !matches!(earlier, Err(None)) {
                    give_up();
                }
                earlier
            }
        }
    }

    /// Whether the plan has this library now, so that nothing is known about it yet.
    fn is_planned(
        &self,
        files: &EffectFiles,
        question: &Question,
        library: &ResolvedModule,
    ) -> bool {
        let mut plan = lock(&self.plan);
        let Some(plan) = plan.as_mut() else {
            return false;
        };
        let is_known = lock(&self.known).contains_key(question)
            || self.read(files, question, library).is_some();
        if !is_known {
            plan.insert(question.clone(), library.clone());
        }
        !is_known
    }

    /// Nobody commits what this finds out about a package that describes itself.
    fn folder_for(&self, purpose: Purpose) -> &str {
        match purpose {
            Purpose::Describe => &self.options.folder,
            Purpose::Replace | Purpose::Own | Purpose::Compare => &self.options.own_folder,
        }
    }

    fn read(
        &self,
        files: &EffectFiles,
        question: &Question,
        library: &ResolvedModule,
    ) -> Option<Value> {
        // Nobody else has what is only in this cache.
        let is_shared = question.purpose == Purpose::Describe && self.is_committed();
        if self.is_frozen && !is_shared {
            return None;
        }
        let name = &file_name_of(&question.specifier, self.target.platforms);
        let text = System::read_file(&join(self.folder_for(question.purpose), name))?;
        // One that is damaged is made again.
        let content: Value = serde_json::from_str(&text).ok()?;
        let made = parse_library_effects(&content, name).ok()?;
        let is_current = made.checker.as_ref() == Some(&self.options.version)
            && files.staleness(&made, library).is_none();
        is_current.then_some(content)
    }

    fn make(
        &self,
        files: &EffectFiles,
        question: &Question,
        library: &ResolvedModule,
    ) -> Result<Value, String> {
        let specifier = &*question.specifier;
        let folder = self.folder_for(question.purpose);
        let file = &library.resolved_file_name;
        let ahead = lock(&self.ahead).clone();
        let read = ahead.and_then(|ahead| ahead.read(file));
        let (answer, time) = read.unwrap_or_else(|| {
            let start = Instant::now();
            let answer = read_apart(&self.input, &[file], None);
            (answer, start.elapsed())
        });
        let mut answer = answer?;
        let made = answer.entry_points.pop().ok_or("it has no exports")?;
        let made_by = (&*self.options.version, self.target);
        let content = content_of(files, (specifier, library), &answer, made, made_by)?;
        if self.is_frozen {
            give_up();
            return Ok(content.into());
        }
        let name = &file_name_of(specifier, self.target.platforms);
        let saved = write(folder, name, &(write_lines(&content) + "\n"));
        let mut line = format!(
            "Read the code of {specifier} {} ({:.1} s)",
            package_id_of(library).version,
            time.as_secs_f64()
        );
        if !answer.is_complete {
            line += ". It takes too much time or memory, so some of its functions count as unknown";
        }
        if let Err(error) = saved {
            line += &format!(
                ". The next check has to do that again, because {folder} cannot be written: {error}"
            );
        }
        // The problems go to the standard output.
        eprintln!("{line}");
        // From now on, the result depends on that file, and on those of the library.
        if is_recording() && self.read(files, question, library).is_none() {
            give_up();
        }
        Ok(content.into())
    }

    fn find(
        &self,
        files: &EffectFiles,
        question: &Question,
        library: &ResolvedModule,
    ) -> Result<Value, Option<String>> {
        if let Some(content) = self.read(files, question, library) {
            return Ok(content);
        }
        // For these, there is nothing that somebody has to commit.
        let is_free = matches!(question.purpose, Purpose::Own | Purpose::Compare);
        if self.is_frozen && !is_free {
            return Err(None);
        }
        let content = self.make(files, question, library);
        if let Err(error) = &content {
            give_up();
            // Nothing else tells that, because what the package says counts anyway.
            if question.purpose == Purpose::Compare {
                eprintln!(
                    "The effect file of {} was not compared with its code: {error}",
                    question.specifier
                );
            }
        }
        content
            .and_then(|content| {
                parse_library_effects(&content, &question.specifier).map(|_| content)
            })
            .map_err(Some)
    }
}

/// The folder for what is known about declarations, next to the effects.
const DECLARATIONS: &str = "declarations";

impl Cache {
    pub fn target(&self) -> Target {
        self.target
    }

    /// Whether the files are meant to be under version control.
    fn is_committed(&self) -> bool {
        self.options.is_chosen
    }

    /// Whether the declarations of these libraries are true, in the same order.
    pub fn verdicts(&self, imports: &[DeclaredImport], at_once: usize) -> Vec<Verdict> {
        let memory = self.input["memory"].as_u64().unwrap_or(0);
        let start = Instant::now();
        let (next, read) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let project = self.project.load(Ordering::Relaxed);
        let work = || {
            while let Some(import) = imports.get(next.fetch_add(1, Ordering::Relaxed)) {
                let key = import.key();
                let earlier = lock(&self.compared).get(&key).cloned();
                let verdict = match earlier {
                    Some((other, verdict)) if other == project || !is_recording() => verdict,
                    Some((_, verdict)) => self.confirm_compared(import, verdict),
                    None => self.compare(import, &read),
                };
                lock(&self.compared).insert(key, (project, verdict));
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..workers_for(memory, imports.len()).min(at_once) {
                scope.spawn(work);
            }
            work();
        });
        let read = read.into_inner();
        if read > 0 {
            eprintln!(
                "Compared the declarations of {read} {} with the code ({:.1} s)",
                if read == 1 { "library" } else { "libraries" },
                start.elapsed().as_secs_f64()
            );
        }
        let compared = lock(&self.compared);
        let verdict = |import: &DeclaredImport| compared[&import.key()].1.clone();
        imports.iter().map(verdict).collect()
    }

    /// What a file with a verdict has to be about.
    fn about(&self, import: &DeclaredImport) -> Value {
        let script = &import.import.script;
        // Paths are from the package, so that they are the same on another computer.
        let base = installed_at(script).unwrap_or(folder_of(script));
        json!({
            "checker": self.options.version,
            "productionOnly": self.target.production_only,
            "platform": self.target.platforms,
            "declarations": relative(base, &import.declared),
        })
    }

    /// The same as [`confirm`](Self::confirm), for a verdict.
    fn confirm_compared(&self, import: &DeclaredImport, earlier: Verdict) -> Verdict {
        let Some(known) = self.read_compared(import) else {
            if !matches!(earlier, Err(NotCompared::Frozen)) {
                give_up();
            }
            return earlier;
        };
        Ok(known)
    }

    fn compare(&self, import: &DeclaredImport, read: &AtomicUsize) -> Verdict {
        let Import {
            specifier, script, ..
        } = &import.import;
        let folder = &join(&self.options.folder, DECLARATIONS);
        let name = &file_name_of(specifier, self.target.platforms);
        let base = installed_at(script).unwrap_or(folder_of(script));
        if let Some(known) = self.read_compared(import) {
            return Ok(known);
        }
        // Without files under version control, nobody could do that before.
        if self.is_frozen && self.is_committed() {
            return Err(NotCompared::Frozen);
        }
        read.fetch_add(1, Ordering::Relaxed);
        let compared: Compared = ask_apart(&self.input, json!({ "compare": import.import }), None)
            .map_err(|error| {
                give_up();
                eprintln!(
                    "The declarations of {specifier} were not compared with its code: {error}"
                );
                NotCompared::Failed
            })?;
        let files: Vec<_> = compared
            .files
            .iter()
            .map(|file| relative(base, file))
            .collect();
        let digest = digest_of(script, &files);
        let to_relative = |mut mismatch: Mismatch| {
            for place in [&mut mismatch.declared, &mut mismatch.code]
                .into_iter()
                .flatten()
            {
                place.file = relative(base, &place.file);
            }
            mismatch
        };
        let mismatches: Vec<_> = compared
            .mismatches
            .iter()
            .cloned()
            .map(to_relative)
            .collect();
        let mut content = self.about(import);
        content["digest"] = json!(digest);
        content["files"] = json!(files);
        content["mistakes"] = json!(mismatches);
        let text = serde_json::to_string_pretty(&content).unwrap_or_default() + "\n";
        if self.is_frozen {
            give_up();
            return Ok(Arc::new(compared.mismatches));
        }
        if let Err(error) = write(folder, name, &text) {
            eprintln!(
                "The next check has to read {specifier} again, because {folder} cannot be written: {error}"
            );
        }
        if is_recording() && self.read_compared(import).is_none() {
            give_up();
        }
        Ok(Arc::new(compared.mismatches))
    }

    fn read_compared(&self, import: &DeclaredImport) -> Option<Arc<Vec<Mismatch>>> {
        let Import {
            specifier, script, ..
        } = &import.import;
        let folder = join(&self.options.folder, DECLARATIONS);
        let name = file_name_of(specifier, self.target.platforms);
        let text = System::read_file(&join(&folder, &name))?;
        let content: Value = serde_json::from_str(&text).ok()?;
        let about = self.about(import);
        let about = about.as_object()?;
        if about.iter().any(|(field, value)| content[field] != *value) {
            return None;
        }
        let files: Vec<String> = serde_json::from_value(content["files"].clone()).ok()?;
        if content["digest"] != json!(digest_of(script, &files)?) {
            return None;
        }
        let base = installed_at(script).unwrap_or(folder_of(script));
        let mut mismatches: Vec<Mismatch> =
            serde_json::from_value(content["mistakes"].clone()).ok()?;
        for mismatch in &mut mismatches {
            for place in [&mut mismatch.declared, &mut mismatch.code]
                .into_iter()
                .flatten()
            {
                place.file = join(base, &place.file);
            }
        }
        Some(Arc::new(mismatches))
    }
}

impl Generator for Cache {
    fn effects_of(
        &self,
        files: &EffectFiles,
        specifier: &str,
        library: &ResolvedModule,
        purpose: Purpose,
    ) -> Result<LibraryEffects, NotGenerated> {
        let question = &Question::new(specifier, library, purpose);
        if self.is_planned(files, question, library) {
            return Err(NotGenerated {
                reason: None,
                todo: None,
            });
        }
        let made = self
            .answer_for(files, question, library)
            .and_then(|content| {
                // `find` has looked for mistakes.
                LibraryEffects::from_checked(content)
                    .map_err(|error| Some(format!("{specifier}: {error}")))
            });
        let is_committed = self.is_frozen && self.options.is_chosen && purpose == Purpose::Describe;
        made.map_err(|reason| NotGenerated {
            reason,
            todo: is_committed.then(|| {
                "run `pure-program check` without `--frozen`, and commit what it writes".to_owned()
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use pure_analysis::Platform;

    use super::file_name_of;

    #[test]
    fn stays_in_the_folder() {
        assert_eq!(
            file_name_of("@mui/material/Button", Platform::Browser.into()),
            "@mui+material+Button.json"
        );
        let name = |specifier| file_name_of(specifier, Platform::Cloudflare.into());
        assert_eq!(name("a/../../b"), "cloudflare/a+..+..+b.json");
        assert_eq!(name("a\\..:b"), "cloudflare/a%5C..%3Ab.json");
    }
}
