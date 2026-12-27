//! Works out what goes into an effect file: what each function that a module exports does.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use indexmap::IndexSet;
use pure_core::Effect;
use pure_typescript::{
    File, Node, Program, Session, Store, Symbol, SyntaxKind as K, symbol_flags, type_flags,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::callees::Runs;
use crate::context::{Context, Room};
use crate::describe::{Describer, merge, without_empty};
use crate::digest::{Digests, package_folder_of};
use crate::effect_files::{Generator, Known};
use crate::effects::{FunctionEffects, ImportEffects, ReadFiles, is_action};
use crate::imports::Imports;
use crate::load::{Loaded, Loader};
use crate::paths::{folder_of, installed_at, relative};
use crate::resolve::{ScriptResolver, Target, library_options};
use crate::syntax::{is_class_like, without_alias};
use crate::together::Worker;
use crate::trust::Settings;

/// What one of the files does that were asked for, as JSON: `import`, `commonJs` and `functions`.
pub type EntryPoint = Map<String, Value>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Described {
    /// One for each file that was asked for.
    pub entry_points: Vec<EntryPoint>,
    pub dependencies: BTreeMap<String, String>,
    /// The files that were read, with their full paths, by the import that leads to their package.
    pub files: BTreeMap<String, Vec<String>>,
    /// Whether all functions were checked before the time limit.
    pub is_complete: bool,
}

static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{ID_Start}$_][\p{ID_Continue}$\u{200c}\u{200d}]*$").expect("it is valid")
});

pub fn is_name(name: &str) -> bool {
    NAME.is_match(name)
}

/// How often to look again at what an import does, with the functions that turned out to run. Real packages need up to ten.
const MOST_ROUNDS: usize = 20;

/// The options for reading all JavaScript of a package.
pub fn options_for(target: Target) -> Value {
    library_options(target, &json!({ "target": 99 }))
}

/// Something that a module exports and that can be called.
struct Exported {
    name: String,
    /// Position of the module.
    module: usize,
}

fn is_common_js(module: Option<Symbol>) -> bool {
    module.is_some_and(|module| module.exports().contains_key("export="))
}

/// The names that a module exports, each with what it stands for.
fn exports_of<'a>(module: Symbol<'a>) -> Vec<(&'a str, Symbol<'a>)> {
    let exports = module.module_exports().iter();
    let mut found: Vec<_> = exports.map(|&symbol| (symbol.name(), symbol)).collect();
    if let Some(&whole) = module.exports().get("export=")
        && !found.iter().any(|(name, _)| *name == "default")
    {
        found.push(("default", whole));
    }
    found.retain(|(name, _)| is_name(name));
    let found = found
        .into_iter()
        .map(|(name, symbol)| (name, without_alias(symbol)));
    found
        .filter(|(_, symbol)| {
            symbol.has_flags(symbol_flags::VALUE) || symbol.escaped_name() == "export="
        })
        .collect()
}

/// How deep to look for functions in objects that are exported, as in `api.dates.add`.
const MAX_DEPTH: usize = 3;

const NO_PARTS: u32 =
    type_flags::ANY | type_flags::STRING_LIKE | type_flags::NUMBER_LIKE | type_flags::BOOLEAN_LIKE;

/// Adds the calls that show what a value and the functions in it do.
fn add_calls<'a>(
    context: Context<'a>,
    symbol: Symbol<'a>,
    (name, code): (String, String),
    depth: usize,
    found: &mut Vec<(String, String)>,
) {
    let r#type = symbol.r#type();
    let is_constructor = !r#type.construct_signatures().is_empty();
    let is_class = is_constructor
        && symbol
            .declarations()
            .iter()
            .any(|&each| is_class_like(each));
    // JavaScript does not always tell what is a function.
    let is_function = context.is_function_type(r#type) || r#type.is_any();
    if is_class || (is_constructor && !is_function) {
        found.push((name.clone(), format!("new {code}()")));
    } else if is_function {
        found.push((name.clone(), format!("{code}()")));
    }
    if depth >= MAX_DEPTH || r#type.has_flags(NO_PARTS) {
        return;
    }
    for &property in r#type.properties() {
        let part = property.name();
        let declarations = property.declarations();
        let is_own = !declarations.is_empty()
            && !declarations
                .iter()
                .any(|&each| context.is_standard_library(each));
        if is_own && is_name(part) && part != "prototype" {
            let place = (format!("{name}.{part}"), format!("{code}.{part}"));
            add_calls(context, property, place, depth + 1, found);
        }
    }
}

