//! The settings, and whether a function or type is in one of their lists.

use std::cell::OnceCell;
use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use pure_core::Effect;
use pure_typescript::{Memory, Node, Symbol, SyntaxKind as K, System};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::builtins::DEFAULT_NAMES;
use crate::context::Context;
use crate::effect_mistakes::parse_library_effects;
use crate::effects::{
    DeclaredEffect, FunctionEffects, LibraryEffects, ParameterEffects, Same, ValueEffects,
};
use crate::mapped::ContentMappers;
use crate::paths::{find_package_file, folder_of, installed_at, package_part, relative};
use crate::platform::Platforms;
use crate::resolve::Target;
use crate::syntax::{is_javascript, is_string_literal_like};

/// Functions of packages, by package name, or of a file of the project, by its full path.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(transparent)]
pub struct FunctionList(IndexMap<String, Names>);

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum Names {
    Some(Vec<String>),
    /// `"*"`
    All(String),
}

impl FunctionList {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn has(&self, package_name: &str, names: &[&str]) -> bool {
        match self.0.get(package_name) {
            None => false,
            Some(Names::All(all)) => all == "*",
            Some(Names::Some(listed)) => listed.iter().any(|entry| {
                names.iter().any(|name| {
                    name == entry
                        || name
                            .strip_suffix(entry.as_str())
                            .is_some_and(|rest| rest.ends_with('.'))
                })
            }),
        }
    }

    /// Whether an import such as `import { computed } from "library"` is listed.
    pub fn has_import(&self, specifier: &str, path: &[String]) -> bool {
        package_part(specifier).is_some_and(|name| self.has(name, &[&path.join(".")]))
    }
}

/// How to recognize values of which changes are tracked.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Reactive {
    pub types: Option<FunctionList>,
    /// Functions that read such a value and do nothing else.
    pub functions: Option<FunctionList>,
}

/// The declarations of a library, with one for each version of it that a repository has.
pub type Versions = Rc<[Rc<LibraryEffects>]>;

/// What is declared for an import path.
#[derive(Clone, Debug)]
pub enum Declared {
    Here(Versions),
    /// At least a part is in files, which are only read if something needs them.
    InFiles(Rc<[Source]>),
}

/// Where the declaration of one version is.
#[derive(Clone, Debug)]
pub enum Source {
    /// The full path.
    File(String),
    Here(Rc<LibraryEffects>),
}

impl<'de> Deserialize<'de> for Source {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match Value::deserialize(deserializer)? {
            Value::String(file) => Ok(Self::File(file)),
            library => LibraryEffects::deserialize(library)
                .map(|library| Self::Here(library.into()))
                .map_err(serde::de::Error::custom),
        }
    }
}

/// The field of an object that stands for files. No declaration has it.
const FILES_FIELD: &str = "inFiles";

/// Declarations by import path. `None` takes back what came before.
#[derive(Clone, Debug, Default)]
pub struct Libraries(pub IndexMap<String, Option<Declared>>);

impl Libraries {
    /// Those that are not in files of their own.
    fn here(&self) -> impl Iterator<Item = &Rc<LibraryEffects>> {
        self.0.values().flatten().flat_map(|declared| {
            let (here, sources) = match declared {
                Declared::Here(versions) => (&versions[..], &[][..]),
                Declared::InFiles(sources) => (&[][..], &sources[..]),
            };
            let sources = sources.iter().filter_map(|source| match source {
                Source::Here(library) => Some(library),
                Source::File(_) => None,
            });
            here.iter().chain(sources)
        })
    }

    fn files(&self) -> impl Iterator<Item = &String> {
        let sources = self
            .0
            .values()
            .flatten()
            .flat_map(|declared| match declared {
                Declared::Here(_) => &[][..],
                Declared::InFiles(sources) => &sources[..],
            });
        sources.filter_map(|source| match source {
            Source::File(file) => Some(file),
            Source::Here(_) => None,
        })
    }
}

