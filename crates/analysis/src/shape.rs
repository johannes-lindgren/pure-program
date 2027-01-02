//! Compares what a person wrote about a library with its types, because both describe the same functions.

use std::cell::OnceCell;
use std::rc::Rc;

use indexmap::IndexMap;
use pure_typescript::{
    File, Node, Signature, Symbol, SyntaxKind as K, Type, symbol_flags, type_flags,
};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use crate::context::Context;
use crate::effect_files::{fits, package_name_of};
use crate::effects::{
    FunctionEffects, Inside, LibraryEffects, Moment, ParameterEffects, Place, Positions,
    ValueEffects,
};
use crate::errors::may_be_promise;
use crate::syntax::is_javascript;
use crate::trust::{Declared, Versions};

/// What a person wrote for an import path. What was made comes from the code, which can have more than its types tell.
struct Written<'s> {
    key: &'s str,
    versions: Versions,
    library: Rc<LibraryEffects>,
    functions: Vec<(String, Rc<FunctionEffects>)>,
}

type Mistake = Result<(), String>;

impl<'a> Context<'a> {
    /// Gives an error if an entry is about something that the types of a library do
    /// not have, such as a function that does not exist. It only looks at what the
    /// program imports, since other types are not there. A library without types has
    /// nothing to compare with.
    pub fn check_shapes(self) -> Result<(), String> {
        let imports = OnceCell::new();
        let imports = || imports.get_or_init(|| self.modules_imported());
        let is_imported = |key: &str| {
            let mut all = imports().keys();
            all.any(|specifier| fits(without_node(key), without_node(specifier)))
        };
        for written in self.written_entries(&is_imported) {
            if let Some(own) = self.program.file(written.key) {
                let module = self.program.symbol_at(own.root());
                self.check_entries(&written, written.key, module, &|| vec![own])?;
                continue;
            }
            let mut checked = FxHashSet::default();
            for (&specifier, &(module, from_file)) in imports() {
                if !fits(without_node(written.key), without_node(specifier)) {
                    continue;
                }
                // The types are those of one version.
                let files = &self.shared.effect_files;
                let installed = files.installed(&written.versions, specifier, from_file);
                if !Rc::ptr_eq(&installed, &written.library) {
                    continue;
                }
                let file = module.declarations().first().map(|first| first.file.root());
                if !file.is_some_and(|file| checked.insert(file)) {
                    continue;
                }
                let package = package_name_of(specifier);
                let files = || {
                    let names = self
                        .program
                        .own_file_names()
                        .filter(|name| self.shared.packages.of(name).as_deref() == package);
                    names
                        .filter_map(|name| self.program.file(name))
                        .filter(|file| file.is_declaration_file())
                        .collect()
                };
                self.check_entries(&written, specifier, Some(module), &files)?;
            }
        }
        Ok(())
    }

