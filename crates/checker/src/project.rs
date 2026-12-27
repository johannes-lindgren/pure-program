//! Checks all files of a TypeScript project.

use std::collections::{BTreeMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread;

use indexmap::IndexMap;
use pure_analysis::{
    Analysis, Context, Generator, Location, Room, Settings, Worker, folder_of, has_other_extension,
    imports_in, join,
};
use pure_correctness::{Correctness, WRONG_DECLARATION};
use pure_typescript::{
    Diagnostic, Engine, File, Node, Program, Session, SharedProject, Store, System, Written, apart,
    find_executable, spawn_deep,
};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::ahead::Ahead;
use crate::cache::{Cache, CacheOptions};
use crate::check::check_file;
use crate::config::Selector;
use crate::declarations::Declarations;
use crate::ignores::{IGNORES, NO_TS_COMMENT};
use crate::options::{OPTIONS, mistake_in};
use crate::purity::Purity;
use crate::rule::{Details, Problem, Range, Related, Rule};
use crate::rules::correctness::CORRECTNESS;

/// The name in the place of a rule, for errors of TypeScript itself.
pub const TYPES: &str = "types";

/// Milliseconds for each file. An editor has to answer soon, but a command has to
/// give the same answer on a slow machine as on a fast one.
const TIME_LIMIT: f64 = 300_000.0;

/// What one worker does at a time.
const CHUNK: usize = 4;
/// Starting a worker takes about as long as checking this many files.
const WORTH_IT: usize = 150;
/// Bytes. Each has a type checker of its own, and everything that it learned about the project.
const MEMORY: u64 = 1 << 31;

/// What Node.js knows, because the config is a program.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Input {
    /// What paths in messages start from.
    pub folder: String,
    /// A folder from which the package `typescript` can be found, for `uses_official`.
    pub typescript: String,
    /// How many bytes the computer has.
    pub memory: u64,
    pub config: Config,
    /// Texts that count instead of what is on the disk, such as those that an editor has not saved.
    pub texts: BTreeMap<String, String>,
    /// Only these files, and no type errors.
    pub files: Option<Vec<String>>,
    /// Whether a linter asks, which tells itself what is wrong where. It gets no type errors, and all files that were checked.
    pub is_for_linter: bool,
    /// Whether TypeScript may start the content mappers that a `tsconfig.json` names. That runs code of packages.
    pub runs_external_code: bool,
    /// Whether the official TypeScript answers in the place of tsrs, a port to Rust that is part of this program.
    pub uses_official: bool,
    /// Where the effects of libraries go that this works out itself. Without it, those are errors.
    pub cache: Option<CacheOptions>,
    /// Where the results of checks go, so that the next one can use them. Without it, each checks everything.
    pub results: Option<String>,
    /// Whether it may not work out any.
    pub is_frozen: bool,
    /// What each rule is about, by name.
    pub descriptions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub settings: Settings,
    /// Which rules run where, as it is written in the config.
    pub check: Option<Value>,
    /// Where the config is.
    pub folder: String,
    /// Why it could not be read.
    pub error: Option<String>,
}

pub fn read_input(input: &str) -> Result<Input, String> {
    serde_json::from_str(input).map_err(|error| format!("the input has a mistake: {error}"))
}

impl Input {
    pub fn start_typescript(&self) -> Result<Session, String> {
        if self.uses_official && cfg!(target_os = "wasi") {
            return Err("--tsc starts the official TypeScript, and the WebAssembly version of the checker cannot start other programs".to_owned());
        }
        let engine = if self.uses_official {
            let executable = find_executable(Path::new(&self.typescript));
            Engine::Official(executable.ok_or("TypeScript 7 is not installed for this computer")?)
        } else {
            Engine::Tsrs
        };
        let start = if self.runs_external_code {
            Session::start_with_external_code
        } else {
            Session::start
        };
        start(&engine, &self.folder)
    }
}

/// Answers something about a project, with all that this needs.
struct Project<'a> {
    worker: Worker,
    context: Context<'a>,
    program: &'a Program<'a>,
    purity: Purity<'a>,
    correctness: Correctness<'a>,
    selector: Selector,
    /// Whether comments can turn off errors.
    can_ignore: bool,
}