impl<'de> Deserialize<'de> for Libraries {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let all = IndexMap::<String, Value>::deserialize(deserializer)?;
        let libraries = all.into_iter().map(|(key, value)| {
            let versions = match value {
                Value::Bool(false) => return Ok((key, None)),
                Value::Object(mut fields) if fields.contains_key(FILES_FIELD) => {
                    let files = fields.remove(FILES_FIELD).unwrap_or_default();
                    let files: Vec<Source> =
                        serde_json::from_value(files).map_err(serde::de::Error::custom)?;
                    return Ok((key, Some(Declared::InFiles(files.into()))));
                }
                Value::Array(versions) => versions,
                library => vec![library],
            };
            let versions = versions
                .into_iter()
                .map(|version| LibraryEffects::deserialize(version).map(Rc::new));
            let versions = versions.collect::<Result<_, _>>();
            let versions = versions.map_err(serde::de::Error::custom)?;
            Ok((key, Some(Declared::Here(versions))))
        });
        libraries.collect::<Result<_, _>>().map(Self)
    }
}

/// What a function of JavaScript or the platform does, according to the settings.
#[derive(Clone, Debug, Deserialize)]
pub struct GlobalEffects {
    pub effects: Vec<DeclaredEffect>,
}

/// A platform, as what differs from the lists of the built-ins.
#[derive(Clone, Debug, Deserialize)]
pub struct ParsedPlatform {
    /// Which of those lists count.
    pub names: Platforms,
    /// Like those of the settings, which go before these.
    #[serde(default)]
    pub globals: IndexMap<String, GlobalEffects>,
    #[serde(default)]
    pub effects: Vec<Libraries>,
}

impl From<Platforms> for ParsedPlatform {
    fn from(names: Platforms) -> Self {
        Self {
            names,
            globals: IndexMap::new(),
            effects: vec![],
        }
    }
}

/// The setting `platform`.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum PlatformSetting {
    All(ParsedPlatform),
    /// By the full path of the `tsconfig.json`.
    Each(IndexMap<String, ParsedPlatform>),
}

/// The settings of `pure-program.config.ts` with full paths, after they were checked.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The folder of the repository.
    pub root: String,
    /// The folder of the config, where the names of files start.
    #[serde(skip)]
    pub folder: String,
    /// Those of each source, with the ones that count most last.
    pub effects: Vec<Libraries>,
    /// Those of the platform. Others are in `effects`, under [`GLOBALS`].
    pub globals: IndexMap<String, GlobalEffects>,
    pub reactive: Option<Reactive>,
    /// Types of objects that can change at any time, such as refs in React.
    pub mutable: Option<FunctionList>,
    /// Trust that hooks of other packages follow the rules of React.
    pub react: bool,
    /// The import path of the module with the function `jsx` that JSX stands for.
    pub jsx: Option<String>,
    /// In milliseconds, for each file.
    pub time_limit: Option<f64>,
    pub production_only: Option<bool>,
    /// Without it, all of them count. The command does not accept a config that leaves it out.
    pub platform: Option<PlatformSetting>,
    /// What the packages that make TypeScript from other files do not tell.
    pub content_mappers: ContentMappers,
}

/// What `effects` has functions under that are not from a module, such as `analytics.track`. No import path can be like this.
pub const GLOBALS: &str = "declare global";

impl Settings {
    /// Whether a person wrote about global functions that the platform does not have.
    pub fn has_other_globals(&self) -> bool {
        self.effects
            .iter()
            .any(|layer| layer.0.contains_key(GLOBALS))
    }

    /// Those for the code of a library, which no config is about.
    pub fn for_libraries(target: Target) -> Self {
        Self {
            production_only: Some(target.production_only),
            platform: Some(PlatformSetting::All(target.platforms.into())),
            ..Self::default()
        }
    }

    /// The settings for the project of a `tsconfig.json`, which can have a platform of its own.
    /// What the rest of the settings says goes before what the platform says.
    pub fn for_project(mut self, config_file: &str) -> Result<Self, String> {
        let platform = match self.platform.take() {
            None => return Ok(self),
            Some(PlatformSetting::All(platform)) => platform,
            Some(PlatformSetting::Each(mut each)) => {
                each.swap_remove(config_file).ok_or_else(|| {
                    let name = relative(&self.root, config_file);
                    format!("`effects.platform` in the config says nothing about {name}")
                })?
            }
        };
        let ParsedPlatform {
            names,
            mut globals,
            mut effects,
        } = platform;
        globals.extend(self.globals);
        effects.extend(self.effects);
        (self.globals, self.effects) = (globals, effects);
        self.platform = Some(PlatformSetting::All(names.into()));
        Ok(self)
    }

    /// What the code runs on. If each project has its own, that is only known for one of them.
    pub fn platforms(&self) -> Platforms {
        match &self.platform {
            Some(PlatformSetting::All(ParsedPlatform { names, .. })) => *names,
            _ => Platforms::default(),
        }
    }

