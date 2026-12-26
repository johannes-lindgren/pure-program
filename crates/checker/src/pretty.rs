//! Shows problems with the code that they are about, as `tsc` does in a terminal.

use std::collections::HashMap;

use indexmap::IndexMap;
use pure_analysis::{Location, relative};
use pure_typescript::System;

use crate::rule::{Problem, Related};

const RED: &str = "\u{1b}[91m";
const YELLOW: &str = "\u{1b}[93m";
const CYAN: &str = "\u{1b}[96m";
const GREY: &str = "\u{1b}[90m";
const GUTTER: &str = "\u{1b}[7m";
const RESET: &str = "\u{1b}[0m";

/// From this many lines on, only the first two and the last two are shown.
const MANY_LINES: usize = 5;

/// Longer lines are left out. They are mostly minified code of libraries, and would fill the screen.
const LONG_LINE: usize = 500;

pub struct Pretty<'a> {
    /// Paths start from there.
    folder: &'a str,
    has_colors: bool,
    /// The lines of each file that was shown. `None` if it cannot be read.
    files: HashMap<String, Option<Vec<String>>>,
}

fn lines_of(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split(['\n', '\r', '\u{2028}', '\u{2029}'])
        // With tabs, the underline would be somewhere else.
        .map(|line| line.trim_end().replace('\t', " "))
        .collect()
}

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Which lines to show, from 1. `None` stands for those that are left out.
fn shown_lines(first: usize, last: usize) -> Vec<Option<usize>> {
    if last + 1 - first < MANY_LINES {
        return (first..=last).map(Some).collect();
    }
    vec![
        Some(first),
        Some(first + 1),
        None,
        Some(last - 1),
        Some(last),
    ]
}

/// Whether a problem has a place in the code. Something about a whole file only has its start.
fn has_place(place: &Location) -> bool {
    (place.line, place.column, place.end_line, place.end_column) != (1, 1, 1, 1)
}

impl<'a> Pretty<'a> {
    pub fn new(folder: &'a str, has_colors: bool) -> Self {
        Self {
            folder,
            has_colors,
            files: HashMap::new(),
        }
    }

    fn colored(&self, color: &str, text: impl std::fmt::Display) -> String {
        if self.has_colors {
            format!("{color}{text}{RESET}")
        } else {
            text.to_string()
        }
    }

    fn path(&self, file_name: &str) -> String {
        // The standard library is part of the program.
        match file_name.strip_prefix("bundled:///libs/") {
            Some(name) => name.to_owned(),
            None => relative(self.folder, file_name),
        }
    }

    fn position(&self, place: &Location) -> String {
        format!(
            "{}:{}:{}",
            self.colored(CYAN, self.path(&place.file_name)),
            self.colored(YELLOW, place.line),
            self.colored(YELLOW, place.column),
        )
    }

    /// The lines of a place, with what it is about underlined. Empty if the file cannot be read.
    fn code(&mut self, place: &Location, color: &str, indent: &str) -> Vec<String> {
        let name = &place.file_name;
        if !self.files.contains_key(name) {
            let lines = System::read_source(name).map(|text| lines_of(&text));
            self.files.insert(name.clone(), lines);
        }
        let Some(Some(lines)) = self.files.get(name) else {
            return vec![];
        };
        // The file can have changed in the meantime.
        if place.end_line > lines.len() || place.end_line < place.line {
            return vec![];
        }
        let shown = shown_lines(place.line, place.end_line);
        let is_long = |number: usize| length(&lines[number - 1]) > LONG_LINE;
        if shown.iter().flatten().any(|&number| is_long(number)) {
            return vec![];
        }
        let has_gap = shown.contains(&None);
        let width = place.end_line.to_string().len();
        let width = if has_gap { width.max(3) } else { width };
        let gutter = |text: &str| self.colored(GUTTER, format!("{text:>width$}"));
        let mut output = vec![];
        for number in shown {
            let Some(number) = number else {
                output.push(format!("{indent}{}", gutter("...")));
                continue;
            };
            let line = &lines[number - 1];
            let start = if number == place.line {
                place.column - 1
            } else {
                0
            };
            let end = if number == place.end_line {
                // An error can be between two characters.
                let is_empty = (place.line, place.column) == (place.end_line, place.end_column);
                place.end_column - 1 + usize::from(is_empty)
            } else {
                length(line)
            };
            let underline = "~".repeat(end.saturating_sub(start));
            output.push(format!("{indent}{} {line}", gutter(&number.to_string())));
            let underline = format!(
                "{indent}{} {}{}",
                gutter(""),
                " ".repeat(start),
                self.colored(color, underline)
            );
            output.push(underline.trim_end().to_owned());
        }
        output
    }