/// The input is read again for each thread, since threads share nothing apart from what tsrs has read.
fn with_project<Answer>(
    input: &str,
    config_file: &str,
    shared: Option<&SharedProject>,
    worker: Worker,
    can_ignore: bool,
    is_last: bool,
    work: impl FnOnce(&Project) -> Result<Answer, String>,
) -> Result<Answer, String> {
    let input = read_input(input)?;
    let session = input.start_typescript()?;
    session.share(&worker.together.modules);
    let (own_store, own_room);
    // At the end, the memory goes back with the process, which is faster than piece by piece.
    let (store, room): (&Store, &Room) = if is_last {
        (Box::leak(Box::default()), Box::leak(Box::default()))
    } else {
        own_store = Store::default();
        own_room = Room::default();
        (&own_store, &own_room)
    };
    let program = match shared {
        Some(shared) => Program::share(store, shared, worker.index),
        None => Program::open(store, &session, config_file, input.texts)?,
    };
    let Config {
        mut settings,
        check,
        folder,
        error,
    } = input.config;
    if let Some(error) = error {
        return Err(error);
    }
    settings = match settings.clone().for_project(config_file) {
        // One that only has references is about no code.
        Err(_) if program.file_names().is_empty() => settings,
        found => found?,
    };
    settings.time_limit.get_or_insert(TIME_LIMIT);
    settings.folder.clone_from(&folder);
    let context = room.context(store, &session, program, settings, worker.clone())?;
    context.check_shapes()?;
    let purity = Purity::new(Analysis::new(context), &input.folder);
    let selector = Selector::new(check.as_ref(), &folder, &purity.named_effects)?;
    let project = Project {
        worker,
        context,
        program,
        purity,
        correctness: Correctness::new(program),
        selector,
        can_ignore,
    };
    let answer = work(&project);
    if is_last {
        std::mem::forget(project);
    }
    answer
}

/// Changes places in made code to those in the file that somebody wrote.
fn to_written(problem: &mut Problem, file: &File, written: &Written) {
    if let Some(place) = written.place(problem.start..problem.end) {
        (problem.line, problem.column) = written.line_and_column(place.start);
        (problem.end_line, problem.end_column) = written.line_and_column(place.end);
        (problem.start, problem.end) = (place.start, place.end);
        return;
    }
    // Rules leave out what only is about the added code. Whatever is left must not get lost.
    let code = file.text.slice(problem.start, problem.end);
    let Written { mapper, .. } = written;
    problem.change_text(|text| format!("In code that {mapper} added, `{code}`: {text}"));
    (problem.line, problem.column) = (1, 1);
    (problem.end_line, problem.end_column) = (1, 1);
    (problem.start, problem.end) = (0, 0);
}

