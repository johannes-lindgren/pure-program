//! The command: what it is asked for, and how it tells what it found.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use indexmap::{IndexMap, IndexSet};
use pure_analysis::{ContentMappers, folder_of, join, relative};
use pure_correctness::WRONG_DECLARATION;
use serde_json::{Value, json};

use crate::cache::Cache;
use crate::project::{Input, ProjectResult, TYPES, check_project, read_input};
use crate::rule::Problem;
use crate::sarif::sarif;

const HELP: &str = r#"Usage: pure-program check [<folder or tsconfig.json>...] [--no-ignores]
                          [--format sarif] [--workers <number>]
                          [--frozen] [--runExternalCode] [--tsc]

Finds type errors, effects that are not allowed, and unsafe code such as type
assertions. "check" in pure-program.config.ts says which rules run where.

  --workers <number>  How many threads to use besides the first one. By default,
                      that depends on the project and the computer.
  --no-ignores        Comments that turn off errors, such as @ts-ignore, are
                      errors themselves.
  --format sarif      Prints the problems as SARIF, which GitHub and other tools
                      can read.
  --frozen            Libraries whose effects are not known yet, or out of date,
                      are errors, instead of working those out. For CI, if you
                      commit the files with the effects.
  --runExternalCode   Lets TypeScript run the packages in "contentMappers" of a
                      tsconfig.json, which read files such as .vue. The same as
                      for tsc.
  --tsc               Uses the official TypeScript 7.1, which is slower, instead
                      of tsrs, a port to Rust that is part of this command."#;

#[derive(Default)]
struct Options {
    paths: Vec<String>,
    workers: Option<usize>,
    is_sarif: bool,
    forbids_ignores: bool,
    runs_external_code: bool,
    uses_official: bool,
    is_frozen: bool,
    is_help: bool,
}

fn read_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg, None),
        };
        match (name, value) {
            ("--help" | "-h", None) => options.is_help = true,
            ("--runExternalCode", None) => options.runs_external_code = true,
            ("--frozen", None) => options.is_frozen = true,
            ("--tsc", None) => options.uses_official = true,
            ("--no-ignores", None) => options.forbids_ignores = true,
            ("--format", value) => {
                let value = value.or_else(|| rest.next());
                options.is_sarif = match value {
                    Some("sarif") => true,
                    Some("text") => false,
                    _ => return Err("--format has to be sarif or text".to_owned()),
                };
            }
            ("--workers", value) => {
                let value = value
                    .or_else(|| rest.next())
                    .ok_or("Option '--workers <value>' argument missing")?;
                let workers = value.parse();
                options.workers = Some(workers.map_err(|_| "--workers needs a whole number")?);
            }
            ("--", None) => options.paths.extend(rest.by_ref().map(str::to_owned)),
            _ if arg.starts_with('-') && arg != "-" => {
                return Err(format!("Unknown option '{name}'"));
            }
            _ => options.paths.push(arg.to_owned()),
        }
    }
    Ok(options)
}

fn config_in(path: String) -> Result<String, String> {
    let found = if Path::new(&path).is_dir() {
        join(&path, "tsconfig.json")
    } else {
        path
    };
    if Path::new(&found).exists() {
        Ok(found)
    } else {
        Err(format!("There is no {found}"))
    }
}

fn read_json(input: &Input, path: &str) -> Result<Value, String> {
    let text = pure_typescript::System::read_file(path)
        .ok_or_else(|| format!("{path}: Cannot read file '{path}'."))?;
    // Most have no comments.
    serde_json::from_str(&text).or_else(|_| {
        let session = input.start_typescript()?;
        session
            .parse_config(path, &text)
            .map_err(|error| format!("{path}: {error}"))
    })
}