    /// A problem in several lines, with an empty one at the end.
    pub fn problem(&mut self, problem: &Problem) -> String {
        let place = Location {
            file_name: problem.file_name.clone(),
            line: problem.line,
            column: problem.column,
            end_line: problem.end_line,
            end_column: problem.end_column,
        };
        let details = problem.details.as_deref();
        let label = details.and_then(|details| details.label.as_ref());
        let label = label.unwrap_or(&problem.rule);
        let text = details.map_or(&problem.message, |details| &details.text);
        let position = if place.file_name.is_empty() {
            String::new()
        } else {
            format!("{} - ", self.position(&place))
        };
        let mut lines = vec![format!(
            "{position}{} {} {text}",
            self.colored(RED, "error"),
            self.colored(GREY, format!("{label}:")),
        )];
        lines.push(String::new());
        if !place.file_name.is_empty() && has_place(&place) {
            let code = self.code(&place, RED, "");
            if !code.is_empty() {
                lines.extend(code);
                lines.push(String::new());
            }
        }
        for Related { place, message } in problem.related() {
            lines.push(format!("  {}", self.position(place)));
            lines.extend(self.code(place, CYAN, "    "));
            lines.push(format!("    {}", message.replace('\n', "\n    ")));
            lines.push(String::new());
        }
        if let Some(help) = details.and_then(|details| details.help.as_ref()) {
            lines.push(format!("  {help}"));
            lines.push(String::new());
        }
        lines.join("\n")
    }

    /// How many errors there are, and in which files.
    pub fn summary(&self, problems: &[Problem]) -> String {
        let mut files: IndexMap<&str, (usize, usize)> = IndexMap::new();
        for problem in problems {
            // Without a file, it is about the whole project.
            if !problem.file_name.is_empty() {
                let found = files.entry(&problem.file_name).or_insert((0, problem.line));
                found.0 += 1;
                found.1 = found.1.min(problem.line);
            }
        }
        let path = |name: &str, line: usize| {
            format!(
                "{}{}",
                self.path(name),
                self.colored(GREY, format!(":{line}"))
            )
        };
        let count = problems.len();
        let errors = if count == 1 { "error" } else { "errors" };
        match files.len() {
            0 => format!("Found {count} {errors}."),
            1 => {
                let (name, (_, line)) = files.first().expect("there is one");
                let path = path(name, *line);
                if count == 1 {
                    format!("Found 1 error in {path}")
                } else {
                    format!("Found {count} errors in the same file, starting at: {path}")
                }
            }
            number => {
                let largest = files.values().map(|(count, _)| *count).max();
                let digits = largest.unwrap_or(0).to_string().len();
                let width = digits.max("Errors".len());
                let mut lines = vec![
                    format!("Found {count} errors in {number} files."),
                    String::new(),
                    format!("{:>width$}  Files", "Errors"),
                ];
                for (name, (count, line)) in &files {
                    lines.push(format!("{count:>width$}  {}", path(name, *line)));
                }
                lines.join("\n")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use pure_analysis::Location;

    use super::Pretty;

    fn code_at(text: &str, [line, column, end_line, end_column]: [usize; 4]) -> Vec<String> {
        let mut pretty = Pretty::new("/app", false);
        let lines = Some(super::lines_of(text));
        pretty.files.insert("/app/a.ts".to_owned(), lines);
        let place = Location {
            file_name: "/app/a.ts".to_owned(),
            line,
            column,
            end_line,
            end_column,
        };
        pretty.code(&place, "", "")
    }

    #[test]
    fn underlines_a_part_of_a_line() {
        assert_eq!(
            code_at("a;\r\n\tf(é);", [2, 4, 2, 5]),
            ["2  f(é);", "     ~"]
        );
        assert_eq!(code_at("f(", [1, 3, 1, 3]), ["1 f(", "    ~"]);
    }

    #[test]
    fn leaves_out_lines_in_the_middle() {
        assert_eq!(
            code_at("f(\n  1,\n  2,\n  3,\n);", [1, 1, 5, 2]),
            [
                "  1 f(", "    ~~", "  2   1,", "    ~~~~", "...", "  4   3,", "    ~~~~",
                "  5 );", "    ~"
            ]
        );
    }

    #[test]
    fn leaves_out_minified_code() {
        let code = "f();".repeat(200);
        assert!(code_at(&code, [1, 5, 1, 7]).is_empty());
    }

    #[test]
    fn shows_nothing_of_a_file_that_is_shorter_now() {
        assert!(code_at("a;", [2, 1, 2, 4]).is_empty());
    }
}
