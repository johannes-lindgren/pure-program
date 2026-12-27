//! Keeps what checks found, so that a project in which nothing changed does not have to be checked again.
//!
//! A result counts as long as the input, this program, and everything that the check asked the
//! disk are the same. There is one file for each project, which the next check replaces.

use std::panic::{AssertUnwindSafe, catch_unwind};

use pure_typescript::{Answers, Recording, System, hash_of};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cache::write;
use crate::project::{Input, ProjectResult};
use crate::rule::{Details, Problem};

/// Changes with the code of this program, and with the packages that it consists of.
const PROGRAM: &str = env!("PURE_PROGRAM_SOURCE");

pub struct Results {
    folder: String,
    /// All that decides the result, apart from the project and the disk.
    input: String,
    /// Different options lead to files of their own, since people take turns with those.
    options: String,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    /// What it is a result of.
    source: String,
    answers: Answers,
    /// The output leaves out the details of a problem.
    problems: Vec<(Problem, Option<Box<Details>>)>,
    files: Vec<String>,
}

impl Results {
    /// `None` if nobody wants that, or if the result depends on more than files.
    pub fn of(input: &Input, text: &str, can_ignore: bool) -> Option<Self> {
        let folder = input.results.clone()?;
        let is_whole = input.texts.is_empty() && input.files.is_none();
        if input.uses_official || !is_whole {
            return None;
        }
        let mut content: Value = serde_json::from_str(text).ok()?;
        let fields = content.as_object_mut()?;
        // The same goes for the number of threads: the result does not depend on it.
        fields.retain(|name, _| !["memory", "results", "typescript"].contains(&name.as_str()));
        let options = [
            can_ignore,
            input.runs_external_code,
            input.is_frozen,
            input.is_for_linter,
            System::is_case_sensitive(),
        ];
        Some(Self {
            folder,
            input: content.to_string(),
            options: options.map(|is_on| if is_on { "1" } else { "0" }).concat(),
        })
    }

    fn name_of(&self, config_file: &str) -> String {
        let parts = [config_file, &self.options].map(str::as_bytes);
        format!("{}.json", &hash_of(parts)[..32])
    }

    fn source_of(&self, config_file: &str) -> String {
        hash_of([PROGRAM, config_file, &self.options, &self.input].map(str::as_bytes))
    }

    fn read(&self, config_file: &str) -> Option<ProjectResult> {
        let path = format!("{}/{}", self.folder, self.name_of(config_file));
        let kept: Kept = serde_json::from_slice(&System::read_bytes(&path)?).ok()?;
        let is_current =
            || kept.source == self.source_of(config_file) && kept.answers.are_current();
        // Whatever is in the file, the project can still be checked.
        if !catch_unwind(AssertUnwindSafe(is_current)).unwrap_or(false) {
            return None;
        }
        let problems = kept.problems.into_iter();
        let problems = problems.map(|(problem, details)| Problem { details, ..problem });
        Some(ProjectResult {
            problems: problems.collect(),
            files: kept.files,
        })
    }

    /// If this fails, the next check only takes longer.
    fn write(&self, config_file: &str, answers: Answers, result: &ProjectResult) {
        let problems = result.problems.iter();
        let kept = Kept {
            source: self.source_of(config_file),
            answers,
            problems: problems
                .map(|problem| (problem.clone(), problem.details.clone()))
                .collect(),
            files: result.files.clone(),
        };
        if let Ok(text) = serde_json::to_string(&kept) {
            let _ = write(&self.folder, &self.name_of(config_file), &text);
        }
    }

    /// The result of the last check if it still counts, and otherwise that of a new one.
    pub fn get(
        &self,
        config_file: &str,
        check: impl FnOnce() -> Result<ProjectResult, String>,
    ) -> Result<ProjectResult, String> {
        if let Some(known) = self.read(config_file) {
            return Ok(known);
        }
        // A new folder would already be a change of the one around it.
        let _ = std::fs::create_dir_all(&self.folder);
        let recording = Recording::start();
        let result = check()?;
        if let Some(answers) = recording.and_then(Recording::finish) {
            self.write(config_file, answers, &result);
        }
        Ok(result)
    }
}
