//! Questions about types that several rules ask.

use pure_typescript::{
    Literal, Memory, Node, Program, Signature, Symbol, SyntaxKind as K, Type, object_flags,
    symbol_flags, type_flags,
};
use rustc_hash::FxHashSet;

use crate::syntax::{inside, is_access};

/// `any` and `unknown`: nothing is known about the value.
pub const ANYTHING: u32 = type_flags::ANY | type_flags::UNKNOWN;

/// How many types to follow into each other. Some never end, as in `type Lists<T> = T | Lists<T[]>[]`,
/// where each is another type than the ones before.
pub const MOST_INSIDE: usize = 8;

/// The parts of an intersection, or the type itself.
pub fn intersected(r#type: Type<'_>) -> Vec<Type<'_>> {
    if r#type.is_intersection() {
        r#type.types().to_vec()
    } else {
        vec![r#type]
    }
}

/// The parts of all intersections in a union.
pub fn all_parts(r#type: Type<'_>) -> impl Iterator<Item = Type<'_>> {
    r#type.members().into_iter().flat_map(intersected)
}

/// Whether some part of a union has one of the flags.
pub fn any_has(r#type: Type<'_>, flags: u32) -> bool {
    r#type.has_flags(flags)
        || r#type.is_union() && r#type.types().iter().any(|part| part.has_flags(flags))
}

/// The same, also for the parts of an intersection.
pub fn any_part_has(r#type: Type<'_>, flags: u32) -> bool {
    all_parts(r#type).any(|part| part.has_flags(flags))
}

/// Whether one of the parts of unions and intersections is meant.
pub fn some_part<'a>(r#type: Type<'a>, is_meant: &impl Fn(Type<'a>) -> bool) -> bool {
    if r#type.is_union_or_intersection() {
        r#type.types().iter().any(|&part| some_part(part, is_meant))
    } else {
        is_meant(r#type)
    }
}

fn may_have_constraint(r#type: Type<'_>) -> bool {
    r#type.has_flags(type_flags::INSTANTIABLE)
        || r#type.is_union_or_intersection()
            && r#type.types().iter().any(|&part| may_have_constraint(part))
}

/// What a type at least is, for one that depends on a type parameter.
pub fn constrained(r#type: Type<'_>) -> Type<'_> {
    if may_have_constraint(r#type) {
        r#type.constraint().unwrap_or(r#type)
    } else {
        r#type
    }
}

/// `true`, or a text or number that counts as true.
fn is_truthy_literal(r#type: Type<'_>) -> bool {
    r#type.value().is_some_and(|value| !is_falsy_value(value))
}

fn is_falsy_value(value: &Literal) -> bool {
    match value {
        Literal::Text(text) => text.is_empty(),
        Literal::Number(number) => *number == 0.0 || number.is_nan(),
        Literal::Boolean(value) => !value,
        Literal::BigInt(digits) => digits.trim_start_matches('-') == "0",
    }
}

pub fn is_possibly_falsy(r#type: Type<'_>) -> bool {
    all_parts(r#type)
        .any(|part| !is_truthy_literal(part) && part.has_flags(type_flags::POSSIBLY_FALSY))
}

pub fn is_possibly_truthy(r#type: Type<'_>) -> bool {
    let is_falsy = |part: Type<'_>| {
        part.has_flags(type_flags::UNDEFINED | type_flags::NULL | type_flags::VOID)
            || part.value().is_some_and(is_falsy_value)
    };
    r#type
        .members()
        .into_iter()
        .any(|part| intersected(part).into_iter().all(|each| !is_falsy(each)))
}

/// Whether every value of the type has one of the flags.
fn is_always(r#type: Type<'_>, flags: u32) -> bool {
    r#type.members().into_iter().all(|part| {
        intersected(part)
            .into_iter()
            .any(|each| each.has_flags(flags))
    })
}

pub fn is_number_like(r#type: Type<'_>) -> bool {
    is_always(r#type, type_flags::NUMBER_LIKE)
}

pub fn is_string_like(r#type: Type<'_>) -> bool {
    is_always(r#type, type_flags::STRING_LIKE)
}

/// Whether a value is certainly a text, so that `+` makes a text of the other side.
pub fn is_text(r#type: Type<'_>) -> bool {
    if r#type.has_flags(type_flags::STRING_LIKE) {
        return true;
    }
    if r#type.is_type_parameter() {
        return r#type.constraint().is_some_and(is_text);
    }
    if r#type.is_union() {
        return r#type.types().iter().copied().all(is_text);
    }
    r#type.is_intersection() && r#type.types().iter().copied().any(is_text)
}

/// Whether a function has a parameter such as `...rest`.
pub fn is_rest(parameter: Symbol<'_>) -> bool {
    parameter.declarations().first().is_some_and(|declaration| {
        declaration.is(K::Parameter) && declaration.dot_dot_dot_token().is_some()
    })
}

/// The parameters that are left for the next arguments.
pub struct Parameters<'a> {
    types: Vec<Type<'a>>,
    rest: Rest<'a>,
    next: usize,
    pub are_places_known: bool,
}

