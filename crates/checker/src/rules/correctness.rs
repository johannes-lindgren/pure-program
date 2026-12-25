//! Code that TypeScript accepts, but that is probably a mistake. Each kind of mistake is an error
//! with a name of its own, and all of them are on or off together.

use pure_correctness::{NAMES, Problem};

use crate::rule::{Checked, FileContext, Range, Rule};

/// The name in the config.
pub const CORRECTNESS: &str = "correctness";

pub struct Correctness;

impl Rule for Correctness {
    fn name(&self) -> &'static str {
        CORRECTNESS
    }

    fn errors(&self) -> Vec<&'static str> {
        NAMES.to_vec()
    }

    fn check_file(&self, context: &FileContext) -> Checked {
        for problem in context.correctness.check(context.file) {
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
}