/// A `tsconfig.json` can have no files itself, and only refer to others.
fn add_projects(input: &Input, path: String, found: &mut IndexSet<String>) -> Result<(), String> {
    if found.contains(&path) {
        return Ok(());
    }
    let config = read_json(input, &path)?;
    found.insert(path.clone());
    let references = config.get("references").and_then(Value::as_array);
    let paths = references
        .into_iter()
        .flatten()
        .filter_map(|each| each.get("path").and_then(Value::as_str));
    for reference in paths {
        let target = join(folder_of(&path), reference);
        let target = if target.ends_with(".json") {
            target
        } else {
            join(&target, "tsconfig.json")
        };
        add_projects(input, target, found)?;
    }
    Ok(())
}

/// Keeps one problem for each library without effects, since one command solves all of them.
fn once_per_library(mut problems: Vec<Problem>) -> Vec<Problem> {
    // Whether its declarations are true is another question.
    let key = |problem: &Problem| {
        let library = problem.library.clone()?;
        Some((library, problem.rule == WRONG_DECLARATION))
    };
    let mut counts: HashMap<_, usize> = HashMap::new();
    for library in problems.iter().filter_map(key) {
        *counts.entry(library).or_default() += 1;
    }
    problems.retain_mut(|problem| {
        let Some(library) = key(problem) else {
            return true;
        };
        match counts.remove(&library) {
            None => false,
            Some(1) => true,
            Some(count) => {
                let others = self::count(count - 1, "other place");
                problem.message += &format!(" So does code at {others}.");
                true
            }
        }
    });
    problems
}

fn count(number: usize, name: &str) -> String {
    let end = if number == 1 { "" } else { "s" };
    format!("{number} {name}{end}")
}

fn text_of(problem: &Problem, folder: &str) -> String {
    let Problem {
        rule,
        message,
        file_name,
        line,
        column,
        ..
    } = problem;
    if file_name.is_empty() {
        format!("tsconfig.json {message} [{rule}]")
    } else {
        let path = relative(folder, file_name);
        format!("{path}:{line}:{column} {message} [{rule}]")
    }
}

/// The input, with what the arguments add to it.
fn with_options(input: &str, options: &Options) -> Result<String, String> {
    let mut input: Value = serde_json::from_str(input).map_err(|error| error.to_string())?;
    for (name, is_on) in [
        ("runsExternalCode", options.runs_external_code),
        ("usesOfficial", options.uses_official),
        ("isFrozen", options.is_frozen),
    ] {
        if is_on {
            input[name] = Value::Bool(true);
        }
    }
    Ok(input.to_string())
}

fn add_files_with(extension: &str, folder: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && name != "node_modules" && !name.starts_with('.') => {
                add_files_with(extension, &entry.path(), found);
            }
            Ok(kind) if kind.is_file() && name.ends_with(extension) => {
                found.push(entry.path().to_string_lossy().replace('\\', "/"));
            }
            _ => {}
        }
    }
}

/// Files that nothing read, although the settings say what reads them. `checked` are those that were.
fn unread_files<'f>(
    mappers: &ContentMappers,
    folders: impl Iterator<Item = &'f str> + Clone,
    checked: &IndexSet<String>,
) -> Vec<Problem> {
    let mut problems = vec![];
    for (package, extension) in mappers
        .iter()
        .flat_map(|(package, mapper)| mapper.extensions.iter().map(move |each| (package, each)))
    {
        // If it reads some of them, the project can choose which.
        if checked.iter().any(|name| name.ends_with(extension)) {
            continue;
        }
        let mut files = vec![];
        for folder in folders.clone() {
            add_files_with(extension, Path::new(folder), &mut files);
        }
        files.sort();
        files.dedup();
        let Some(first) = files.first() else {
            continue;
        };
        let others = match files.len() - 1 {
            0 => String::new(),
            others => format!(" The same goes for {}.", count(others, "other file")),
        };
        problems.push(Problem {
            rule: TYPES.to_owned(),
            message: format!("Nothing reads this file, so nothing checks it. Install {package}, add `\"contentMappers\": [{{ \"package\": \"{package}\" }}]` to the tsconfig.json, and use --runExternalCode.{others}"),
            file_name: first.clone(),
            start: 0,
            end: 0,
            library: None,
            line: 1,
            column: 1,
            end_line: 1,
            end_column: 1,
        });
    }
    problems
}