enum Rest<'a> {
    None,
    Each(Type<'a>),
    Tuple(&'a [Type<'a>]),
}

impl<'a> Parameters<'a> {
    pub fn new(signature: Signature<'a>) -> Self {
        let mut types = Vec::new();
        let mut rest = Rest::None;
        for &parameter in signature.parameters() {
            let r#type = parameter.r#type();
            if is_rest(parameter) {
                let list = constrained(r#type);
                rest = if list.is_tuple() {
                    Rest::Tuple(list.arguments())
                } else {
                    Rest::Each(list.number_index_type().unwrap_or(list))
                };
                break;
            }
            types.push(r#type);
        }
        Self {
            types,
            rest,
            next: 0,
            are_places_known: true,
        }
    }

    pub fn next(&mut self) -> Option<Type<'a>> {
        let position = self.next;
        self.next += 1;
        if let Some(&found) = self.types.get(position).filter(|_| self.are_places_known) {
            return Some(found);
        }
        match self.rest {
            Rest::None => None,
            Rest::Each(each) => Some(each),
            Rest::Tuple(parts) => position
                .checked_sub(self.types.len())
                .filter(|_| self.are_places_known)
                .and_then(|place| parts.get(place))
                .or(parts.last())
                .copied(),
        }
    }
}

/// The type of `value[Symbol.name]`.
pub fn well_known_property<'a>(r#type: Type<'a>, name: &str) -> Option<Symbol<'a>> {
    let is_meant = |symbol: &Symbol<'a>| {
        symbol
            .escaped_name()
            .strip_prefix("__@")
            .and_then(|rest| rest.strip_prefix(name))
            .is_some_and(|rest| rest.starts_with('@'))
    };
    r#type.properties().iter().copied().find(is_meant)
}

/// The names that a literal type or a union of them stands for.
pub fn literal_names(r#type: Type<'_>) -> Option<Vec<String>> {
    r#type
        .members()
        .into_iter()
        .map(|part| match part.value()? {
            Literal::Text(text) => Some(text.clone()),
            Literal::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .collect()
}

/// The class or interface that `Box<string>` is made of, or the type itself.
fn target_of(r#type: Type<'_>) -> Type<'_> {
    if r#type.is_reference() {
        r#type.target().unwrap_or(r#type)
    } else {
        r#type
    }
}

/// The class that a value was made of.
pub fn class_of(r#type: Type<'_>) -> Option<Type<'_>> {
    Some(target_of(r#type)).filter(|target| {
        r#type.has_flags(type_flags::OBJECT) && target.has_object_flags(object_flags::CLASS)
    })
}

/// The type itself or the first one that it extends, directly or not, for which `is_meant` holds.
pub fn itself_or_base<'a>(
    r#type: Type<'a>,
    is_meant: &impl Fn(Type<'a>) -> bool,
) -> Option<Type<'a>> {
    fn find<'a>(
        r#type: Type<'a>,
        is_meant: &impl Fn(Type<'a>) -> bool,
        seen: &mut FxHashSet<Type<'a>>,
    ) -> Option<Type<'a>> {
        if !seen.insert(r#type) {
            return None;
        }
        if is_meant(r#type) {
            return Some(r#type);
        }
        if !r#type.has_flags(type_flags::OBJECT) {
            return None;
        }
        target_of(r#type)
            .base_types()
            .iter()
            .find_map(|&base| find(base, is_meant, seen))
    }
    find(r#type, is_meant, &mut FxHashSet::default())
}

/// The answers that are remembered for all files of a program.
#[derive(Default)]
pub struct Answers<'a> {
    are_thenable: Memory<Type<'a>, bool>,
    are_built_in: Memory<Symbol<'a>, bool>,
    pub have_text: Memory<Type<'a>, HasText>,
}

/// Whether an object as a text says something, or is only `[object Object]`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HasText {
    Always,
    Never,
    Sometimes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Awaitable {
    Always,
    Never,
    Perhaps,
}

#[derive(Clone, Copy)]
pub struct Types<'c, 'a> {
    pub program: &'a Program<'a>,
    pub answers: &'c Answers<'a>,
}