impl<'a> Project<'a> {
    fn mapped_file(&self, file_name: &str) -> Option<&'a File> {
        let file = has_other_extension(file_name).then(|| self.program.file(file_name))?;
        file.filter(|file| file.written.is_some())
    }

    /// The files to check: those that the project names, and what it imports from content mappers.
    /// Otherwise nothing would tell that `"include": ["src/*.ts"]` leaves those out.
    fn files_to_check(&self) -> Vec<String> {
        let named = self.program.file_names();
        let is_checked = |name: &&String| {
            if !has_other_extension(name) {
                // Without ignores, those with only types are searched for comments too.
                return is_code(name) || (!self.can_ignore && !name.ends_with(".json"));
            }
            self.mapped_file(name).is_some_and(|file| {
                named.contains(name) || !self.program.metadata(file).is_from_external_library
            })
        };
        let others = self.program.all_file_names().iter();
        let others = others.filter(|name| has_other_extension(name) && !named.contains(name));
        named
            .iter()
            .chain(others)
            .filter(is_checked)
            .cloned()
            .collect()
    }

    /// What these files import that can be a library, each with the first file that has it. From
    /// another folder, the same path can lead to another version, which is only read when it is needed.
    fn library_imports(&self, names: &[String]) -> IndexMap<&'a str, &'a str> {
        let mut found = IndexMap::new();
        let files = names.iter().filter_map(|name| self.program.file(name));
        for file in files.filter(|file| is_code(&file.file_name) || file.written.is_some()) {
            for specifier in imports_in(file) {
                if !specifier.starts_with('.') {
                    found.entry(specifier).or_insert(&*file.file_name);
                }
            }
        }
        found
    }

    fn check(&self, file_name: &str, declarations: &Declarations) -> Result<Vec<Problem>, String> {
        let Some(file) = self.program.file(file_name) else {
            return Ok(vec![]);
        };
        let has_code = is_code(file_name) || file.written.is_some();
        let mut rules = self.selector.rules_for(file_name);
        if !has_code {
            // These are here only for their comments.
            rules = Rc::new([]);
        } else if !is_code(file.code_name()) {
            // In JavaScript, nobody wrote types, so everything would be `any`.
            let without_types = rules.iter().filter(|rule| rule.name() != CORRECTNESS);
            rules = without_types.cloned().collect();
        }
        // So that it does not matter which files this thread checked before.
        let check = || {
            check_file(
                file,
                self.program,
                &self.purity,
                &self.correctness,
                declarations,
                &rules,
                self.can_ignore,
            )
        };
        let mut problems = apart(check)?;
        problems.extend(self.unread_imports(file));
        if let Some(written) = &file.written {
            for problem in &mut problems {
                to_written(problem, file, written);
            }
            problems.extend(self.hidden_errors(file, written, &rules));
        }
        Ok(problems)
    }

    /// Whether a file must not use anything whose declaration is wrong.
    fn compares_declarations(&self, file_name: &str) -> bool {
        let rules = self.selector.rules_for(file_name);
        rules
            .iter()
            .any(|rule| rule.errors().contains(&WRONG_DECLARATION))
    }

    /// Comments that a content mapper reads itself, and that turn off type errors.
    fn hidden_errors(
        &self,
        file: &File,
        written: &Written,
        rules: &[Rc<dyn Rule>],
    ) -> Vec<Problem> {
        let is_on = rules
            .iter()
            .any(|rule| rule.errors().contains(&NO_TS_COMMENT));
        if self.can_ignore && !is_on {
            return vec![];
        }
        let found = self.context.comments_for_mapper(written);
        let to_problem = |place: std::ops::Range<u32>| {
            let (rule, message) = if self.can_ignore {
                (
                    NO_TS_COMMENT,
                    "This comment hides type errors. Fix the error instead.",
                )
            } else {
                (
                    IGNORES,
                    "This comment turns off errors, which `--no-ignores` does not allow. Fix the error instead.",
                )
            };
            let mut problem =
                Problem::new(rule, message.to_owned(), file, Range { start: 0, end: 0 });
            (problem.start, problem.end) = (place.start, place.end);
            (problem.line, problem.column) = written.line_and_column(place.start);
            (problem.end_line, problem.end_column) = written.line_and_column(place.end);
            problem
        };
        found.into_iter().map(to_problem).collect()
    }

    /// Imports of files that nothing reads, although a declaration such as `declare module "*.vue"` hides that.
    fn unread_imports(&self, file: &'a File) -> Vec<Problem> {
        let unread = file.imports().filter(|&specifier| {
            let path = specifier.text();
            let is_relative = path.starts_with('.');
            has_other_extension(path)
                && path.contains('/')
                && !path.contains(':')
                && self.context.is_unknown_import(specifier)
                && self.program.resolved_module(specifier).is_none()
                && (!is_relative || System::file_exists(&join(folder_of(&file.file_name), path)))
        });
        let to_problem = |specifier: Node| {
            let path = specifier.text();
            let message = format!(
                "Nothing reads `{path}`, so nothing checks it. Add a content mapper for such files to `contentMappers` in the tsconfig.json, or say in `effects` what importing it does."
            );
            Problem::new(TYPES, message, file, specifier.into())
        };
        unread.map(to_problem).collect()
    }

    /// Takes files until there are none left. `taken` is about each part of them.
    fn take_files(
        &self,
        taken: &[AtomicBool],
        names: &[String],
        declarations: &Declarations,
    ) -> Result<Vec<Problem>, String> {
        let mut problems = vec![];
        self.take_parts(taken, names, |names| {
            for name in names {
                problems.extend(self.check(name, declarations)?);
            }
            Ok(())
        })?;
        Ok(problems)
    }

    fn take_parts(
        &self,
        taken: &[AtomicBool],
        names: &[String],
        mut work: impl FnMut(&[String]) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut parts: Vec<_> = names.chunks(CHUNK).zip(taken).collect();
        // Another thread starts elsewhere, and in the end they help each other.
        let first = self.worker.first_of(parts.len());
        parts.rotate_left(first);
        for (names, is_taken) in parts {
            if !is_taken.swap(true, Ordering::Relaxed) {
                work(names)?;
            }
        }
        Ok(())
    }

    /// Options of TypeScript that the project needs.
    fn mistake_in_options(&self, config_file: &str) -> Option<Problem> {
        if !self.selector.needs_options(config_file) {
            return None;
        }
        let message = mistake_in(self.program.options().as_object()?)?;
        Some(Problem {
            rule: OPTIONS.to_owned(),
            message,
            details: None,
            file_name: config_file.to_owned(),
            start: 0,
            end: 0,
            library: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
        })
    }

    /// A linter hears nothing of type errors. Without this, a file for which a content mapper fails would seem to be fine.
    fn check_mappers(&self) -> Result<(), String> {
        let errors = self.program.setup_diagnostics().into_iter();
        let mut texts = errors.map(|error| error.text);
        let is_about_mapper = |text: &String| text.to_lowercase().contains("content mapper");
        texts.find(is_about_mapper).map_or(Ok(()), Err)
    }

    /// Finds type errors in files until there are none left, as [`take_files`](Self::take_files) does.
    fn take_type_errors(&self, taken: &[AtomicBool], names: &[String]) -> Vec<Diagnostic> {
        let mut errors = vec![];
        self.take_parts(taken, names, |names| {
            errors.extend(self.program.type_diagnostics(names));
            Ok(())
        })
        .expect("this never fails");
        // Before any rule asks something, which could find errors in places that do not matter.
        errors.extend(self.program.global_diagnostics());
        errors
    }

    fn to_problems(&self, errors: Vec<Diagnostic>) -> Vec<Problem> {
        let to_problem = |error: Diagnostic| {
            let place = self.place_of(&error);
            let related = error.related_information.iter().filter_map(|related| {
                related.file_name.as_ref()?;
                Some(Related {
                    place: self.place_of(related),
                    message: related.full_text(),
                })
            });
            let text = error.full_text();
            // One line for each problem, for tools that read them.
            let lines: Vec<_> = text.lines().map(str::trim).collect();
            let message = format!("{} (TS{})", lines.join(" "), error.code);
            let details = Details {
                label: Some(format!("TS{}", error.code)),
                related: related.collect(),
                text,
                help: None,
            };
            let Location {
                file_name,
                line,
                column,
                end_line,
                end_column,
            } = place;
            Problem {
                rule: TYPES.to_owned(),
                message,
                details: Some(Box::new(details)),
                file_name,
                start: error.pos,
                end: error.end,
                library: None,
                line,
                column,
                end_line,
                end_column,
            }
        };
        errors.into_iter().map(to_problem).collect()
    }

    fn place_of(&self, error: &Diagnostic) -> Location {
        let name = error.file_name.as_deref();
        let file = name.and_then(|name| self.program.file(name));
        let place = |position: u32| {
            let first_line = (1, position as usize + 1);
            // TypeScript already gives the place in the file that somebody wrote.
            file.map_or(first_line, |file| match &file.written {
                Some(written) => written.line_and_column(position),
                None => file.line_and_column(position),
            })
        };
        let (line, column) = place(error.pos);
        let (end_line, end_column) = place(error.end);
        Location {
            file_name: error.file_name.clone().unwrap_or_default(),
            line,
            column,
            end_line,
            end_column,
        }
    }
}

