//! Finds things in a TypeScript program, and in the JavaScript of the packages it uses.

use std::cell::{OnceCell, RefCell};
use std::ops::Deref;
use std::rc::Rc;

use pure_core::Effect;
use pure_typescript::{
    File, IMPORT, Memory, Node, Program, Resolver, Session, Store, Symbol, SyntaxKind as K,
    import_mode, node_flags,
};
use rustc_hash::FxHashSet;
use serde_json::Value;
use typed_arena::Arena;

use crate::builtins::BuiltinMemory;
use crate::callees::{CalleeMemory, ImportRuns, ProgramCallees, Runs};
use crate::checker::CheckerMemory;
use crate::describe::Describer;
use crate::effect_files::{EffectFiles, LeftOut, Problem, Written};
use crate::effects::{
    Completed, FunctionEffects, ImportEffects, LibraryEffects, Reason, is_action,
};
use crate::errors::ErrorMemory;
use crate::escapes::EscapeMemory;
use crate::facts::is_imported;
use crate::implicit::ImplicitMemory;
use crate::library_source::{LibraryMemory, Reference};
use crate::mapped::MappedMemory;
use crate::narrowed::NarrowedMemory;
use crate::ownership::{OwnerMemory, ProgramOwners};
use crate::paths::{folder_of, installed_at};
use crate::platform::origin_of;
use crate::reads::{OtherFiles, ReadMemory};
use crate::resolve::library_options;
use crate::scopes::ScopeMemory;
use crate::syntax::{SyntaxMemory, is_class_like, unwrap, without_alias};
use crate::tags::{ProgramTags, TagMemory};
use crate::time_limit::TimeLimit;
use crate::together::Worker;
use crate::trust::{FunctionList, GLOBALS, PackageNames, Settings};
use crate::widened::WidenedMemory;

/// What is needed to find out which function is called. It is cheap to copy.
#[derive(Clone, Copy)]
pub struct Context<'a>(&'a ContextData<'a>);

pub struct ContextData<'a> {
    pub program: &'a Program<'a>,
    /// What the contexts of the project and of its packages have together.
    pub shared: &'a Shared<'a>,
    is_library: bool,
    /// If this is a program with calls of what a library exports, where that is. See [`Context::calling`].
    called: Option<Called<'a>>,
    found: Found<'a>,
    pub callees: ProgramCallees<'a>,
    pub other_files: OtherFiles<'a>,
    pub owners: ProgramOwners<'a>,
    pub tags: ProgramTags,
}

/// What a file imports from the program of another context.
struct Called<'a> {
    library: Context<'a>,
    /// By the import path.
    modules: Vec<(String, Symbol<'a>)>,
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Context")
    }
}

impl<'a> Deref for Context<'a> {
    type Target = ContextData<'a>;

    fn deref(&self) -> &ContextData<'a> {
        self.0
    }
}

impl PartialEq for Context<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

/// What was found in effect files.
#[derive(Default)]
struct Found<'a> {
    written: Memory<Node<'a>, Option<Written<Rc<FunctionEffects>>>>,
    /// By folder, since each can have another version of a package.
    jsx: Memory<String, Option<Rc<FunctionEffects>>>,
    modules: Memory<(String, String), Option<Symbol<'a>>>,
}