impl<'a> Types<'_, 'a> {
    pub fn at(self, node: Node<'a>) -> Type<'a> {
        self.program.type_at(node)
    }

    /// The type at a place, without type parameters.
    pub fn constrained_at(self, node: Node<'a>) -> Type<'a> {
        constrained(self.at(node))
    }

    /// Whether something is a part of JavaScript or of the browser, and not of the project or a library.
    pub fn is_built_in(self, symbol: Symbol<'a>) -> bool {
        self.answers.are_built_in.get(symbol, || {
            symbol
                .declarations()
                .iter()
                .any(|declaration| self.program.metadata(declaration.file).is_default_library)
        })
    }

    /// Whether a type is one of the built-in ones with these names, or extends one.
    pub fn is_built_in_named(self, r#type: Type<'a>, names: &[&str]) -> bool {
        if r#type.is_intersection() {
            return r#type
                .types()
                .iter()
                .any(|&part| self.is_built_in_named(part, names));
        }
        if r#type.is_union() {
            return r#type
                .types()
                .iter()
                .all(|&part| self.is_built_in_named(part, names));
        }
        if r#type.is_type_parameter() {
            return r#type
                .constraint()
                .is_some_and(|constraint| self.is_built_in_named(constraint, names));
        }
        let Some(symbol) = r#type.symbol() else {
            return false;
        };
        if names.contains(&symbol.name()) && self.is_built_in(symbol) {
            return true;
        }
        symbol.has_flags(symbol_flags::CLASS | symbol_flags::INTERFACE)
            && symbol
                .declared_type()
                .base_types()
                .iter()
                .any(|&base| self.is_built_in_named(base, names))
    }

    fn has_callable_parts(self, r#type: Type<'a>) -> bool {
        r#type
            .apparent()
            .members()
            .into_iter()
            .any(|part| !part.call_signatures().is_empty())
    }

    /// Whether `await` waits for a value of one type that is no union.
    fn is_part_thenable(self, part: Type<'a>) -> bool {
        self.answers.are_thenable.get(part, || {
            if part.has_flags(type_flags::PRIMITIVE) {
                return false;
            }
            let Some(then) = part.property("then") else {
                return false;
            };
            let takes_callback = |parameter: Symbol<'a>| {
                let r#type = parameter.r#type();
                if is_rest(parameter) {
                    r#type
                        .apparent()
                        .number_index_type()
                        .is_some_and(|each| self.has_callable_parts(each))
                } else {
                    self.has_callable_parts(r#type)
                }
            };
            then.r#type()
                .members()
                .into_iter()
                .flat_map(|each| each.call_signatures())
                .filter_map(|signature| signature.parameters().first())
                .any(|&first| takes_callback(first))
        })
    }

    fn thenable_parts(self, r#type: Type<'a>) -> impl Iterator<Item = bool> {
        let apparent = if r#type.has_flags(type_flags::INSTANTIABLE) {
            r#type.apparent()
        } else {
            r#type
        };
        apparent
            .members()
            .into_iter()
            .map(move |part| self.is_part_thenable(part))
    }

    /// Whether a value can be a promise, or anything else with a method `then`.
    pub fn is_thenable(self, r#type: Type<'a>) -> bool {
        self.thenable_parts(r#type).any(|is_thenable| is_thenable)
    }

    pub fn is_always_thenable(self, r#type: Type<'a>) -> bool {
        self.thenable_parts(r#type).all(|is_thenable| is_thenable)
    }

    pub fn is_awaitable(self, r#type: Type<'a>) -> Awaitable {
        let known = if r#type.is_type_parameter() {
            r#type.constraint()
        } else {
            Some(r#type)
        };
        match known {
            Some(known) if !known.has_flags(ANYTHING) => {
                if self.is_thenable(known) {
                    Awaitable::Always
                } else {
                    Awaitable::Never
                }
            }
            _ => Awaitable::Perhaps,
        }
    }

    /// Whether calling a value can give a promise.
    pub fn returns_thenable(self, r#type: Type<'a>) -> bool {
        r#type
            .apparent()
            .members()
            .into_iter()
            .flat_map(|part| part.call_signatures())
            .any(|signature| self.is_thenable(signature.return_type()))
    }

    /// The name of the property that is read, also if it is a constant.
    pub fn accessed_name(self, access: Node<'a>) -> Option<String> {
        if access.is(K::PropertyAccessExpression) {
            return access.name().map(|name| name.text().to_owned());
        }
        if !access.is(K::ElementAccessExpression) {
            return None;
        }
        let r#type = self.at(inside(access.argument_expression()));
        let mut names = (!r#type.is_union()).then(|| literal_names(r#type))??;
        names.pop()
    }

    /// The object and the name of the method, for a call such as `object.name()`.
    pub fn called_method(self, call: Node<'a>) -> Option<(Node<'a>, String)> {
        if !call.is(K::CallExpression) {
            return None;
        }
        let callee = inside(call.expression());
        if !is_access(callee) {
            return None;
        }
        Some((inside(callee.expression()), self.accessed_name(callee)?))
    }

    /// Whether a name is declared in the same file, so that it is not a global one.
    pub fn is_declared_here(self, name: Node<'a>) -> bool {
        self.program.symbol_at(name).is_some_and(|symbol| {
            symbol
                .declarations()
                .iter()
                .any(|declaration| std::ptr::eq(declaration.file, name.file))
        })
    }

    /// Whether this calls a method such as `find` of an array, which uses the result of a function as a condition.
    pub fn is_search_in_array(self, call: Node<'a>) -> bool {
        const NAMES: [&str; 7] = [
            "every",
            "filter",
            "find",
            "findIndex",
            "findLast",
            "findLastIndex",
            "some",
        ];
        self.called_method(call).is_some_and(|(object, name)| {
            NAMES.contains(&name.as_str())
                && all_parts(self.constrained_at(object))
                    .any(|part| part.is_tuple() || part.is_array())
        })
    }
}
