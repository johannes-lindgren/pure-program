//! Finds the JavaScript that an import leads to, as a bundler for browsers or as
//! Node.js does. TypeScript's own resolver knows `exports` and `main`. It does not
//! know the older fields of `package.json` that bundlers read before `main`.

use std::cell::OnceCell;
use std::rc::Rc;

use pure_typescript::{Files, Memory, PackageId, ResolvedModule, Resolver, Session, System};
use serde_json::{Map, Value, json};

use crate::environment::{Environment, Environments, is_built_in};
use crate::paths::{folder_of, installed_at, join, package_part};

/// What the code runs on, and in which mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub production_only: bool,
    pub environments: Environments,
}

impl Target {
    /// The conditions in `exports` that count, next to `import` or `require`, and `default`.
    fn conditions(self) -> Vec<&'static str> {
        let mode = if self.production_only {
            "production"
        } else {
            "development"
        };
        match self.environments.first() {
            Environment::Browser => vec![mode, "module", "browser"],
            Environment::Node => vec![mode, "node"],
            // The same as the plugin for Vite. Wrangler takes no `module`, which few packages have.
            Environment::Cloudflare => vec![mode, "workerd", "worker", "module", "browser"],
        }
    }
}

/// The name of a file that stands for a module that is left out for browsers.
const EMPTY: &str = "/__empty__.js";

/// What bundlers read before `main`, after `browser`.
const FIELDS: [&str; 3] = ["module", "jsnext:main", "jsnext"];

/// How to find the JavaScript of a package. Some have other files for production than for development.
pub fn library_options(target: Target, main: &Value) -> Value {
    let mut options = json!({
        "allowJs": true,
        "customConditions": target.conditions(),
        // TypeScript counts files here, not packages.
        "maxNodeModuleJsDepth": 1000,
        "module": 99,
        "moduleResolution": 100,
        "noEmit": true,
        "types": [],
        // Without it, imports lead to declarations again.
        "noDtsResolution": true,
    });
    for name in ["lib", "target"] {
        if !main[name].is_null() {
            options[name] = main[name].clone();
        }
    }
    options
}

/// TypeScript would apply `typesVersions` to the JavaScript too, and then not find
/// it. It would also take an `index.ts` that is published next to the JavaScript,
/// even before the file that `main` names.
pub struct Scripts;

fn is_typescript(path: &str) -> bool {
    let extension = path.rsplit_once('.').map_or("", |(_, extension)| extension);
    matches!(extension, "ts" | "tsx" | "cts" | "ctsx" | "mts" | "mtsx")
}

impl Files for Scripts {
    fn exists(&self, path: &str) -> bool {
        !(is_typescript(path) && installed_at(path).is_some()) && System::file_exists(path)
    }

    fn read(&self, path: &str) -> Option<String> {
        let text = System::read_file(path)?;
        if !path.ends_with("package.json") {
            return Some(text);
        }
        const NAME: &str = "\"typesVersions\"";
        match text.find(NAME) {
            Some(start) if text[start + NAME.len()..].trim_start().starts_with(':') => Some(
                format!("{}\"-\"{}", &text[..start], &text[start + NAME.len()..]),
            ),
            _ => Some(text),
        }
    }
}

/// Finds the JavaScript of packages with some options.
pub struct ScriptResolver {
    session: Session,
    /// The process that sees the files as [`Scripts`] gives them. It is only started if it is needed.
    over_scripts: Rc<OnceCell<Session>>,
    options: Value,
    pub environments: Environments,
    /// With the files as [`Scripts`] gives them.
    scripts: OnceCell<Resolver>,
    /// With all files. Some packages only have TypeScript.
    all: OnceCell<Resolver>,
    with_json: OnceCell<Resolver>,
    packages: Memory<String, Option<Rc<Map<String, Value>>>>,
    found: Memory<(String, String, Option<u32>), Option<ResolvedModule>>,
}

fn script_at(path: String) -> ResolvedModule {
    ResolvedModule {
        resolved_file_name: path,
        is_external_library_import: true,
        extension: ".js".to_owned(),
        package_id: None,
    }
}

fn empty_in(folder: &str) -> ResolvedModule {
    script_at(format!("{folder}{EMPTY}"))
}

pub fn is_empty_module(path: &str) -> bool {
    path.ends_with(EMPTY)
}

fn is_relative(specifier: &str) -> bool {
    matches!(specifier, "." | "..") || specifier.starts_with("./") || specifier.starts_with("../")
}

