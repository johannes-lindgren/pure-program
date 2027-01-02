//! Finds mistakes in effect files. A typing error must not make a function pure.

use pure_core::Effect;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::effects::{DeclaredEffect, EFFECTS, FORMAT, LibraryEffects, Reason, effect_name};
use crate::platform::Platforms;
use crate::spelling::distance;

/// Whether a value is right.
enum Found {
    Right,
    Wrong,
    /// Where in it the mistake is.
    At(String),
}

impl From<bool> for Found {
    fn from(is_right: bool) -> Self {
        if is_right { Self::Right } else { Self::Wrong }
    }
}

impl Found {
    fn is_right(&self) -> bool {
        matches!(self, Self::Right)
    }

    /// `None` if there is no mistake.
    fn under(self, key: &str) -> Option<String> {
        match self {
            Self::Right => None,
            Self::Wrong => Some(key.to_owned()),
            Self::At(path) => Some(format!("{key}.{path}")),
        }
    }
}

fn is_position(value: &Value) -> bool {
    value.as_u64().is_some()
}

fn is_place(value: &Value) -> bool {
    value == "this" || is_position(value)
}

fn is_list(value: &Value, is_item: impl Fn(&Value) -> bool) -> Found {
    value
        .as_array()
        .is_some_and(|items| items.iter().all(is_item))
        .into()
}

fn is_text(value: &Value) -> bool {
    value.is_string()
}

/// An effect can have any name, but `unknow` is a mistake, and so is `mutates` without telling what.
fn is_name(value: &Value) -> bool {
    let Some(name) = value.as_str() else {
        return false;
    };
    let names = EFFECTS.iter().map(effect_name);
    // Nearly all files only have these, very many times.
    if names.clone().any(|effect| effect == name) {
        return true;
    }
    if name.is_empty()
        || name.contains(|letter: char| letter.is_whitespace() || ",()".contains(letter))
    {
        return false;
    }
    let letters = letters_of(name);
    let is_similar = |effect: &str| {
        let most = effect.len() / 5;
        letters.len().abs_diff(effect.len()) <= most
            && distance(&letters, &letters_of(effect)) <= most
    };
    !names
        .chain(["mutates".into(), "escapes".into()])
        .any(|effect| is_similar(&effect))
}

fn letters_of(name: &str) -> String {
    let small = name.to_lowercase();
    small.chars().filter(char::is_ascii_lowercase).collect()
}

fn is_effect(value: &Value) -> bool {
    if value.is_object() {
        DeclaredEffect::deserialize(value).is_ok()
    } else {
        is_name(value)
    }
}

/// One that is not about an argument.
fn is_other_effect(value: &Value) -> bool {
    if value.is_object() {
        Effect::deserialize(value).is_ok()
    } else {
        is_name(value)
    }
}

/// A record of which the keys fit, and all values are right.
fn is_record(
    value: &Value,
    is_key: impl Fn(&str) -> bool,
    is_item: impl Fn(&Value) -> Found,
) -> Found {
    let Value::Object(fields) = value else {
        return Found::Wrong;
    };
    for (key, item) in fields {
        if !is_key(key) {
            return Found::At(key.clone());
        }
        if let Some(mistake) = is_item(item).under(key) {
            return Found::At(mistake);
        }
    }
    Found::Right
}

fn is_position_key(key: &str) -> bool {
    key == "*"
        || key
            .parse::<u32>()
            .is_ok_and(|index| index.to_string() == key)
}

fn is_promise(value: &Value) -> Found {
    is_shape(value, |key, field| {
        Some(match key {
            "effects" => is_list(field, |effect| effect == "throws"),
            _ => return None,
        })
    })
}

/// Checks every field. `None` is one that does not exist.
fn is_shape(value: &Value, check: impl Fn(&str, &Value) -> Option<Found>) -> Found {
    let Value::Object(fields) = value else {
        return Found::Wrong;
    };
    match mistake_in(fields, check) {
        None => Found::Right,
        Some(mistake) => Found::At(mistake),
    }
}

