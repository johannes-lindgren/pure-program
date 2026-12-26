//! The names of effects that rules have in their options.

use indexmap::IndexSet;
use pure_analysis::{EFFECTS, effect_name, effect_named};
use pure_core::Effect;
use serde_json::Value;

/// Otherwise, a typing error would only show as an error about something else, or not at all.
pub fn check_names<'n>(
    mut names: impl Iterator<Item = &'n str>,
    named_effects: &IndexSet<String>,
) -> Result<(), String> {
    let known: Vec<_> = EFFECTS
        .iter()
        .map(effect_name)
        .chain(named_effects.iter().map(String::as_str))
        .collect();
    match names.find(|name| !known.contains(name)) {
        Some(unknown) => Err(format!(
            "it allows the effect \"{unknown}\", but nothing in the settings has it. These exist: {}",
            known.join(", ")
        )),
        None => Ok(()),
    }
}

/// For a list that can only have names.
pub fn read_names(list: &[Value], named_effects: &IndexSet<String>) -> Result<Vec<Effect>, String> {
    let names: Option<Vec<_>> = list.iter().map(Value::as_str).collect();
    let names = names.ok_or("`effects` can only have names of effects")?;
    check_names(names.iter().copied(), named_effects)?;
    Ok(names.into_iter().map(effect_named).collect())
}
