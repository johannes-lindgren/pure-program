//! Symbols: what names stand for, such as a variable, a property or a module.

use std::cell::OnceCell;
use std::fmt;
use std::hash::{Hash, Hasher};

use indexmap::IndexMap;

use crate::ast::Node;
use crate::generated::symbol_flags;
use crate::javascript::{declaration_in, flags_of, is_placeholder};
use crate::program::{Memory, Program, location, parse};
use crate::types::Type;
use crate::wire::{FileReference, Reference, SymbolId, SymbolResponse};

/// Symbols by the name that TypeScript uses inside, in the order of the code.
pub type SymbolTable<'a> = IndexMap<&'a str, Symbol<'a>>;

pub(crate) struct SymbolData<'a> {
    program: &'a Program<'a>,
    file: Option<&'a FileReference<'static>>,
    kind: u8,
    snapshot: Option<u64>,
    project: Option<u64>,
    id: u64,
    escaped_name: Box<str>,
    raw_flags: u32,
    declarations: Box<[Box<str>]>,
    value_declaration: Option<Box<str>>,
    parent_id: Option<SymbolId>,

    flags: OnceCell<u32>,
    found_declarations: OnceCell<Vec<Node<'a>>>,
    found_value_declaration: OnceCell<Option<Node<'a>>>,
    exports: OnceCell<SymbolTable<'a>>,
    members: OnceCell<SymbolTable<'a>>,
    parent: OnceCell<Option<Symbol<'a>>>,
    aliased: OnceCell<Symbol<'a>>,
    final_aliased: OnceCell<Symbol<'a>>,
    nearest_aliased: OnceCell<Option<Symbol<'a>>>,
    r#type: OnceCell<Type<'a>>,
    declared_type: OnceCell<Type<'a>>,
    module_exports: OnceCell<Vec<Symbol<'a>>>,
    qualified_name: OnceCell<String>,
}

impl<'a> SymbolData<'a> {
    pub fn new(
        program: &'a Program<'a>,
        response: SymbolResponse<'_>,
        file: Option<&'a FileReference<'static>>,
    ) -> Self {
        let Reference {
            kind,
            snapshot,
            project,
            id,
            ..
        } = response.reference;
        Self {
            program,
            file,
            kind,
            snapshot,
            project,
            id,
            escaped_name: response.name.into(),
            raw_flags: response.flags,
            declarations: response.declarations.into_iter().map(Into::into).collect(),
            value_declaration: response.value_declaration.map(Into::into),
            parent_id: response.parent.map(|parent| parent.id()),
            flags: OnceCell::new(),
            found_declarations: OnceCell::new(),
            found_value_declaration: OnceCell::new(),
            exports: OnceCell::new(),
            members: OnceCell::new(),
            parent: OnceCell::new(),
            aliased: OnceCell::new(),
            final_aliased: OnceCell::new(),
            nearest_aliased: OnceCell::new(),
            r#type: OnceCell::new(),
            declared_type: OnceCell::new(),
            module_exports: OnceCell::new(),
            qualified_name: OnceCell::new(),
        }
    }
}

/// Equal to another one if both are the same symbol.
#[derive(Clone, Copy)]
pub struct Symbol<'a>(&'a SymbolData<'a>);

impl PartialEq for Symbol<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Symbol<'_> {}

impl Hash for Symbol<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(std::ptr::from_ref(self.0) as usize);
    }
}

impl fmt::Debug for Symbol<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "symbol {}", self.0.escaped_name)
    }
}

impl<'a> Symbol<'a> {
    pub(crate) fn new(data: &'a SymbolData<'a>) -> Self {
        Self(data)
    }

    fn program(self) -> &'a Program<'a> {
        self.0.program
    }

    pub(crate) fn number(self) -> u64 {
        self.0.id
    }

