//! Checks all files of a TypeScript project.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use pure_analysis::{Analysis, Context, Room, Settings, VueScript, Worker, vue_scripts};
use pure_correctness::Correctness;
use pure_typescript::{Diagnostic, Program, Session, Store, find_executable, spawn_deep};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::check::check_file;
use crate::config::Selector;
use crate::options::{OPTIONS, mistake_in};
use crate::purity::Purity;
use crate::rule::{Problem, Rule};
use crate::rules::correctness::CORRECTNESS;

/// The name in the place of a rule, for errors of TypeScript itself.
const TYPES: &str = "types";

/// Milliseconds for each file. An editor has to answer soon, but a command has to
/// give the same answer on a slow machine as on a fast one.
const TIME_LIMIT: f64 = 300_000.0;

/// What one worker does at a time.
const CHUNK: usize = 16;
/// Starting a worker takes about as long as checking this many files.
const WORTH_IT: usize = 150;
/// Bytes. Each has a TypeScript of its own, and everything that it learned about the project.
const MEMORY: u64 = 1 << 31;

/// What Node.js knows, because the config is a program.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Input {
    /// What paths in messages start from.
    pub folder: String,
    /// A folder from which the package `typescript` can be found.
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
        let executable = find_executable(Path::new(&self.typescript))
            .ok_or("TypeScript 7 is not installed for this computer")?;
        Session::start(&executable, &self.folder)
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

/// The input is read again for each thread, since threads share nothing.
fn with_project<Answer>(
    input: &str,
    config_file: &str,
    worker: Worker,
    can_ignore: bool,
    work: impl FnOnce(&Project) -> Result<Answer, String>,
) -> Result<Answer, String> {
    let input = read_input(input)?;
    let session = input.start_typescript()?;
    let store = Store::default();
    let room = Room::default();
    let (scripts, mut texts) = vue_scripts(config_file, &input.texts);
    texts.extend(input.texts);
    let program = Program::open(&store, &session, config_file, texts)?;
    let Config {
        mut settings,
        check,
        folder,
        error,
    } = input.config;
    if let Some(error) = error {
        return Err(error);
    }
    settings.time_limit.get_or_insert(TIME_LIMIT);
    let context = room.context(&store, &session, program, settings, scripts, worker.clone())?;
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
    work(&project)
}

