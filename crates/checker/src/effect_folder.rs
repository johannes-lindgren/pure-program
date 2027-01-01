//! The folder with the effects of libraries: a folder for each import path, and in it a file for
//! each version and its code, such as `clsx/2.1.1-5e6ab53b.json`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use indexmap::IndexMap;
use pure_analysis::{LibraryEffects, join, parse_library_effects, short_digest};
use pure_typescript::System;
use serde_json::{Map, Value};

/// An entry that this command made, for one version of a library.
#[derive(Clone)]
pub struct Entry {
    /// As it is in the file, because a person can have written a part of it.
    pub content: Arc<Value>,
    pub is_new: bool,
}

/// The effects by import path and by the name of the file, which can also be something that a person wrote.
#[derive(Clone, Default)]
pub struct Folder {
    path: String,
    libraries: BTreeMap<String, BTreeMap<String, Arc<Value>>>,
    /// Where files say that their JSON Schema is. That stays, although an install can add a shorter path.
    schemas: BTreeMap<String, Value>,
}

const MODULES: &str = "node_modules";

/// A name that every system can have for a file, and that says what it was before.
fn encode(name: &str) -> String {
    let mut encoded = String::new();
    for (index, byte) in name.bytes().enumerate() {
        let is_plain = byte.is_ascii_alphanumeric() || b"@-_.+~".contains(&byte);
        // No name can lead out of the folder, be hidden, or look like the folder of a package manager.
        let is_special = index == 0 && (byte == b'.' || name == MODULES);
        if is_plain && !is_special {
            encoded.push(byte.into());
        } else {
            encoded += &format!("%{byte:02X}");
        }
    }
    encoded
}

