//! The file with the effects of all libraries, `index.json`, and the types that go with it.

use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pure_analysis::{LibraryEffects, join, parse_library_effects};
use serde_json::{Map, Value};

pub const INDEX: &str = "index.json";
const TYPES: &str = "index.d.ts";

/// An entry that this command made, for one version of a library.
#[derive(Clone)]
pub struct Entry {
    /// As it is in the file, because a person can have written a part of it.
    pub content: Arc<Value>,
    pub is_new: bool,
}

/// What the index has for each import path, which can also be something that a person wrote.
#[derive(Clone, Default)]
pub struct Index(Map<String, Value>);

fn items_of(entry: &Value) -> &[Value] {
    match entry {
        Value::Array(items) => items,
        item => std::slice::from_ref(item),
    }
}

impl Index {
    pub fn read(folder: &str) -> Result<Self, String> {
        let file_name = join(folder, INDEX);
        let Some(text) = pure_typescript::System::read_file(&file_name) else {
            return Ok(Self::default());
        };
        let content = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| format!("{file_name} cannot be read: {error}"))?;
        match content {
            Value::Object(content) => Ok(Self(content)),
            _ => Err(format!(
                "{file_name} must have an object with the effects by import path"
            )),
        }
    }

    /// The import paths that this command wrote an entry for.
    pub fn described(&self) -> Vec<&str> {
        let is_made = |entry: &Value| {
            items_of(entry)
                .iter()
                .any(|item| item.get("checker").is_some())
        };
        let mut found: Vec<_> = self
            .0
            .iter()
            .filter(|(_, entry)| is_made(entry))
            .map(|(specifier, _)| specifier.as_str())
            .collect();
        found.sort_unstable();
        found
    }

    /// The entries for an import path, one for each version.
    pub fn entries(
        &self,
        specifier: &str,
        folder: &str,
    ) -> Result<Vec<(Entry, LibraryEffects)>, String> {
        let place = format!("{}[\"{specifier}\"]", join(folder, INDEX));
        let read = |item: &Value| {
            let library = match item {
                Value::Bool(false) => LibraryEffects::default(),
                item => parse_library_effects(item.clone(), &place)?,
            };
            if !library.is_made() {
                return Err(format!(
                    "{place} was not made by this command, so it is left as it is"
                ));
            }
            let content = Arc::new(item.clone());
            Ok((
                Entry {
                    content,
                    is_new: false,
                },
                library,
            ))
        };
        let items = self.0.get(specifier).map_or(&[][..], items_of);
        items.iter().map(read).collect()
    }

    /// Those for other versions than the ones in a list.
    pub fn others(&self, specifier: &str, made: &[Entry]) -> Vec<Entry> {
        let items = self.0.get(specifier).map_or(&[][..], items_of);
        let is_other = |item: &&Value| {
            !made
                .iter()
                .any(|entry| entry.content["version"] == item["version"])
        };
        items
            .iter()
            .filter(is_other)
            .map(|item| Entry {
                content: Arc::new(item.clone()),
                is_new: false,
            })
            .collect()
    }

    /// Writes the index with other entries for some import paths. Returns whether something changed in the files.
    /// `schema` is the path to the JSON Schema, by which an editor explains and checks the file.
    pub fn write(
        &mut self,
        folder: &str,
        schema: &str,
        changes: IndexMap<String, Vec<Entry>>,
    ) -> Result<bool, String> {
        for (specifier, mut versions) in changes {
            let entry = match versions.len() {
                0 => continue,
                1 => Arc::unwrap_or_clone(versions.remove(0).content),
                _ => versions
                    .into_iter()
                    .map(|entry| Arc::unwrap_or_clone(entry.content))
                    .collect(),
            };
            self.0.insert(specifier, entry);
        }
        let schema = self.0.shift_remove("$schema").unwrap_or(schema.into());
        self.0.sort_keys();
        let types = self.types();
        self.0.shift_insert(0, "$schema".to_owned(), schema);
        let error = |error: std::io::Error| format!("{folder} cannot be written: {error}");
        std::fs::create_dir_all(folder).map_err(error)?;
        let text = write_lines(&self.0) + "\n";
        let is_changed = write_text(&join(folder, INDEX), &text).map_err(error)?;
        Ok(write_text(&join(folder, TYPES), &types).map_err(error)? || is_changed)
    }

    /// From JSON alone, TypeScript only knows that `"primitive"` is some text.
    fn types(&self) -> String {
        let names = if self.0.contains_key("globals") {
            "GlobalEffects, LibraryEffects"
        } else {
            "LibraryEffects"
        };
        let fields = self.0.iter().map(|(specifier, entry)| {
            let kind = match entry {
                Value::Bool(false) => "false",
                _ if specifier == "globals" => "GlobalEffects",
                Value::Array(_) => "readonly LibraryEffects[]",
                _ => "LibraryEffects",
            };
            format!("  readonly {}: {kind};\n", Value::from(specifier.as_str()))
        });
        let fields: String = fields.collect();
        format!(
            "// Made by `pure-program generate`: the types of {INDEX}.\nimport type {{ {names} }} from \"pure-program\";\n\ndeclare const effects: {{\n{fields}}};\nexport default effects;\n"
        )
    }
}