    /// Files about libraries that the program does not import stay closed.
    fn written_entries(self, is_imported: &dyn Fn(&str) -> bool) -> Vec<Written<'a>> {
        let mut removed = FxHashSet::default();
        let mut found = vec![];
        for (key, declared) in self
            .settings()
            .effects
            .iter()
            .rev()
            .flat_map(|layer| layer.0.iter())
        {
            if removed.contains(key.as_str()) {
                continue;
            }
            let Some(declared) = declared else {
                removed.insert(key.as_str());
                continue;
            };
            if matches!(declared, Declared::InFiles(_)) && !is_imported(key) {
                continue;
            }
            let Some(versions) = self.shared.effect_files.versions_in(declared) else {
                continue;
            };
            for library in versions.iter() {
                let functions: Vec<_> = library
                    .functions
                    .iter()
                    .flatten()
                    .filter(|(name, entry)| {
                        *name != "*" && (!library.is_made() || entry.reviewed.is_some())
                    })
                    .map(|(name, entry)| (name.clone(), entry.clone()))
                    .collect();
                if !functions.is_empty() {
                    found.push(Written {
                        key,
                        versions: versions.clone(),
                        library: library.clone(),
                        functions,
                    });
                }
            }
        }
        found
    }

    fn check_entries(
        self,
        written: &Written,
        path: &str,
        module: Option<Symbol<'a>>,
        files: &dyn Fn() -> Vec<&'a File>,
    ) -> Result<(), String> {
        let mut finder = Finder {
            context: self,
            module,
            files,
            declared: None,
        };
        for (name, entry) in &written.functions {
            let names: Vec<_> = name.split('.').collect();
            let result = match finder.find(&names) {
                Some(types) => self.in_function(&types, entry, &[]),
                None if entry.optional == Some(true) || written.key.contains('*') => continue,
                None => Err("does not exist".to_owned()),
            };
            result.map_err(|mistake| {
                format!("The entry for `{name}` in `effects` of the config does not fit the types of `{path}`: {mistake}")
            })?;
        }
        Ok(())
    }

    /// The modules with types that the project imports, each with a file that does.
    fn modules_imported(self) -> IndexMap<&'a str, (Symbol<'a>, &'a str), FxBuildHasher> {
        let mut found = IndexMap::default();
        for &file in self.program.code_files() {
            if self.program.metadata(file).is_from_external_library {
                continue;
            }
            for statement in file.root().statements().iter() {
                let specifier = match statement.kind() {
                    K::ImportDeclaration | K::ExportDeclaration => statement.module_specifier(),
                    K::ImportEqualsDeclaration => Some(statement.module_reference())
                        .filter(|reference| reference.is(K::ExternalModuleReference))
                        .map(Node::expression),
                    _ => None,
                };
                let Some(specifier) = specifier.filter(|specifier| {
                    specifier.is(K::StringLiteral)
                        && !specifier.text().starts_with('.')
                        && !found.contains_key(specifier.text())
                }) else {
                    continue;
                };
                let module = self.program.symbol_at(specifier).filter(|module| {
                    let first = module.declarations().first();
                    first.is_some_and(|first| !is_javascript(first.file))
                });
                if let Some(module) = module {
                    found.insert(specifier.text(), (module, file.file_name.as_str()));
                }
            }
        }
        found
    }

    fn in_function(self, types: &[Type<'a>], entry: &FunctionEffects, path: &[&str]) -> Mistake {
        let parts = parts_of_all(types);
        if parts.iter().any(|&part| is_loose(part)) {
            return Ok(());
        }
        let signatures = signatures_of_all(&parts);
        if signatures.is_empty() {
            return Err(format!("{}is not a function", at(path)));
        }
        let places = entry.mutated().into_iter().chain(entry.escaping());
        let passed = entry.passes_on.iter().chain(&entry.passes_on_inside);
        for place in places.chain(passed.flatten().copied()) {
            if let Place::At(index) = place
                && parameter_types(&signatures, index).is_none()
            {
                return Err(format!("{}has no parameter at position {index}", at(path)));
            }
        }
        self.at_positions(
            &signatures,
            entry.params.as_ref(),
            path,
            "function",
            |types, item, path| self.in_parameter(types, item, path),
        )?;
        let Some(returns) = &entry.returns else {
            return Ok(());
        };
        let mut results: Vec<_> = signatures.iter().map(|each| each.return_type()).collect();
        let has_promise = returns
            .object()
            .is_some_and(|object| object.promise.is_some());
        if has_promise
            && results
                .iter()
                .all(|&result| !may_be_promise(result) && !is_loose(result))
        {
            return Err(format!(
                "{}is about a promise, but the function does not return one",
                at(&[path, &["returns", "promise"]].concat())
            ));
        }
        let awaited: Vec<_> = results.iter().filter_map(|each| each.awaited()).collect();
        results.extend(awaited);
        self.in_value(
            &results,
            returns,
            &[path, &["returns"]].concat(),
            &signatures,
        )
    }

    /// Checks what is said about the parameters of a function.
    fn at_positions<Item>(
        self,
        signatures: &[Signature<'a>],
        items: Option<&Positions<Item>>,
        path: &[&str],
        called: &str,
        check: impl Fn(&[Type<'a>], &Item, &[&str]) -> Mistake,
    ) -> Mistake {
        for (place, item) in items.iter().flat_map(|items| &items.0) {
            let Place::At(index) = place else {
                continue;
            };
            let key = index.to_string();
            let path = [path, &["params", &key]].concat();
            let Some(types) = parameter_types(signatures, *index) else {
                return Err(format!(
                    "{}does not exist, since the {called} has no parameter at that position",
                    at(&path)
                ));
            };
            check(&types, item, &path)?;
        }
        Ok(())
    }

    fn in_parameter(
        self,
        types: &[Type<'a>],
        parameter: &ParameterEffects,
        path: &[&str],
    ) -> Mistake {
        let parts = parts_of_all(types);
        if parts.iter().any(|&part| is_loose(part)) {
            return Ok(());
        }
        let ParameterEffects {
            params,
            returns,
            inside,
            promise,
            ..
        } = parameter;
        if promise.is_some() {
            return if parts.iter().any(|&part| may_be_promise(part)) {
                Ok(())
            } else {
                Err(format!(
                    "{}is about a promise, but the parameter does not take one",
                    at(&[path, &["promise"]].concat())
                ))
            };
        }
        let signatures = signatures_of_all(&parts);
        if signatures.is_empty() {
            if params.is_some() || returns.is_some() {
                return Err(format!("{}is not a function", at(path)));
            }
            if inside.is_none() && !types.iter().any(|&each| self.holds_functions(each, true)) {
                return Err(format!(
                    "{}is not a function, and has none inside",
                    at(path)
                ));
            }
        }
        self.at_positions(
            &signatures,
            params.as_ref(),
            path,
            "callback",
            |types, item, path| self.in_value(types, item, path, &[]),
        )?;
        let is_optional = |_: &Rc<ParameterEffects>| false;
        in_inside(
            &parts,
            inside.as_ref(),
            path,
            is_optional,
            |types, item, path| self.in_parameter(types, item, path),
        )?;
        // To say that nothing is called fits every type.
        let Some(returns) = returns.as_ref().filter(|returns| {
            returns.runs != Some(Moment::Later)
                || returns.params.is_some()
                || returns.returns.is_some()
                || returns.inside.is_some()
        }) else {
            return Ok(());
        };
        let results: Vec<_> = signatures
            .iter()
            .map(|each| each.return_type())
            .flat_map(|result| [Some(result), result.awaited()])
            .flatten()
            .collect();
        self.in_parameter(&results, returns, &[path, &["returns"]].concat())
    }

    /// `outer` are the signatures of the function that returns the value.
    fn in_value(
        self,
        types: &[Type<'a>],
        value: &ValueEffects,
        path: &[&str],
        outer: &[Signature<'a>],
    ) -> Mistake {
        let parts = parts_of_all(types);
        let Some(object) = value.object() else {
            return Ok(());
        };
        if parts.iter().any(|&part| is_loose(part)) {
            return Ok(());
        }
        if let Some(Place::At(param)) = object.param
            && !outer.is_empty()
            && parameter_types(outer, param).is_none()
        {
            return Err(format!(
                "{}is about a parameter that does not exist",
                at(&[path, &["param"]].concat())
            ));
        }
        // What is only about the value itself says nothing about calling it.
        let called = FunctionEffects {
            param: None,
            new: None,
            inside: None,
            optional: None,
            promise: None,
            ..(**object).clone()
        };
        let is_missing = object.optional == Some(true) && signatures_of_all(&parts).is_empty();
        if called != FunctionEffects::default() && !is_missing {
            self.in_function(types, &called, path)?;
        }
        let is_optional = |value: &ValueEffects| {
            value
                .object()
                .is_some_and(|object| object.optional == Some(true))
        };
        in_inside(
            &parts,
            object.inside.as_ref(),
            path,
            is_optional,
            |types, item, path| self.in_value(types, item, path, &[]),
        )
    }
}

/// Finds the types of a function by the name that an entry has.
struct Finder<'a, 'f> {
    context: Context<'a>,
    module: Option<Symbol<'a>>,
    files: &'f dyn Fn() -> Vec<&'a File>,
    declared: Option<FxHashMap<&'a str, Vec<Symbol<'a>>>>,
}

fn target_of(symbol: Symbol) -> Symbol {
    if symbol.is_alias() {
        symbol.aliased()
    } else {
        symbol
    }
}

fn types_of(symbol: Symbol) -> Vec<Type> {
    let value = symbol
        .has_flags(symbol_flags::VALUE)
        .then(|| symbol.r#type());
    let alias = symbol
        .has_flags(symbol_flags::TYPE_ALIAS)
        .then(|| symbol.declared_type());
    value.into_iter().chain(alias).collect()
}

fn types_at<'a>(symbol: Symbol<'a>, path: &[&str]) -> Vec<Type<'a>> {
    let Some((&name, rest)) = path.split_first() else {
        return types_of(symbol);
    };
    // Of a class, a method can be static or not.
    let instance = symbol
        .has_flags(symbol_flags::CLASS | symbol_flags::INTERFACE)
        .then(|| symbol.declared_type());
    let all: Vec<_> = types_of(symbol).into_iter().chain(instance).collect();
    let holders = parts_of_all(&all);
    if let Some(&loose) = holders.iter().find(|&&holder| is_loose(holder)) {
        return vec![loose];
    }
    let inside: &[Symbol] = if symbol.has_flags(symbol_flags::MODULE) {
        symbol.module_exports()
    } else {
        &[]
    };
    let inside = inside
        .iter()
        .copied()
        .filter(|member| member.name() == name);
    let members = holders.iter().filter_map(|holder| holder.property(name));
    inside
        .chain(members)
        .flat_map(|member| types_at(target_of(member), rest))
        .collect()
}

impl<'a> Finder<'a, '_> {
    /// `None` if it does not exist.
    fn find(&mut self, path: &[&str]) -> Option<Vec<Type<'a>>> {
        let (&first, rest) = path.split_first()?;
        let mut types = vec![];
        if let Some(module) = self.module {
            for &symbol in module.module_exports() {
                if symbol.name() == first {
                    types.extend(types_at(target_of(symbol), rest));
                }
            }
            if let Some(&whole) = module.exports().get("export=") {
                types.extend(types_at(target_of(whole), path));
                if first == "default" {
                    types.extend(types_at(target_of(whole), rest));
                }
            }
        }
        if types.is_empty() {
            // A type does not have to be exported, such as the one that `create()` returns.
            let declared = self
                .declared
                .get_or_insert_with(|| self.context.declared_in(&(self.files)()));
            let found = declared.get(first).into_iter().flatten();
            types.extend(found.flat_map(|&symbol| types_at(symbol, rest)));
        }
        (!types.is_empty()).then_some(types)
    }
}

impl<'a> Context<'a> {
    /// What is declared in these files, by its own name.
    fn declared_in(self, files: &[&'a File]) -> FxHashMap<&'a str, Vec<Symbol<'a>>> {
        let mut names = vec![];
        let mut statements: Vec<Node<'a>> = files
            .iter()
            .flat_map(|file| file.root().statements().iter())
            .collect();
        while let Some(statement) = statements.pop() {
            match statement.kind() {
                K::VariableStatement => {
                    let all = statement.declaration_list().declarations();
                    names.extend(all.iter().filter_map(Node::name));
                }
                K::FunctionDeclaration
                | K::ClassDeclaration
                | K::InterfaceDeclaration
                | K::TypeAliasDeclaration => names.extend(statement.name()),
                K::ModuleDeclaration => {
                    names.extend(statement.name().filter(|name| name.is(K::Identifier)));
                    match statement.body() {
                        Some(body) if body.is(K::ModuleBlock) => {
                            statements.extend(body.statements().iter());
                        }
                        body => statements.extend(body),
                    }
                }
                _ => {}
            }
        }
        let mut found: FxHashMap<&'a str, Vec<Symbol<'a>>> = FxHashMap::default();
        for symbol in names
            .into_iter()
            .filter_map(|name| self.program.symbol_at(name))
        {
            found.entry(symbol.name()).or_default().push(symbol);
        }
        found
    }
}

fn without_node(specifier: &str) -> &str {
    specifier.strip_prefix("node:").unwrap_or(specifier)
}

/// What a value of this type can be.
fn parts_of(r#type: Type) -> Vec<Type> {
    if r#type.is_union_or_intersection() {
        return parts_of_all(r#type.types());
    }
    let constraint = r#type
        .has_flags(type_flags::INSTANTIABLE)
        .then(|| r#type.constraint())
        .flatten()
        .filter(|&constraint| constraint != r#type);
    constraint.map_or_else(|| vec![r#type], parts_of)
}

fn parts_of_all<'a>(types: &[Type<'a>]) -> Vec<Type<'a>> {
    types.iter().flat_map(|&each| parts_of(each)).collect()
}

/// Whether a type allows anything, so that there is nothing to compare with.
fn is_loose(r#type: Type) -> bool {
    r#type.has_flags(
        type_flags::ANY
            | type_flags::UNKNOWN
            | type_flags::INSTANTIABLE
            | type_flags::NON_PRIMITIVE,
    ) || (r#type
        .symbol()
        .is_some_and(|symbol| symbol.name() == "Function")
        && r#type.call_signatures().is_empty())
        || (r#type.has_flags(type_flags::OBJECT)
            && r#type.properties().is_empty()
            && r#type.call_signatures().is_empty()
            && r#type.construct_signatures().is_empty()
            && r#type.index_infos().is_empty())
}

fn signatures_of_all<'a>(types: &[Type<'a>]) -> Vec<Signature<'a>> {
    let of_type = |r#type: &Type<'a>| {
        let (called, constructed) = (r#type.call_signatures(), r#type.construct_signatures());
        called.iter().chain(constructed).copied()
    };
    types.iter().flat_map(of_type).collect()
}

/// What the types of an argument at this position are. `None` if the function does not get that many.
fn parameter_types<'a>(signatures: &[Signature<'a>], index: usize) -> Option<Vec<Type<'a>>> {
    let mut found = vec![];
    for signature in signatures {
        let parameters = signature.parameters();
        let rest = parameters.last().filter(|last| {
            index + 1 >= parameters.len()
                && last.value_declaration().is_some_and(|declaration| {
                    declaration.is(K::Parameter) && declaration.dot_dot_dot_token().is_some()
                })
        });
        let Some(rest) = rest else {
            found.extend(parameters.get(index).map(|parameter| parameter.r#type()));
            continue;
        };
        for list in parts_of(rest.r#type()) {
            if is_loose(list) {
                found.push(list);
                continue;
            }
            let place = if list.is_tuple() {
                index + 1 - parameters.len()
            } else {
                0
            };
            found.extend(list.arguments().get(place));
        }
    }
    (!found.is_empty()).then_some(found)
}

/// Where something in an entry is, to begin a message with.
fn at(path: &[&str]) -> String {
    if path.is_empty() {
        "it ".to_owned()
    } else {
        format!("`{}` ", path.join("."))
    }
}

fn in_inside<'a, Item>(
    parts: &[Type<'a>],
    inside: Option<&Inside<Item>>,
    path: &[&str],
    is_optional: impl Fn(&Item) -> bool,
    check: impl Fn(&[Type<'a>], &Item, &[&str]) -> Mistake,
) -> Mistake {
    for (name, item) in inside
        .into_iter()
        .flatten()
        .filter(|(name, _)| *name != "*")
    {
        let is_index = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit());
        let types: Vec<_> = parts
            .iter()
            .flat_map(|part| match part.property(name) {
                Some(property) => vec![property.r#type()],
                None => {
                    let fitting = part.index_infos().iter().filter(|info| {
                        info.key.has_flags(type_flags::STRING)
                            || (is_index && info.key.has_flags(type_flags::NUMBER))
                    });
                    fitting.map(|info| info.value).collect()
                }
            })
            .collect();
        let path = [path, &["inside", name]].concat();
        if !types.is_empty() {
            check(&types, item, &path)?;
        } else if !is_optional(item) {
            return Err(format!("{}does not exist", at(&path)));
        }
    }
    Ok(())
}
