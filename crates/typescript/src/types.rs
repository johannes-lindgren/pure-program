//! Types, and the signatures of functions.

use std::cell::OnceCell;
use std::fmt;
use std::hash::{Hash, Hasher};

use serde::de::DeserializeOwned;
use tsrs_checker::{
    Checker, MappedType, ObjectFlags, Signature as RawSignature, SignatureKind as RawKind,
    Type as RawType, TypeFlags, is_tuple_type_exported, is_tuple_type_target,
};
use tsrs_core::P;
use tsrs_core::stringutil::encode_js_string;

use crate::ast::Node;
use crate::generated::{object_flags, type_flags};
use crate::program::{Program, parse, quote};
use crate::stack::check_depth;
use crate::symbols::Symbol;
use crate::tsrs::{literal, text_of};
use crate::wire::{IndexInfoResponse, SignatureResponse, SymbolId, TypeResponse};

/// The value of a type such as `"text"` or `1`.
#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Text(String),
    Number(f64),
    Boolean(bool),
    /// Without the `n`.
    BigInt(String),
}

impl Literal {
    fn read(value: serde_json::Value, flags: u32) -> Option<Self> {
        match value {
            serde_json::Value::Bool(value) => Some(Self::Boolean(value)),
            serde_json::Value::Number(value) => value.as_f64().map(Self::Number),
            serde_json::Value::String(text) if flags & type_flags::BIG_INT_LITERAL != 0 => {
                Some(Self::BigInt(text))
            }
            // JSON has no infinite numbers.
            serde_json::Value::String(text) if flags & type_flags::NUMBER_LITERAL != 0 => {
                Some(Self::Number(match text.as_str() {
                    "+Infinity" => f64::INFINITY,
                    "-Infinity" => f64::NEG_INFINITY,
                    _ => f64::NAN,
                }))
            }
            serde_json::Value::String(text) => Some(Self::Text(text)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignatureKind {
    Call = 0,
    Construct = 1,
}

/// `[name: string]: Value`
#[derive(Clone, Copy, Debug)]
pub struct IndexInfo<'a> {
    pub key: Type<'a>,
    pub value: Type<'a>,
    pub is_readonly: bool,
    pub declaration: Option<Node<'a>>,
}

/// Where the other types and symbols that belong to a type come from.
enum TypeOrigin {
    /// The numbers of those that a TypeScript in another process has named.
    Sent {
        target: Option<u32>,
        symbol: Option<SymbolId>,
        alias_symbol: Option<SymbolId>,
        alias_arguments: Box<[u32]>,
    },
    /// In the memory of tsrs.
    Direct(P<RawType>),
}

pub(crate) struct TypeData<'a> {
    program: &'a Program<'a>,
    id: u32,
    flags: u32,
    object_flags: u32,
    is_tuple: bool,
    element_flags: Box<[u32]>,
    value: Option<Literal>,
    origin: TypeOrigin,

    symbol: OnceCell<Option<Symbol<'a>>>,
    alias_symbol: OnceCell<Option<Symbol<'a>>>,
    alias_arguments: OnceCell<Vec<Type<'a>>>,
    target: OnceCell<Option<Type<'a>>>,
    types: OnceCell<Vec<Type<'a>>>,
    arguments: OnceCell<Vec<Type<'a>>>,
    base_types: OnceCell<Vec<Type<'a>>>,
    call_signatures: OnceCell<Vec<Signature<'a>>>,
    construct_signatures: OnceCell<Vec<Signature<'a>>>,
    properties: OnceCell<Vec<Symbol<'a>>>,
    index_infos: OnceCell<Vec<IndexInfo<'a>>>,
    apparent: OnceCell<Type<'a>>,
    awaited: OnceCell<Option<Type<'a>>>,
    non_nullable: OnceCell<Type<'a>>,
    constraint: OnceCell<Option<Type<'a>>>,
    own_constraint: OnceCell<Option<Type<'a>>>,
    accessed: OnceCell<Option<(Type<'a>, Type<'a>)>>,
    template: OnceCell<Option<Type<'a>>>,
    checked: OnceCell<Option<Type<'a>>>,
    base_of_literal: OnceCell<Type<'a>>,
    is_array: OnceCell<bool>,
    is_array_like: OnceCell<bool>,
    text: OnceCell<String>,
    key: OnceCell<Option<String>>,
}

impl<'a> TypeData<'a> {
    pub fn new(program: &'a Program<'a>, response: TypeResponse<'_>) -> Self {
        let TypeResponse {
            id,
            flags,
            object_flags,
            is_tuple_type,
            element_flags,
            value,
            target,
            symbol,
            alias_symbol,
            alias_type_arguments,
        } = response;
        let origin = TypeOrigin::Sent {
            target,
            symbol: symbol.map(|link| link.id()),
            alias_symbol: alias_symbol.map(|link| link.id()),
            alias_arguments: alias_type_arguments.unwrap_or_default().into(),
        };
        Self {
            object_flags,
            is_tuple: is_tuple_type,
            element_flags: element_flags.unwrap_or_default().into(),
            value: value.and_then(|value| Literal::read(value, flags)),
            ..Self::with(program, origin, id, flags)
        }
    }

    pub fn direct(program: &'a Program<'a>, raw: P<RawType>) -> Self {
        let flags = raw.flags();
        let mut data = Self::with(program, TypeOrigin::Direct(raw), raw.id().0, flags.bits());
        if flags.intersects(TypeFlags::Literal) {
            data.value = raw.as_literal_type().value().map(literal);
        } else if flags.intersects(TypeFlags::Object) {
            // The others are only for tsrs itself.
            data.object_flags = (raw.object_flags() - ObjectFlags::WeakTypeMemo).bits();
            data.is_tuple = is_tuple_type_exported(raw);
            if is_tuple_type_target(raw) {
                let flags = raw.as_tuple_type().element_flags();
                data.element_flags = flags.iter().map(|flags| flags.bits()).collect();
            }
        }
        data
    }

    fn with(program: &'a Program<'a>, origin: TypeOrigin, id: u32, flags: u32) -> Self {
        Self {
            program,
            id,
            flags,
            object_flags: 0,
            is_tuple: false,
            element_flags: Box::default(),
            value: None,
            origin,
            symbol: OnceCell::new(),
            alias_symbol: OnceCell::new(),
            alias_arguments: OnceCell::new(),
            target: OnceCell::new(),
            types: OnceCell::new(),
            arguments: OnceCell::new(),
            base_types: OnceCell::new(),
            call_signatures: OnceCell::new(),
            construct_signatures: OnceCell::new(),
            properties: OnceCell::new(),
            index_infos: OnceCell::new(),
            apparent: OnceCell::new(),
            awaited: OnceCell::new(),
            non_nullable: OnceCell::new(),
            constraint: OnceCell::new(),
            own_constraint: OnceCell::new(),
            accessed: OnceCell::new(),
            template: OnceCell::new(),
            checked: OnceCell::new(),
            base_of_literal: OnceCell::new(),
            is_array: OnceCell::new(),
            is_array_like: OnceCell::new(),
            text: OnceCell::new(),
            key: OnceCell::new(),
        }
    }
}

/// Equal to another one if TypeScript has only one type for both. Two types can be different, and still mean the same.
#[derive(Clone, Copy)]
pub struct Type<'a>(&'a TypeData<'a>);

impl PartialEq for Type<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Type<'_> {}

impl Hash for Type<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(std::ptr::from_ref(self.0) as usize);
    }
}