impl Project<'_> {
    fn rules_for(&self, file_name: &str) -> Rc<[Rc<dyn Rule>]> {
        let rules = self
            .selector
            .rules_for(self.context.written_name(file_name));
        let script = self.context.vue_script(file_name);
        if script.is_none_or(|script| script.is_typescript) {
            return rules;
        }
        // Without types, everything would be `any`.
        rules
            .iter()
            .filter(|rule| rule.name() != CORRECTNESS)
            .cloned()
            .collect()
    }

    fn check(&self, file_name: &str) -> Result<Vec<Problem>, String> {
        let Some(file) = self.program.file(file_name) else {
            return Ok(vec![]);
        };
        // Files without code of ours are here only for their comments.
        let rules = if is_code(file_name) {
            self.rules_for(file_name)
        } else {
            Rc::new([])
        };
        let mut problems = check_file(
            file,
            &self.purity,
            &self.correctness,
            &rules,
            self.can_ignore,
        )?;
        if let Some(VueScript {
            file_name, text, ..
        }) = self.context.vue_script(file_name)
        {
            // The last line is ours: it stands for the component.
            let end = text.encode_utf16().count() as u32;
            problems.retain(|problem| problem.start < end);
            for problem in &mut problems {
                problem.file_name.clone_from(file_name);
            }
        }
        Ok(problems)
    }

    /// Takes files until there are none left. `taken` is about each part of them.
    fn take_files(&self, taken: &[AtomicBool], names: &[String]) -> Result<Vec<Problem>, String> {
        let mut problems = vec![];
        let mut parts: Vec<_> = names.chunks(CHUNK).zip(taken).collect();
        // Another thread starts elsewhere, and in the end they help each other.
        let first = self.worker.first_of(parts.len());
        parts.rotate_left(first);
        for (names, is_taken) in parts {
            if !is_taken.swap(true, Ordering::Relaxed) {
                for name in names {
                    problems.extend(self.check(name)?);
                }
            }
        }
        Ok(problems)
    }

    /// Types depend on the template too, so `vue-tsc` has to check these.
    fn is_about_vue(&self, diagnostic: &Diagnostic) -> bool {
        let Some(name) = &diagnostic.file_name else {
            return false;
        };
        if self.context.vue_script(name).is_some() {
            return true;
        }
        // A package can have `.vue` files too, which are read without types.
        let Some(file) = self.program.file(name) else {
            return false;
        };
        let text = file.text.slice(diagnostic.pos, diagnostic.end).trim();
        let path = text
            .strip_prefix(['"', '\''])
            .and_then(|text| text.strip_suffix(['"', '\'']));
        path.filter(|path| path.ends_with(".vue"))
            .is_some_and(|path| self.context.resolve_vue_file(path, name).is_some())
    }

    /// Options of TypeScript that the project needs.
    fn mistake_in_options(&self, config_file: &str) -> Option<Problem> {
        let message = mistake_in(self.program.options().as_object()?)?;
        Some(Problem {
            rule: OPTIONS.to_owned(),
            message,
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

    fn type_errors(&self) -> Vec<Problem> {
        let mut errors = self.program.diagnostics();
        errors.retain(|error| !self.is_about_vue(error));
        let to_problem = |error: Diagnostic| {
            let name = error.file_name.as_deref();
            let file = name.and_then(|name| self.program.file(name));
            let place = |position: u32| {
                let first_line = (1, position as usize + 1);
                file.map_or(first_line, |file| file.line_and_column(position))
            };
            let (line, column) = place(error.pos);
            let (end_line, end_column) = place(error.end);
            Problem {
                rule: TYPES.to_owned(),
                message: format!("{} (TS{})", error.text, error.code),
                file_name: error.file_name.unwrap_or_default(),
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

/// `workers` is how many threads to use, besides this one.
pub fn check_project(
    input: &str,
    config_file: &str,
    workers: Option<usize>,
    can_ignore: bool,
) -> Result<ProjectResult, String> {
    let worker = Worker {
        count: 1,
        ..Worker::default()
    };
    without_panic(|| {
        with_project(input, config_file, worker.clone(), can_ignore, |project| {
            let own = read_input(input)?;
            let written = |name: &str| project.context.written_name(name).to_owned();
            let mut names: Vec<String> = project
                .program
                .file_names()
                .iter()
                .filter(|name| is_code(name) || (!can_ignore && !name.ends_with(".json")))
                .cloned()
                .collect();
            if let Some(files) = &own.files {
                names.retain(|name| files.contains(&written(name)));
            }
            let others = workers.unwrap_or_else(|| {
                let processors = thread::available_parallelism().map_or(1, usize::from);
                let fitting = processors.min((own.memory / MEMORY) as usize);
                if names.len() < WORTH_IT {
                    0
                } else {
                    fitting.saturating_sub(1)
                }
            });
            let parts = names.len().div_ceil(CHUNK);
            let taken: Vec<_> = (0..parts).map(|_| AtomicBool::default()).collect();
            let mut problems = thread::scope(|scope| {
                let work = |index: usize| {
                    let worker = Worker {
                        index,
                        count: others + 1,
                        ..worker.clone()
                    };
                    let (taken, names) = (&taken, &names);
                    let check = |project: &Project| project.take_files(taken, names);
                    move || {
                        without_panic(|| {
                            with_project(input, config_file, worker, can_ignore, check)
                        })
                    }
                };
                let running = (1..=others).map(|index| spawn_deep(scope, work(index)));
                let running: Vec<_> = running
                    .collect::<Result<_, _>>()
                    .map_err(|error| format!("a thread did not start: {error}"))?;
                let is_whole = own.files.is_none();
                let mut problems = vec![];
                if is_whole && !own.is_for_linter {
                    problems = project.type_errors();
                }
                // Without files, it only refers to other projects.
                if (is_whole || own.is_for_linter) && !names.is_empty() {
                    problems.extend(project.mistake_in_options(config_file));
                }
                problems.extend(project.take_files(&taken, &names)?);
                for thread in running {
                    problems.extend(thread.join().map_err(|_| "a thread stopped")??);
                }
                Ok::<_, String>(problems)
            })?;
            problems.sort_by(|a, b| (&a.file_name, a.start).cmp(&(&b.file_name, b.start)));
            Ok(ProjectResult {
                problems,
                files: names
                    .iter()
                    .filter(|name| is_code(name))
                    .map(|name| written(name))
                    .collect(),
            })
        })
    })
}
