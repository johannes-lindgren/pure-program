//! Code that TypeScript accepts, but that is probably a mistake. Each kind of mistake is an error
//! with a name of its own, which the config can turn off.

use pure_correctness::{Problem, UNSAFE_NARROWING};
use pure_typescript::Node;

use super::{narrowed, widened};
use crate::rule::{Checked, FileContext, Range, Rule};

/// The name in the config that stands for all of the errors.
pub const CORRECTNESS: &str = "correctness";

pub struct Correctness {
    /// Those that are on.
    pub errors: Vec<&'static str>,
}

impl Rule for Correctness {
    fn name(&self) -> &'static str {
        CORRECTNESS
    }

    fn errors(&self) -> Vec<&'static str> {
        self.errors.clone()
    }

    fn check_file(&self, context: &FileContext) -> Checked {
        let mut problems = context.correctness.check(context.file);
        problems.retain(|problem| self.errors.contains(&problem.name));
        if self.errors.contains(&UNSAFE_NARROWING) {
            narrowed::check(context, &mut problems);
        }
        for problem in problems {
            let Problem {
                name,
                start,
                end,
                message,
            } = problem;
            context.report_error(name, Range { start, end }, message);
        }
        Ok(())
    }

    fn check_node<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) -> Checked {
        widened::check(node, context, &self.errors);
        Ok(())
    }
}