impl fmt::Debug for Type<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "type {}", self.text())
    }
}

/// Finds an object that an answer only named by its number.
fn find<Id, Found>(
    id: Option<Id>,
    known: impl FnOnce(&Id) -> Option<Found>,
    ask: impl FnOnce() -> Option<Found>,
) -> Option<Found> {
    let id = id?;
    Some(known(&id).or_else(ask).expect("TypeScript named it before"))
}

impl<'a> Type<'a> {
    pub(crate) fn new(data: &'a TypeData<'a>) -> Self {
        Self(data)
    }

    pub(crate) fn id(self) -> u32 {
        self.0.id
    }

    pub fn program(self) -> &'a Program<'a> {
        self.0.program
    }

    /// See `type_flags`.
    pub fn flags(self) -> u32 {
        self.0.flags
    }

    pub fn has_flags(self, flags: u32) -> bool {
        self.0.flags & flags != 0
    }

    /// See `object_flags`.
    pub fn object_flags(self) -> u32 {
        self.0.object_flags
    }

    pub fn has_object_flags(self, flags: u32) -> bool {
        self.0.object_flags & flags != 0
    }

    pub fn is_any(self) -> bool {
        self.has_flags(type_flags::ANY)
    }

    pub fn is_union(self) -> bool {
        self.has_flags(type_flags::UNION)
    }