fn mistake_in(
    fields: &Map<String, Value>,
    check: impl Fn(&str, &Value) -> Option<Found>,
) -> Option<String> {
    fields
        .iter()
        .find_map(|(key, value)| check(key, value).unwrap_or(Found::Wrong).under(key))
}

fn is_parameter(value: &Value) -> Found {
    is_shape(value, |key, field| {
        Some(match key {
            "runs" => (field == "now" || field == "later").into(),
            "effects" => is_list(field, |effect| {
                effect.is_string() || is_other_effect(effect)
            }),
            "promise" => is_promise(field),
            "params" => is_record(field, is_position_key, is_value),
            "returns" => is_parameter(field),
            "inside" => is_record(field, |_| true, is_parameter),
            _ => return None,
        })
    })
}

fn is_function_field(key: &str, field: &Value) -> Option<Found> {
    Some(match key {
        "effects" => is_list(field, is_effect),
        "params" => is_record(field, is_position_key, is_parameter),
        "passesOn" | "passesOnInside" => is_list(field, is_place),
        "rest" => is_position(field).into(),
        "returns" => is_value(field),
        _ => return None,
    })
}

/// A version, or the digest of the code with its version.
fn is_reviewed(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.len() == 2 && is_text(&value["version"]) && is_text(&value["digest"])
        }
        value => is_text(value),
    }
}

fn is_entry(value: &Value) -> Found {
    is_shape(value, |key, field| {
        Some(match key {
            "reviewed" => is_reviewed(field).into(),
            "optional" => field.is_boolean().into(),
            "generated" => match is_entry(field) {
                Found::Right => match gap_in(field, true) {
                    Some(gap) => Found::At(gap),
                    None => Found::Right,
                },
                Found::Wrong => Found::At("it".to_owned()),
                mistake => mistake,
            },
            _ => return is_function_field(key, field),
        })
    })
}

fn is_value(value: &Value) -> Found {
    if value == "new" || value == "primitive" {
        return Found::Right;
    }
    let result = is_shape(value, |key, field| {
        Some(match key {
            "param" => is_place(field).into(),
            "new" => (field == true).into(),
            "promise" => is_promise(field),
            "inside" => is_record(field, |_| true, is_value),
            "keeps" | "keepsInside" => is_list(field, |place| place == "*" || is_place(place)),
            "optional" => field.is_boolean().into(),
            _ => return is_function_field(key, field),
        })
    });
    let says_something = value
        .as_object()
        .is_some_and(|fields| fields.keys().any(|key| key != "optional"));
    if result.is_right() && !says_something {
        return Found::Wrong;
    }
    result
}

fn is_library_field(key: &str, field: &Value) -> Option<Found> {
    Some(match key {
        "package" | "version" | "checker" => is_text(field).into(),
        "format" => is_position(field).into(),
        "productionOnly" | "commonJs" => field.is_boolean().into(),
        "platform" => Platforms::deserialize(field).is_ok().into(),
        "dependencies" => is_flat(is_record(field, |_| true, |item| is_text(item).into())),
        "files" => is_flat(is_record(
            field,
            |_| true,
            |files| {
                (is_text(&files["digest"]) && is_list(&files["names"], is_text).is_right()).into()
            },
        )),
        "import" => is_flat(is_shape(field, |key, field| {
            Some(match key {
                "effects" => is_list(field, is_other_effect),
                "hidden" => is_list(field, is_text),
                "reasons" => is_list(field, is_reason),
                "reviewed" => is_reviewed(field).into(),
                _ => return None,
            })
        })),
        "functions" => field.is_object().into(),
        _ => return None,
    })
}

