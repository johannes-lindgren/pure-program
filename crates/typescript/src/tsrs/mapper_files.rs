//! What the output of a content mapper depends on, apart from the text that it gets.
//!
//! A mapper names the files that it gets its options from. The rest is recorded here: its own code, the versions
//! of the packages around the project, which it can look for, and to which package a file belongs.

use rustc_hash::FxHashSet;
use tsrs_core::tspath;
use tsrs_vfs::FS;

use crate::record::RecordedDisk;
use crate::system::System;

#[derive(Default)]
pub(super) struct MapperFiles {
    /// The folders that were looked at, each for one purpose.
    packages: FxHashSet<String>,
    installed: FxHashSet<String>,
    around: FxHashSet<String>,
}

fn is_script(name: &str) -> bool {
    [".js", ".cjs", ".mjs", ".ts", ".cts", ".mts"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// A folder and those around it, from the inside to the outside.
fn upwards(folder: &str) -> impl Iterator<Item = &str> {
    std::iter::successors(Some(folder.trim_end_matches('/')), |folder| {
        let (outer, _) = folder.rsplit_once('/')?;
        Some(outer)
    })
}

/// The packages that `package.json` says it uses, apart from those that its user has to install.
fn dependencies_in(manifest: &[u8]) -> Vec<String> {
    let content: serde_json::Value = serde_json::from_slice(manifest).unwrap_or_default();
    ["dependencies", "optionalDependencies"]
        .iter()
        .filter_map(|field| content.get(field)?.as_object())
        .flat_map(|packages| packages.keys().cloned())
        .collect()
}

impl MapperFiles {
    /// A file that a mapper names. `false` if it is code, such as a plugin, which can use more than this file.
    pub fn add_watched(name: &str) -> bool {
        System::read_bytes(name);
        !is_script(name)
    }

    /// The code of a package, and of all that it uses.
    pub fn add_package(&mut self, folder: &str) {
        let folder = System::real_path(folder);
        if !self.packages.insert(folder.clone()) {
            return;
        }
        Self::add_code(&folder);
        let manifest = System::read_bytes(&format!("{folder}/package.json"));
        for name in dependencies_in(&manifest.unwrap_or_default()) {
            let places = upwards(&folder).filter(|outer| !outer.ends_with("/node_modules"));
            let mut places = places.map(|outer| format!("{outer}/node_modules/{name}"));
            // The questions about places where it is not are recorded too.
            if let Some(found) = places.find(|place| System::directory_exists(place)) {
                self.add_package(&found);
            }
        }
    }

    fn add_code(folder: &str) {
        let entries = RecordedDisk.get_accessible_entries(folder);
        for name in entries.files {
            if is_script(&name) || name.ends_with(".json") {
                System::read_bytes(&format!("{folder}/{name}"));
            }
        }
        for name in entries.directories {
            if name != "node_modules" {
                Self::add_code(&format!("{folder}/{name}"));
            }
        }
    }

    /// The packages that code in a folder can import, with their versions.
    pub fn add_installed(&mut self, folder: &str) {
        for outer in upwards(folder) {
            let modules = format!("{outer}/node_modules");
            if !self.installed.insert(modules.clone()) {
                return;
            }
            for name in RecordedDisk.get_accessible_entries(&modules).directories {
                let place = format!("{modules}/{name}");
                if name.starts_with('@') {
                    for name in RecordedDisk.get_accessible_entries(&place).directories {
                        System::read_bytes(&format!("{place}/{name}/package.json"));
                    }
                } else if !name.starts_with('.') {
                    System::read_bytes(&format!("{place}/package.json"));
                }
            }
        }
    }

    /// Each `package.json` that a file in this folder can belong to.
    pub fn add_packages_around(&mut self, folder: &str) {
        for outer in upwards(tspath::remove_trailing_directory_separator(folder)) {
            if !self.around.insert(outer.to_owned()) {
                return;
            }
            System::read_bytes(&format!("{outer}/package.json"));
        }
    }
}
