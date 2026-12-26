//! Makes a program of the JavaScript of a package, and of the packages that it uses.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use indexmap::IndexMap;
use pure_typescript::{
    File, Node, Program, Resolution, ResolutionResult, Session, Store, Symbol, SyntaxKind as K,
    System, import_mode,
};
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use crate::environment::types_for;
use crate::library_source::is_script_name;
use crate::paths::{folder_of, installed_at};
use crate::production::without_dead_code;
use crate::resolve::{ScriptResolver, is_empty_module, package_id_of};

/// What some browsers have, but TypeScript does not know.
const MORE_OF_BROWSER: &str = "
interface NavigatorUABrandVersion { readonly brand: string; readonly version: string }
interface NavigatorUAData { readonly brands: readonly NavigatorUABrandVersion[]; readonly mobile: boolean; readonly platform: string }
interface Navigator { readonly userAgentData?: NavigatorUAData }
";

/// A program that reads the JavaScript of packages instead of their declarations.
pub struct Loaded<'a> {
    pub program: &'a Program<'a>,
    /// The file that imports the others.
    pub entry: &'a File,
    /// What each of the files that were asked for exports.
    pub modules: Vec<Option<Symbol<'a>>>,
    /// The other packages that it uses, with their versions. A package is given by the
    /// import that leads to it. For one that is used by another one, that is `"other > package"`.
    pub dependencies: BTreeMap<String, String>,
    /// The files that it read, with their full paths, by the same imports. `"."` stands for the package itself.
    pub files: BTreeMap<String, Vec<String>>,
}

/// The code of a file as the program gets it.
struct Code {
    /// If it is other code than what is on the disk.
    text: Option<String>,
    /// What it imports, each with the mode.
    imports: Vec<(String, u32)>,
}

pub struct Loader<'s, 'a> {
    store: &'a Store<'a>,
    session: &'s Session,
    scripts: &'s ScriptResolver,
    options: &'s Value,
    /// Whether to read what is installed too, and then, whether without what only runs in development.
    production_only: Option<bool>,
    /// Whether types count that nothing checks, as in `/** @returns {string} */`.
    believes_claims: bool,
    known: RefCell<FxHashMap<String, Option<Rc<Code>>>>,
}

/// Where the imports of all files lead.
#[derive(Default)]
struct Graph {
    texts: BTreeMap<String, String>,
    places: IndexMap<(String, String), IndexMap<u32, Option<String>>>,
    dependencies: BTreeMap<String, String>,
    /// The imports that lead to each package that is installed. `None` is for all other code.
    packages: FxHashMap<Option<String>, Vec<String>>,
}

impl Graph {
    fn resolutions(self) -> Vec<Resolution> {
        let resolutions = self.places.into_iter().flat_map(|((folder, name), modes)| {
            let entry = move |mode: Option<u32>, to: Option<String>| Resolution {
                module_name: name.clone(),
                containing_directory: folder.clone(),
                resolution_mode: mode,
                result: ResolutionResult {
                    resolved_file_name: to,
                },
            };
            // TypeScript only gets a mode where that matters.
            let is_same = modes.values().all(|to| Some(to) == modes.values().next());
            let modes: Vec<_> = modes.into_iter().collect();
            let count = if is_same { 1 } else { modes.len() };
            modes
                .into_iter()
                .take(count)
                .map(move |(mode, to)| entry((!is_same).then_some(mode), to))
        });
        resolutions.collect()
    }
}

/// For TypeScript, a file without any import or export shares its variables with all other
/// files, and `const navigator = { ... }` in there would be the one of the browser. But in a
/// package, every file is a module of its own.
fn is_shared(file: &File) -> bool {
    !file.is_declaration_file() && !file.is_external_module() && !file.is_common_js()
}

impl<'s, 'a> Loader<'s, 'a> {
    /// For a package of the repository. What is installed needs an effect file, so imports of that lead nowhere.
    pub fn of_linked(
        store: &'a Store<'a>,
        session: &'s Session,
        scripts: &'s ScriptResolver,
        options: &'s Value,
    ) -> Self {
        Self {
            store,
            session,
            scripts,
            options,
            production_only: None,
            believes_claims: true,
            known: RefCell::default(),
        }
    }