fn is_reason(value: &Value) -> bool {
    let reason = Reason::deserialize(value);
    let effect = reason.and_then(|reason| serde_json::to_value(reason.effect));
    effect.is_ok_and(|effect| is_other_effect(&effect))
}

/// Without the place of the mistake.
fn is_flat(found: Found) -> Found {
    found.is_right().into()
}

/// The place in an entry that was made where it does not say what a function does. There, that is always known, or `unknown`.
fn gap_in(value: &Value, is_function: bool) -> Option<String> {
    let fields = value.as_object()?;
    let ignored: &[&str] = if is_function {
        &["reviewed", "optional", "generated"]
    } else {
        &["param", "new", "inside", "optional", "promise"]
    };
    let says_of_calling = is_function || fields.keys().any(|key| !ignored.contains(&key.as_str()));
    if !fields.contains_key("effects") && says_of_calling {
        return Some("effects".to_owned());
    }
    gap_inside(fields, "params", gap_in_parameter)
        .or_else(|| gap_inside(fields, "inside", |value| gap_in(value, false)))
        .or_else(|| {
            Some(format!(
                "returns.{}",
                gap_in(fields.get("returns")?, false)?
            ))
        })
}

fn gap_in_parameter(parameter: &Value) -> Option<String> {
    let fields = parameter.as_object()?;
    if !fields.contains_key("runs") {
        return Some("runs".to_owned());
    }
    gap_inside(fields, "params", |value| gap_in(value, false))
        .or_else(|| gap_inside(fields, "inside", gap_in_parameter))
        .or_else(|| {
            Some(format!(
                "returns.{}",
                gap_in_parameter(fields.get("returns")?)?
            ))
        })
}

fn gap_inside(
    fields: &Map<String, Value>,
    field: &str,
    find: impl Fn(&Value) -> Option<String>,
) -> Option<String> {
    let items = fields.get(field)?.as_object()?;
    items
        .iter()
        .find_map(|(key, item)| Some(format!("{field}.{key}.{}", find(item)?)))
}

fn hint_for(mistake: &str) -> &'static str {
    let last = mistake.rsplit('.').next().unwrap_or(mistake);
    if last == "promise" || mistake == "promise.effects" || mistake.ends_with(".promise.effects") {
        return r#". For a promise, that is { effects: ["throws"] } if it can be rejected, and { effects: [] } if it cannot"#;
    }
    match last {
        "effects" if is_about_parameter(mistake) => {
            r#". For a function that is passed, it is a list of names, such as ["log"], which is empty if it has to be pure"#
        }
        "allow" => {
            r#". What a function that is passed may do is in `effects` too: { runs: "now", effects: [] }"#
        }
        "throws" | "mutates" | "escapes" => {
            r#". It goes in the list of effects: ["throws", mutates(param(0)), escapes(thisObject)]"#
        }
        "effects" => {
            r#". It is a list such as ["network", "throws", mutates(param(0))], which is empty for a function that only depends on what it gets"#
        }
        _ if mistake.starts_with("params") => {
            r#". For each position, or "*" for all others, it says what happens to a function that is passed: { 0: { runs: "now" } } or { 0: { runs: "later" } }"#
        }
        _ if mistake == "it" => ". It has to be an object, such as { effects: [] }",
        _ => "",
    }
}

/// Whether a path is `params.0.effects`, with any number of `returns` and `inside.name` before the end.
fn is_about_parameter(mistake: &str) -> bool {
    let mut parts = mistake.split('.');
    if parts.next() != Some("params") || parts.next().is_none() {
        return false;
    }
    loop {
        match parts.next() {
            Some("returns") => {}
            Some("inside") => {
                parts.next();
            }
            Some("effects") => return parts.next().is_none(),
            _ => return false,
        }
    }
}

