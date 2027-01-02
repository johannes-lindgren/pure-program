//! The names of effects that rules have in their options.

use std::borrow::Cow;

use pure_analysis::{EFFECTS, EffectNames, effect_name, effect_named};
use pure_core::Effect;
use serde::Deserialize;
use serde_json::Value;

/// Otherwise, a typing error would only show as an error about something else, or not at all.
pub fn check_names<'n>(
    names: impl Iterator<Item = &'n str>,
    named_effects: &EffectNames,
) -> Result<(), String> {
    let names: Vec<_> = names.collect();
    let mistake = named_effects.check(|named| {
        let known: Vec<Cow<str>> = EFFECTS
            .iter()
            .map(effect_name)
            .chain(named.iter().map(|name| name.into()))
            .collect();
        let unknown = names
            .iter()
            .find(|name| !known.iter().any(|known| known == *name))?;
        Some(format!(
            "it allows the effect \"{unknown}\", but nothing in the settings has it. These exist: {}",
            known.join(", ")
        ))
    });
    mistake.map_or(Ok(()), Err)
}

/// For a list of effects that are not about an argument.
pub fn read_effects(list: &[Value], named_effects: &EffectNames) -> Result<Vec<Effect>, String> {
    let read = |value: &Value| match value {
        Value::String(name) => Some(effect_named(name)),
        value => Effect::deserialize(value).ok(),
    };
    let effects: Option<Vec<_>> = list.iter().map(read).collect();
    let effects = effects.ok_or(
        "`effects` can only have names of effects, and changes such as mutates(global(\"fetch\"))",
    )?;
    check_names(list.iter().filter_map(Value::as_str), named_effects)?;
    Ok(effects)
}