/// Calling each function in code of its own lets the analysis treat it as any other call.
fn code_for<'a>(
    context: Context<'a>,
    modules: &[Option<Symbol<'a>>],
    file_names: &[String],
) -> (String, Vec<Exported>) {
    let mut imports = String::new();
    let mut calls = String::new();
    let mut exported: Vec<Exported> = vec![];
    for (module, &symbol) in modules.iter().enumerate() {
        let Some(symbol) = symbol else {
            continue;
        };
        let first = exported.len();
        for (index, (name, member)) in exports_of(symbol).into_iter().enumerate() {
            let variable = format!("value{module}_{index}");
            let from = Value::from(file_names[module].as_str());
            imports += &format!("import {{ {name} as {variable} }} from {from};\n");
            let mut found = vec![];
            add_calls(context, member, (name.to_owned(), variable), 1, &mut found);
            for (name, code) in found {
                // For `module.exports = { add }`, `add` is an export.
                let own = name
                    .strip_prefix("default.")
                    .filter(|_| is_common_js(Some(symbol)));
                let name = own.unwrap_or(&name).to_owned();
                if exported[first..].iter().any(|other| other.name == name) {
                    continue;
                }
                calls += &format!("(() => {code});\n");
                exported.push(Exported { name, module });
            }
        }
    }
    (imports + &calls, exported)
}

/// The functions around the calls in the code of [`code_for`].
fn callers_in(entry: &File) -> Vec<Node<'_>> {
    let statements = entry.root().statements().iter();
    statements
        .filter(|statement| statement.is(K::ExpressionStatement))
        .map(|statement| statement.expression().expression())
        .collect()
}

fn import_of<'a>(imports: &Imports<'a>, file: &'a File) -> ImportEffects {
    let found = imports.describe(file);
    ImportEffects {
        effects: found.effects.clone(),
        hidden: found.hidden.clone(),
        reasons: found.reasons.clone(),
        reviewed: None,
    }
}

/// The code of [`code_for`], in a program of its own.
struct Calls<'a> {
    program: &'a Program<'a>,
    entry: &'a File,
    exported: Vec<Exported>,
}

/// `context` is for the program without the calls, and `modules` are what the files export there.
fn describe_modules<'a>(
    context: Context<'a>,
    imports: &Rc<Imports<'a>>,
    modules: &[Option<Symbol<'a>>],
    file_names: &[String],
    calls: &Calls<'a>,
) -> Vec<EntryPoint> {
    let files = file_names.iter().map(|name| context.program.file(name));
    let files: Vec<_> = files.collect();
    let named = file_names.iter().cloned().zip(modules);
    let named = named.filter_map(|(name, module)| Some((name, (*module)?)));
    let calling = context.calling(calls.program, named.collect());
    let left = files.iter().copied().flatten();
    let describer = Describer::of_exports(calling, imports.clone(), left);
    let mut functions = vec![BTreeMap::<String, FunctionEffects>::new(); file_names.len()];
    for (exported, caller) in calls.exported.iter().zip(callers_in(calls.entry)) {
        let found = &mut functions[exported.module];
        let mut add = |name: String, effects: FunctionEffects| {
            // A class can have a static method with the same name.
            let entry = match found.remove(&name) {
                Some(known) => merge(&[known, effects]),
                None => effects,
            };
            found.insert(name, entry);
        };
        let call = caller.body().expect("it is a call");
        add(exported.name.clone(), describer.describe_call(caller, call));
        if call.is(K::NewExpression) {
            for (method, effects) in describer.describe_methods(call) {
                add(format!("{}.{method}", exported.name), effects);
            }
        }
    }
    let entry_points = files.into_iter().zip(functions).enumerate();
    let entry_points = entry_points.map(|(module, (file, functions))| {
        let import = file.map_or_else(ImportEffects::unknown, |file| import_of(imports, file));
        let functions: Map<_, _> = functions
            .into_iter()
            .map(|(name, entry)| (name, without_empty(&entry).to_json()))
            .collect();
        let mut entry = Map::new();
        entry.insert("import".to_owned(), import.to_json());
        if is_common_js(modules[module]) {
            entry.insert("commonJs".to_owned(), true.into());
        }
        entry.insert("functions".to_owned(), functions.into());
        entry
    });
    entry_points.collect()
}

