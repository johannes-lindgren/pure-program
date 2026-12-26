//! Checks that no longer count, because a function or other code changed the value since.
//! This error belongs to `correctness`, but needs to know what functions do.

use pure_analysis::{Checked, Location, Narrowed, code_of};
use pure_correctness::{Problem, UNNECESSARY_CONDITION, UNSAFE_NARROWING};
use pure_typescript::{Node, SyntaxKind as K};

use crate::rule::{FileContext, Related};

/// Leaves out the conditions that only seem to be unnecessary: they check again what a function changed.
pub fn check(context: &FileContext<'_, '_>, problems: &mut Vec<Problem>) {
    let conditions: Vec<_> = problems
        .iter()
        .filter(|problem| problem.name == UNNECESSARY_CONDITION)
        .map(|problem| problem.start..problem.end)
        .collect();
    let found = context.purity.narrowed_in(context.file, &conditions);
    let mut is_needed = found.is_needed.into_iter();
    problems.retain(|problem| {
        problem.name != UNNECESSARY_CONDITION || !is_needed.next().unwrap_or(false)
    });
    for narrowed in &found.errors {
        let message = message_of(narrowed, context);
        let is_wait = matches!(narrowed.call.kind(), K::AwaitExpression | K::ForOfStatement);
        let text = if is_wait {
            "Other code runs while this waits."
        } else {
            "This may change the value."
        };
        let mut related = vec![Related {
            place: Location::of(narrowed.call),
            message: text.to_owned(),
        }];
        if narrowed.site != narrowed.call {
            related.push(Related {
                place: Location::of(narrowed.site),
                message: format!("`{}` may change here.", narrowed.changed),
            });
        }
        context.report_with(UNSAFE_NARROWING, narrowed.value, message, related);
    }
}

fn line_of(node: Node<'_>) -> usize {
    node.file.written_line_and_column(node).0
}

fn message_of<'a>(narrowed: &Narrowed<'a>, context: &FileContext<'_, 'a>) -> String {
    let Narrowed {
        value: _,
        code,
        r#type,
        changed,
        is_inside,
        call,
        site,
        checked,
    } = narrowed;
    let place = if site == call {
        String::new()
    } else {
        format!(", in {}", context.purity.code_at(*site))
    };
    let what = match checked {
        Some(Checked::Condition(node)) => format!("the check on line {}", line_of(*node)),
        Some(Checked::Assignment(node)) => format!("what line {} assigns", line_of(*node)),
        None => "what was known about it".to_owned(),
    };
    let line = line_of(*call);
    let (who, wait) = match call.kind() {
        K::AwaitExpression => (
            format!(
                "While `{}` (line {line}) waited, other code",
                code_of(*call)
            ),
            "`await`",
        ),
        K::ForOfStatement => (
            format!("While `for await` (line {line}) waited, other code"),
            "wait",
        ),
        _ => (format!("`{}` (line {line})", code_of(*call)), "call"),
    };
    let after = format!(
        "{who} may have changed `{changed}`{place}, so {what} no longer counts. Here, `{code}` can be `{type}`."
    );
    if *is_inside {
        return format!(
            "{after} Check `{changed}` again after the {wait}, or read what you need from `{code}` before the {wait}."
        );
    }
    let name = name_for(code);
    format!(
        "{after} Check `{code}` again after the {wait}, or save it before the {wait} and use that: `const {name} = {code}`."
    )
}

/// A name for a variable with this value: `name` for `user.name`.
fn name_for(code: &str) -> &str {
    let last = code.rsplit('.').next().unwrap_or(code);
    let is_name = |text: &str| {
        text.chars()
            .all(|each| each.is_alphanumeric() || each == '_' || each == '$')
    };
    if last != code && is_name(last) && !last.starts_with(|first: char| first.is_ascii_digit()) {
        last
    } else {
        "saved"
    }
}
