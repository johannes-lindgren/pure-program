//! Puts an explanation into words.

use pure_core::Effect;
use pure_typescript::Node;

use super::{Analysis, Cause, Explanation, Location};
use crate::builtins::DEFAULT_NAMES;
use crate::effects::{effect_name, is_change};
use crate::paths::relative;

fn action_of(effect: &Effect, code: &str) -> String {
    match effect {
        Effect::SideEffect | Effect::Mutates(_) => format!("assigns to `{code}`"),
        Effect::Unknown => format!("uses a function that cannot be traced: `{code}`"),
        Effect::ReadsReactive => format!("reads `{code}`, a reactive value"),
        Effect::ReadsMutable => format!("reads `{code}`, which can change"),
        Effect::Throws => format!("throws `{code}`"),
        Effect::Named(name) => format!("calls `{code}`, which has the effect `{name}`"),
    }
}

fn import_of(effect: &Effect, code: &str) -> String {
    match effect {
        Effect::SideEffect => format!("imports the styles in `{code}`"),
        Effect::Unknown => format!("imports `{code}`, which cannot be traced"),
        Effect::Named(name) => format!("imports `{code}`, which has the effect `{name}`"),
        _ => String::new(),
    }
}

/// For the last function that is called, if its code is not known.
fn ability_of(effect: &Effect) -> Option<String> {
    Some(match effect {
        Effect::Throws => "can throw".to_owned(),
        Effect::ReadsReactive => "reads a reactive value".to_owned(),
        Effect::ReadsMutable => "reads something that can change".to_owned(),
        Effect::Named(name) => format!("has the effect `{name}`"),
        Effect::SideEffect | Effect::Mutates(_) | Effect::Unknown => return None,
    })
}

fn action_in(cause: &Cause) -> String {
    if cause.is_out_of_time {
        "takes longer to check than the time limit allows".to_owned()
    } else if cause.is_change && is_change(&cause.effect) {
        format!("changes `{}`", cause.code)
    } else if cause.is_import {
        import_of(&cause.effect, &cause.code)
    } else {
        action_of(&cause.effect, &cause.code)
    }
}

fn listed(steps: &[String]) -> String {
    let steps: Vec<_> = steps.iter().map(|step| format!("`{step}`")).collect();
    steps.join(" → ")
}

/// Leaves out where a package is installed, which is a long path with pnpm.
fn shorten(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.rfind("/node_modules/") {
        Some(start) => path[start + 1..].to_owned(),
        None => path,
    }
}

impl Analysis<'_> {
    /// For example: "calls `total` → `Math.random` (src/pricing.ts:20)".
    pub fn describe(&self, explanation: &Explanation, folder: &str) -> String {
        let Explanation {
            effect,
            imports,
            calls,
            cause,
            problem,
            ..
        } = explanation;
        let mut parts = vec![];
        if !imports.is_empty() {
            parts.push(format!("imports {}", listed(imports)));
        }
        if !calls.is_empty() {
            parts.push(format!("calls {}", listed(calls)));
        }
        if let Some(problem) = problem {
            if let Some(cause) = cause {
                let action = if cause.is_import { "imports" } else { "calls" };
                parts.push(format!("{action} `{}`", cause.code));
            }
            if !problem.is_empty() {
                parts.push(problem.clone());
            }
        } else if let Some(cause) = cause {
            parts.push(action_in(cause));
        } else {
            // What a standard function does is only clear from its name if it is a side effect.
            // The same goes for one with a name, unless that is from the settings.
            let is_default = DEFAULT_NAMES.contains(&&*effect_name(effect));
            let is_named = matches!(effect, Effect::Named(_));
            if (parts.is_empty() && is_named) || (!parts.is_empty() && !is_default) {
                parts.extend(ability_of(effect));
            }
        }
        // The required function is itself one from the lists in the core.
        if parts.is_empty() {
            return "is not known to be free of side effects".to_owned();
        }
        let reason = parts.join(", which ");
        match &explanation.location {
            Some(location) => format!("{reason} ({})", Self::describe_location(location, folder)),
            None => reason,
        }
    }

    fn describe_location(location: &Location, folder: &str) -> String {
        let path = shorten(&relative(folder, &location.file_name));
        format!("{path}:{}", location.line)
    }

    /// Where some code is, such as `src/pricing.ts:20`.
    pub fn place_of(&self, node: Node<'_>, folder: &str) -> String {
        Self::describe_location(&Location::of(node), folder)
    }
}