/// Reads the JavaScript of a package from npm, and of the packages that it uses. The limit is in milliseconds.
pub fn describe_library(
    session: &Session,
    file_names: &[String],
    target: Target,
    time_limit: f64,
) -> Result<Described, String> {
    let store = Store::default();
    let room = Room::default();
    let options = options_for(target);
    let scripts = ScriptResolver::new(session, options.clone(), target.platforms);
    let loader = Loader::of_installed(&store, session, &scripts, &options, target.production_only);
    let library = loader.load(file_names)?;
    // Trust from the settings does not go into the file. It is applied when code is checked, so that taking it away has an effect.
    let settings = Settings::for_libraries(target);
    let context = room.library(&store, session, library.program, settings)?;
    let (code, exported) = code_for(context, &library.modules, file_names);
    let Loaded { program, entry, .. } = loader.load_with(file_names, &code)?;
    let calls = Calls {
        program,
        entry,
        exported,
    };
    let imports = Rc::new(Imports::new(context));
    let (mut entry_points, is_complete) = describe_for(
        context,
        &imports,
        &library.modules,
        file_names,
        &calls,
        time_limit,
    );
    if is_complete {
        let library = Library {
            store: &store,
            session,
            room: &room,
            program: library.program,
            target,
            time_limit,
        };
        for (entry, name) in entry_points.iter_mut().zip(file_names) {
            let file = library
                .program
                .file(name)
                .filter(|file| is_unsettled(&imports.describe(file).effects));
            let settled = file.map(|file| library.settled_import(&imports, file));
            if let Some(import) = settled.transpose()?.flatten() {
                entry.insert("import".to_owned(), import.to_json());
            }
        }
    }
    library.program.release();
    calls.program.release();
    Ok(Described {
        entry_points,
        dependencies: library.dependencies,
        files: library.files,
        is_complete,
    })
}

/// The limit is in milliseconds. Also tells whether there was enough time.
fn describe_for<'a>(
    context: Context<'a>,
    imports: &Rc<Imports<'a>>,
    modules: &[Option<Symbol<'a>>],
    file_names: &[String],
    calls: &Calls<'a>,
    time_limit: f64,
) -> (Vec<EntryPoint>, bool) {
    let limit = &context.shared.time_limit;
    limit.run_alone(&calls.entry.file_name, time_limit, || {
        let found = describe_modules(context, imports, modules, file_names, calls);
        (found, !limit.is_over())
    })
}

/// What the effects of a package in the repository depend on.
#[derive(Default)]
pub struct Sources {
    /// The files that were read, with their full paths.
    files: BTreeSet<String>,
    /// The packages from npm whose effects were needed, by the imports that lead there.
    dependencies: BTreeMap<String, String>,
    libraries: BTreeMap<String, ReadFiles>,
}