    pub fn is_intersection(self) -> bool {
        self.has_flags(type_flags::INTERSECTION)
    }

    pub fn is_union_or_intersection(self) -> bool {
        self.has_flags(type_flags::UNION_OR_INTERSECTION)
    }

    pub fn is_type_parameter(self) -> bool {
        self.has_flags(type_flags::TYPE_PARAMETER)
    }

    pub fn is_string_literal(self) -> bool {
        self.has_flags(type_flags::STRING_LITERAL)
    }

    pub fn is_number_literal(self) -> bool {
        self.has_flags(type_flags::NUMBER_LITERAL)
    }

    /// Of a text or a number.
    pub fn is_literal(self) -> bool {
        self.has_flags(
            type_flags::STRING_LITERAL | type_flags::NUMBER_LITERAL | type_flags::BIG_INT_LITERAL,
        )
    }

    pub fn is_class(self) -> bool {
        self.has_object_flags(object_flags::CLASS)
    }

    pub fn is_class_or_interface(self) -> bool {
        self.has_object_flags(object_flags::CLASS | object_flags::INTERFACE)
    }

    /// Such as `Array<string>`.
    pub fn is_reference(self) -> bool {
        self.has_flags(type_flags::OBJECT) && self.has_object_flags(object_flags::REFERENCE)
    }

    pub fn is_tuple(self) -> bool {
        self.0.is_tuple
    }