fn check(args: &[String], input: &str, print: &mut dyn FnMut(&str)) -> Result<i32, String> {
    let options = read_options(args)?;
    if options.is_help {
        print(HELP);
        return Ok(0);
    }
    let start = Instant::now();
    let input = &with_options(input, &options)?;
    let own = read_input(input)?;
    let folder = &own.folder;
    let mut configs = IndexSet::new();
    let paths = if options.paths.is_empty() {
        vec![".".to_owned()]
    } else {
        options.paths
    };
    for path in paths {
        let path = config_in(join(folder, &path.replace('\\', "/")))?;
        add_projects(&own, path, &mut configs)?;
    }

    let mut caches = HashMap::new();
    // A file can be in more than one project.
    let mut problems = IndexMap::new();
    let mut files = IndexSet::new();
    for (index, config_file) in configs.iter().enumerate() {
        let settings = &own.config.settings;
        // If this project has none, checking it says so.
        let target = settings
            .clone()
            .for_project(config_file)
            .map_or_else(|_| settings.target(), |settings| settings.target());
        let cache = caches
            .entry(target)
            .or_insert_with(|| Cache::of(&own, target).map(Arc::new));
        let ProjectResult {
            problems: found,
            files: checked,
        } = check_project(
            input,
            config_file,
            options.workers,
            !options.forbids_ignores,
            cache.as_ref(),
            index + 1 == configs.len(),
        )?;
        files.extend(checked);
        for problem in found {
            let key = (
                problem.file_name.clone(),
                problem.start,
                problem.rule.clone(),
                problem.message.clone(),
            );
            problems.insert(key, problem);
        }
    }
    if own.files.is_none() && !own.is_for_linter {
        let mappers = &own.config.settings.content_mappers;
        let with_problem: IndexSet<_> = problems
            .values()
            .map(|problem: &Problem| problem.file_name.clone())
            .collect();
        for problem in unread_files(mappers, configs.iter().map(|name| folder_of(name)), &files) {
            // If its content mapper failed, TypeScript already said so.
            if with_problem.contains(&problem.file_name) {
                continue;
            }
            problems.insert(
                (
                    problem.file_name.clone(),
                    0,
                    TYPES.to_owned(),
                    String::new(),
                ),
                problem,
            );
        }
    }
    let all = once_per_library(problems.into_values().collect());
    if own.is_for_linter {
        print(&json!({ "files": files, "problems": all }).to_string());
    } else if options.is_sarif {
        print(&sarif(&all, &own.descriptions).to_string());
    } else {
        for problem in &all {
            print(&text_of(problem, folder));
        }
        if files.is_empty() {
            let names: Vec<_> = configs.iter().map(|name| relative(folder, name)).collect();
            return Err(format!(
                "There are no TypeScript files in {}",
                names.join(", ")
            ));
        }
        if !all.is_empty() {
            print("");
        }
        print(&format!(
            "{} in {} ({:.1} s)",
            count(all.len(), "problem"),
            count(files.len(), "file"),
            start.elapsed().as_secs_f64()
        ));
    }
    Ok(i32::from(!all.is_empty()))
}

/// What stops an answer is caught where it matters, and told there.
pub fn keep_panics_quiet() {
    if std::env::var_os("RUST_BACKTRACE").is_none() {
        std::panic::set_hook(Box::new(|_| {}));
    }
}

/// Runs the command, and returns the exit code: 1 for problems in the code, 2 if it could not be checked.
pub fn run(args: &[String], input: &str, print: &mut dyn FnMut(&str)) -> i32 {
    keep_panics_quiet();
    check(args, input, print).unwrap_or_else(|error| {
        print(&format!("Error: {error}"));
        2
    })
}
