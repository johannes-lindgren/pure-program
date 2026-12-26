//! Which kinds of values a type has, as `typeof` tells them apart.

use pure_typescript::{Literal, Node, Symbol, SyntaxKind as K, Type, type_flags as flags};

use crate::syntax::is_class_like;

/// A set of kinds, with one bit for each.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Kinds(u16);

const NAMES: [&str; 9] = [
    "undefined",
    "null",
    "a string",
    "a number",
    "a boolean",
    "a bigint",
    "a symbol",
    "a function",
    "an object",
];

impl Kinds {
    pub const UNDEFINED: Self = Self(1);
    pub const NULL: Self = Self(1 << 1);
    pub const STRING: Self = Self(1 << 2);
    pub const NUMBER: Self = Self(1 << 3);
    pub const BOOLEAN: Self = Self(1 << 4);
    pub const BIG_INT: Self = Self(1 << 5);
    pub const SYMBOL: Self = Self(1 << 6);
    pub const FUNCTION: Self = Self(1 << 7);
    pub const OBJECT: Self = Self(1 << 8);
    pub const EMPTY: Self = Self(3);
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self((1 << 9) - 1);
    pub const NOT_EMPTY: Self = Self(Self::ALL.0 & !3);
    const PRIMITIVE: Self = Self(0b111_1100);

    pub fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    pub fn is_within(self, other: Self) -> bool {
        self.0 & !other.0 == 0
    }

    /// Such as `a string or undefined`.
    pub fn text(self) -> String {
        let names = NAMES.iter().enumerate();
        let found: Vec<_> = names
            .filter(|(bit, _)| self.0 & (1 << bit) != 0)
            .map(|(_, name)| *name)
            .collect();
        match found.split_last() {
            None => "nothing".to_owned(),
            Some((last, [])) => (*last).to_owned(),
            Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        }
    }
}

fn of_primitive(r#type: Type) -> Option<Kinds> {
    let kinds = [
        (flags::UNDEFINED, Kinds::UNDEFINED),
        (flags::NULL, Kinds::NULL),
        (flags::STRING_LIKE, Kinds::STRING),
        (flags::NUMBER_LIKE, Kinds::NUMBER),
        (flags::BOOLEAN_LIKE, Kinds::BOOLEAN),
        (flags::BIG_INT_LIKE, Kinds::BIG_INT),
        (flags::ES_SYMBOL_LIKE, Kinds::SYMBOL),
    ];
    let mut kinds = kinds.into_iter();
    kinds
        .find(|(flag, _)| r#type.has_flags(*flag))
        .map(|(_, kind)| kind)
}

pub fn is_callable(r#type: Type) -> bool {
    !r#type.call_signatures().is_empty() || !r#type.construct_signatures().is_empty()
}

fn name_of(r#type: Type<'_>) -> &str {
    r#type.symbol().map_or("", |symbol| symbol.name())
}

/// Whether `new` can give another value than an instance, because the constructor of the class or of its base returns one.
fn is_replaced(r#type: Type, depth: usize) -> bool {
    const MOST: usize = 10;
    let declarations = r#type.symbol().map_or(&[][..], Symbol::declarations);
    let mut classes = declarations.iter().filter(|class| is_class_like(**class));
    classes.any(|class| {
        let members = class.members().iter();
        let mut bodies = members
            .filter(|member| member.is(K::Constructor))
            .filter_map(Node::body);
        bodies.any(|body| {
            body.walk(|node| !node.kind().is_function_like())
                .any(|node| node.is(K::ReturnStatement) && node.try_expression().is_some())
        })
    }) || depth < MOST && r#type.is_class() && {
        let bases = r#type.base_types();
        let has_base = declarations
            .iter()
            .any(|class| is_class_like(*class) && !class.heritage_clauses().is_empty());
        // Without a type, the base is a function that can return anything.
        has_base && bases.is_empty() || bases.iter().any(|&base| is_replaced(base, depth + 1))
    }
}

