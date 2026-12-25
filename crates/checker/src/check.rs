//! Runs rules on files. Each file is walked once, for all rules together.

use std::rc::Rc;

use pure_typescript::File;

use crate::config::rule_names;
use crate::ignores::{may_ignore, without_ignored};
use crate::purity::Purity;
use crate::rule::{FileContext, Problem, Rule};

pub fn check_file<'a>(
    file: &'a File,
    purity: &Purity<'a>,
    rules: &[Rc<dyn Rule>],
) -> Result<Vec<Problem>, String> {
    let context = FileContext::new(file, purity);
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
    if may_ignore(file) {
        let known: Vec<_> = rule_names().collect();
        let active: Vec<_> = rules.iter().map(|rule| rule.name()).collect();
        problems = without_ignored(file, problems, &known, &active);
    }
    problems.sort_by_key(|problem| (problem.start, problem.end));
    Ok(problems)
}