/// Everything that lives as long as the analysis of a project. Each module has a field for what it remembers.
pub struct Shared<'a> {
    pub store: &'a Store<'a>,
    pub session: Session,
    pub settings: Settings,
    pub main_options: &'a Value,
    /// The options for the JavaScript of packages.
    pub library_options: Value,
    pub resolver: Resolver,
    pub effect_files: EffectFiles,
    pub packages: PackageNames,
    /// Which of the threads this is.
    pub worker: Worker,
    pub time_limit: TimeLimit,
    /// For an analysis of nothing but what an import does.
    pub import_runs: Option<ImportRuns<'a>>,
    contexts: Arena<ContextData<'a>>,
    main: OnceCell<Context<'a>>,
    library_contexts: RefCell<Vec<Context<'a>>>,
    texts: RefCell<FxHashSet<&'a str>>,
    text_room: Arena<String>,
    pub builtins: BuiltinMemory<'a>,
    pub callees: CalleeMemory<'a>,
    pub checker: CheckerMemory<'a>,
    pub describer: OnceCell<Describer<'a>>,
    pub errors: ErrorMemory<'a>,
    pub escapes: EscapeMemory<'a>,
    pub implicit: ImplicitMemory<'a>,
    pub libraries: LibraryMemory<'a>,
    pub owners: OwnerMemory<'a>,
    pub reads: ReadMemory<'a>,
    pub scopes: ScopeMemory<'a>,
    pub syntax: SyntaxMemory<'a>,
    pub tags: TagMemory<'a>,
    pub widened: WidenedMemory<'a>,
    pub mapped: MappedMemory,
    pub narrowed: NarrowedMemory<'a>,
}

/// Keeps what an analysis needs. It has to live longer than the contexts.
#[derive(Default)]
pub struct Room<'a>(Arena<Shared<'a>>);

impl<'a> Room<'a> {
    /// The context for a program.
    pub fn context(
        &'a self,
        store: &'a Store<'a>,
        session: &Session,
        program: &'a Program<'a>,
        settings: Settings,
        worker: Worker,
    ) -> Result<Context<'a>, String> {
        self.create(store, session, program, settings, worker, false, None)
    }

    /// For a program that reads the JavaScript of packages itself, so that all imports lead to files of its own.
    pub fn library(
        &'a self,
        store: &'a Store<'a>,
        session: &Session,
        program: &'a Program<'a>,
        settings: Settings,
    ) -> Result<Context<'a>, String> {
        self.create(
            store,
            session,
            program,
            settings,
            Worker::default(),
            true,
            None,
        )
    }

    /// The same, only to tell what importing its files does, if that runs no other functions than these.
    pub fn imported_library(
        &'a self,
        store: &'a Store<'a>,
        session: &Session,
        program: &'a Program<'a>,
        settings: Settings,
        runs: Runs<'a>,
    ) -> Result<Context<'a>, String> {
        self.create(
            store,
            session,
            program,
            settings,
            Worker::default(),
            true,
            Some(ImportRuns::assuming(runs)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn create(
        &'a self,
        store: &'a Store<'a>,
        session: &Session,
        program: &'a Program<'a>,
        settings: Settings,
        worker: Worker,
        is_library: bool,
        import_runs: Option<ImportRuns<'a>>,
    ) -> Result<Context<'a>, String> {
        let target = settings.target();
        let library_options = library_options(target, program.options());
        let shared = self.0.alloc(Shared {
            store,
            session: session.clone(),
            main_options: program.options(),
            resolver: Resolver::new(session, program.options())?,
            effect_files: EffectFiles::new(session, &library_options, &settings, target)
                .with_generator(
                    worker.generator.clone(),
                    Resolver::new(session, program.options())?,
                ),
            library_options,
            settings,
            packages: PackageNames::default(),
            worker,
            time_limit: TimeLimit::default(),
            import_runs,
            contexts: Arena::new(),
            main: OnceCell::new(),
            library_contexts: RefCell::default(),
            texts: RefCell::default(),
            text_room: Arena::new(),
            builtins: BuiltinMemory::default(),
            callees: CalleeMemory::default(),
            checker: CheckerMemory::default(),
            describer: OnceCell::new(),
            errors: ErrorMemory::default(),
            escapes: EscapeMemory::default(),
            implicit: ImplicitMemory::default(),
            libraries: LibraryMemory::default(),
            owners: OwnerMemory::default(),
            reads: ReadMemory::default(),
            scopes: ScopeMemory::default(),
            syntax: SyntaxMemory::default(),
            tags: TagMemory::default(),
            widened: WidenedMemory::default(),
            mapped: MappedMemory::default(),
            narrowed: NarrowedMemory::default(),
        });
        let shared: &'a Shared<'a> = shared;
        Ok(*shared
            .main
            .get_or_init(|| shared.create_context(program, is_library, None)))
    }
}

