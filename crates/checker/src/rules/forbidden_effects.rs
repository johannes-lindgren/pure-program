//! The code of a project must not change certain global variables, wherever that is.

use pure_analysis::effect_name;
use pure_core::{Effect, Outside};
use pure_typescript::Node;
use serde::Deserialize;
use serde_json::Value;

use crate::rule::{Checked, FileContext, Rule};

/// What must not be changed. A `*` in it stands for one name.
pub struct ForbiddenEffects(Vec<Outside>);

impl Default for ForbiddenEffects {
    /// Everything on `window` itself, and the prototypes of all built-in classes.
    fn default() -> Self {
        let names = ["*", "*.prototype.*"];
        Self(
            names
                .map(|name| Outside::Global { name: name.into() })
                .to_vec(),
        )
    }
}

impl ForbiddenEffects {
    /// Reads the options. They come from a config, which can have anything.
    pub fn read(options: &Value) -> Result<Self, String> {
        let list = options
            .as_array()
            .ok_or("it must be true, false, or a list such as [mutates(global(\"*\"))]")?;
        let read = |effect: &Value| match Effect::deserialize(effect) {
            Ok(Effect::Mutates(target @ Outside::Global { .. })) => Ok(target),
            _ => Err(format!(
                "it has {effect}, but it can only have changes of something global, such as mutates(global(\"fetch\")). To limit other effects, use \"allowed-effects\""
            )),
        };
        list.iter().map(read).collect::<Result<_, _>>().map(Self)
    }
}

/// How it is written in code. `None` if only a part of its name is known.
fn code_for(name: &str) -> Option<String> {
    if name.contains('*') {
        return None;
    }
    let is_on_window = !name.contains('.');
    Some(if is_on_window {
        format!("window.{name}")
    } else {
        name.to_owned()
    })
}

impl Rule for ForbiddenEffects {
    fn name(&self) -> &'static str {
        "forbidden-effects"
    }

    fn check_node<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) -> Checked {
        if self.0.is_empty() {
            return Ok(());
        }
        for (site, target) in context.purity.global_changes_at(node) {
            let Some(forbidden) = self.0.iter().find(|each| each.covers(&target, true)) else {
                continue;
            };
            let Outside::Global { name } = &target else {
                continue;
            };
            let what = match code_for(name) {
                Some(code) => format!("This changes `{code}`"),
                None if &**name == "*" || &**name == "**" => {
                    "This can change any property of `window`".to_owned()
                }
                None => format!("This can change anything that fits `{name}`"),
            };
            let forbidden = Effect::Mutates(forbidden.clone());
            context.report(
                self,
                site,
                format!(
                    "{what}, which all code shares. The config forbids `{}`.",
                    effect_name(&forbidden)
                ),
            );
        }
        Ok(())
    }
}
