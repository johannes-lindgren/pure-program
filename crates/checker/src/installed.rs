//! Finds the libraries that a repository uses, and where they are installed.

use std::cell::RefCell;
use std::path::Path;
use std::sync::LazyLock;

use indexmap::IndexMap;
use pure_analysis::{
    EffectFiles, Settings, Target, imports_in, installed_at, is_in_repo, is_script_name, join,
    options_for, package_id_of, package_name_of,
};
use pure_typescript::{ResolvedModule, Session, Store, System};
use regex::Regex;
use rustc_hash::FxHashSet;
use serde_json::{Map, Value};

/// What is installed in one place. A repository can have several versions of a library, and copies that use other versions of something else.
#[derive(Clone, Debug)]
pub struct Library {
    pub name: String,
    pub version: String,
    /// The import paths, such as `react-dom/client`, with the file that each leads to.
    pub modules: IndexMap<String, ResolvedModule>,
}

pub fn read_package(folder: &str) -> Option<Map<String, Value>> {
    let text = System::read_file(&join(folder, "package.json"))?;
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(content)) => Some(content),
        _ => None,
    }
}

/// The names in a field such as `dependencies`.
fn names_in<'p>(package: &'p Map<String, Value>, field: &str) -> impl Iterator<Item = &'p str> {
    let listed = package.get(field).and_then(Value::as_object);
    listed.into_iter().flat_map(Map::keys).map(String::as_str)
}

const LISTS: [&str; 4] = [
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
];

const CODE: [&str; 8] = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".vue"];

/// The scripts in a file of Vue.
static SCRIPTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?ms)^<script\b(?:"[^"]*"|'[^']*'|[^>"'])*>(.*?)</script\s*>"#)
        .expect("it is valid")
});

/// Looks for libraries from the folders of a repository.
pub struct Finder<'t> {
    session: &'t Session,
    /// Says where imports lead, and whether an effect file still fits.
    pub files: EffectFiles,
    root: &'t str,
    folders: &'t [String],
    packages: RefCell<IndexMap<String, Option<Map<String, Value>>>>,
}

impl<'t> Finder<'t> {
    /// `folders` are those of the packages, with the one to look from first.
    pub fn new(session: &'t Session, root: &'t str, folders: &'t [String], target: Target) -> Self {
        let settings = Settings::for_libraries(target);
        Self {
            session,
            files: EffectFiles::new(session, &options_for(target), &settings, target),
            root,
            folders,
            packages: RefCell::default(),
        }
    }

    fn lists(&self, folder: &str, name: &str) -> bool {
        let mut packages = self.packages.borrow_mut();
        let package = packages
            .entry(folder.to_owned())
            .or_insert_with(|| read_package(folder));
        let package = package.as_ref();
        package.is_some_and(|package| {
            LISTS
                .iter()
                .any(|field| names_in(package, field).any(|listed| listed == name))
        })
    }

    /// What each package that lists the library has. If none does, that is what the first one finds.
    pub fn installed(&self, specifier: &str) -> Vec<ResolvedModule> {
        let Some(name) = package_name_of(specifier) else {
            return vec![];
        };
        let find = |folder: &String| {
            let library = self
                .files
                .find_library(specifier, &join(folder, "index.ts"))
                .filter(|library| library.is_external_library_import)?;
            Some((library, self.lists(folder, name)))
        };
        let found: Vec<_> = self.folders.iter().filter_map(find).collect();
        let is_listed = found.iter().any(|(_, is_listed)| *is_listed);
        let count = if is_listed { found.len() } else { 1 };
        found
            .into_iter()
            .take(count)
            .filter(|(_, listed)| *listed == is_listed)
            .map(|(library, _)| library)
            .collect()
    }

    /// The libraries that the code in these packages imports, by import path. What is only in `devDependencies` is for tools and tests.
    pub fn used(
        &self,
        folders: &[String],
    ) -> Result<IndexMap<String, Vec<ResolvedModule>>, String> {
        let mut used = IndexMap::<String, Vec<ResolvedModule>>::new();
        for folder in folders {
            let package = read_package(folder).unwrap_or_default();
            let listed: FxHashSet<&str> = names_in(&package, "dependencies").collect();
            if listed.is_empty() {
                continue;
            }
            let mut files = vec![];
            // The folders of other packages are looked at on their own.
            let is_other = |path: &str| path != folder && folders.iter().any(|other| other == path);
            add_code(folder, &is_other, &mut FxHashSet::default(), &mut files);
            for file_name in &files {
                for specifier in self.imports_of(file_name)? {
                    if !package_name_of(&specifier).is_some_and(|name| listed.contains(name)) {
                        continue;
                    }
                    let library = self.files.find_library(&specifier, file_name);
                    let Some(library) = library.filter(|library| {
                        let path = &library.resolved_file_name;
                        is_script_name(path)
                            && !is_in_repo(path, self.root)
                            // It already says what it does.
                            && !self.files.is_shipped(&specifier, file_name, library)
                    }) else {
                        continue;
                    };
                    let known = used.entry(specifier).or_default();
                    let is_known = known
                        .iter()
                        .any(|known| known.resolved_file_name == library.resolved_file_name);
                    if !is_known {
                        known.push(library);
                    }
                }
            }
        }
        Ok(used)
    }