/// Writes a file, unless it has this text already. Tells whether it did.
fn write_text(file_name: &str, text: &str) -> std::io::Result<bool> {
    let is_same = |old: Vec<u8>| String::from_utf8_lossy(&old).replace("\r\n", "\n") == text;
    if Path::new(file_name).exists() && std::fs::read(file_name).is_ok_and(is_same) {
        return Ok(false);
    }
    std::fs::write(file_name, text)?;
    Ok(true)
}

/// Writes each function on a line of its own, to make changes easy to review.
pub fn write_lines(all: &Map<String, Value>) -> String {
    let mut text = String::new();
    add_object(all, &mut vec![], &mut text);
    text
}

fn add_object<'v>(fields: &'v Map<String, Value>, path: &mut Vec<&'v str>, text: &mut String) {
    let indent = "  ".repeat(path.len());
    *text += "{\n";
    for (index, (name, value)) in fields.iter().enumerate() {
        if index > 0 {
            *text += ",\n";
        }
        *text += &format!("{indent}  {}: ", Value::from(name.as_str()));
        path.push(name);
        add_lines(value, path, text);
        path.pop();
    }
    *text += &format!("\n{indent}}}");
}

fn add_lines<'v>(value: &'v Value, path: &mut Vec<&'v str>, text: &mut String) {
    let is_function = path.len() > 1 && path[path.len() - 2] == "functions";
    let is_entry = is_function || path.last() == Some(&"import");
    match value {
        // The versions of a library.
        Value::Array(items) if !is_entry && items.iter().any(Value::is_object) => {
            let indent = "  ".repeat(path.len());
            *text += "[\n";
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    *text += ",\n";
                }
                *text += &format!("{indent}  ");
                path.push("");
                add_lines(item, path, text);
                path.pop();
            }
            *text += &format!("\n{indent}]");
        }
        Value::Object(fields) if !is_entry && !fields.is_empty() => add_object(fields, path, text),
        value => add_spaced(value, text),
    }
}

/// Writes a value on one line.
fn add_spaced(value: &Value, text: &mut String) {
    match value {
        Value::Array(items) => {
            *text += "[";
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    *text += ", ";
                }
                add_spaced(item, text);
            }
            *text += "]";
        }
        Value::Object(fields) if !fields.is_empty() => {
            for (index, (name, value)) in fields.iter().enumerate() {
                *text += if index > 0 { ", " } else { "{ " };
                *text += &format!("{}: ", Value::from(name.as_str()));
                add_spaced(value, text);
            }
            *text += " }";
        }
        value => *text += &value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::write_lines;

    #[test]
    fn writes_each_function_on_a_line() {
        let index = json!({
            "$schema": "./a.json",
            "day": { "files": {}, "import": { "effects": [] }, "functions": { "add": { "effects": ["throws", { "kind": "mutates", "target": { "kind": "param", "index": 0 } }] } } },
            "two": [{ "version": "1" }, { "version": "2" }],
        });
        let Value::Object(index) = index else {
            panic!("it is an object")
        };
        let expected = r#"{
  "$schema": "./a.json",
  "day": {
    "files": {},
    "import": { "effects": [] },
    "functions": {
      "add": { "effects": ["throws", { "kind": "mutates", "target": { "kind": "param", "index": 0 } }] }
    }
  },
  "two": [
    {
      "version": "1"
    },
    {
      "version": "2"
    }
  ]
}"#;
        assert_eq!(write_lines(&index), expected);
    }
}