    /// Of each part of a tuple. See `element_flags`.
    pub fn element_flags(self) -> &'a [u32] {
        &self.target().unwrap_or(self).0.element_flags
    }

    pub fn value(self) -> Option<&'a Literal> {
        self.0.value.as_ref()
    }

    /// The value of a literal type for a text.
    pub fn text_value(self) -> Option<&'a str> {
        match self.value()? {
            Literal::Text(text) => Some(text),
            _ => None,
        }
    }

    pub(crate) fn raw(self) -> Option<P<RawType>> {
        match self.0.origin {
            TypeOrigin::Sent { .. } => None,
            TypeOrigin::Direct(raw) => Some(raw),
        }
    }

    /// A type that tsrs finds with this one, or `None` if it is not asked directly.
    fn direct(self, find: impl FnOnce(&mut Checker, P<RawType>) -> P<RawType>) -> Option<Type<'a>> {
        let raw = self.raw()?;
        Some(self.program().direct_type(|checker| find(checker, raw)))
    }

    /// The same for questions that can have no answer.
    fn direct_or_none(
        self,
        find: impl FnOnce(&mut Checker, P<RawType>) -> Option<P<RawType>>,
    ) -> Option<Option<Type<'a>>> {
        let raw = self.raw()?;
        Some(
            self.program()
                .direct_type_or_none(|checker| find(checker, raw)),
        )
    }

    fn direct_list(
        self,
        find: impl FnOnce(&mut Checker, P<RawType>) -> &'static [P<RawType>],
    ) -> Option<Vec<Type<'a>>> {
        let raw = self.raw()?;
        Some(self.program().direct_types(|checker| find(checker, raw)))
    }

    fn field(self) -> String {
        format!(r#","type":{}"#, self.0.id)
    }

    fn object(self) -> String {
        format!(r#","objectId":{}"#, self.0.id)
    }

    fn ask<Answer: DeserializeOwned>(self, method: &str) -> Answer {
        parse(method, &self.program().ask(method, &self.field()))
    }

    pub fn symbol(self) -> Option<Symbol<'a>> {
        let program = self.program();
        *self.0.symbol.get_or_init(|| {
            let id = match &self.0.origin {
                TypeOrigin::Sent { symbol, .. } => *symbol,
                TypeOrigin::Direct(raw) => {
                    return program.direct_symbol_or_none(|_| raw.symbol());
                }
            };
            find(
                id,
                |id| program.symbols.known(id),
                || program.ask_symbol("getSymbolOfType", &self.object()),
            )
        })
    }

    /// The name of a type alias, such as `Names` for `type Names = string[]`.
    pub fn alias_symbol(self) -> Option<Symbol<'a>> {
        let program = self.program();
        *self.0.alias_symbol.get_or_init(|| {
            let id = match &self.0.origin {
                TypeOrigin::Sent { alias_symbol, .. } => *alias_symbol,
                TypeOrigin::Direct(raw) => {
                    return program.direct_symbol_or_none(|_| raw.alias()?.symbol());
                }
            };
            find(
                id,
                |id| program.symbols.known(id),
                || program.ask_symbol("getAliasSymbolOfType", &self.object()),
            )
        })
    }

    pub fn alias_arguments(self) -> &'a [Type<'a>] {
        let program = self.program();
        self.0.alias_arguments.get_or_init(|| match &self.0.origin {
            TypeOrigin::Sent {
                alias_arguments, ..
            } => program.types_with(alias_arguments, "getAliasTypeArgumentsOfType", self.0.id),
            TypeOrigin::Direct(raw) => {
                program.direct_types(|_| raw.alias().map_or(&[], |alias| alias.type_arguments()))
            }
        })
    }

    /// The parts of a union or an intersection.
    pub fn types(self) -> &'a [Type<'a>] {
        check_depth();
        self.0.types.get_or_init(|| {
            if self.is_union_or_intersection() {
                self.direct_list(|_, raw| raw.types())
                    .unwrap_or_else(|| self.program().ask_types("getTypesOfType", &self.object()))
            } else {
                Vec::new()
            }
        })
    }

    /// The parts of a union, or the type itself.
    pub fn members(self) -> Vec<Type<'a>> {
        if self.is_union() {
            self.types().to_vec()
        } else {
            vec![self]
        }
    }

    /// The type that `Array<string>` is made of.
    pub fn target(self) -> Option<Type<'a>> {
        let program = self.program();
        *self.0.target.get_or_init(|| {
            if !(self.is_reference() || self.is_tuple()) {
                return None;
            }
            let id = match &self.0.origin {
                TypeOrigin::Sent { target, .. } => *target,
                TypeOrigin::Direct(raw) => {
                    return program.direct_type_or_none(|_| raw.target());
                }
            };
            find(
                id,
                |id| program.types.known(id),
                || program.ask_type("getTargetOfType", &self.object()),
            )
        })
    }

    pub fn arguments(self) -> &'a [Type<'a>] {
        check_depth();
        self.0.arguments.get_or_init(|| {
            if self.is_reference() || self.is_tuple() {
                self.direct_list(Checker::get_type_arguments_exported)
                    .unwrap_or_else(|| self.program().ask_types("getTypeArguments", &self.field()))
            } else {
                Vec::new()
            }
        })
    }

    /// What a class or an interface extends.
    pub fn base_types(self) -> &'a [Type<'a>] {
        self.0.base_types.get_or_init(|| {
            if self.is_class_or_interface() {
                self.direct_list(Checker::get_base_types_exported)
                    .unwrap_or_else(|| self.program().ask_types("getBaseTypes", &self.field()))
            } else {
                Vec::new()
            }
        })
    }

    pub fn signatures(self, kind: SignatureKind) -> &'a [Signature<'a>] {
        let known = if kind == SignatureKind::Call {
            &self.0.call_signatures
        } else {
            &self.0.construct_signatures
        };
        known.get_or_init(|| {
            if let Some(raw) = self.raw() {
                let kind = match kind {
                    SignatureKind::Call => RawKind::Call,
                    SignatureKind::Construct => RawKind::Construct,
                };
                let direct = self.program().direct();
                let found =
                    direct.with(|checker| checker.get_signatures_of_type_exported(raw, kind));
                let to_signature = |&each: &P<RawSignature>| self.program().direct_signature(each);
                return found.iter().map(to_signature).collect();
            }
            let answer = self.program().ask(
                "getSignaturesOfType",
                &format!(r#"{},"kind":{}"#, self.field(), kind as u8),
            );
            self.program().read_signatures(&answer)
        })
    }

    pub fn call_signatures(self) -> &'a [Signature<'a>] {
        self.signatures(SignatureKind::Call)
    }

    pub fn construct_signatures(self) -> &'a [Signature<'a>] {
        self.signatures(SignatureKind::Construct)
    }

    pub(crate) fn know_call_signatures(self, found: Vec<Signature<'a>>) {
        let _ = self.0.call_signatures.set(found);
    }

    pub fn properties(self) -> &'a [Symbol<'a>] {
        self.0.properties.get_or_init(|| {
            if let Some(raw) = self.raw() {
                return self
                    .program()
                    .direct_symbols(|checker| checker.get_properties_of_type_exported(raw));
            }
            self.program()
                .ask_symbols("getPropertiesOfType", &self.field())
        })
    }

    pub(crate) fn are_properties_known(self) -> bool {
        self.0.properties.get().is_some()
    }

    pub(crate) fn know_properties(self, found: Vec<Symbol<'a>>) {
        let _ = self.0.properties.set(found);
    }

    pub fn property(self, name: &str) -> Option<Symbol<'a>> {
        let program = self.program();
        program.properties.get((self, name.to_owned()), || {
            if let Some(raw) = self.raw() {
                let name = encode_js_string(name);
                return program.direct_symbol_or_none(|checker| {
                    checker.get_property_of_type_exported(raw, &name)
                });
            }
            program.ask_symbol(
                "getPropertyOfType",
                &format!(r#"{},"name":{}"#, self.field(), quote(name)),
            )
        })
    }

    pub fn index_infos(self) -> &'a [IndexInfo<'a>] {
        self.0.index_infos.get_or_init(|| {
            let (program, method) = (self.program(), "getIndexInfosOfType");
            if let Some(raw) = self.raw() {
                return program.direct_index_infos(raw);
            }
            let answer = program.ask(method, &self.field());
            let found = parse::<Option<Vec<IndexInfoResponse<'_>>>>(method, &answer)
                .into_iter()
                .flatten();
            found
                .map(
                    |IndexInfoResponse {
                         key_type,
                         value_type,
                         is_readonly,
                         declaration,
                     }| IndexInfo {
                        key: program.r#type(key_type),
                        value: program.r#type(value_type),
                        is_readonly,
                        declaration: declaration.and_then(|handle| program.resolve(&handle)),
                    },
                )
                .collect()
        })
    }

    /// The type of what is under any text, such as `box[name]`.
    pub fn string_index_type(self) -> Option<Type<'a>> {
        self.index_infos()
            .iter()
            .find(|info| info.key.has_flags(type_flags::STRING))
            .map(|info| info.value)
    }

    /// The type of what is under any number, such as `list[index]`. A text is fine for that too.
    pub fn number_index_type(self) -> Option<Type<'a>> {
        self.index_infos()
            .iter()
            .find(|info| info.key.has_flags(type_flags::NUMBER))
            .map(|info| info.value)
    }

    /// With the methods that a text or a number has.
    pub fn apparent(self) -> Type<'a> {
        // An object is what it seems, and so is a union.
        if self.is_union()
            || self.has_flags(type_flags::OBJECT) && !self.has_object_flags(object_flags::MAPPED)
        {
            return self;
        }
        *self.0.apparent.get_or_init(|| {
            self.direct(Checker::get_apparent_type_exported)
                .unwrap_or_else(|| {
                    self.program()
                        .ask_some_type("getApparentType", &self.object())
                })
        })
    }

    /// What `await` gives.
    pub fn awaited(self) -> Option<Type<'a>> {
        *self.0.awaited.get_or_init(|| {
            self.direct_or_none(Checker::get_awaited_type_exported)
                .unwrap_or_else(|| self.program().ask_type("getAwaitedType", &self.field()))
        })
    }

    /// Without `null` and `undefined`.
    pub fn non_nullable(self) -> Type<'a> {
        *self.0.non_nullable.get_or_init(|| {
            self.direct(Checker::get_non_nullable_type)
                .unwrap_or_else(|| {
                    self.program()
                        .ask_some_type("getNonNullableType", &self.object())
                })
        })
    }

    /// What a type parameter has to extend. TypeScript gives some types, such as that of
    /// `crypto.randomUUID()`, themselves: then there is none, because following it would never end.
    pub fn constraint(self) -> Option<Type<'a>> {
        *self.0.constraint.get_or_init(|| {
            self.direct_or_none(Checker::get_base_constraint_of_type_exported)
                .unwrap_or_else(|| {
                    self.program()
                        .ask_type("getBaseConstraintOfType", &self.field())
                })
                .filter(|&constraint| constraint != self)
        })
    }

    /// What is written after `extends` in a type parameter, such as `keyof T`.
    pub fn own_constraint(self) -> Option<Type<'a>> {
        *self.0.own_constraint.get_or_init(|| {
            if !self.is_type_parameter() {
                return None;
            }
            self.direct_or_none(Checker::get_constraint_of_type_parameter_exported)
                .unwrap_or_else(|| {
                    self.program()
                        .ask_type("getConstraintOfTypeParameter", &self.object())
                })
        })
    }

    /// `T` and `K` of `T[K]`, if that depends on a type parameter.
    pub fn accessed(self) -> Option<(Type<'a>, Type<'a>)> {
        *self.0.accessed.get_or_init(|| {
            if !self.has_flags(type_flags::INDEXED_ACCESS) {
                return None;
            }
            if let Some(raw) = self.raw() {
                let access = raw.as_indexed_access_type();
                let part = |part: Option<P<RawType>>| self.program().direct_type_or_none(|_| part);
                return Some((part(access.object_type())?, part(access.index_type())?));
            }
            let ask = |method| self.program().ask_some_type(method, &self.object());
            Some((ask("getObjectTypeOfType"), ask("getIndexTypeOfType")))
        })
    }

    /// `Value` of `{ [Key in Keys]: Value }`.
    pub fn template(self) -> Option<Type<'a>> {
        *self.0.template.get_or_init(|| {
            if !self.has_flags(type_flags::OBJECT) || !self.has_object_flags(object_flags::MAPPED) {
                return None;
            }
            let find = |checker: &mut Checker, raw: P<RawType>| {
                // It is only there once something has asked for it.
                MappedType::resolve_components(checker, raw);
                raw.as_mapped_type().template_type()
            };
            self.direct_or_none(find).unwrap_or_else(|| {
                self.program()
                    .ask_type("getTemplateTypeOfMappedType", &self.object())
            })
        })
    }

    /// `T` of `T extends string ? A : B`.
    pub fn checked(self) -> Option<Type<'a>> {
        *self.0.checked.get_or_init(|| {
            if !self.has_flags(type_flags::CONDITIONAL) {
                return None;
            }
            self.direct_or_none(|_, raw| raw.as_conditional_type().check_type())
                .unwrap_or_else(|| {
                    self.program()
                        .ask_type("getCheckTypeOfType", &self.object())
                })
        })
    }

    /// `string` for `"text"`, and the type itself if it is of no literal.
    pub fn base_of_literal(self) -> Type<'a> {
        *self.0.base_of_literal.get_or_init(|| {
            self.direct(Checker::get_base_type_of_literal_type_exported)
                .unwrap_or_else(|| {
                    self.program()
                        .ask_some_type("getBaseTypeOfLiteralType", &self.field())
                })
        })
    }

    pub fn is_array(self) -> bool {
        *self.0.is_array.get_or_init(|| match self.raw() {
            Some(raw) => {
                let direct = self.program().direct();
                direct.with(|checker| checker.is_array_type_exported(raw))
            }
            None => self.ask("isArrayType"),
        })
    }

    pub(crate) fn know_is_array(self, answer: bool) {
        let _ = self.0.is_array.set(answer);
    }

    pub fn is_array_like(self) -> bool {
        *self.0.is_array_like.get_or_init(|| match self.raw() {
            Some(raw) => {
                let direct = self.program().direct();
                direct.with(|checker| checker.is_array_like_type_exported(raw))
            }
            None => self.ask("isArrayLikeType"),
        })
    }

    /// The type as TypeScript shows it in an error.
    pub fn text(self) -> &'a str {
        self.0.text.get_or_init(|| match self.raw() {
            Some(raw) => self
                .program()
                .direct()
                .with(|checker| text_of(checker, raw)),
            None => self.ask("typeToString"),
        })
    }

    /// Of the type of one symbol, such as `Symbol.iterator`: the name of properties with it.
    pub fn property_key(self) -> Option<&'a str> {
        let find = || {
            let symbol = self
                .symbol()
                .filter(|_| self.has_flags(type_flags::UNIQUE_ES_SYMBOL))?;
            Some(format!("__@{}@{}", symbol.escaped_name(), symbol.number()))
        };
        self.0.key.get_or_init(find).as_deref()
    }
}

