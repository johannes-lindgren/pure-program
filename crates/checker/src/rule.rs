//! What a rule is. Each looks at one thing.

use std::cell::RefCell;

use pure_analysis::Location;
use pure_correctness::Correctness;
use pure_typescript::{File, Node, Program};
use serde::{Deserialize, Serialize};

use crate::declarations::Declarations;
use crate::purity::{Doubt, Purity};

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

/// Another place that matters for a problem, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Related {
    pub place: Location,
    pub message: String,
}

/// The parts of a message, for output that shows the code at each place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {
    /// What to show in the place of the name of the rule, such as `TS2322`.
    pub label: Option<String>,
    /// The message without other places and without help.
    pub text: String,
    pub related: Vec<Related>,
    /// What to do about it.
    pub help: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub rule: String,
    /// All that there is to say, in one line.
    pub message: String,
    /// `None` if the message is all.
    #[serde(skip)]
    pub details: Option<Box<Details>>,
    pub file_name: String,
    pub start: u32,
    pub end: u32,
    /// The import path of a library, if the problem is that nothing says what it does. One command solves all of those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
            details: None,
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

    pub fn change_text(&mut self, change: impl Fn(&str) -> String) {
        self.message = change(&self.message);
        if let Some(details) = &mut self.details {
            details.text = change(&details.text);
        }
    }

    /// Other places to look at, besides the one that the problem already has.
    pub fn related(&self) -> impl Iterator<Item = &Related> {
        let is_in_line = |place: &Location| {
            place.file_name == self.file_name
                && self.line == self.end_line
                && (place.line, place.end_line) == (self.line, self.line)
                && place.column >= self.column
                && place.end_column <= self.end_column
        };
        self.details
            .iter()
            .flat_map(|details| &details.related)
            .filter(move |related| !is_in_line(&related.place))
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
        self.report_with(name, place, message, vec![]);
    }

    /// The same with other places that matter.
    pub fn report_with(
        &self,
        name: &str,
        place: impl Into<Range>,
        message: String,
        related: Vec<Related>,
    ) {
        let mut problem = Problem::new(name, message, self.file, place.into());
        if !related.is_empty() {
            problem.details = Some(Box::new(Details {
                text: problem.message.clone(),
                related,
                ..Details::default()
            }));
        }
        self.problems.borrow_mut().push(problem);
    }

    /// The same with everything that there is to show.
    pub fn report_details(&self, name: &str, place: Node, message: String, details: Details) {
        let mut problem = Problem::new(name, message, self.file, place.into());
        problem.details = Some(Box::new(details));
        self.problems.borrow_mut().push(problem);
    }

    /// For a library that a check with `--frozen` may not read.
    pub fn report_library(&self, name: &str, place: Node, message: String, library: &str) {
        let mut problem = Problem::new(name, message, self.file, place.into());
        problem.library = Some(library.to_owned());
        self.problems.borrow_mut().push(problem);
    }

    /// `message` puts a reason into words. If a library has no effects, only that is reported,
    /// and what to do about it.
    pub fn report_doubt(
        &self,
        rule: &dyn Rule,
        place: impl Into<Range>,
        doubt: &Doubt,
        help: Option<&str>,
        message: impl Fn(&str) -> String,
    ) {
        let problem = if let Some(missing) = &doubt.missing {
            Problem {
                library: Some(missing.library.clone()),
                ..Problem::new(
                    rule.name(),
                    missing.message.clone(),
                    self.file,
                    place.into(),
                )
            }
        } else {
            let whole = message(&doubt.reason);
            let whole = help.map_or(whole.clone(), |help| format!("{whole} {help}"));
            let details = Details {
                label: None,
                text: message(&doubt.short_reason),
                related: doubt.related().into_iter().collect(),
                help: help.map(str::to_owned),
            };
            Problem {
                details: Some(Box::new(details)),
                ..Problem::new(rule.name(), whole, self.file, place.into())
            }
        };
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
