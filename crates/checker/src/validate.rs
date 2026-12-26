//! `pure-program validate`: finds what the declarations of libraries say that is not true.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use indexmap::{IndexMap, IndexSet};
use pure_analysis::{
    Comparable, Import, Location, Mismatch, Target, compare_declarations, installed_at, join,
    package_id_of, relative,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::generate::{ask_apart, workers_for};
use crate::installed::Finder;
use crate::project::Input;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Validate {
    root: String,
    /// The folders of the packages to look in.
    folders: Vec<String>,
    /// Import paths. Without any, those that the code imports.
    names: Vec<String>,
}

/// An import path of a library in one of its versions.
struct Task {
    import: Import,
    version: String,
}

/// Finds the import paths. If packages have the same version of a library, one of them is enough.
fn find_tasks(finder: &Finder, task: &Validate, folders: &[String]) -> Result<Vec<Task>, String> {
    let used;
    let names: Vec<&String> = if task.names.is_empty() {
        used = finder.used(&task.folders)?;
        used.keys().collect()
    } else {
        task.names.iter().collect()
    };
    let mut found = IndexMap::new();
    for specifier in names {
        let modules = finder.installed(specifier);
        if modules.is_empty() {
            return Err(format!(
                "The JavaScript of {specifier} was not found. Is it installed?"
            ));
        }
        for folder in folders {
            let from = join(folder, "index.ts");
            let Some(module) = finder.files.find_library(specifier, &from) else {
                continue;
            };
            let script = module.resolved_file_name.clone();
            let is_meant = modules
                .iter()
                .any(|module| module.resolved_file_name == script);
            if is_meant {
                found
                    .entry((specifier.clone(), script.clone()))
                    .or_insert_with(|| Task {
                        import: Import {
                            folder: folder.clone(),
                            specifier: specifier.clone(),
                            script,
                        },
                        version: package_id_of(&module).version,
                    });
            }
        }
    }
    Ok(found.into_values().collect())
}

/// What the process for one import path answers.
pub fn compare(own: &Input, target: Target, import: &Import) -> Result<Value, String> {
    let found = compare_declarations(&own.start_typescript()?, import, target)?;
    serde_json::to_value(found).map_err(|error| error.to_string())
}

/// A place, from the folder of the package.
fn place(location: &Location) -> String {
    let Location { file, line, column } = location;
    let folder = installed_at(file).unwrap_or("/");
    let name = folder
        .rsplit_once("/node_modules/")
        .map_or("", |(_, name)| name);
    format!("{name}/{}:{line}:{column}", relative(folder, file))
}

fn lines_for(mismatch: &Mismatch) -> Vec<String> {
    let mut lines = vec![format!("  `{}` {}", mismatch.name, mismatch.problem)];
    for (title, location) in [("declared", &mismatch.declared), ("code", &mismatch.code)] {
        if let Some(location) = location {
            lines.push(format!("    {title}: {}", place(location)));
        }
    }
    lines
}

/// Returns the import paths with mistakes, and those that could not be compared because of an error.
pub fn validate(
    own: &Input,
    target: Target,
    task: &Validate,
    input: &Value,
    print: &mut dyn FnMut(&str),
) -> Result<IndexSet<String>, String> {
    let folders: IndexSet<_> = [&own.folder].into_iter().chain(&task.folders).collect();
    let folders: Vec<_> = folders.into_iter().cloned().collect();
    let tasks = {
        let session = own.start_typescript()?;
        let finder = Finder::new(&session, &task.root, &folders, target);
        find_tasks(&finder, task, &folders)?
    };
    let next = AtomicUsize::new(0);
    let answers = Mutex::new(IndexMap::new());
    std::thread::scope(|scope| {
        for _ in 0..workers_for(own.memory, tasks.len()) {
            scope.spawn(|| {
                while let Some((position, task)) = {
                    let position = next.fetch_add(1, Ordering::Relaxed);
                    tasks.get(position).map(|task| (position, task))
                } {
                    let answer = ask_apart::<Comparable>(input, json!({ "compare": task.import }));
                    let mut answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
                    answers.insert(position, answer);
                }
            });
        }
    });
    let mut answers = answers.into_inner().unwrap_or_else(PoisonError::into_inner);
    answers.sort_unstable_keys();
    let mut failed = IndexSet::new();
    let mut is_any_compared = false;
    for (task, answer) in tasks.iter().zip(answers.into_values()) {
        let specifier = &task.import.specifier;
        let title = format!("{specifier} {}", task.version);
        match answer {
            Err(error) => {
                print(&format!("{title}: {error}"));
                failed.insert(specifier.clone());
            }
            Ok(Comparable::Nothing { reason }) => {
                print(&format!("{title}: not compared, because {reason}"));
            }
            Ok(Comparable::Compared {
                declared,
                known,
                mismatches,
            }) => {
                let count = mismatches.len();
                print(&format!(
                    "{title}: {count} {}, and the code says what {known} of {declared} exports are",
                    if count == 1 { "mistake" } else { "mistakes" }
                ));
                for line in mismatches.iter().flat_map(lines_for) {
                    print(&line);
                }
                is_any_compared = true;
                if count > 0 {
                    failed.insert(specifier.clone());
                }
            }
        }
    }
    if is_any_compared && failed.is_empty() {
        print("No mistakes were found in the declarations.");
    }
    Ok(failed)
}