enum SignatureOrigin {
    /// What a TypeScript in another process has named.
    Sent {
        id: u32,
        declaration: Option<Box<str>>,
        type_parameters: Box<[u32]>,
        parameters: Box<[SymbolId]>,
    },
    /// In the memory of tsrs.
    Direct(P<RawSignature>),
}

pub(crate) struct SignatureData<'a> {
    program: &'a Program<'a>,
    origin: SignatureOrigin,

    found_declaration: OnceCell<Option<Node<'a>>>,
    type_parameters: OnceCell<Vec<Type<'a>>>,
    parameters: OnceCell<Vec<Symbol<'a>>>,
    return_type: OnceCell<Type<'a>>,
}

impl<'a> SignatureData<'a> {
    pub fn new(program: &'a Program<'a>, response: SignatureResponse<'_>) -> Self {
        let parameters = response.parameters.unwrap_or_default();
        let origin = SignatureOrigin::Sent {
            id: response.id,
            declaration: response.declaration.map(Into::into),
            type_parameters: response.type_parameters.unwrap_or_default().into(),
            parameters: parameters.iter().map(|link| link.id()).collect(),
        };
        Self::with(program, origin)
    }

    pub fn direct(program: &'a Program<'a>, raw: P<RawSignature>) -> Self {
        Self::with(program, SignatureOrigin::Direct(raw))
    }