    /// Which code of libraries counts.
    pub fn target(&self) -> Target {
        Target {
            production_only: self.production_only.unwrap_or(true),
            platforms: self.platforms(),
        }
    }

    /// Whether some libraries have files of their own, which are not read before something needs them.
    fn has_files(&self) -> bool {
        self.effects
            .iter()
            .any(|layer| layer.files().next().is_some())
    }

    /// Everything that is said about functions that are passed to a library, without what is in files of their own.
    fn parameters(&self) -> Vec<Rc<ParameterEffects>> {
        let mut found = vec![];
        for library in self.effects.iter().flat_map(Libraries::here) {
            for entry in library.functions.iter().flat_map(IndexMap::values) {
                add_parameters(entry, &mut found);
            }
        }
        found
    }

    /// Whether some callback may only have some effects, or whether that is not known.
    pub fn has_limit(&self) -> bool {
        let has = |parameter: &Rc<ParameterEffects>| {
            parameter.effects.is_some() || parameter.promise.is_some()
        };
        self.has_files() || self.parameters().iter().any(has)
    }

    /// Whether that goes for functions that are inside of something that is passed, or for promises.
    pub fn has_limit_inside(&self) -> bool {
        if self.has_files() {
            return true;
        }
        let all = self.parameters();
        // What a function returns is not something that a call passes.
        let mut returned = vec![];
        for returns in all
            .iter()
            .filter_map(|parameter| parameter.returns.as_ref())
        {
            add_inner(returns, &mut returned);
        }
        let returned: IndexSet<_> = returned.into_iter().map(Same).collect();
        all.into_iter()
            .filter(|parameter| !returned.contains(&Same(parameter.clone())))
            .any(|parameter| {
                parameter.promise.is_some()
                    || parameter
                        .inside
                        .iter()
                        .flat_map(|inside| inside.values())
                        .any(|item| item.has_limit())
            })
    }

    /// All names that effects have: those of the built-ins, and those in the settings. What a callback may do does not add a name.
    pub fn names(&self) -> EffectNames {
        let mut known: IndexSet<String> = DEFAULT_NAMES.iter().map(|&name| name.into()).collect();
        for library in self.effects.iter().flat_map(Libraries::here) {
            add_names_in(library, &mut known);
        }
        for entry in self.globals.values() {
            add_names(&entry.effects, &mut known);
        }
        EffectNames {
            known,
            files: self
                .effects
                .iter()
                .flat_map(Libraries::files)
                .cloned()
                .collect(),
            all: OnceCell::new(),
        }
    }
}

/// The names of effects. The files of libraries can have more, but hardly ever do, so they are only read for a name that nothing else has.
pub struct EffectNames {
    known: IndexSet<String>,
    files: Vec<String>,
    all: OnceCell<IndexSet<String>>,
}

impl From<IndexSet<String>> for EffectNames {
    fn from(known: IndexSet<String>) -> Self {
        Self {
            known,
            files: vec![],
            all: OnceCell::new(),
        }
    }
}

impl EffectNames {
    /// Looks for a mistake, which has to be one with all names there are.
    pub fn check<Mistake>(
        &self,
        find: impl Fn(&IndexSet<String>) -> Option<Mistake>,
    ) -> Option<Mistake> {
        let mistake = find(&self.known)?;
        if self.files.is_empty() {
            return Some(mistake);
        }
        find(self.all.get_or_init(|| {
            let mut all = self.known.clone();
            for file in &self.files {
                // A mistake in it is reported where it is used.
                if let Ok(library) = read_library_file(file) {
                    add_names_in(&library, &mut all);
                }
            }
            all
        }))
    }
}

fn add_names(effects: &[DeclaredEffect], names: &mut IndexSet<String>) {
    for effect in effects {
        if let DeclaredEffect::Named(Effect::Named(name)) = effect {
            names.insert(name.clone());
        }
    }
}

fn add_names_in(library: &LibraryEffects, names: &mut IndexSet<String>) {
    for effect in library.import.iter().flat_map(|import| &import.effects) {
        if let Effect::Named(name) = effect {
            names.insert(name.clone());
        }
    }
    for entry in library.functions.iter().flat_map(IndexMap::values) {
        visit_effects(entry, &mut |effects| add_names(effects, names));
    }
}

