//! Symbols: what names stand for, such as a variable, a property or a module.

use std::cell::OnceCell;
use std::fmt;
use std::hash::{Hash, Hasher};

use indexmap::IndexMap;
use tsrs_ast::{Symbol as RawSymbol, escape_symbol_name, get_symbol_id};
use tsrs_checker::Checker;
use tsrs_core::P;
use tsrs_core::stringutil::js_string_for_json;

use crate::ast::Node;
use crate::generated::symbol_flags;
use crate::javascript::{declaration_in, flags_of, is_placeholder};
use crate::program::{Program, location, parse, raw_node};
use crate::table::Table;
use crate::tsrs::{in_order, sort};
use crate::types::Type;
use crate::wire::{FileReference, Handle, Reference, SymbolId, SymbolResponse};

/// Symbols by the name that TypeScript uses inside, in the order of the code.
pub type SymbolTable<'a> = IndexMap<&'a str, Symbol<'a>>;

/// What a TypeScript in another process says about a symbol.
struct Sent<'a> {
    file: Option<&'a FileReference<'static>>,
    kind: u8,
    snapshot: Option<u64>,
    project: Option<u64>,
    declarations: Box<[Box<str>]>,
    value_declaration: Option<Box<str>>,
    parent_id: Option<SymbolId>,
}

enum Origin<'a> {
    Sent(Box<Sent<'a>>),
    /// In the memory of tsrs.
    Direct(P<RawSymbol>),
}

pub(crate) struct SymbolData<'a> {
    program: &'a Program<'a>,
    origin: Origin<'a>,
    id: u64,
    escaped_name: Box<str>,
    raw_flags: u32,

    flags: OnceCell<u32>,
    found_declarations: OnceCell<Vec<Node<'a>>>,
    found_value_declaration: OnceCell<Option<Node<'a>>>,
    parent: OnceCell<Option<Symbol<'a>>>,
    r#type: OnceCell<Type<'a>>,
    rare: OnceCell<Box<RareSymbolData<'a>>>,
}

/// What most symbols are never asked for. There are very many symbols.
#[derive(Default)]
struct RareSymbolData<'a> {
    exports: OnceCell<SymbolTable<'a>>,
    members: OnceCell<SymbolTable<'a>>,
    aliased: OnceCell<Symbol<'a>>,
    final_aliased: OnceCell<Symbol<'a>>,
    nearest_aliased: OnceCell<Option<Symbol<'a>>>,
    declared_type: OnceCell<Type<'a>>,
    module_exports: OnceCell<Vec<Symbol<'a>>>,
    qualified_name: OnceCell<String>,
}