impl<'a> Context<'a> {
    /// Whether this is about the project itself.
    pub fn is_main(self) -> bool {
        self.shared.main.get() == Some(&self)
    }
}

impl<'a> Shared<'a> {
    fn create_context(
        &'a self,
        program: &'a Program<'a>,
        is_library: bool,
        called: Option<Called<'a>>,
    ) -> Context<'a> {
        Context(self.contexts.alloc(ContextData {
            program,
            shared: self,
            is_library,
            called,
            found: Found::default(),
            callees: ProgramCallees::default(),
            other_files: OtherFiles::default(),
            owners: ProgramOwners::default(),
            tags: ProgramTags::default(),
        }))
    }

    /// Keeps a text, so that it lives as long as the code.
    pub fn text(&'a self, text: &str) -> &'a str {
        let known = self.texts.borrow().get(text).copied();
        known.unwrap_or_else(|| {
            let kept = self.text_room.alloc(text.to_owned()).as_str();
            self.texts.borrow_mut().insert(kept);
            kept
        })
    }

    pub fn main(&self) -> Context<'a> {
        *self.main.get().expect("it is made with the first context")
    }

    fn library_context(&'a self, program: &'a Program<'a>) -> Context<'a> {
        let known = self
            .library_contexts
            .borrow()
            .iter()
            .copied()
            .find(|context| std::ptr::eq(context.program, program));
        known.unwrap_or_else(|| {
            let context = self.create_context(program, true, None);
            self.library_contexts.borrow_mut().push(context);
            context
        })
    }
}

/// Compilers call this function of the module for JSX, and `jsxs` or `jsxDEV`, which do the same.
const JSX: &str = "jsx";

impl<'a> Context<'a> {
    pub fn data(self) -> &'a ContextData<'a> {
        self.0
    }