    /// The name as in the code, or one such as `__type` if it has none there.
    pub fn name(self) -> &'a str {
        let name = &*self.0.escaped_name;
        let private = name
            .strip_prefix("__#")
            .and_then(|rest| rest.split_once('@'));
        let is_number =
            |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        if let Some((_, private)) =
            private.filter(|(number, private)| is_number(number) && private.starts_with('#'))
        {
            return private;
        }
        if name.starts_with("___") {
            &name[1..]
        } else {
            name
        }
    }

    /// The name that TypeScript uses inside, in which two underscores at the start stand for something special.
    pub fn escaped_name(self) -> &'a str {
        &self.0.escaped_name
    }

    /// See `symbol_flags`.
    pub fn flags(self) -> u32 {
        *self
            .0
            .flags
            .get_or_init(|| flags_of(self, self.0.raw_flags))
    }

    pub fn has_flags(self, flags: u32) -> bool {
        self.flags() & flags != 0
    }

    pub fn is_alias(self) -> bool {
        self.0.raw_flags & symbol_flags::ALIAS != 0
    }

    /// The declaration that gives the value, as TypeScript names it.
    pub(crate) fn raw_value_declaration(self) -> Option<&'a str> {
        self.0.value_declaration.as_deref()
    }

    /// The declaration as TypeScript gives it.
    pub(crate) fn resolve_raw(self, handle: &str) -> Option<Node<'a>> {
        self.program().resolve(handle)
    }

    fn resolve(self, handle: &str) -> Option<Node<'a>> {
        self.program()
            .resolve(handle)
            .map(|declaration| declaration_in(self, declaration))
    }

    /// Everywhere that it is declared, which is nowhere for some symbols of TypeScript itself.
    pub fn declarations(self) -> &'a [Node<'a>] {
        self.0.found_declarations.get_or_init(|| {
            let found: Vec<Node<'a>> = self
                .0
                .declarations
                .iter()
                .filter_map(|handle| self.resolve(handle))
                .collect();
            let real: Vec<Node<'a>> = found
                .iter()
                .copied()
                .filter(|&declaration| !is_placeholder(declaration))
                .collect();
            if real.is_empty() { found } else { real }
        })
    }

    /// Where it gets its value, if it has one. Types have none.
    pub fn value_declaration(self) -> Option<Node<'a>> {
        *self.0.found_value_declaration.get_or_init(|| {
            let found = self.resolve(self.0.value_declaration.as_deref()?)?;
            if is_placeholder(found) {
                self.declarations().first().copied()
            } else {
                Some(found)
            }
        })
    }

    /// How questions name it.
    fn reference(self) -> String {
        let SymbolData {
            file,
            kind,
            snapshot,
            project,
            id,
            ..
        } = *self.0;
        let reference = Reference {
            kind,
            file: file.cloned(),
            snapshot,
            project,
            id,
        };
        serde_json::to_string(&reference).expect("this can always be written")
    }

    pub(crate) fn field(self) -> String {
        format!(r#","symbol":{}"#, self.reference())
    }

    fn table(self, method: &str) -> SymbolTable<'a> {
        let answer = self
            .program()
            .request(method, &format!(r#"{{"symbol":{}}}"#, self.reference()));
        let found = parse::<Option<Vec<SymbolResponse<'_>>>>(method, &answer)
            .into_iter()
            .flatten();
        found
            .map(|response| self.program().symbol(response))
            .map(|symbol| (symbol.escaped_name(), symbol))
            .collect()
    }

    /// What a module exports, and the static members of a class.
    pub fn exports(self) -> &'a SymbolTable<'a> {
        self.0
            .exports
            .get_or_init(|| self.table("getExportsOfSymbol"))
    }

    /// The members of a class or an interface.
    pub fn members(self) -> &'a SymbolTable<'a> {
        self.0
            .members
            .get_or_init(|| self.table("getMembersOfSymbol"))
    }

    /// The module, class or namespace that has it.
    pub fn parent(self) -> Option<Symbol<'a>> {
        *self.0.parent.get_or_init(|| {
            let id = self.0.parent_id?;
            self.program().symbols.known(&id).or_else(|| {
                let method = "getParentOfSymbol";
                let answer = self
                    .program()
                    .request(method, &format!(r#"{{"symbol":{}}}"#, self.reference()));
                Some(self.program().symbol(parse(method, &answer)))
            })
        })
    }

    pub(crate) fn is_aliased_known(self) -> bool {
        self.0.aliased.get().is_some()
    }

    pub(crate) fn know_aliased(self, target: Symbol<'a>) {
        let _ = self.0.aliased.set(target);
    }

    pub(crate) fn know_nearest_aliased(self, target: Option<Symbol<'a>>) {
        let _ = self.0.nearest_aliased.set(target);
    }

    fn raw_aliased(self) -> Symbol<'a> {
        *self.0.aliased.get_or_init(|| {
            let found = self.program().ask_symbol("getAliasedSymbol", &self.field());
            found.expect("an alias leads to something, even if it is unknown")
        })
    }

    /// What an import or export finally stands for.
    pub fn aliased(self) -> Symbol<'a> {
        *self.0.final_aliased.get_or_init(|| {
            let found = self.raw_aliased();
            // TypeScript stops at `module.exports = other`. If there are two of those, the first says nothing about the other.
            let is_other = found != self
                && found.name() == "export="
                && found.is_alias()
                && found.0.declarations.len() == 1;
            if is_other { found.raw_aliased() } else { found }
        })
    }

    /// The same, but only one step.
    pub fn nearest_aliased(self) -> Option<Symbol<'a>> {
        *self.0.nearest_aliased.get_or_init(|| {
            self.program()
                .ask_symbol("getImmediateAliasedSymbol", &self.field())
        })
    }

    /// The type of its value.
    pub fn r#type(self) -> Type<'a> {
        *self.0.r#type.get_or_init(|| {
            self.program()
                .ask_some_type("getTypeOfSymbol", &self.field())
        })
    }

    /// The type that a class, an interface or a type alias stands for.
    pub fn declared_type(self) -> Type<'a> {
        *self.0.declared_type.get_or_init(|| {
            self.program()
                .ask_some_type("getDeclaredTypeOfSymbol", &self.field())
        })
    }

    /// The type of its value at some place, which can be more exact.
    pub fn type_at(self, node: Node<'a>) -> Type<'a> {
        let program = self.program();
        let ask = || {
            program.ask_some_type(
                "getTypeOfSymbolAtLocation",
                &format!(r#"{},"location":{}"#, self.field(), location(node)),
            )
        };
        Memory::get(&program.types_of_symbols_at, (self, node), ask)
    }

    /// Everything that a module exports, also with `export * from`.
    pub fn module_exports(self) -> &'a [Symbol<'a>] {
        self.0.module_exports.get_or_init(|| {
            self.program()
                .ask_symbols("getExportsOfModule", &self.field())
        })
    }

    /// The name with those of the modules and namespaces around it.
    pub fn qualified_name(self) -> &'a str {
        let method = "getFullyQualifiedName";
        self.0
            .qualified_name
            .get_or_init(|| parse(method, &self.program().ask(method, &self.field())))
    }
}