impl<'a> SymbolData<'a> {
    fn rare(&self) -> &RareSymbolData<'a> {
        self.rare.get_or_init(Box::default)
    }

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
        let sent = Sent {
            file,
            kind,
            snapshot,
            project,
            declarations: response.declarations.into_iter().map(Into::into).collect(),
            value_declaration: response.value_declaration.map(Into::into),
            parent_id: response.parent.map(|parent| parent.id()),
        };
        let name = response.name.into();
        Self::with(
            program,
            Origin::Sent(Box::new(sent)),
            id,
            name,
            response.flags,
        )
    }

    pub fn direct(program: &'a Program<'a>, raw: P<RawSymbol>) -> Self {
        let name = escape_symbol_name(&js_string_for_json(raw.name()));
        let id = get_symbol_id(raw).0;
        Self::with(
            program,
            Origin::Direct(raw),
            id,
            name.into(),
            raw.flags().bits(),
        )
    }

    fn with(
        program: &'a Program<'a>,
        origin: Origin<'a>,
        id: u64,
        escaped_name: Box<str>,
        raw_flags: u32,
    ) -> Self {
        Self {
            program,
            origin,
            id,
            escaped_name,
            raw_flags,
            flags: OnceCell::new(),
            found_declarations: OnceCell::new(),
            found_value_declaration: OnceCell::new(),
            parent: OnceCell::new(),
            r#type: OnceCell::new(),
            rare: OnceCell::new(),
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

fn to_table<'a>(symbols: impl IntoIterator<Item = Symbol<'a>>) -> SymbolTable<'a> {
    let symbols = symbols.into_iter();
    symbols
        .map(|symbol| (symbol.escaped_name(), symbol))
        .collect()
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

    /// The kind of the declaration that gives the value.
    pub(crate) fn kind_of_value_declaration(self) -> Option<u32> {
        match &self.0.origin {
            Origin::Sent(sent) => {
                let handle = sent.value_declaration.as_deref()?;
                Some(Handle::parse(handle).kind)
            }
            Origin::Direct(raw) => {
                let find = || raw.value_declaration().map(|found| found.kind() as u32);
                self.program().direct().with(|_| find())
            }
        }
    }

    /// The declaration that gives the value, as TypeScript gives it.
    pub(crate) fn raw_value_declaration(self) -> Option<Node<'a>> {
        let program = self.program();
        match &self.0.origin {
            Origin::Sent(sent) => program.resolve(sent.value_declaration.as_deref()?),
            Origin::Direct(raw) => {
                let found = program.direct().with(|_| raw.value_declaration())?;
                program.place_of(found)
            }
        }
    }

    fn raw_declarations(self) -> Vec<Node<'a>> {
        let program = self.program();
        match &self.0.origin {
            Origin::Sent(sent) => {
                let handles = sent.declarations.iter();
                handles
                    .filter_map(|handle| program.resolve(handle))
                    .collect()
            }
            Origin::Direct(raw) => {
                let found = program.direct().with(|_| raw.declarations().to_vec());
                found
                    .into_iter()
                    .filter_map(|declaration| program.place_of(declaration))
                    .collect()
            }
        }
    }

    fn count_of_declarations(self) -> usize {
        match &self.0.origin {
            Origin::Sent(sent) => sent.declarations.len(),
            Origin::Direct(raw) => self.program().direct().with(|_| raw.declarations().len()),
        }
    }

    /// Symbols that tsrs finds with this one, if it is asked directly.
    fn direct_symbols(
        self,
        find: impl FnOnce(&mut Checker, P<RawSymbol>) -> Vec<P<RawSymbol>>,
    ) -> Option<Vec<Symbol<'a>>> {
        let Origin::Direct(raw) = self.0.origin else {
            return None;
        };
        let program = self.program();
        let found = program.direct().with(|checker| find(checker, raw));
        let found = found.into_iter().map(|each| program.direct_symbol(each));
        Some(found.collect())
    }

    pub(crate) fn raw(self) -> Option<P<RawSymbol>> {
        match self.0.origin {
            Origin::Sent(_) => None,
            Origin::Direct(raw) => Some(raw),
        }
    }

    /// Everywhere that it is declared, which is nowhere for some symbols of TypeScript itself.
    pub fn declarations(self) -> &'a [Node<'a>] {
        self.0.found_declarations.get_or_init(|| {
            let found: Vec<Node<'a>> = self
                .raw_declarations()
                .into_iter()
                .map(|declaration| declaration_in(self, declaration))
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
            let found = declaration_in(self, self.raw_value_declaration()?);
            if is_placeholder(found) {
                self.declarations().first().copied()
            } else {
                Some(found)
            }
        })
    }

    /// How questions name it.
    fn reference(self) -> String {
        let Origin::Sent(sent) = &self.0.origin else {
            panic!("{self:?} was not sent");
        };
        let reference = Reference {
            kind: sent.kind,
            file: sent.file.cloned(),
            snapshot: sent.snapshot,
            project: sent.project,
            id: self.0.id,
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
        to_table(found.map(|response| self.program().symbol(response)))
    }

    /// What a module exports, and the static members of a class.
    pub fn exports(self) -> &'a SymbolTable<'a> {
        self.0.rare().exports.get_or_init(|| {
            let found = self.direct_symbols(|checker, raw| {
                let found = raw.exports().map(|table| table.values());
                in_order(checker, raw, found.unwrap_or_default())
            });
            found.map_or_else(|| self.table("getExportsOfSymbol"), to_table)
        })
    }

    /// The members of a class or an interface.
    pub fn members(self) -> &'a SymbolTable<'a> {
        self.0.rare().members.get_or_init(|| {
            let found = self.direct_symbols(|checker, raw| {
                let found = raw.members().map(|table| table.values());
                in_order(checker, raw, found.unwrap_or_default())
            });
            found.map_or_else(|| self.table("getMembersOfSymbol"), to_table)
        })
    }

    /// The module, class or namespace that has it.
    pub fn parent(self) -> Option<Symbol<'a>> {
        *self.0.parent.get_or_init(|| {
            let sent = match &self.0.origin {
                Origin::Sent(sent) => sent,
                Origin::Direct(raw) => {
                    let parent = self.program().direct().with(|_| raw.parent())?;
                    return Some(self.program().direct_symbol(parent));
                }
            };
            self.program().symbols.known(&sent.parent_id?).or_else(|| {
                let method = "getParentOfSymbol";
                let answer = self
                    .program()
                    .request(method, &format!(r#"{{"symbol":{}}}"#, self.reference()));
                Some(self.program().symbol(parse(method, &answer)))
            })
        })
    }

    pub(crate) fn is_aliased_known(self) -> bool {
        let rare = self.0.rare.get();
        rare.is_some_and(|rare| rare.aliased.get().is_some())
    }

    pub(crate) fn know_aliased(self, target: Symbol<'a>) {
        let _ = self.0.rare().aliased.set(target);
    }

    pub(crate) fn know_nearest_aliased(self, target: Option<Symbol<'a>>) {
        let _ = self.0.rare().nearest_aliased.set(target);
    }

    fn raw_aliased(self) -> Symbol<'a> {
        *self.0.rare().aliased.get_or_init(|| {
            if let Some(raw) = self.raw() {
                let program = self.program();
                let found = program
                    .direct()
                    .with(|checker| checker.get_aliased_symbol(raw));
                return program.direct_symbol(found);
            }
            let found = self.program().ask_symbol("getAliasedSymbol", &self.field());
            found.expect("an alias leads to something, even if it is unknown")
        })
    }

    /// What an import or export finally stands for.
    pub fn aliased(self) -> Symbol<'a> {
        *self.0.rare().final_aliased.get_or_init(|| {
            let found = self.raw_aliased();
            // TypeScript stops at `module.exports = other`. If there are two of those, the first says nothing about the other.
            let is_other = found != self
                && found.name() == "export="
                && found.is_alias()
                && found.count_of_declarations() == 1;
            if is_other { found.raw_aliased() } else { found }
        })
    }

    /// The same, but only one step.
    pub fn nearest_aliased(self) -> Option<Symbol<'a>> {
        *self.0.rare().nearest_aliased.get_or_init(|| {
            if let Some(raw) = self.raw() {
                let program = self.program();
                let found = program
                    .direct()
                    .with(|checker| checker.get_immediate_aliased_symbol_exported(raw));
                return found.map(|found| program.direct_symbol(found));
            }
            self.program()
                .ask_symbol("getImmediateAliasedSymbol", &self.field())
        })
    }

    /// The type of its value.
    pub fn r#type(self) -> Type<'a> {
        *self.0.r#type.get_or_init(|| {
            if let Some(raw) = self.raw() {
                return self
                    .program()
                    .direct_type(|checker| checker.get_type_of_symbol_exported(raw));
            }
            self.program()
                .ask_some_type("getTypeOfSymbol", &self.field())
        })
    }

    /// The type that a class, an interface or a type alias stands for.
    pub fn declared_type(self) -> Type<'a> {
        *self.0.rare().declared_type.get_or_init(|| {
            if let Some(raw) = self.raw() {
                return self
                    .program()
                    .direct_type(|checker| checker.get_declared_type_of_symbol_exported(raw));
            }
            self.program()
                .ask_some_type("getDeclaredTypeOfSymbol", &self.field())
        })
    }

    /// The type of its value at some place, which can be more exact.
    pub fn type_at(self, node: Node<'a>) -> Type<'a> {
        let program = self.program();
        let ask = || {
            if let Some(raw) = self.raw() {
                let place = Some(raw_node(node));
                let found = program.direct_type_or_none(|checker| {
                    checker.get_type_of_symbol_at_location(raw, place)
                });
                return found.unwrap_or_else(|| panic!("TypeScript has no type for {self:?}"));
            }
            program.ask_some_type(
                "getTypeOfSymbolAtLocation",
                &format!(r#"{},"location":{}"#, self.field(), location(node)),
            )
        };
        Table::get(&program.types_of_symbols_at, (self, node), ask)
    }

    /// Everything that a module exports, also with `export * from`.
    pub fn module_exports(self) -> &'a [Symbol<'a>] {
        self.0.rare().module_exports.get_or_init(|| {
            let found = self.direct_symbols(|checker, raw| {
                let mut found = checker.get_exports_of_module_exported(raw);
                sort(checker, &mut found);
                found
            });
            if let Some(found) = found {
                return found;
            }
            self.program()
                .ask_symbols("getExportsOfModule", &self.field())
        })
    }

    /// The name with those of the modules and namespaces around it.
    pub fn qualified_name(self) -> &'a str {
        let method = "getFullyQualifiedName";
        self.0
            .rare()
            .qualified_name
            .get_or_init(|| match self.raw() {
                Some(raw) => {
                    let direct = self.program().direct();
                    direct.with(|checker| checker.get_fully_qualified_name_exported(raw))
                }
                None => parse(method, &self.program().ask(method, &self.field())),
            })
    }
}