    pub fn settings(self) -> &'a Settings {
        &self.0.shared.settings
    }

    pub fn is_out_of_time(self) -> bool {
        self.shared.time_limit.is_over()
    }

    /// The context for a file, which can be a file of a package.
    pub fn context_of(self, file: &File) -> Context<'a> {
        let has = |context: &Context<'a>| {
            context
                .program
                .file(&file.file_name)
                .is_some_and(|own| std::ptr::eq(own, file))
        };
        let main = self.shared.main();
        let libraries = self.shared.library_contexts.borrow();
        if libraries.is_empty() || has(&main) {
            return main;
        }
        libraries.iter().copied().find(has).unwrap_or(main)
    }

    /// The context for another program, with code that calls what modules of this one export. It is
    /// apart, because how a library uses its functions tells something about them, and those calls do not.
    pub fn calling(
        self,
        program: &'a Program<'a>,
        modules: Vec<(String, Symbol<'a>)>,
    ) -> Context<'a> {
        let called = Called {
            library: self,
            modules,
        };
        let context = self
            .shared
            .create_context(program, self.is_library, Some(called));
        self.shared.library_contexts.borrow_mut().push(context);
        context
    }

    /// Whether the expression refers to one of these functions.
    pub fn refers_to(self, expression: Node<'a>, functions: Option<&FunctionList>) -> bool {
        let Some(functions) = functions.filter(|functions| !functions.is_empty()) else {
            return false;
        };
        let node = unwrap(expression);
        let is_listed = matches!(node.kind(), K::Identifier | K::PropertyAccessExpression)
            && self
                .symbol_of(node)
                .is_some_and(|symbol| self.is_listed(symbol, functions));
        // A package can pass on functions of another one, as `vue` does.
        is_listed
            || (!self.is_library
                && self.reference_to(node).is_some_and(|reference| {
                    functions.has_import(&reference.specifier, &reference.path)
                }))
    }

    /// Looks for an imported value in the JavaScript of its package.
    pub fn find_in_library(self, expression: Node<'a>) -> Option<(Context<'a>, Symbol<'a>)> {
        if let Some(Called { library, modules }) = &self.0.called
            && let Some(symbol) = self.exported_value(unwrap(expression), modules)
        {
            return Some((*library, symbol));
        }
        // The imports of a library already lead to JavaScript, in files of its own.
        if self.is_library {
            return Some((self, self.imported_value(unwrap(expression))?));
        }
        let reference = self.reference_to(unwrap(expression))?;
        let files = &self.shared.effect_files;
        if files.is_unusable(&reference.specifier, &reference.from_file) {
            return None;
        }
        let (program, symbol) = self.library_value(&reference)?;
        Some((self.shared.library_context(program), symbol))
    }

    /// Finds the module that an import leads to, if that is code that can be followed.
    pub fn find_module(self, specifier: Node<'a>) -> Option<&'a File> {
        let from_file = specifier.file.file_name.as_str();
        let text = specifier.text();
        if self.is_library {
            return self
                .program
                .file(&self.script_of(text, from_file, import_mode(specifier))?);
        }
        if let Some(file) = self.find_mapped(specifier) {
            return Some(file);
        }
        let file = self
            .resolve_import(text, from_file)
            .and_then(|name| self.program.file(&name))
            .filter(|file| !file.is_declaration_file());
        if file.is_some() {
            return file;
        }
        if self.is_library(text, from_file) && self.shared.effect_files.is_unusable(text, from_file)
        {
            return None;
        }
        let (program, file) = self.library_module(specifier)?;
        self.shared.library_context(program);
        Some(file)
    }

    /// The file that an import in a program leads to, as TypeScript finds it.
    fn resolve_import(self, specifier: &str, from_file: &str) -> Option<String> {
        let folder = folder_of(from_file);
        let found = self.shared.resolver.resolve(specifier, folder, None)?;
        Some(found.resolved_file_name)
    }

    fn is_from_library(self, specifier: Node<'a>) -> bool {
        // Part of a package can be imported with a path, from inside that package.
        !specifier.text().starts_with(['.', '/']) && self.leads_to_library(specifier)
    }

    /// For a method, the class or interface that its object has as its type, and the package where that is from.
    fn library_class_of(self, expression: Node<'a>) -> Option<(Symbol<'a>, String)> {
        if !expression.is(K::PropertyAccessExpression) {
            return None;
        }
        let symbol = self.type_at(expression.expression()).symbol()?;
        let declaration = *symbol.declarations().first()?;
        let is_class = is_class_like(declaration) || declaration.is(K::InterfaceDeclaration);
        let file = declaration.file;
        if !is_class || !file.is_declaration_file() || self.is_default_library(file) {
            return None;
        }
        Some((symbol, self.shared.packages.of(&file.file_name)?))
    }

    /// A class can have another name in its file than the one that it is exported with.
    fn method_of(self, expression: Node<'a>) -> Option<Rc<FunctionEffects>> {
        let (_, library, path) = self.library_method(expression)?;
        self.shared.effect_files.entry_in(&library, &path)
    }

    /// The import path that a method of a library comes from, what is known about that, and the name of the method there.
    fn library_method(
        self,
        expression: Node<'a>,
    ) -> Option<(String, Rc<LibraryEffects>, [String; 2])> {
        let (class, package_name) = self.library_class_of(expression)?;
        let from_file = &expression.file.file_name;
        let files = &self.shared.effect_files;
        files
            .entry_points_of(&package_name, from_file)
            .into_iter()
            .find_map(|(specifier, library)| {
                let exported = self
                    .exports_of_module(&specifier, from_file)
                    .iter()
                    .find(|&&symbol| without_alias(symbol) == class)?;
                let path = [
                    exported.name().to_owned(),
                    expression.name()?.text().to_owned(),
                ];
                files.entry_in(&library, &path)?;
                Some((specifier, library, path))
            })
    }

    /// Whether what counts for an import is what the package says about itself.
    pub fn uses_shipped(self, specifier: Node<'a>) -> bool {
        let files = &self.shared.effect_files;
        self.is_from_library(specifier)
            && files.uses_shipped(specifier.text(), &specifier.file.file_name)
            && self.find_written_import(specifier, None).is_none()
    }

    /// What the file of a package leaves out about an import that uses it.
    pub fn left_out_of_import(self, specifier: Node<'a>) -> Vec<LeftOut> {
        let files = &self.shared.effect_files;
        files.left_out(specifier.text(), &specifier.file.file_name, None)
    }

    /// The same for a function of a package, with the import path and the name of the function.
    pub fn left_out_of(self, expression: Node<'a>) -> Option<(String, String, Vec<LeftOut>)> {
        let node = unwrap(expression);
        let files = &self.shared.effect_files;
        let (specifier, from_file, path) = match self.reference_to(node) {
            Some(reference) => (reference.specifier, reference.from_file, reference.path),
            None => {
                let (specifier, _, path) = self.library_method(node)?;
                (specifier, node.file.file_name.clone(), path.to_vec())
            }
        };
        let left_out = files.left_out(&specifier, &from_file, Some(&path));
        if left_out.is_empty() || self.written_for(node).is_some() {
            return None;
        }
        let name = if path.is_empty() {
            "default".to_owned()
        } else {
            path.join(".")
        };
        Some((specifier.to_string(), name, left_out))
    }

    fn module_of(self, specifier: &str, from_file: &str) -> Option<Symbol<'a>> {
        let key = (folder_of(from_file).to_owned(), specifier.to_owned());
        self.0.found.modules.get(key, || {
            let file = self
                .program
                .file(&self.resolve_import(specifier, from_file)?)?;
            self.symbol_at(file.root())
        })
    }

    fn exports_of_module(self, specifier: &str, from_file: &str) -> &'a [Symbol<'a>] {
        self.module_of(specifier, from_file)
            .map_or(&[], Symbol::module_exports)
    }

    /// What the effect file of a package says about a function, or the constructor of a class.
    pub fn find_effects(self, expression: Node<'a>) -> Option<Rc<FunctionEffects>> {
        let node = unwrap(expression);
        self.reference_to(node)
            .and_then(|reference| self.shared.effect_files.find_function(&reference))
            .or_else(|| self.method_of(node))
    }

    /// What was found for a function that a person wrote about: in an effect file, or in its code.
    fn made_for(self, node: Node<'a>) -> Option<Rc<FunctionEffects>> {
        self.find_effects(node).or_else(|| {
            if self.hidden_in(node).is_empty() {
                self.describe_value(node)
            } else {
                None
            }
        })
    }

    /// Fills in what an entry leaves out.
    fn complete_with(
        self,
        all: &[Written<Rc<FunctionEffects>>],
        made: Option<Rc<FunctionEffects>>,
        specifier: Option<String>,
    ) -> Option<Written<Rc<FunctionEffects>>> {
        let (first, others) = all.split_first()?;
        let entries = &self.shared.effect_files.entries;
        let is_known = made.is_some();
        let other = others
            .iter()
            .filter(|other| other.outdated.is_none())
            .rfold(made, |made, other| {
                Some(entries.complete(&other.entry, made.as_ref()).entry)
            });
        let Completed { entry, missing } = entries.complete(&first.entry, other.as_ref());
        Some(Written {
            entry,
            outdated: first.outdated.clone(),
            to_generate: specifier.filter(|_| !missing.is_empty() && !is_known),
            missing,
        })
    }

    fn written_for(self, expression: Node<'a>) -> Option<Written<Rc<FunctionEffects>>> {
        if self.settings().effects.is_empty() {
            return None;
        }
        let node = unwrap(expression);
        if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
            return None;
        }
        let known = &self.0.found.written;
        if let Some(known) = known.settled(&node) {
            return known;
        }
        // For most names, there is nothing. Finding that out is faster than remembering it.
        let (all, specifier) = self.all_written_for(node);
        if all.is_empty() {
            return None;
        }
        // Its own code can call it. Nothing is known about it then.
        let without_code = || self.complete_with(&all, None, None);
        let find = || self.complete_with(&all, self.made_for(node), specifier);
        known.get_or(node, without_code, find)
    }

    /// Everything that people wrote about a function, and the import path that it is from.
    fn all_written_for(
        self,
        node: Node<'a>,
    ) -> (Vec<Written<Rc<FunctionEffects>>>, Option<String>) {
        let from_file = &node.file.file_name;
        let files = &self.shared.effect_files;
        let reference = self.reference_to(node);
        if let Some(reference) = &reference {
            let Reference {
                specifier,
                path,
                from_file,
                ..
            } = reference;
            let name = if path.is_empty() {
                "default".to_owned()
            } else {
                path.join(".")
            };
            // `import x from "x"` gives everything that a CommonJS module exports.
            let is_whole = path.len() > 1
                && path[0] == "default"
                && self
                    .module_of(specifier, from_file)
                    .is_some_and(|module| module.exports().contains_key("export="));
            let inner = path.get(1..).unwrap_or_default().join(".");
            let names = [name.as_str(), inner.as_str()];
            let found = files.written_for(reference, &names[..if is_whole { 2 } else { 1 }]);
            if !found.is_empty() {
                return (found, Some(specifier.clone()));
            }
        }
        if reference.is_none() && self.settings().has_other_globals() {
            let path = self.global_name_in(node).unwrap_or_default();
            let name = path.join(".");
            let found = if path.is_empty() {
                vec![]
            } else {
                files.written_at(GLOBALS, None, &[&name], from_file, |_| false)
            };
            if !found.is_empty() {
                return (found, None);
            }
        }
        let place = self.symbol_of(node).and_then(|symbol| {
            if self.settings().has_other_globals() {
                self.place_of(symbol)
            } else {
                self.place_if_described(symbol)
            }
        });
        let Some(place) = place else {
            return (vec![], None);
        };
        // An import path has functions of its own, but a method goes by the name of its class.
        let [name, _] = place.names;
        let is_method = name.contains('.');
        if reference.is_some() && !is_method {
            return (vec![], None);
        }
        // `set` alone could be a method of any class.
        let names = if is_method {
            std::iter::once(name).chain(suffixes_of(name)).collect()
        } else {
            place.names.to_vec()
        };
        if is_method
            && reference.is_none()
            && self.settings().has_other_globals()
            && self.is_member_of_global(node)
        {
            let found = files.written_at(GLOBALS, None, &[name], from_file, |_| false);
            if !found.is_empty() {
                return (found, None);
            }
        }
        let class = name.split('.').next().unwrap_or(name);
        let all = files.written_at(
            place.file_name,
            place.package_name.as_deref(),
            &names,
            from_file,
            |specifier| {
                self.exports_of_module(specifier, from_file)
                    .iter()
                    .any(|&exported| without_alias(exported).name() == class)
            },
        );
        (all, place.package_name)
    }

    /// Whether it is a member of a class or interface that is declared as a global.
    fn is_member_of_global(self, node: Node<'a>) -> bool {
        self.symbol_of(node).is_some_and(|symbol| {
            let declarations = symbol.declarations();
            !declarations.is_empty()
                && declarations.iter().all(|each| {
                    each.parent().is_some_and(|parent| {
                        (is_class_like(parent) || parent.is(K::InterfaceDeclaration))
                            && is_global_declaration(parent)
                    })
                })
        })
    }

    /// `["analytics", "track"]` for `analytics.track` and `window.analytics.track`, if that is declared as a global variable.
    fn global_name_in(self, node: Node<'a>) -> Option<Vec<&'a str>> {
        if node.is(K::PropertyAccessExpression) {
            let mut object = self.global_name_in(unwrap(node.expression()))?;
            object.push(node.name()?.text());
            return Some(object);
        }
        if !node.is(K::Identifier) {
            return None;
        }
        let symbol = self.symbol_of(node)?;
        let declarations = symbol.declarations();
        if !declarations.iter().all(|&each| is_global_declaration(each)) {
            return None;
        }
        // No declaration has `globalThis`.
        match node.text() {
            "globalThis" | "self" | "window" => Some(vec![]),
            _ if declarations.is_empty() => None,
            name => Some(vec![name]),
        }
    }

    /// What a person wrote in the settings about a function, or the constructor of a
    /// class. It counts even if the code is there, unless the version is another one.
    /// What it leaves out is filled in, or unknown.
    pub fn find_written(self, expression: Node<'a>) -> Option<Rc<FunctionEffects>> {
        self.written_for(expression).map(|written| written.entry)
    }

    /// The same by the name of the type of a function, for one that is not exported, such as `Dispatch` for the state setters of React.
    pub fn find_written_by_type(self, expression: Node<'a>) -> Option<Rc<FunctionEffects>> {
        if self.settings().effects.is_empty() {
            return None;
        }
        let alias = self.type_at(expression).alias_symbol()?;
        let place = self.place_of(alias)?;
        let from_file = &expression.file.file_name;
        // `React.Dispatch` can be listed as `Dispatch`.
        let mut names: Vec<&str> = vec![];
        for name in place.names {
            for name in [name, name.rsplit('.').next().unwrap_or(name)] {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let all = self.shared.effect_files.written_at(
            place.file_name,
            place.package_name.as_deref(),
            &names,
            from_file,
            |specifier| {
                self.exports_of_module(specifier, from_file)
                    .iter()
                    .any(|&exported| without_alias(exported) == alias)
            },
        );
        self.complete_with(&all, None, None)
            .map(|written| written.entry)
    }

    /// The same for a function that is imported under this name.
    pub fn find_written_for(
        self,
        specifier: &str,
        name: &str,
        from_file: &str,
    ) -> Option<Rc<FunctionEffects>> {
        let files = &self.shared.effect_files;
        let reference = Reference {
            specifier: specifier.to_owned(),
            from_file: from_file.to_owned(),
            mode: IMPORT,
            path: vec![name.to_owned()],
        };
        let all = files.written_for(&reference, &[name]);
        if all.is_empty() {
            return None;
        }
        self.complete_with(&all, files.find_function(&reference), None)
            .map(|written| written.entry)
    }

    /// What the function does that JSX stands for, according to the settings. `None` if nothing says that.
    pub fn find_jsx(self, node: Node<'a>) -> Option<Rc<FunctionEffects>> {
        let jsx = self.settings().jsx.as_deref()?;
        let from_file = &node.file.file_name;
        self.0.found.jsx.get(folder_of(from_file).to_owned(), || {
            self.find_written_for(jsx, JSX, from_file).or_else(|| {
                self.shared.effect_files.find_function(&Reference {
                    specifier: jsx.to_owned(),
                    from_file: from_file.clone(),
                    mode: IMPORT,
                    path: vec![JSX.to_owned()],
                })
            })
        })
    }

    /// What a person wrote about importing something.
    pub fn find_written_import(
        self,
        specifier: Node<'a>,
        module: Option<&File>,
    ) -> Option<ImportEffects> {
        self.shared
            .effect_files
            .written_for_import(
                specifier.text(),
                &specifier.file.file_name,
                module.map(|module| module.file_name.as_str()),
            )
            .map(|written| written.entry)
    }

    /// What the effect file says about importing the package.
    pub fn find_import_effects(self, specifier: Node<'a>) -> Option<Vec<Effect>> {
        if !self.is_from_library(specifier) {
            return None;
        }
        let files = &self.shared.effect_files;
        files.find_import(specifier.text(), &specifier.file.file_name)
    }

    /// Why importing the package has an effect, if that is from its effect file.
    pub fn find_import_reason(self, specifier: Node<'a>, effect: &Effect) -> Option<Reason> {
        if !is_imported(specifier)
            || !self.is_from_library(specifier)
            || self.find_written_import(specifier, None).is_some()
        {
            return None;
        }
        let files = &self.shared.effect_files;
        files.find_import_reason(specifier.text(), &specifier.file.file_name, effect)
    }

    /// The names of the hidden functions with an effect, such as `toString`, that it leaves behind but does not run.
    pub fn hidden_in_import(self, specifier: Node<'a>) -> Vec<String> {
        if !self.is_from_library(specifier) {
            return vec![];
        }
        let files = &self.shared.effect_files;
        files.hidden_in(specifier.text(), &specifier.file.file_name)
    }

    /// The same for the import that a value comes from.
    pub fn hidden_in(self, expression: Node<'a>) -> Vec<String> {
        self.reference_to(unwrap(expression))
            .map(|reference| {
                self.shared
                    .effect_files
                    .hidden_in(&reference.specifier, &reference.from_file)
            })
            .unwrap_or_default()
    }

    /// Why it is not known what an import, or a function of a package, does. It is text to go after "which".
    pub fn problem_of(self, node: Node<'a>) -> Option<Problem> {
        let from_file = &node.file.file_name;
        let files = &self.shared.effect_files;
        if node.is(K::StringLiteral) {
            if let Some(own) = files.written_for_import(node.text(), from_file, None) {
                return problem_in(&own, &own.entry.effects).map(Problem::from);
            }
            return self
                .is_from_library(node)
                .then(|| files.problem_of(node.text(), from_file, None))
                .flatten();
        }
        if let Some(own) = self.written_for(node) {
            return problem_in(&own, &own.entry.names()).map(Problem::from);
        }
        let expression = unwrap(node);
        if let Some(reference) = self.reference_to(expression) {
            let Reference {
                specifier,
                from_file,
                path,
                ..
            } = &reference;
            return files.problem_of(specifier, from_file, Some(path));
        }
        let (class, package_name) = self.library_class_of(expression)?;
        let file = class.declarations().first()?.file;
        installed_at(&file.file_name)?;
        // No package has the functions of a platform, only types for them.
        if origin_of(file).is_some() {
            return None;
        }
        let path = [
            class.name().to_owned(),
            expression.name()?.text().to_owned(),
        ];
        files.problem_of(&package_name, from_file, Some(&path))
    }
}

/// Whether it only says that a global variable exists, as in `declare const analytics: Analytics`.
fn is_global_declaration(declaration: Node) -> bool {
    let is_module = |node: &Node| node.is(K::ModuleDeclaration);
    let is_in_global = declaration
        .ancestors()
        .filter(is_module)
        .any(|node| node.name().is_some_and(|name| name.code() == "global"));
    if is_in_global {
        return true;
    }
    let is_inside = declaration.ancestors().any(|node| {
        (node != declaration && node.kind().is_function_like())
            || (is_module(&node) && node.name().is_some_and(|name| name.is(K::StringLiteral)))
    });
    declaration.has_flags(node_flags::AMBIENT)
        && !is_inside
        && !declaration.file.is_external_module()
}

/// What is wrong with an entry of a person, in words that go after "which".
fn problem_in<Entry>(written: &Written<Entry>, effects: &[Effect]) -> Option<String> {
    let Written {
        outdated,
        missing,
        to_generate,
        ..
    } = written;
    if let Some(outdated) = outdated {
        return Some(format!(
            "was reviewed for {outdated}: check its entry in `effects` of the config"
        ));
    }
    if !missing.is_empty() {
        let fields: Vec<_> = missing.iter().map(|field| format!("`{field}`")).collect();
        let command = to_generate
            .as_ref()
            .map(|library| format!(", or run `pure-program generate {library}`"))
            .unwrap_or_default();
        let fields = fields.join(", ");
        return Some(format!(
            "has an entry in `effects` of the config that does not say {fields}: add that{command}"
        ));
    }
    if effects
        .iter()
        .any(|effect| *effect != Effect::Unknown && is_action(effect))
    {
        return Some("has side effects, according to `effects` in the config".to_owned());
    }
    effects
        .contains(&Effect::Unknown)
        .then(|| "is marked as unknown in `effects` of the config".to_owned())
}

/// `Color.hex` for `chroma.Color.hex`, but not `hex`, which could be anything.
fn suffixes_of(name: &str) -> impl Iterator<Item = &str> {
    let starts = name.match_indices('.').map(|(index, _)| index + 1);
    starts
        .map(|start| &name[start..])
        .filter(|rest| rest.contains('.'))
}