    /// For a package that is installed, with everything that it uses.
    pub fn of_installed(
        store: &'a Store<'a>,
        session: &'s Session,
        scripts: &'s ScriptResolver,
        options: &'s Value,
        production_only: bool,
    ) -> Self {
        Self {
            production_only: Some(production_only),
            ..Self::of_linked(store, session, scripts, options)
        }
    }

    /// The same, but only code counts. See [`without_claims`].
    pub fn without_unchecked_types(self) -> Self {
        Self {
            believes_claims: false,
            ..self
        }
    }

    fn parse(&self, name: &str, text: &str) -> Result<&'a File, String> {
        self.session.parse(self.store, name, text)
    }

    fn read(&self, name: &str) -> Result<Option<Rc<Code>>, String> {
        if let Some(known) = self.known.borrow().get(name) {
            return Ok(known.clone());
        }
        let code = self.read_code(name)?.map(Rc::new);
        self.known
            .borrow_mut()
            .insert(name.to_owned(), code.clone());
        Ok(code)
    }

    fn read_code(&self, name: &str) -> Result<Option<Code>, String> {
        if is_empty_module(name) {
            return Ok(Some(Code {
                text: Some("module.exports = {};".to_owned()),
                imports: vec![],
            }));
        }
        if name.ends_with(".json") {
            return Ok(None);
        }
        let Some(original) = System::read_file(name) else {
            return Ok(None);
        };
        let mut file = self.parse(name, &original)?;
        let mut text = None;
        if let Some(production_only) = self
            .production_only
            .filter(|_| installed_at(name).is_some())
        {
            if is_script_name(name) {
                text = without_dead_code(file, &original, production_only);
                if let Some(live) = &text {
                    file = self.parse(name, live)?;
                }
                if !self.believes_claims
                    && let Some(plain) = without_claims(file)
                {
                    file = self.parse(name, &plain)?;
                    text = Some(plain);
                }
            }
            if is_shared(file) {
                let code = text.as_ref().unwrap_or(&original);
                text = Some(format!("{code}\nexport {{}};"));
            }
        }
        Ok(Some(Code {
            imports: imports_of(file),
            text,
        }))
    }

    /// Follows all imports, starting with some files that have these texts.
    fn follow(&self, texts: BTreeMap<String, String>, first: &str) -> Result<Graph, String> {
        let mut queue: Vec<String> = vec![];
        let mut seen = FxHashSet::default();
        let mut graph = Graph::default();
        let start = installed_at(first).map(str::to_owned);
        graph.packages.insert(start, vec![]);
        for (name, text) in texts {
            let imports = imports_of(self.parse(&name, &text)?);
            let code = Code {
                text: Some(text),
                imports,
            };
            self.known
                .borrow_mut()
                .insert(name.clone(), Some(Rc::new(code)));
            seen.insert(name.clone());
            queue.push(name);
        }
        let mut position = 0;
        while let Some(name) = queue.get(position).cloned() {
            position += 1;
            let Some(code) = self.read(&name)? else {
                continue;
            };
            if let Some(text) = &code.text {
                graph.texts.insert(name.clone(), text.clone());
            }
            for (specifier, mode) in &code.imports {
                let to = self.lead(&mut graph, specifier, *mode, &name);
                if let Some(to) = to.as_ref().filter(|to| !seen.contains(*to)) {
                    seen.insert(to.clone());
                    queue.push(to.clone());
                }
                let place = (folder_of(&name).to_owned(), specifier.clone());
                graph.places.entry(place).or_default().insert(*mode, to);
            }
        }
        Ok(graph)
    }

    /// The file that an import leads to.
    fn lead(&self, graph: &mut Graph, specifier: &str, mode: u32, from: &str) -> Option<String> {
        let module = self.scripts.resolve(specifier, from, Some(mode))?;
        let to = installed_at(&module.resolved_file_name);
        if to.is_some() && self.production_only.is_none() {
            return None;
        }
        let from = installed_at(from).map(str::to_owned);
        if to.is_some()
            && to != from.as_deref()
            && let Some(path) = graph.packages.get(&from)
        {
            let to = to.map(str::to_owned);
            if !graph.packages.contains_key(&to) {
                let mut path = path.clone();
                path.push(specifier.to_owned());
                let version = package_id_of(&module).version;
                graph.dependencies.insert(path.join(" > "), version);
                graph.packages.insert(to, path);
            }
        }
        Some(module.resolved_file_name)
    }

    pub fn load(&self, file_names: &[String]) -> Result<Loaded<'a>, String> {
        self.load_with(file_names, "")
    }

    /// Reads the JavaScript of packages, starting with these files. `code` goes after the imports of those.
    pub fn load_with(&self, file_names: &[String], code: &str) -> Result<Loaded<'a>, String> {
        let first = file_names.first().map_or("", String::as_str);
        let entry_name = format!("{first}.entry.js");
        let browser = format!("{first}.browser.d.ts");
        // TypeScript gives access to a CommonJS module only through an import.
        let imports = file_names.iter().enumerate().map(|(index, name)| {
            format!(
                "import * as module{index} from {};\n",
                Value::from(name.as_str())
            )
        });
        let entry = imports.collect::<String>() + code;
        let mut own = BTreeMap::from([
            (entry_name.clone(), entry),
            (browser.clone(), MORE_OF_BROWSER.to_owned()),
        ]);
        let mut roots = vec![entry_name.clone(), browser];
        for (name, text) in types_for(self.scripts.environments, first) {
            roots.push(name.clone());
            own.insert(name, text);
        }
        let mut graph = self.follow(own, first)?;
        let texts = std::mem::take(&mut graph.texts);
        let dependencies = std::mem::take(&mut graph.dependencies);
        let packages = std::mem::take(&mut graph.packages);
        let program = Program::of_files(
            self.store,
            self.session,
            &roots,
            self.options,
            &graph.resolutions(),
            texts,
        )?;
        let entry = program.file(&entry_name).ok_or("the entry was not read")?;
        let statements = entry.root().statements().iter().take(file_names.len());
        let modules = statements
            .map(|statement| program.symbol_at(statement.module_specifier()?))
            .collect();
        let mut files = BTreeMap::<String, Vec<String>>::new();
        for name in program.own_file_names() {
            if roots.iter().any(|root| root == name) || is_empty_module(name) {
                continue;
            }
            let package = installed_at(name).map(str::to_owned);
            let path = packages.get(&package).map(|path| path.join(" > "));
            let path = path.filter(|path| !path.is_empty());
            let all = files.entry(path.unwrap_or_else(|| ".".to_owned()));
            all.or_default().push(name.to_owned());
        }
        Ok(Loaded {
            program,
            entry,
            modules,
            dependencies,
            files,
        })
    }
}