/// Whether a type is that of a component of React or Vue. Those are objects, but declared as functions or classes, so that
/// TypeScript knows their properties in JSX and templates.
fn is_component(r#type: Type) -> bool {
    let of_vue = r#type.construct_signatures().first();
    r#type.property("$$typeof").is_some()
        || of_vue.is_some_and(|new| new.return_type().property("$props").is_some())
}

/// What an expression in the code gives. Anything that is not clear counts as all kinds.
pub fn of_code(r#type: Type) -> Kinds {
    if r#type.is_union() {
        let kinds = r#type.types().iter().map(|&part| of_code(part));
        return kinds.fold(Kinds::NONE, Kinds::or);
    }
    if r#type.has_flags(flags::VOID) {
        return Kinds::UNDEFINED;
    }
    if let Some(kinds) = of_primitive(r#type) {
        return kinds;
    }
    if !r#type.has_flags(flags::OBJECT) || matches!(name_of(r#type), "Object" | "String" | "Number")
    {
        return Kinds::ALL;
    }
    if is_callable(r#type) || name_of(r#type) == "Function" {
        return Kinds::FUNCTION;
    }
    if r#type.property("$$typeof").is_some() || is_replaced(r#type, 0) {
        return Kinds::ALL;
    }
    Kinds::OBJECT
}

/// What fits a declared type.
pub fn of_declared(r#type: Type) -> Kinds {
    if r#type.is_union() {
        let kinds = r#type.types().iter().map(|&part| of_declared(part));
        return kinds.fold(Kinds::NONE, Kinds::or);
    }
    if r#type.is_intersection() {
        let kinds = r#type.types().iter();
        return kinds.fold(Kinds::ALL, |all, &part| {
            // `string & { brand: ... }` stands for a string.
            let is_brand = part.has_flags(flags::OBJECT) && !is_callable(part);
            all.and(if is_brand {
                Kinds::NOT_EMPTY
            } else {
                of_declared(part)
            })
        });
    }
    if let Some(kinds) = of_primitive(r#type) {
        return kinds;
    }
    if r#type.has_flags(flags::NON_PRIMITIVE) {
        return Kinds::OBJECT.or(Kinds::FUNCTION);
    }
    // For `void`, any value does.
    if !r#type.has_flags(flags::OBJECT) {
        return Kinds::ALL;
    }
    if is_component(r#type) {
        return Kinds::ALL;
    }
    // The types of Angular say that `new` works on an event emitter itself.
    let is_only_new = r#type.call_signatures().is_empty()
        && r#type
            .properties()
            .iter()
            .any(|each| each.name() != "prototype");
    if is_callable(r#type) && !is_only_new || name_of(r#type) == "Function" {
        return Kinds::FUNCTION;
    }
    if r#type.properties().is_empty() && r#type.index_infos().is_empty() {
        return Kinds::NOT_EMPTY;
    }
    let mut kinds = Kinds::OBJECT.or(Kinds::FUNCTION);
    // A string fits `{ length: number }`.
    let is_of_primitive = r#type.properties().iter().all(|property| {
        matches!(
            property.name(),
            "length" | "toString" | "valueOf" | "toLocaleString" | "charAt" | "indexOf"
        )
    });
    if is_of_primitive {
        kinds = kinds.or(Kinds::PRIMITIVE);
    }
    kinds
}

/// The values of a type that has only certain ones, such as `"a" | "b"`.
pub fn values_of(r#type: Type<'_>) -> Option<Vec<&Literal>> {
    let members = r#type.members();
    members.into_iter().map(Type::value).collect()
}

pub fn text_of(value: &Literal) -> String {
    match value {
        Literal::Text(text) => format!("\"{text}\""),
        Literal::Number(number) => number.to_string(),
        Literal::Boolean(value) => value.to_string(),
        Literal::BigInt(digits) => format!("{digits}n"),
    }
}
