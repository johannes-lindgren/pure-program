//! What a rule is. Each looks at one thing.

use std::cell::RefCell;

use pure_analysis::Missing;
use pure_correctness::Correctness;
use pure_typescript::{File, Node, Program};
use serde::Serialize;

use crate::declarations::Declarations;
use crate::purity::Purity;

/// Part of a file, as TypeScript counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: u32,
    pub end: u32,
}

impl From<Node<'_>> for Range {
    fn from(node: Node) -> Self {
        Self {
            start: node.start(),
            end: node.end(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub rule: String,
    pub message: String,
    pub file_name: String,
    pub start: u32,
    pub end: u32,
    /// The import path of a library, if the problem is that nothing says what it does. One command solves all of those.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// From 1.
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl Problem {
    pub fn new(rule: &str, message: String, file: &File, place: Range) -> Self {
        let (line, column) = file.line_and_column(place.start);
        let (end_line, end_column) = file.line_and_column(place.end);
        Self {
            rule: rule.to_owned(),
            message,
            file_name: file.file_name.clone(),
            start: place.start,
            end: place.end,
            library: None,
            line,
            column,
            end_line,
            end_column,
        }
    }
}

/// What a rule can use while it looks at a file.
pub struct FileContext<'c, 'a> {
    pub file: &'a File,
    pub program: &'a Program<'a>,
    /// Answers questions about effects.
    pub purity: &'c Purity<'a>,
    /// Finds what is probably a mistake.
    pub correctness: &'c Correctness<'a>,
    /// What libraries say about themselves that is not true.
    pub declarations: &'c Declarations,
    problems: RefCell<Vec<Problem>>,
}

impl<'c, 'a> FileContext<'c, 'a> {
    pub fn new(
        file: &'a File,
        program: &'a Program<'a>,
        purity: &'c Purity<'a>,
        correctness: &'c Correctness<'a>,
        declarations: &'c Declarations,
    ) -> Self {
        Self {
            file,
            program,
            purity,
            correctness,
            declarations,
            problems: RefCell::default(),
        }
    }

    pub fn into_problems(self) -> Vec<Problem> {
        self.problems.into_inner()
    }

    pub fn report(&self, rule: &dyn Rule, place: impl Into<Range>, message: String) {
        self.report_error(rule.name(), place, message);
    }

    /// For a rule whose errors have names of their own.
    pub fn report_error(&self, name: &str, place: impl Into<Range>, message: String) {
        let problem = Problem::new(name, message, self.file, place.into());
        self.problems.borrow_mut().push(problem);
    }

    /// For a library that a check with `--frozen` may not read.
    pub fn report_library(&self, name: &str, place: Node, message: String, library: &str) {
        let mut problem = Problem::new(name, message, self.file, place.into());
        problem.library = Some(library.to_owned());
        self.problems.borrow_mut().push(problem);
    }

    /// If a library has no effects, only that is reported, and what to do about it.
    pub fn report_unless_missing(
        &self,
        rule: &dyn Rule,
        place: impl Into<Range>,
        message: String,
        missing: Option<&Missing>,
    ) {
        let message = missing.map_or(message, |missing| missing.message.clone());
        let mut problem = Problem::new(rule.name(), message, self.file, place.into());
        problem.library = missing.map(|missing| missing.library.clone());
        self.problems.borrow_mut().push(problem);
    }
}

/// An error is about the settings, and stops the command.
pub type Checked = Result<(), String>;

/// A rule with its options.
pub trait Rule {
    /// The name in the config.
    fn name(&self) -> &'static str;

    /// The names of its errors, which comments use.
    fn errors(&self) -> Vec<&'static str> {
        vec![self.name()]
    }

    /// Looks at a file as a whole.
    fn check_file(&self, _: &FileContext) -> Checked {
        Ok(())
    }

    /// Looks at each place in the code, after the file as a whole.
    fn check_node<'a>(&self, _: Node<'a>, _: &FileContext<'_, 'a>) -> Checked {
        Ok(())
    }
}