/// What says that a parameter can be anything. TypeScript takes the type of `size = 10` from the default.
pub const ANY_TYPE: &str = "/** @type {any} */";

/// Takes out the types that nothing checks: those in comments, and those that parameters get from their defaults. All lines
/// keep their number. `None` if there are none.
fn without_claims(file: &File) -> Option<String> {
    let comments = file.comments();
    let mut edits: Vec<_> = comments
        .filter(|comment| comment.text.starts_with("/**") && comment.text.contains('@'))
        .map(|comment| (comment.start, comment.start + 3, "/* "))
        .collect();
    for node in file.root().walk(|_| true) {
        let is_pattern = |name: Node| !name.is(K::Identifier);
        if node.is(K::Parameter)
            && node.dot_dot_dot_token().is_none()
            && (node.initializer().is_some() || node.name().is_some_and(is_pattern))
        {
            edits.push((node.start(), node.start(), ANY_TYPE));
        }
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_unstable();
    let mut found = String::new();
    let mut position = 0;
    for (start, end, text) in edits {
        found.push_str(file.text.slice(position, start));
        found.push_str(text);
        position = end;
    }
    found.push_str(file.text.slice(position, file.root().end().max(position)));
    Some(found)
}

fn imports_of(file: &File) -> Vec<(String, u32)> {
    let imports = file.imports();
    imports
        .map(|specifier| (specifier.text().to_owned(), import_mode(specifier)))
        .collect()
}