/// Reads a file about one version of a library.
pub fn read_library_file(file_name: &str) -> Result<LibraryEffects, String> {
    let text = System::read_file(file_name).ok_or_else(|| format!("{file_name} cannot be read"))?;
    let mut content: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{file_name} cannot be read: {error}"))?;
    if let Value::Object(fields) = &mut content {
        // An editor uses it.
        fields.shift_remove("$schema");
    }
    parse_library_effects(&content, file_name)
}

fn visit_effects(entry: &FunctionEffects, add: &mut impl FnMut(&[DeclaredEffect])) {
    if let Some(effects) = &entry.effects {
        add(effects);
    }
    for parameter in entry.params.iter().flat_map(|params| params.0.values()) {
        visit_parameter(parameter, add);
    }
    if let Some(generated) = &entry.generated {
        visit_effects(generated, add);
    }
    let inside = entry.inside.iter().flat_map(IndexMap::values);
    for value in inside.chain(&entry.returns) {
        visit_value(value, add);
    }
}

fn visit_value(value: &ValueEffects, add: &mut impl FnMut(&[DeclaredEffect])) {
    if let Some(object) = value.object() {
        visit_effects(object, add);
    }
}

fn visit_parameter(parameter: &ParameterEffects, add: &mut impl FnMut(&[DeclaredEffect])) {
    for value in parameter.params.iter().flat_map(|params| params.0.values()) {
        visit_value(value, add);
    }
    let inside = parameter.inside.iter().flat_map(IndexMap::values);
    for parameter in inside.chain(&parameter.returns) {
        visit_parameter(parameter, add);
    }
}

/// Everything that is said about functions that are passed, also deeper inside.
fn add_parameters(entry: &FunctionEffects, found: &mut Vec<Rc<ParameterEffects>>) {
    for parameter in entry.params.iter().flat_map(|params| params.0.values()) {
        add_inner(parameter, found);
    }
    if let Some(returns) = &entry.returns {
        add_parameters_of_value(returns, found);
    }
}

fn add_parameters_of_value(value: &ValueEffects, found: &mut Vec<Rc<ParameterEffects>>) {
    if let Some(object) = value.object() {
        add_parameters(object, found);
        for value in object.inside.iter().flat_map(IndexMap::values) {
            add_parameters_of_value(value, found);
        }
    }
}

fn add_inner(parameter: &Rc<ParameterEffects>, found: &mut Vec<Rc<ParameterEffects>>) {
    found.push(parameter.clone());
    for value in parameter.params.iter().flat_map(|params| params.0.values()) {
        add_parameters_of_value(value, found);
    }
    let inside = parameter.inside.iter().flat_map(IndexMap::values);
    for parameter in parameter.returns.iter().chain(inside) {
        add_inner(parameter, found);
    }
}

/// Where a function or type is declared, and what it can be called there.
#[derive(Clone, Debug)]
pub struct Location<'a> {
    pub file_name: &'a str,
    /// For `declare module "fs"`, that is `fs`.
    pub package_name: Option<String>,
    pub names: [&'a str; 2],
}

fn is_named_module(node: Node) -> bool {
    node.is(K::ModuleDeclaration) && node.name().is_some_and(|name| name.is(K::StringLiteral))
}

/// The packages of folders.
#[derive(Default)]
pub struct PackageNames(Memory<String, Option<String>>);

impl PackageNames {
    /// Name of the package that a file belongs to. For `@types/x`, that is `x`.
    pub fn of(&self, file_name: &str) -> Option<String> {
        let folder = folder_of(file_name);
        self.0.get(folder.to_owned(), || {
            let Some(path) = installed_at(folder) else {
                return workspace_package_of(folder);
            };
            let name = path
                .rsplit_once("/node_modules/")
                .map_or(path, |(_, name)| name);
            Some(match name.strip_prefix("@types/") {
                None => name.to_owned(),
                Some(name) => match name.split_once("__") {
                    Some((scope, name)) => format!("@{scope}/{name}"),
                    None => name.to_owned(),
                },
            })
        })
    }
}

/// Packages in a monorepo are linked, so their path does not tell the name.
fn workspace_package_of(folder: &str) -> Option<String> {
    let text = System::read_file(&find_package_file(folder)?)?;
    let content: Value = serde_json::from_str(&text).ok()?;
    content["name"].as_str().map(str::to_owned)
}