    fn imports_of(&self, file_name: &str) -> Result<Vec<String>, String> {
        let Some(mut text) = System::read_file(file_name) else {
            return Ok(vec![]);
        };
        let mut name = file_name.to_owned();
        if file_name.ends_with(".vue") {
            let scripts = SCRIPTS
                .captures_iter(&text)
                .map(|script| script[1].to_owned() + "\n");
            text = scripts.collect();
            name += ".tsx";
        }
        // This keeps no file, since there can be thousands.
        let store = Store::default();
        let file = self.session.parse(&store, &name, &text)?;
        Ok(imports_in(file).into_iter().map(str::to_owned).collect())
    }
}

/// Finds the files with code, without those that something made.
fn add_code(
    folder: &str,
    is_other: &impl Fn(&str) -> bool,
    seen: &mut FxHashSet<String>,
    found: &mut Vec<String>,
) {
    // A link can lead back.
    if !seen.insert(System::real_path(folder)) {
        return;
    }
    let mut folders = vec![];
    let mut files = vec![];
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_left_out = matches!(&*name, "node_modules" | "dist" | "build");
        let path = join(folder, &name);
        if is_left_out || name.starts_with('.') || is_other(&path) {
            continue;
        }
        if Path::new(&path).is_dir() {
            folders.push(path);
        } else if CODE.iter().any(|extension| name.ends_with(extension)) {
            files.push(path);
        }
    }
    files.sort_unstable();
    folders.sort_unstable();
    found.append(&mut files);
    for folder in folders {
        add_code(&folder, is_other, seen, found);
    }
}

/// Collects libraries by the place where they are installed.
#[derive(Default)]
pub struct Libraries(IndexMap<(String, String), Library>);

impl Libraries {
    pub fn add(&mut self, specifier: &str, module: ResolvedModule) {
        let name = package_name_of(specifier).unwrap_or(specifier).to_owned();
        let path = &module.resolved_file_name;
        let place = installed_at(path).unwrap_or(path).to_owned();
        let library = self.0.entry((name.clone(), place));
        let library = library.or_insert_with(|| Library {
            name,
            version: package_id_of(&module).version,
            modules: IndexMap::new(),
        });
        library.modules.insert(specifier.to_owned(), module);
    }

    /// Those of each name together, with the newest version first.
    pub fn by_name(self) -> Vec<Vec<Library>> {
        let mut groups = IndexMap::<String, Vec<Library>>::new();
        for library in self.0.into_values() {
            groups
                .entry(library.name.clone())
                .or_default()
                .push(library);
        }
        groups.sort_unstable_keys();
        let sorted = groups.into_values().map(|mut group| {
            group.sort_by(|a, b| compare_versions(&b.version, &a.version));
            group
        });
        sorted.collect()
    }
}

/// Compares numbers in a text as numbers, so that 10 comes after 9.
fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |version: &str| {
        let parts = version.split_inclusive(|letter: char| !letter.is_ascii_digit());
        let parts = parts.map(|part| {
            let end = part.find(|letter: char| !letter.is_ascii_digit());
            let (number, rest) = part.split_at(end.unwrap_or(part.len()));
            (number.parse::<u64>().unwrap_or(0), rest.to_owned())
        });
        parts.collect::<Vec<_>>()
    };
    parts(a).cmp(&parts(b))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::compare_versions;

    #[test]
    fn compares_versions() {
        assert_eq!(compare_versions("1.10.0", "1.9.0"), Ordering::Greater);
        assert_eq!(compare_versions("2.0.0", "10.0.0"), Ordering::Less);
        assert_eq!(compare_versions("1.0.0-beta.2", "1.0.0"), Ordering::Greater);
        assert_eq!(compare_versions("1.0.0", "1.0.0"), Ordering::Equal);
    }
}