impl ScriptResolver {
    pub fn new(session: &Session, options: Value, environments: Environments) -> Self {
        Self {
            session: session.clone(),
            over_scripts: Rc::default(),
            options,
            environments,
            scripts: OnceCell::new(),
            all: OnceCell::new(),
            with_json: OnceCell::new(),
            packages: Memory::default(),
            found: Memory::default(),
        }
    }

    /// Another one, which shares the processes.
    pub fn with_options(&self, options: Value) -> Self {
        Self {
            over_scripts: self.over_scripts.clone(),
            ..Self::new(&self.session, options, self.environments)
        }
    }

    fn over_scripts<'r>(&self, resolver: &'r OnceCell<Resolver>, options: &Value) -> &'r Resolver {
        resolver.get_or_init(|| {
            let session = self.over_scripts.get_or_init(|| {
                self.session
                    .with_files(Box::new(Scripts))
                    .unwrap_or_else(|error| panic!("{error}"))
            });
            Resolver::new(session, options).unwrap_or_else(|error| panic!("{error}"))
        })
    }

    fn ask(&self, specifier: &str, folder: &str, mode: Option<u32>) -> Option<ResolvedModule> {
        let all = || {
            self.all.get_or_init(|| {
                Resolver::new(&self.session, &self.options)
                    .unwrap_or_else(|error| panic!("{error}"))
            })
        };
        self.over_scripts(&self.scripts, &self.options)
            .resolve(specifier, folder, mode)
            .or_else(|| all().resolve(specifier, folder, mode))
    }

    fn package_in(&self, folder: &str) -> Option<Rc<Map<String, Value>>> {
        self.packages.get(folder.to_owned(), || {
            let text = Scripts.read(&format!("{folder}/package.json"))?;
            match serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()? {
                Value::Object(content) => Some(Rc::new(content)),
                _ => None,
            }
        })
    }

    /// The JavaScript that an import in a file leads to. `mode` is for `import` or `require`.
    pub fn resolve(
        &self,
        specifier: &str,
        from_file: &str,
        mode: Option<u32>,
    ) -> Option<ResolvedModule> {
        let folder = folder_of(from_file);
        let key = (folder.to_owned(), specifier.to_owned(), mode);
        self.found
            .get(key, || self.find(specifier, from_file, folder, mode))
    }

    fn find(
        &self,
        specifier: &str,
        from_file: &str,
        folder: &str,
        mode: Option<u32>,
    ) -> Option<ResolvedModule> {
        let is_built_in = is_built_in(self.environments, specifier);
        // Node.js never takes a package with the name of one of its modules.
        if self.environments.first() == Environment::Node {
            return (!is_built_in).then(|| self.ask(specifier, folder, mode))?;
        }
        let is_relative = is_relative(specifier);
        let from = installed_at(from_file);
        // A package can replace what it imports: `"browser": { "fs": false, "./node.js": "./browser.js" }`.
        let own = from.and_then(|from| self.package_in(from));
        let replaced = own
            .as_ref()
            .filter(|_| !is_relative)
            .and_then(|own| own.get("browser")?.as_object()?.get(specifier));
        let wanted = match replaced {
            Some(Value::Bool(false)) => return from.map(empty_in),
            Some(Value::String(replaced)) => {
                let folder = from.filter(|_| replaced.starts_with('.')).unwrap_or(folder);
                self.ask(replaced, folder, mode)
            }
            _ => None,
        };
        let is_wanted = wanted.is_some();
        if !is_wanted && is_built_in {
            return None;
        }
        let found = wanted
            .or_else(|| {
                is_relative
                    .then(|| resolve_module_file(specifier, from_file))
                    .flatten()
            })
            .or_else(|| self.ask(specifier, folder, mode));
        let Some(found) = found else {
            return self.resolve_by_field(specifier, folder, mode);
        };
        let Some(root) = installed_at(&found.resolved_file_name).map(str::to_owned) else {
            return Some(found);
        };
        let entry = if is_relative || is_wanted {
            found
        } else {
            self.with_field(found, &root, specifier, mode)
        };
        Some(self.replace_file(entry, &root, mode))
    }

    /// For a folder with a `package.json` without `exports`, other fields go before `main`.
    fn with_field(
        &self,
        found: ResolvedModule,
        root: &str,
        specifier: &str,
        mode: Option<u32>,
    ) -> ResolvedModule {
        if self.has_exports(root) {
            return found;
        }
        self.entry_of(&path_in(root, specifier), mode)
            .unwrap_or(found)
    }

    fn has_exports(&self, root: &str) -> bool {
        self.package_in(root)
            .is_some_and(|content| content.contains_key("exports"))
    }

    /// A package can have only `module`, and no `main`.
    fn resolve_by_field(
        &self,
        specifier: &str,
        folder: &str,
        mode: Option<u32>,
    ) -> Option<ResolvedModule> {
        if specifier.starts_with(['.', '/']) {
            return None;
        }
        let mut options = self.options.clone();
        options["resolveJsonModule"] = true.into();
        let file = format!("{}/package.json", package_part(specifier)?);
        let found = self
            .over_scripts(&self.with_json, &options)
            .resolve(&file, folder, None)?;
        let root = installed_at(&found.resolved_file_name)?;
        if self.has_exports(root) {
            return None;
        }
        let entry = self.entry_of(&path_in(root, specifier), mode)?;
        Some(self.replace_file(entry, root, mode))
    }

    fn entry_of(&self, folder: &str, mode: Option<u32>) -> Option<ResolvedModule> {
        let content = self.package_in(folder)?;
        let browser = content.get("browser").and_then(|browser| match browser {
            Value::Object(files) => files.get("."),
            browser => Some(browser),
        });
        let field = browser
            .into_iter()
            .chain(FIELDS.iter().filter_map(|&name| content.get(name)))
            .find_map(Value::as_str)?;
        self.ask(&with_dot(field), folder, mode)
    }

    /// Applies `"browser": { "./node.js": "./browser.js" }`.
    fn replace_file(
        &self,
        found: ResolvedModule,
        folder: &str,
        mode: Option<u32>,
    ) -> ResolvedModule {
        let content = self.package_in(folder);
        let Some(files) = content
            .as_ref()
            .and_then(|content| content.get("browser")?.as_object())
        else {
            return found;
        };
        let path = format!(".{}", &found.resolved_file_name[folder.len()..]);
        let without = |end: &str| {
            ["js", "cjs", "mjs"]
                .iter()
                .find_map(|extension| path.strip_suffix(&format!("{end}.{extension}")))
                .unwrap_or(&path)
        };
        let names = [&path, &path[2..], without(""), without("/index")];
        let other = names.iter().find_map(|&name| files.get(name));
        match other {
            Some(Value::Bool(false)) => empty_in(folder),
            Some(Value::String(other)) => self.ask(&with_dot(other), folder, mode).unwrap_or(found),
            _ => found,
        }
    }
}