impl Sources {
    /// Follows all imports from these files.
    fn of(context: Context, file_names: &[String], entry: &str) -> Self {
        let program = context.program;
        let mut sources = Self::default();
        // Declarations can be about all files.
        let declared = program.own_file_names().filter(|name| {
            installed_at(name).is_none()
                && program.file(name).is_some_and(File::is_declaration_file)
        });
        let mut queue: Vec<String> = file_names.to_vec();
        queue.extend(declared.map(str::to_owned));
        while let Some(name) = queue.pop() {
            let Some(file) = program.file(&name).filter(|_| name != entry) else {
                continue;
            };
            if !sources.files.insert(name) {
                continue;
            }
            for specifier in file.imports() {
                sources.add_library(context, specifier);
                let to = program.resolved_module(specifier);
                let to = to.map(|to| to.resolved_file_name);
                queue.extend(to.filter(|to| installed_at(to).is_none()));
            }
        }
        sources
    }

    fn add_library(&mut self, context: Context, specifier: Node) {
        let name = specifier.text();
        let from_file = &specifier.file.file_name;
        match context.shared.effect_files.known(name, from_file) {
            Some(Known::Own(file)) => {
                self.files.insert(file);
            }
            Some(Known::Installed(effects, version)) => {
                let path_of = |path: &str| match path {
                    "." => name.to_owned(),
                    path => format!("{name} > {path}"),
                };
                self.dependencies.insert(name.to_owned(), version);
                for (path, version) in &effects.dependencies {
                    self.dependencies.insert(path_of(path), version.clone());
                }
                for (path, files) in &effects.files {
                    self.libraries.insert(path_of(path), files.clone());
                }
            }
            None => {}
        }
    }

    /// What tells later whether an effect file has to be made again, as JSON.
    pub fn digest(&self, effect_file: &str) -> Result<EntryPoint, String> {
        let folder = package_folder_of(effect_file);
        let names = self.files.iter().map(|name| relative(&folder, name));
        let mut names: Vec<_> = names.collect();
        names.sort();
        let digest = Digests::default()
            .of(effect_file, &names)
            .ok_or("the source changed while it was read")?;
        let own = (".".to_owned(), ReadFiles { digest, names });
        let mut files = Map::new();
        for (path, ReadFiles { digest, names }) in [own].into_iter().chain(self.libraries.clone()) {
            files.insert(path, json!({ "digest": digest, "names": names }));
        }
        let mut content = Map::new();
        content.insert("dependencies".to_owned(), json!(self.dependencies));
        content.insert("files".to_owned(), files.into());
        Ok(content)
    }
}

/// Reads the source of a package in the repository: files of the project of a `tsconfig.json`, which
/// can depend on where its options say that the source is.
pub fn describe_source(
    session: &Session,
    config_file: &str,
    find_files: impl FnOnce(Option<&str>) -> Result<Vec<String>, String>,
    settings: Settings,
    generator: Option<Arc<dyn Generator>>,
    time_limit: f64,
) -> Result<(Described, Sources), String> {
    let store = Store::default();
    let room = Room::default();
    let project = Program::open(&store, session, config_file, BTreeMap::new())?;
    let root = project.options().get("rootDir").and_then(Value::as_str);
    let file_names = &find_files(root)?[..];
    let folder = folder_of(config_file);
    let first = file_names.first().ok_or("there are no files")?;
    let entry_name = format!("{first}.entry.ts");
    // Another config adds a file to the project, for the calls.
    let own_config = format!("{folder}/tsconfig.pure-program.json");
    let load = |code: &str| {
        let roots = project.file_names().iter().chain(file_names);
        let roots: IndexSet<_> = roots.chain([&entry_name]).collect();
        let config = json!({ "extends": config_file, "files": roots, "include": [] });
        let texts = BTreeMap::from([
            (own_config.clone(), config.to_string()),
            (entry_name.clone(), code.to_owned()),
        ]);
        Program::open(&store, session, &own_config, texts)
    };
    let imports = file_names
        .iter()
        .map(|name| format!("import {};\n", Value::from(name.as_str())))
        .collect::<String>();
    let source = load(&imports)?;
    let worker = Worker {
        generator,
        ..Worker::default()
    };
    let context = room.context(&store, session, source, settings, worker)?;
    let modules = file_names
        .iter()
        .map(|name| source.symbol_at(source.file(name)?.root()));
    let modules: Vec<_> = modules.collect();
    let (code, exported) = code_for(context, &modules, file_names);
    let program = load(&(imports + &code))?;
    let entry = program.file(&entry_name).ok_or("the entry was not read")?;
    let calls = Calls {
        program,
        entry,
        exported,
    };
    let imports = Rc::new(Imports::new(context));
    let (entry_points, is_complete) =
        describe_for(context, &imports, &modules, file_names, &calls, time_limit);
    let described = Described {
        entry_points,
        dependencies: BTreeMap::new(),
        files: BTreeMap::new(),
        is_complete,
    };
    Ok((described, Sources::of(context, file_names, &entry_name)))
}

