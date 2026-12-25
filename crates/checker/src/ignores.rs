//! Comments that turn off rules for one place:
//!
//! ```text
//! // pure-program-ignore no-assertion: the server has checked this
//! // pure-program-ignore-file no-any, no-assertion: generated code
//! ```
//!
//! They name the rules, so that an ignored error does not hide others, and one
//! that is not needed is an error too.

use std::collections::HashSet;
use std::sync::LazyLock;

use pure_correctness::hides_errors;
use pure_typescript::{Comment, File};
use regress::Regex;

use crate::rule::{Problem, Range};

pub const IGNORES: &str = "ignores";

/// The error about comments that hide type errors.
pub const NO_TS_COMMENT: &str = "no-ts-comment";

static IGNORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\/\/|\/\*)[\s*]*pure-program-ignore(-file)?(?![\w-])\s*([^:*\n]*)")
        .expect("it is valid")
});

struct Ignore<'a> {
    comment: Comment<'a>,
    rules: Vec<&'a str>,
    /// The line that it is about. `None` for the whole file.
    line: Option<usize>,
}

pub fn may_ignore(file: &File) -> bool {
    file.text.as_str().contains("pure-program-ignore")
}

fn read_ignore<'a>(file: &'a File, comment: Comment<'a>) -> Option<Ignore<'a>> {
    let found = IGNORE.find(comment.text)?;
    let names = found.group(2).map_or("", |range| &comment.text[range]);
    let before = file.text.slice(0, comment.start);
    let before = before.rsplit('\n').next().unwrap_or_default().trim();
    // In JSX, a comment is inside of braces.
    let is_alone = before.is_empty() || before == "{";
    let line = if is_alone {
        file.line_and_column(comment.end).0 + 1
    } else {
        file.line_and_column(comment.start).0
    };
    Some(Ignore {
        comment,
        rules: names
            .split(|character: char| character == ',' || character.is_whitespace())
            .filter(|name| !name.is_empty())
            .collect(),
        line: found.group(1).is_none().then_some(line),
    })
}

/// For `--no-ignores`: a comment that turns off errors has no effect here, and is an error itself.
pub fn forbidden(file: &File, mut problems: Vec<Problem>) -> Vec<Problem> {
    for comment in file.comments() {
        // A content mapper needs such comments for the code that it adds.
        let is_added = file
            .written
            .as_ref()
            .is_some_and(|written| !written.has_written(&file.text, comment.start..comment.end));
        if is_added {
            continue;
        }
        let hides = hides_errors(comment.text).map(|name| format!("@{name}"));
        let ignores = || {
            IGNORE
                .find(comment.text)
                .map(|_| "pure-program-ignore".to_owned())
        };
        let Some(name) = hides.or_else(ignores) else {
            continue;
        };
        // This would say the same.
        problems.retain(|problem| {
            (problem.rule.as_str(), problem.start) != (NO_TS_COMMENT, comment.start)
        });
        let place = Range {
            start: comment.start,
            end: comment.end,
        };
        let message = format!(
            "`{name}` turns off errors, which `--no-ignores` does not allow. Fix the error instead."
        );
        problems.push(Problem::new(IGNORES, message, file, place));
    }
    problems
}

/// Leaves out what comments ignore, and adds what is wrong with those comments.
pub fn without_ignored(
    file: &File,
    mut problems: Vec<Problem>,
    known: &[&str],
    active: &[&str],
) -> Vec<Problem> {
    let mut used = HashSet::new();
    let ignores: Vec<_> = file
        .comments()
        .filter_map(|comment| read_ignore(file, comment))
        .collect();
    problems.retain(|Problem { rule, line, .. }| {
        let mut is_ignored = false;
        for ignore in &ignores {
            let is_here = ignore.line.is_none_or(|own| own == *line);
            if let Some(&name) = ignore.rules.iter().find(|&name| name == rule && is_here) {
                used.insert((ignore.comment.start, name));
                is_ignored = true;
            }
        }
        !is_ignored
    });
    for Ignore { comment, rules, .. } in &ignores {
        let mut add = |message: String| {
            let place = Range {
                start: comment.start,
                end: comment.end,
            };
            problems.push(Problem::new(IGNORES, message, file, place));
        };
        if rules.is_empty() {
            add("Name the rules to ignore, such as `pure-program-ignore no-assertion: why this is safe`.".to_owned());
        }
        for rule in rules {
            if !known.contains(rule) {
                add(format!(
                    "There is no rule `{rule}`. These exist: {}.",
                    known.join(", ")
                ));
            } else if active.contains(rule) && !used.contains(&(comment.start, *rule)) {
                add(format!(
                    "`{rule}` finds nothing here, so this comment can go."
                ));
            }
        }
    }
    problems
}
