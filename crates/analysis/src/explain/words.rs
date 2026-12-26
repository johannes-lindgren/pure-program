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
        Effect::Unknown if code == "import" => "loads a module with `import()`".to_owned(),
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

/// What a function with one of the default names does, to use after "it".
pub fn meaning_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "dom" => "works with the page",
        "log" => "writes to the console",
        "network" => "uses the network",
        "random" => "gives a random value",
        "storage" => "uses the storage of the browser",
        "time" => "reads the clock",
        "timer" => "starts or stops a timer",
        _ => return None,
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

/// What it does step by step, such as "calls `total`", to join with "which". Empty if there is nothing to say.
pub(super) fn steps_of(explanation: &Explanation, calls: &[String]) -> Vec<String> {
    let Explanation {
        effect,
        imports,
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
    parts
}

impl Analysis<'_> {
    /// For example: "calls `total` → `Math.random`". [`place_in`](Self::place_in) says where that is.
    pub fn describe(&self, explanation: &Explanation) -> String {
        let steps = steps_of(explanation, &explanation.calls);
        // The required function is itself one from the lists in the core.
        if steps.is_empty() {
            return "is not known to be free of side effects".to_owned();
        }
        steps.join(", which ")
    }

    /// The same for code that runs on import, as a sentence without its period. For example:
    /// "`applyTheme` runs as soon as this file is imported, and it assigns to `document.title`".
    pub fn describe_import(&self, explanation: &Explanation) -> String {
        let is_import = |cause: &Cause| cause.is_import;
        if !explanation.imports.is_empty() || explanation.cause.as_ref().is_some_and(is_import) {
            return format!("Importing this file also {}", self.describe(explanation));
        }
        let calls = explanation.calls.split_first();
        let Some((first, others)) = calls.filter(|_| !explanation.is_in_callback) else {
            let action = self.describe(explanation);
            return format!("This runs as soon as the file is imported, and it {action}");
        };
        let is_last =
            others.is_empty() && explanation.cause.is_none() && explanation.problem.is_none();
        let action = if !is_last {
            steps_of(explanation, others).join(", which ")
        } else if let Effect::Named(name) = &explanation.effect {
            meaning_of(name).map_or_else(|| format!("has the effect `{name}`"), str::to_owned)
        } else if explanation.effect == Effect::Unknown {
            "cannot be traced".to_owned()
        } else {
            "has a side effect".to_owned()
        };
        format!("`{first}` runs as soon as this file is imported, and it {action}")
    }

    /// Where the last step of an explanation is, such as `src/pricing.ts:20`. `None` if the text already says it.
    pub fn place_in(&self, explanation: &Explanation, folder: &str) -> Option<String> {
        if explanation.is_placed {
            return None;
        }
        let location = explanation.location.as_ref()?;
        Some(Self::describe_location(location, folder))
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