fn decode(name: &str) -> String {
    let mut parts = name.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.get(..2).map(|code| u8::from_str_radix(code, 16)) {
            Some(Ok(byte)) => {
                bytes.push(byte);
                bytes.extend(&part.as_bytes()[2..]);
            }
            _ => {
                bytes.push(b'%');
                bytes.extend(part.as_bytes());
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Such as `@scope/name/part`.
fn folder_for(specifier: &str) -> String {
    let names: Vec<_> = specifier.split('/').map(encode).collect();
    names.join("/")
}

/// The name of the file for an entry. What a person changes in the effects does not change it.
fn file_name_for(library: &LibraryEffects) -> String {
    let version = library
        .version
        .as_deref()
        .filter(|version| !version.is_empty());
    let digest = library.digest();
    let parts = [
        version.map(encode),
        digest.map(|digest| short_digest(&digest).to_owned()),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    format!("{}.json", parts.join("-"))
}

fn is_made(content: &Value) -> bool {
    content.get("checker").is_some()
}

fn is_reviewed(content: &Value) -> bool {
    let functions = content["functions"].as_object().into_iter().flatten();
    functions
        .map(|(_, entry)| entry)
        .chain([&content["import"]])
        .any(|entry| entry.get("reviewed").is_some())
}

impl Folder {
    pub fn read(path: &str) -> Result<Self, String> {
        let mut folder = Self {
            path: path.to_owned(),
            libraries: BTreeMap::new(),
            schemas: BTreeMap::new(),
        };
        // Next to the folders can be other files, such as `package.json`.
        for name in System::entries(path).1 {
            folder.read_inside(&name)?;
        }
        Ok(folder)
    }

    fn read_inside(&mut self, path: &str) -> Result<(), String> {
        let name = path.rsplit('/').next().unwrap_or(path);
        if name == MODULES || name.starts_with('.') {
            return Ok(());
        }
        let (files, folders) = System::entries(&join(&self.path, path));
        for file in files.iter().filter(|file| file.ends_with(".json")) {
            let file_name = join(&self.path, &format!("{path}/{file}"));
            let text = System::read_file(&file_name).unwrap_or_default();
            let content = serde_json::from_str(&text)
                .map_err(|error| format!("{file_name} cannot be read: {error}"))?;
            let Value::Object(mut content) = content else {
                return Err(format!("{file_name} must have an object"));
            };
            if let Some(schema) = content.shift_remove("$schema") {
                self.schemas.insert(format!("{path}/{file}"), schema);
            }
            let specifier: Vec<_> = path.split('/').map(decode).collect();
            let library = self.libraries.entry(specifier.join("/")).or_default();
            library.insert(file.clone(), Arc::new(content.into()));
        }
        for name in folders {
            self.read_inside(&format!("{path}/{name}"))?;
        }
        Ok(())
    }

    /// The import paths that this command wrote a file for.
    pub fn described(&self) -> Vec<&str> {
        let libraries = self.libraries.iter();
        let made = libraries.filter(|(_, files)| files.values().any(|content| is_made(content)));
        made.map(|(specifier, _)| specifier.as_str()).collect()
    }

    fn files_of(&self, specifier: &str) -> impl Iterator<Item = (&String, &Arc<Value>)> {
        self.libraries.get(specifier).into_iter().flatten()
    }

    /// The entries for an import path, one for each version.
    pub fn entries(&self, specifier: &str) -> Result<Vec<(Entry, LibraryEffects)>, String> {
        let read = |(name, content): (&String, &Arc<Value>)| {
            let place = join(&self.path, &format!("{}/{name}", folder_for(specifier)));
            let library = parse_library_effects(content, &place)?;
            if !library.is_made() {
                return Err(format!(
                    "{place} was not made by this command, so it is left as it is"
                ));
            }
            let content = content.clone();
            let is_new = false;
            Ok((Entry { content, is_new }, library))
        };
        self.files_of(specifier).map(read).collect()
    }

    /// Those for other versions than the ones in a list.
    pub fn others(&self, specifier: &str, made: &[Entry]) -> Vec<Entry> {
        let is_other = |content: &&Arc<Value>| {
            !made
                .iter()
                .any(|entry| entry.content["version"] == content["version"])
        };
        let contents = self.files_of(specifier).map(|(_, content)| content);
        let others = contents.filter(is_other).cloned();
        others
            .map(|content| Entry {
                content,
                is_new: false,
            })
            .collect()
    }

    /// Writes the files for some import paths, and deletes the others that it has for them. Returns whether something
    /// changed. `schema` is the path from the folder to the JSON Schema, by which an editor explains and checks a file.
    pub fn write(
        &mut self,
        schema: &str,
        changes: IndexMap<String, Vec<Entry>>,
    ) -> Result<bool, String> {
        let mut is_changed = false;
        for (specifier, entries) in changes {
            if entries.is_empty() {
                continue;
            }
            let folder = folder_for(&specifier);
            let up = "../".repeat(folder.split('/').count());
            let schema = format!("{up}{}", schema.trim_start_matches("./"));
            let mut files = BTreeMap::new();
            for Entry { content, .. } in entries {
                let name = file_name_for(&parse_library_effects(&content, &specifier)?);
                let mut all = Map::new();
                let known = self.schemas.get(&format!("{folder}/{name}")).cloned();
                all.insert(
                    "$schema".to_owned(),
                    known.unwrap_or_else(|| schema.clone().into()),
                );
                all.extend(content.as_object().cloned().unwrap_or_default());
                let path = join(&self.path, &format!("{folder}/{name}"));
                is_changed |= write_text(&path, &(write_lines(&all) + "\n"))
                    .map_err(|error| format!("{path} cannot be written: {error}"))?;
                files.insert(name, content);
            }
            let old = self.libraries.insert(specifier, files.clone());
            let unused = old.iter().flatten();
            for (name, _) in unused.filter(|(name, _)| !files.contains_key(*name)) {
                self.delete(&format!("{folder}/{name}"))?;
                is_changed = true;
            }
        }
        Ok(is_changed)
    }

    /// Deletes the files for an import path that nothing uses any more. Returns `false` if a person wrote a part of them, and then leaves them.
    pub fn remove(&mut self, specifier: &str) -> Result<bool, String> {
        let contents = self.files_of(specifier).map(|(_, content)| content);
        if contents
            .into_iter()
            .any(|content| !is_made(content) || is_reviewed(content))
        {
            return Ok(false);
        }
        let folder = folder_for(specifier);
        for name in self.libraries.remove(specifier).unwrap_or_default().keys() {
            self.delete(&format!("{folder}/{name}"))?;
        }
        Ok(true)
    }

    /// Also deletes the folders around a file that are empty then.
    fn delete(&self, path: &str) -> Result<(), String> {
        let mut path = join(&self.path, path);
        std::fs::remove_file(&path)
            .map_err(|error| format!("{path} cannot be deleted: {error}"))?;
        while let Some((folder, _)) = path.rsplit_once('/')
            && folder != self.path.trim_end_matches('/')
            && std::fs::remove_dir(folder).is_ok()
        {
            path = folder.to_owned();
        }
        Ok(())
    }
}

/// Writes a file, unless it has this text already. Tells whether it did.
fn write_text(file_name: &str, text: &str) -> std::io::Result<bool> {
    let is_same = |old: Vec<u8>| String::from_utf8_lossy(&old).replace("\r\n", "\n") == text;
    if Path::new(file_name).exists() && std::fs::read(file_name).is_ok_and(is_same) {
        return Ok(false);
    }
    if let Some(folder) = Path::new(file_name).parent() {
        std::fs::create_dir_all(folder)?;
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

    use super::{decode, folder_for, write_lines};

    #[test]
    fn names_folders_by_import_path() {
        let all = [
            ("react-dom/client", "react-dom/client"),
            ("@scope/name/a.js", "@scope/name/a.js"),
            ("a/../b", "a/%2E./b"),
            ("node_modules/c:d", "%6Eode_modules/c%3Ad"),
        ];
        for (specifier, folder) in all {
            assert_eq!(folder_for(specifier), folder);
            let names: Vec<_> = folder.split('/').map(decode).collect();
            assert_eq!(names.join("/"), specifier);
        }
    }

    #[test]
    fn writes_each_function_on_a_line() {
        let library = json!({
            "version": "1",
            "files": { ".": { "names": ["a.js", "b.js"] } },
            "import": { "effects": [] },
            "functions": { "add": { "effects": ["throws", { "kind": "mutates", "target": { "kind": "param", "index": 0 } }] } },
        });
        let Value::Object(library) = library else {
            panic!("it is an object")
        };
        let expected = r#"{
  "version": "1",
  "files": {
    ".": {
      "names": ["a.js", "b.js"]
    }
  },
  "import": { "effects": [] },
  "functions": {
    "add": { "effects": ["throws", { "kind": "mutates", "target": { "kind": "param", "index": 0 } }] }
  }
}"#;
        assert_eq!(write_lines(&library), expected);
    }
}
