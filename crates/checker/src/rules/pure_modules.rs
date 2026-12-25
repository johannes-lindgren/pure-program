//! Importing a module must not do anything.

use crate::rule::{Checked, FileContext, Rule};

pub struct PureModules;

impl Rule for PureModules {
    fn name(&self) -> &'static str {
        "pure-modules"
    }

    fn check_file(&self, context: &FileContext) -> Checked {
        for statement in context.file.root().statements().iter() {
            if !context.purity.runs_on_import(statement) {
                continue;
            }
            if let Some(doubt) = context.purity.import_reason(statement) {
                let message = format!(
                    "Importing this module must not have side effects, but this {}.",
                    doubt.reason
                );
                context.report_unless_missing(self, statement, message, doubt.missing.as_ref());
            }
        }
        Ok(())
    }
}
