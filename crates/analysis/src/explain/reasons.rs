//! Why importing a library has an effect, in a few words for its effect file.

use pure_core::{Effect, FunctionId};

use super::words::steps_of;
use super::{Analysis, Location};
use crate::effects::Reason;
use crate::paths::{find_package_file, folder_of, installed_at, relative};

/// The file with the name of its package in front, as an import would write it.
fn name_of(file_name: &str) -> String {
    let (folder, package) = match installed_at(file_name) {
        Some(folder) => {
            let start = "/node_modules/";
            let index = folder.rfind(start).expect("it is installed");
            (folder.to_owned(), folder[index + start.len()..].to_owned())
        }
        None => {
            let Some(package_file) = find_package_file(folder_of(file_name)) else {
                return relative(folder_of(file_name), file_name);
            };
            let text = pure_typescript::System::read_file(&package_file).unwrap_or_default();
            let content: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let folder = folder_of(&package_file).to_owned();
            let name = content["name"].as_str().unwrap_or_default().to_owned();
            (folder, name)
        }
    };
    let path = relative(&folder, file_name);
    if package.is_empty() {
        path
    } else {
        format!("{package}/{path}")
    }
}

/// Code of others is printed in a terminal, which acts on some characters.
fn printable(text: &str) -> String {
    text.chars().filter(|char| !char.is_control()).collect()
}

impl<'a> Analysis<'a> {
    /// What the code does that has the effect by itself, without the functions that lead there.
    pub(crate) fn reason_of(&self, id: FunctionId, effect: &Effect) -> Option<Reason> {
        let path = self.analyzer.explain(id, effect);
        let last = self.functions.facts_of(*path.last()?);
        let cause = last.effects.get(effect).copied().flatten();
        // The effect file of another library already has the reason.
        if let Some(reason) = cause.and_then(|cause| self.reason_at(cause, effect)) {
            return Some(reason);
        }
        let mut explanation = self.explain_path(&path, effect, cause)?;
        let Location {
            file_name, line, ..
        } = explanation.location.take()?;
        explanation.imports.clear();
        let has_cause = explanation.cause.is_some();
        let calls = explanation.calls.last().filter(|_| !has_cause).cloned();
        let steps = steps_of(&explanation, calls.as_slice());
        (!steps.is_empty()).then(|| Reason {
            effect: effect.clone(),
            text: printable(&steps.join(", which ")),
            file: printable(&name_of(&file_name)),
            line,
        })
    }
}