/// Only what importing a file does, which takes far less time.
pub fn describe_import(
    session: &Session,
    file_name: &str,
    target: Target,
    time_limit: f64,
) -> Result<Value, String> {
    let store = Store::default();
    let room = Room::default();
    let options = options_for(target);
    let scripts = ScriptResolver::new(session, options.clone(), target.platforms);
    let loader = Loader::of_installed(&store, session, &scripts, &options, target.production_only);
    let loaded = loader.load(&[file_name.to_owned()])?;
    let Some(file) = loaded.program.file(file_name) else {
        return Ok(ImportEffects::unknown().to_json());
    };
    let library = Library {
        store: &store,
        session,
        room: &room,
        program: loaded.program,
        target,
        time_limit,
    };
    let settings = Settings::for_libraries(target);
    let context = room.library(&store, session, loaded.program, settings)?;
    let limit = &context.shared.time_limit;
    let imports = Imports::new(context);
    let import = limit.run_alone(file_name, time_limit, || {
        let import = import_of(&imports, file);
        (!limit.is_over()).then_some(import)
    });
    let import = match import {
        None => ImportEffects::unknown(),
        Some(import) if is_unsettled(&import.effects) => {
            library.settled_import(&imports, file)?.unwrap_or(import)
        }
        Some(import) => import,
    };
    loaded.program.release();
    Ok(import.to_json())
}

/// Whether more can be found out about an import with these effects. What is a side effect may turn
/// out to be a change of an object that the import made itself. Effects with a name stay.
fn is_unsettled(effects: &[Effect]) -> bool {
    let mut actions = effects.iter().filter(|effect| is_action(effect)).peekable();
    actions.peek().is_some()
        && actions.all(|effect| matches!(effect, Effect::Unknown | Effect::SideEffect))
}

/// The JavaScript of a package from npm, with the packages that it uses.
struct Library<'a, 's> {
    store: &'a Store<'a>,
    session: &'s Session,
    room: &'a Room<'a>,
    program: &'a Program<'a>,
    target: Target,
    time_limit: f64,
}

impl<'a> Library<'a, '_> {
    /// What importing a file does, by following every value through the code that runs for that.
    /// `None` if that does not tell either. `known` is what was found without doing that.
    fn settled_import(
        &self,
        known: &Imports<'a>,
        file: &'a File,
    ) -> Result<Option<ImportEffects>, String> {
        let mut runs = Runs::default();
        for _ in 0..MOST_ROUNDS {
            let settings = Settings::for_libraries(self.target);
            let context = self.room.imported_library(
                self.store,
                self.session,
                self.program,
                settings,
                runs,
            )?;
            let limit = &context.shared.time_limit;
            let imports = Imports::new(context);
            let is_clear = limit.run_alone(&file.file_name, self.time_limit, || {
                let effects = &imports.describe(file).effects;
                !limit.is_over() && !effects.contains(&Effect::Unknown)
            });
            if !is_clear {
                return Ok(None);
            }
            match context.runs_to_add() {
                Some(more) => runs = more,
                None if context.has_empty_call() => return Ok(None),
                None => {
                    let hidden = known.hidden_left_by(&imports.describe(file), file);
                    let import = import_of(&imports, file);
                    return Ok(Some(ImportEffects { hidden, ..import }));
                }
            }
        }
        Ok(None)
    }
}