fn with_dot(path: &str) -> String {
    if path.starts_with('.') {
        path.to_owned()
    } else {
        format!("./{path}")
    }
}

/// The folder in a package that an import such as `name/part` is about.
fn path_in(root: &str, specifier: &str) -> String {
    let skipped = if specifier.starts_with('@') { 2 } else { 1 };
    let parts = specifier.split('/').skip(skipped);
    std::iter::once(root)
        .chain(parts)
        .collect::<Vec<_>>()
        .join("/")
}

/// Without an extension, `.mjs` goes first.
fn resolve_module_file(specifier: &str, from_file: &str) -> Option<ResolvedModule> {
    let last = specifier.rsplit('/').next().unwrap_or(specifier);
    let extension = last.rsplit_once('.').map_or("", |(_, extension)| extension);
    let has_extension = is_typescript(last)
        || matches!(
            extension,
            "js" | "jsx" | "cjs" | "cjsx" | "mjs" | "mjsx" | "json"
        );
    if has_extension || matches!(last, "" | "." | "..") || installed_at(from_file).is_none() {
        return None;
    }
    let path = format!("{}.mjs", join(folder_of(from_file), specifier));
    System::file_exists(&path).then(|| script_at(path))
}

/// The name and version of the package that an import leads to. TypeScript looks in
/// the nearest `package.json`, but a folder inside a package can have one without a
/// version, as `fp-ts/function` does.
pub fn package_id_of(module: &ResolvedModule) -> PackageId {
    let Some(folder) = installed_at(&module.resolved_file_name) else {
        return module.package_id.clone().unwrap_or_default();
    };
    let content: Value = System::read_file(&format!("{folder}/package.json"))
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    let field = |name: &str| content[name].as_str().unwrap_or_default().to_owned();
    PackageId {
        name: field("name"),
        version: field("version"),
    }
}