    fn with(program: &'a Program<'a>, origin: SignatureOrigin) -> Self {
        Self {
            program,
            origin,
            found_declaration: OnceCell::new(),
            type_parameters: OnceCell::new(),
            parameters: OnceCell::new(),
            return_type: OnceCell::new(),
        }
    }
}

/// One way to call a function.
#[derive(Clone, Copy)]
pub struct Signature<'a>(&'a SignatureData<'a>);

impl PartialEq for Signature<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for Signature<'_> {}

impl Hash for Signature<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(std::ptr::from_ref(self.0) as usize);
    }
}

impl fmt::Debug for Signature<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "signature of {:?}", self.declaration())
    }
}

impl<'a> Signature<'a> {
    pub(crate) fn new(data: &'a SignatureData<'a>) -> Self {
        Self(data)
    }

    pub fn declaration(self) -> Option<Node<'a>> {
        let program = self.0.program;
        *self
            .0
            .found_declaration
            .get_or_init(|| match &self.0.origin {
                SignatureOrigin::Sent { declaration, .. } => {
                    program.resolve(declaration.as_deref()?)
                }
                SignatureOrigin::Direct(raw) => {
                    program.place_of(program.direct().with(|_| raw.declaration())?)
                }
            })
    }

    pub fn type_parameters(self) -> &'a [Type<'a>] {
        let program = self.0.program;
        self.0.type_parameters.get_or_init(|| match &self.0.origin {
            SignatureOrigin::Sent {
                type_parameters,
                id,
                ..
            } => program.types_with(type_parameters, "getTypeParametersOfSignature", *id),
            SignatureOrigin::Direct(raw) => program.direct_types(|_| raw.type_parameters()),
        })
    }

    pub fn parameters(self) -> &'a [Symbol<'a>] {
        let program = self.0.program;
        self.0.parameters.get_or_init(|| {
            let (parameters, id) = match &self.0.origin {
                SignatureOrigin::Sent { parameters, id, .. } => (parameters, id),
                SignatureOrigin::Direct(raw) => {
                    return program.direct_symbols(|_| raw.parameters());
                }
            };
            let known: Option<Vec<Symbol<'a>>> = parameters
                .iter()
                .map(|id| program.symbols.known(id))
                .collect();
            known.unwrap_or_else(|| {
                program.ask_symbols("getParametersOfSignature", &format!(r#","objectId":{id}"#))
            })
        })
    }

    pub fn return_type(self) -> Type<'a> {
        let program = self.0.program;
        *self.0.return_type.get_or_init(|| match &self.0.origin {
            SignatureOrigin::Sent { id, .. } => {
                program.ask_some_type("getReturnTypeOfSignature", &format!(r#","objectId":{id}"#))
            }
            SignatureOrigin::Direct(raw) => {
                program.direct_type(|checker| checker.get_return_type_of_signature_exported(*raw))
            }
        })
    }
}

impl<'a> Program<'a> {
    fn direct_index_infos(&'a self, raw: P<RawType>) -> Vec<IndexInfo<'a>> {
        let infos = self.direct().with(|checker| {
            let infos = checker.get_index_infos_of_type_exported(raw).iter();
            infos
                .map(|info| {
                    let types = (info.key_type(), info.value_type());
                    (types, info.is_readonly(), info.declaration())
                })
                .collect::<Vec<_>>()
        });
        infos
            .into_iter()
            .map(|((key, value), is_readonly, declaration)| IndexInfo {
                key: self.direct_type(|_| key),
                value: self.direct_type(|_| value),
                is_readonly,
                declaration: declaration.and_then(|found| self.place_of(found)),
            })
            .collect()
    }

    /// The types with these numbers, or what TypeScript answers if some are not known yet.
    fn types_with(&'a self, ids: &[u32], method: &str, object: u32) -> Vec<Type<'a>> {
        let known: Option<Vec<Type<'a>>> = ids.iter().map(|id| self.types.known(id)).collect();
        known.unwrap_or_else(|| self.ask_types(method, &format!(r#","objectId":{object}"#)))
    }

    pub(crate) fn read_signatures(&'a self, answer: &[u8]) -> Vec<Signature<'a>> {
        parse::<Option<Vec<SignatureResponse<'_>>>>("getSignaturesOfType", answer)
            .into_iter()
            .flatten()
            .map(|found| self.signature(found))
            .collect()
    }
}