impl<'a> Context<'a> {
    pub fn place_of(self, symbol: Symbol<'a>) -> Option<Location<'a>> {
        self.place_if(symbol, |_, _| true)
    }

    /// The same if the config can say something about the file or its package.
    pub fn place_if_described(self, symbol: Symbol<'a>) -> Option<Location<'a>> {
        self.place_if(symbol, |file_name, package_name| {
            self.shared.effect_files.describes(file_name, package_name)
        })
    }

    /// The same if the file or its package is wanted. Most symbols are from another package, and this saves finding their full name.
    fn place_if(
        self,
        symbol: Symbol<'a>,
        is_wanted: impl Fn(&str, Option<&str>) -> bool,
    ) -> Option<Location<'a>> {
        let declaration = *symbol.declarations().first()?;
        let file_name = declaration.file.file_name.as_str();
        // Something else can have the same name inside a function.
        let is_in_function = declaration.parent().is_some_and(|parent| {
            parent
                .ancestors()
                .any(|node| node.kind().is_function_like() && node.body().is_some())
        });
        if is_in_function {
            return None;
        }
        let is_in_module = declaration.ancestors().any(is_named_module);
        let package_of_file = self.shared.packages.of(file_name);
        if !is_in_module && !is_wanted(file_name, package_of_file.as_deref()) {
            return None;
        }

        // `"/path/to/file".Class.method`, or `"fs".readFileSync` for `declare module "fs"`.
        let whole = symbol.qualified_name();
        let (module, name) = match whole
            .strip_prefix('"')
            .and_then(|rest| rest.rsplit_once("\"."))
        {
            Some((module, name)) => (Some(module), name),
            None => (None, whole),
        };
        // A relative name is a library that adds to its own module, as lodash does.
        let ambient = module.filter(|module| is_in_module && !module.starts_with('.'));
        let package_name = match ambient {
            Some(module) => Some(module.strip_prefix("node:").unwrap_or(module).to_owned()),
            None => package_of_file,
        };
        // A default export is called `default`, but can have a name of its own.
        let own_name = name_of_declaration(declaration).map(Node::code);
        Some(Location {
            file_name,
            package_name,
            names: [name, own_name.unwrap_or(name)],
        })
    }

    pub fn is_listed(self, symbol: Symbol<'a>, functions: &FunctionList) -> bool {
        if functions.is_empty() {
            return false;
        }
        let place = self.place_if(symbol, |file_name, package_name| {
            functions.0.contains_key(file_name)
                || package_name.is_some_and(|name| functions.0.contains_key(name))
        });
        place.is_some_and(|place| {
            [Some(place.file_name), place.package_name.as_deref()]
                .into_iter()
                .flatten()
                .any(|name| functions.has(name, &place.names))
        })
    }
}

/// The name of what is declared. For `exports.f = ...`, that is `f`.
pub fn name_of_declaration(declaration: Node) -> Option<Node> {
    match declaration.kind() {
        K::BinaryExpression => {
            let target = declaration.left();
            let is_module_exports = target.is(K::PropertyAccessExpression)
                && target.code() == "module.exports"
                && is_javascript(target.file);
            (!is_module_exports).then(|| accessed_literal(target).unwrap_or(target))
        }
        K::ExportAssignment => {
            let value = declaration.expression();
            value.is(K::Identifier).then_some(value)
        }
        K::CallExpression => declaration.arguments().get(1),
        _ => declaration.name().or_else(|| assigned_name(declaration)),
    }
}

/// The name in `object.name` or `object["name"]`.
fn accessed_literal(access: Node) -> Option<Node> {
    match access.kind() {
        K::PropertyAccessExpression => access.name(),
        K::ElementAccessExpression => {
            let mut name = access.argument_expression();
            while name.is(K::ParenthesizedExpression) {
                name = name.expression();
            }
            (is_string_literal_like(name) || name.is(K::NumericLiteral)).then_some(name)
        }
        _ => None,
    }
}

/// What a function or class without a name is given to.
fn assigned_name(value: Node) -> Option<Node> {
    let can_be_named = matches!(
        value.kind(),
        K::FunctionExpression | K::ArrowFunction | K::ClassExpression
    );
    let outer = value.parent().filter(|_| can_be_named)?;
    match outer.kind() {
        K::PropertyAssignment | K::BindingElement => outer.name(),
        K::VariableDeclaration => outer.name().filter(|name| name.is(K::Identifier)),
        K::BinaryExpression if outer.right() == value => {
            let target = outer.left();
            if target.is(K::Identifier) {
                Some(target)
            } else {
                accessed_literal(target)
            }
        }
        _ => None,
    }
}
