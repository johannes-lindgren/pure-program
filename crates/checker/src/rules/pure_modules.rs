//! Importing a module must not do anything, besides what the config accepts.

use std::rc::Rc;

use pure_analysis::{AcceptedImport, relative};
use pure_core::Effect;
use serde_json::Value;

use crate::config::Given;
use crate::effect_names::read_effects;
use crate::glob::Matcher;
use crate::purity::{Doubt, names_of};
use crate::rule::{Checked, FileContext, Rule};

/// Files that are there to do something when they run.
struct Script {
    files: Matcher,
    /// The only effects that they may have. Without it, they can have any.
    effects: Option<Vec<Effect>>,
}

#[derive(Default)]
struct Options {
    allow: Rc<[AcceptedImport]>,
    scripts: Vec<Script>,
    /// Paths of files start there.
    folder: String,
}

/// What a file may do at its top level.
enum Limit {
    Any,
    Only(Vec<Effect>),
}

/// Without options, nothing is accepted.
#[derive(Default)]
pub struct PureModules(Option<Options>);

const SHAPE: &str = "it must be true, false, or an object such as { allow: [{ path: \"some-library\", effects: [\"random\"] }], scripts: [{ path: \"src/main.ts\" }] }";

type PathAndEffects = (String, Option<Vec<Effect>>);

fn read_list(options: &Value, name: &str, given: &Given) -> Result<Vec<PathAndEffects>, String> {
    let Some(list) = options.get(name) else {
        return Ok(vec![]);
    };
    let shape = || {
        format!(
            "`{name}` must be a list of objects such as {{ path: \"...\", effects: [\"random\"] }}"
        )
    };
    let read_entry = |entry: &Value| {
        let entry = entry.as_object().ok_or_else(shape)?;
        if let Some(other) = entry
            .keys()
            .find(|key| !["path", "effects"].contains(&key.as_str()))
        {
            return Err(format!("an entry of `{name}` has no option \"{other}\""));
        }
        let path = entry.get("path").and_then(Value::as_str);
        let path = path.filter(|path| !path.is_empty()).ok_or_else(shape)?;
        let effects = entry.get("effects").map(|effects| {
            let effects = effects.as_array().ok_or_else(shape)?;
            read_effects(effects, given.names)
                .map_err(|mistake| format!("`{name}` for \"{path}\": {mistake}"))
        });
        Ok((path.to_owned(), effects.transpose()?))
    };
    let list = list.as_array().ok_or_else(shape)?;
    list.iter().map(read_entry).collect()
}

impl PureModules {
    /// Reads the options. They come from a config, which can have anything.
    pub fn read(options: &Value, given: &Given) -> Result<Self, String> {
        let entries = options.as_object().ok_or(SHAPE)?;
        if let Some(other) = entries
            .keys()
            .find(|key| !["allow", "scripts"].contains(&key.as_str()))
        {
            return Err(format!("it has no option \"{other}\""));
        }
        let allow = read_list(options, "allow", given)?.into_iter();
        let allow = allow.map(|(path, effects)| match effects {
            Some(effects) => Ok(AcceptedImport { path, effects }),
            // An update of the library could have others.
            None => Err(format!("`allow` for \"{path}\" must have `effects`")),
        });
        let scripts = read_list(options, "scripts", given)?.into_iter();
        let scripts = scripts.map(|(path, effects)| {
            let files = Matcher::new(&[path])?;
            Ok(Script { files, effects })
        });
        Ok(Self(Some(Options {
            allow: allow.collect::<Result<_, String>>()?,
            scripts: scripts.collect::<Result<_, String>>()?,
            folder: given.folder.to_owned(),
        })))
    }
}

impl Options {
    /// `None` for a file that is not a script. If more than one entry is about it, all of them count.
    fn limit_for(&self, file_name: &str) -> Option<Limit> {
        let path = relative(&self.folder, file_name);
        let mut scripts = self
            .scripts
            .iter()
            .filter(|script| script.files.is_match(&path))
            .peekable();
        scripts.peek()?;
        let effects: Option<Vec<_>> = scripts.map(|script| script.effects.as_deref()).collect();
        Some(effects.map_or(Limit::Any, |effects| Limit::Only(effects.concat())))
    }
}

impl Rule for PureModules {
    fn name(&self) -> &'static str {
        "pure-modules"
    }

    fn check_file(&self, context: &FileContext) -> Checked {
        let limit = self
            .0
            .as_ref()
            .and_then(|options| options.limit_for(&context.file.file_name));
        let accepted = match &limit {
            Some(Limit::Any) => return Ok(()),
            Some(Limit::Only(effects)) => effects.as_slice(),
            None => &[],
        };
        let must = if limit.is_some() {
            "This script must only do what the config accepts"
        } else {
            "Importing this module must not have side effects"
        };
        for statement in context.file.root().statements().iter() {
            if !context.purity.runs_on_import(statement) {
                continue;
            }
            let Some(options) = &self.0 else {
                if let Some(doubt) = context.purity.import_reason(statement) {
                    let message = format!("{must}, but this {}.", doubt.reason);
                    context.report_unless_missing(self, statement, message, doubt.missing.as_ref());
                }
                continue;
            };
            let found = context
                .purity
                .import_reason_besides(statement, accepted, &options.allow);
            if let Some((
                Doubt {
                    reason, missing, ..
                },
                effects,
            )) = found
            {
                let effects = names_of(&effects);
                let message = format!(
                    "{must}, but this {reason}. The config does not accept {effects} here."
                );
                context.report_unless_missing(self, statement, message, missing.as_ref());
            }
        }
        Ok(())
    }
}