/// Checks a declaration, where `whose` is what to call it in an error.
pub fn parse_library_effects(value: &Value, whose: &str) -> Result<LibraryEffects, String> {
    let reject = |mistake: &str, name: &str| {
        let hint = hint_for(mistake);
        Err(format!(
            "{whose}: {mistake} is missing or not valid{name}{hint}"
        ))
    };
    let Value::Object(fields) = value else {
        return reject("it", "");
    };
    let is_made = fields.contains_key("checker");
    // One of another version can have other fields. It does not count, and says so where it is used.
    if let Some(checker) = fields.get("checker").and_then(Value::as_str)
        && value["format"] != FORMAT
    {
        return Ok(LibraryEffects {
            checker: Some(checker.to_owned()),
            format: Some(-1),
            ..LibraryEffects::default()
        });
    }
    if let Some(mistake) = mistake_in(fields, is_library_field) {
        return reject(&mistake, "");
    }
    for (name, entry) in fields
        .get("functions")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let mistake = match is_entry(entry) {
            Found::Right if is_made && entry.get("reviewed").is_none() => gap_in(entry, true),
            // It names no files, so nothing has this digest.
            Found::Right if !is_made && entry["reviewed"].is_object() => {
                Some("reviewed".to_owned())
            }
            Found::Right => None,
            Found::Wrong => Some("it".to_owned()),
            Found::At(mistake) => Some(mistake),
        };
        if let Some(mistake) = mistake {
            return reject(&mistake, &format!(" in the entry for {name}"));
        }
    }
    if !is_made && value["import"]["reviewed"].is_object() {
        return reject("import.reviewed", "");
    }
    let needed = [
        "package",
        "version",
        "productionOnly",
        "platform",
        "dependencies",
        "files",
        "import",
        "functions",
    ];
    if let Some(missing) = needed
        .iter()
        .find(|&&key| is_made && !fields.contains_key(key))
    {
        return reject(missing, "");
    }
    LibraryEffects::deserialize(value).map_err(|error| format!("{whose}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(functions: &str) -> Result<LibraryEffects, String> {
        let text = format!(r#"{{ "functions": {{ "f": {functions} }} }}"#);
        let content = serde_json::from_str(&text).expect("it is JSON");
        parse_library_effects(&content, "x")
    }

    #[test]
    fn finds_typing_errors() {
        assert!(parse(r#"{ "effects": ["log", { "kind": "mutates", "target": { "kind": "param", "index": 0 } }] }"#).is_ok());
        for wrong in [
            r#"{ "effects": ["unknow"] }"#,
            r#"{ "effect": [] }"#,
            r#"{ "effects": ["mutates"] }"#,
            r#"{ "effects": [{ "mutates": 0 }] }"#,
            r#"{ "effects": [{ "kind": "mutates", "target": { "kind": "global" } }] }"#,
            r#"{ "effects": [{ "kind": "escapes", "target": { "kind": "global", "name": "a" } }] }"#,
            r#"{ "effects": [], "params": { "x": {} } }"#,
            r#"{ "effects": [], "returns": {} }"#,
            r#"{ "generated": { "params": {} } }"#,
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        let error = parse(r#"{ "params": { "0": { "effects": 1 } } }"#).unwrap_err();
        assert!(error.starts_with("x: params.0.effects is missing or not valid in the entry for f. For a function that is passed"));
    }

    #[test]
    fn knows_all_names() {
        for name in [
            "sideEffect",
            "throws",
            "readsMutable",
            "readsReactive",
            "unknown",
            "log",
            "network",
        ] {
            assert!(is_name(&name.into()), "{name}");
        }
        for name in [
            "",
            "a b",
            "Throws",
            "throw",
            "thorws",
            "reads-mutable",
            "mutate",
            "escapes",
        ] {
            assert!(!is_name(&name.into()), "{name}");
        }
    }

    #[test]
    fn does_not_read_other_formats() {
        let old = serde_json::json!({ "checker": "1", "format": 8, "other": true });
        assert_eq!(parse_library_effects(&old, "x").unwrap().format, Some(-1));
    }
}