fn session_of(input: &str) -> Result<Session, String> {
    read_input(input)?.start_typescript()
}

fn is_code(file_name: &str) -> bool {
    static CODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.[cm]?tsx?$").expect("it is valid"));
    static TYPES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.d\.([^.]+\.)?[cm]?ts$").expect("it is valid"));
    CODE.is_match(file_name) && !TYPES.is_match(file_name)
}

/// What a question to TypeScript, or the code itself, stops at. Nothing may count as checked then.
fn without_panic<Answer>(work: impl FnOnce() -> Result<Answer, String>) -> Result<Answer, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|error| {
        let text = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied());
        Err(text.unwrap_or("the checker stopped").to_owned())
    })
}

pub struct ProjectResult {
    pub problems: Vec<Problem>,
    /// The files that were checked.
    pub files: Vec<String>,
}

/// Which parts of the files are taken.
fn parts_of(names: &[String]) -> Vec<AtomicBool> {
    let parts = names.len().div_ceil(CHUNK);
    (0..parts).map(|_| AtomicBool::default()).collect()
}

/// `workers` is how many threads to use, besides this one.
///
/// More than one thread already reads several libraries at once. With one, this first finds out
/// which ones are missing, reads those together, and then checks the project again.
pub fn check_project(
    input: &str,
    config_file: &str,
    workers: Option<usize>,
    can_ignore: bool,
    cache: Option<&Arc<Cache>>,
    is_last: bool,
) -> Result<ProjectResult, String> {
    let at_once = workers.map_or_else(System::processors, |workers| workers + 1);
    let check = |plans| {
        check_once(
            input,
            config_file,
            workers,
            can_ignore,
            cache,
            plans,
            is_last,
        )
    };
    let result = check(at_once > 1);
    let missing = cache.map(|cache| cache.take_plan()).unwrap_or_default();
    match cache {
        Some(cache) if !missing.is_empty() => {
            cache.read_all(input, &missing, at_once)?;
            check(false)
        }
        _ => result,
    }
}

