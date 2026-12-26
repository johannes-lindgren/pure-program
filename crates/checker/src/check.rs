//! Runs rules on files. Each file is walked once, for all rules together.

use std::rc::Rc;

use pure_correctness::Correctness;
use pure_typescript::{File, Program};

use crate::config::error_names;
use crate::declarations::Declarations;
use crate::ignores::{forbidden, may_ignore, without_ignored};
use crate::purity::Purity;
use crate::rule::{FileContext, Problem, Rule};

pub fn check_file<'a>(
    file: &'a File,
    program: &'a Program<'a>,
    purity: &Purity<'a>,
    correctness: &Correctness<'a>,
    declarations: &Declarations,
    rules: &[Rc<dyn Rule>],
    can_ignore: bool,
) -> Result<Vec<Problem>, String> {
    let context = FileContext::new(file, program, purity, correctness, declarations);
    for rule in rules {
        rule.check_file(&context)?;
    }
    if !rules.is_empty() {
        for node in file.root().walk(|_| true) {
            for rule in rules {
                rule.check_node(node, &context)?;
            }
        }
    }
    let mut problems = context.into_problems();
    if !can_ignore {
        problems = forbidden(file, problems);
    } else if may_ignore(file) {
        let known: Vec<_> = error_names().collect();
        let active: Vec<_> = rules.iter().flat_map(|rule| rule.errors()).collect();
        problems = without_ignored(file, problems, &known, &active);
    }
    problems.sort_by_key(|problem| (problem.start, problem.end));
    Ok(problems)
}