/// With `plans`, one thread leaves libraries that are missing for later.
fn check_once(
    input: &str,
    config_file: &str,
    workers: Option<usize>,
    can_ignore: bool,
    cache: Option<&Arc<Cache>>,
    plans: bool,
    is_last: bool,
) -> Result<ProjectResult, String> {
    if let Some(cache) = cache {
        cache.start_project();
    }
    let worker = Worker {
        count: 1,
        generator: cache.map(|cache| cache.clone() as Arc<dyn Generator>),
        ..Worker::default()
    };
    without_panic(|| {
        let own = read_input(input)?;
        let others_for = |files: usize| {
            workers.unwrap_or_else(|| {
                let fitting = System::processors().min((own.memory / MEMORY) as usize);
                if files < WORTH_IT {
                    0
                } else {
                    fitting.saturating_sub(1)
                }
            })
        };
        let shared = if own.uses_official {
            None
        } else {
            let texts = own.texts.clone();
            Some(SharedProject::open(
                config_file,
                texts,
                own.runs_external_code,
                |files| others_for(files) + 1,
            )?)
        };
        let shared = shared.as_ref();
        if let Some(shared) = shared {
            shared
                .read_ahead()
                .map_err(|error| format!("a thread did not start: {error}"))?;
        }
        // After a plan, everything can be checked once more. Only a single thread makes one.
        let can_plan =
            plans && cache.is_some() && shared.is_none_or(|shared| shared.threads() == 1);
        let is_last = is_last && !can_plan;
        with_project(
            input,
            config_file,
            shared,
            worker.clone(),
            can_ignore,
            is_last,
            |project| {
                let mut names = project.files_to_check();
                let declarations = match cache {
                    Some(cache) if names.iter().any(|name| project.compares_declarations(name)) => {
                        let at_once =
                            workers.map_or_else(System::processors, |workers| workers + 1);
                        Declarations::of(
                            project.program,
                            &session_of(input)?,
                            cache,
                            &names,
                            at_once,
                        )
                    }
                    _ => Declarations::default(),
                };
                if let Some(files) = &own.files {
                    names.retain(|name| files.contains(name));
                }
                let others =
                    shared.map_or_else(|| others_for(names.len()), |shared| shared.threads() - 1);
                if let Some(cache) = cache.filter(|_| plans && others == 0) {
                    cache.start_plan();
                }
                let finds_types = own.files.is_none() && !own.is_for_linter;
                // The official TypeScript finds all type errors at once.
                let with_types = match shared {
                    Some(_) if finds_types => {
                        let known: HashSet<_> = names.iter().collect();
                        let all = project.program.all_file_names().iter();
                        let others = all.filter(|name| !known.contains(name));
                        names.iter().chain(others).cloned().collect()
                    }
                    _ => vec![],
                };
                // Files that use each other are mostly in the same folder. If one thread gets those,
                // there is less that two threads have to find out. For the same reason, each thread
                // finds the type errors in about the same files that it checks later.
                let (taken, taken_types) = (parts_of(&names), parts_of(&with_types));
                let check = |project: &Project| {
                    let errors = if shared.is_some() && finds_types {
                        project.take_type_errors(&taken_types, &with_types)
                    } else {
                        vec![]
                    };
                    Ok((errors, project.take_files(&taken, &names, &declarations)?))
                };
                // Without other threads, a plan does the same.
                let can_read = others > 0 && !own.is_frozen && !cfg!(target_os = "wasi");
                let ahead = cache
                    .filter(|_| can_read)
                    .map(|cache| (cache, Arc::new(Ahead::default())));
                let imports = ahead.as_ref().map(|_| project.library_imports(&names));
                let imports = &imports.unwrap_or_default();
                let problems = thread::scope(|scope| {
                    let _ending = ahead.as_ref().map(|(cache, ahead)| {
                        let read = move || cache.read_ahead(ahead, input, imports, others + 1);
                        if spawn_deep(scope, read).is_ok() {
                            cache.read_with(Some(ahead));
                        }
                        ahead.ending()
                    });
                    let work = |index: usize| {
                        let worker = Worker {
                            index,
                            count: others + 1,
                            ..worker.clone()
                        };
                        let check = &check;
                        move || {
                            without_panic(|| {
                                with_project(
                                    input,
                                    config_file,
                                    shared,
                                    worker,
                                    can_ignore,
                                    is_last,
                                    check,
                                )
                            })
                        }
                    };
                    let running = (1..=others).map(|index| spawn_deep(scope, work(index)));
                    let running: Vec<_> = running
                        .collect::<Result<_, _>>()
                        .map_err(|error| format!("a thread did not start: {error}"))?;
                    let mut setup_errors = vec![];
                    let mut type_errors = vec![];
                    if finds_types {
                        setup_errors = project.program.setup_diagnostics();
                        if shared.is_none() {
                            type_errors = project.program.type_diagnostics(&[]);
                            type_errors.extend(project.program.global_diagnostics());
                        }
                    } else if own.is_for_linter {
                        project.check_mappers()?;
                    }
                    let mut found = vec![];
                    // Without files, it only refers to other projects.
                    if (own.files.is_none() || own.is_for_linter) && !names.is_empty() {
                        found.extend(project.mistake_in_options(config_file));
                    }
                    let (errors, problems) = check(project)?;
                    type_errors.extend(errors);
                    found.extend(problems);
                    for thread in running {
                        let (errors, problems) =
                            thread.join().map_err(|_| "a thread stopped")??;
                        type_errors.extend(errors);
                        found.extend(problems);
                    }
                    // Some errors are about two files, and found in both.
                    type_errors.sort();
                    type_errors.dedup();
                    setup_errors.extend(type_errors);
                    let mut problems = project.to_problems(setup_errors);
                    problems.extend(found);
                    Ok::<_, String>(problems)
                });
                if let Some((cache, _)) = ahead {
                    cache.read_with(None);
                }
                if let Some(shared) = shared {
                    shared.record_mappers();
                }
                let mut problems = problems?;
                problems.sort_by(|a, b| (&a.file_name, a.start).cmp(&(&b.file_name, b.start)));
                Ok(ProjectResult {
                    problems,
                    files: names
                        .into_iter()
                        .filter(|name| is_code(name) || project.mapped_file(name).is_some())
                        .collect(),
                })
            },
        )
    })
}
