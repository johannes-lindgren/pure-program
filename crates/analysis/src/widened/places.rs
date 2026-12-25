//! Places inside of a value, and what types say about them.

use pure_typescript::{
    Node, Symbol, SyntaxKind as K, Type, modifier_flags, symbol_flags, type_flags,
};

use crate::context::Context;

/// A step from a value to something inside of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step<'a> {
    Name(&'a str),
    /// Any item of a list.
    Item,
    /// The item with this number, such as `[0]`. In a tuple, each has a type of its own.
    ItemAt(&'a str),
    /// The keys of a `Map` or items of a `Set` for 0, and the values of a `Map` for 1.
    Argument(usize),
    /// A property of which the name is not known.
    Any,
}

impl<'a> Step<'a> {
    pub fn matches(self, other: Self) -> bool {
        let is_any = |one, other| match one {
            Self::Any => true,
            Self::Item => matches!(other, Self::ItemAt(_)),
            _ => false,
        };
        self == other || is_any(self, other) || is_any(other, self)
    }

    pub fn is_item(self) -> bool {
        matches!(self, Self::Item | Self::ItemAt(_))
    }

    /// Whether it leads to what a list, `Map` or `Set` holds.
    pub fn is_held(self) -> bool {
        self.is_item() || matches!(self, Self::Argument(_))
    }

    /// `[0]` and `["name"]`
    fn of_key(context: Context<'a>, key: Node<'a>) -> Self {
        let name = context.constant_name(key);
        if context.is_index(key) {
            return name.map_or(Self::Item, Self::ItemAt);
        }
        // A symbol has a type of its own.
        let symbol = || context.type_at(key).property_key();
        name.or_else(symbol).map_or(Self::Any, Self::Name)
    }

    /// The step of `object.name` or `object[key]`.
    pub fn of_access(context: Context<'a>, access: Node<'a>) -> Self {
        if access.is(K::PropertyAccessExpression) {
            access
                .name()
                .map_or(Self::Any, |name| Self::Name(name.text()))
        } else {
            Self::of_key(context, access.argument_expression())
        }
    }

    /// The step of the name of a property that is written in an object or a pattern.
    pub fn of_name(context: Context<'a>, name: Node<'a>) -> Self {
        match name.kind() {
            K::ComputedPropertyName => Self::of_key(context, name.expression()),
            K::NumericLiteral => Self::ItemAt(name.text()),
            K::Identifier | K::PrivateIdentifier | K::StringLiteral => Self::Name(name.text()),
            _ => Self::Any,
        }
    }
}

/// For a message, such as `.pets[…].name`.
pub fn text_of(path: &[Step]) -> String {
    let step = |step: &Step| match step {
        Step::Name(name) if !name.starts_with("__@") => format!(".{name}"),
        _ => "[…]".to_owned(),
    };
    path.iter().map(step).collect()
}

const NOTHING: u32 =
    type_flags::NULL | type_flags::UNDEFINED | type_flags::VOID | type_flags::NEVER;

/// The parts of a union that can have something inside of them. What depends on a type parameter counts as its constraint.
pub fn parts_of<'a>(r#type: Type<'a>) -> Vec<Type<'a>> {
    let known = |each: Type<'a>| {
        if each.has_flags(type_flags::INSTANTIABLE) {
            each.apparent().members()
        } else {
            vec![each]
        }
    };
    let members = r#type.members().into_iter().flat_map(known);
    members.filter(|each| !each.has_flags(NOTHING)).collect()
}

fn is_named(r#type: Type, names: &[&str]) -> bool {
    r#type.is_reference()
        && r#type
            .symbol()
            .is_some_and(|symbol| names.contains(&symbol.name()))
}

pub fn is_map(r#type: Type) -> bool {
    is_named(r#type, &["Map", "ReadonlyMap", "WeakMap"])
}

pub fn is_set(r#type: Type) -> bool {
    is_named(r#type, &["Set", "ReadonlySet", "WeakSet"])
}

pub fn is_list(r#type: Type) -> bool {
    r#type.is_tuple() || r#type.is_array()
}

fn types_after<'a>(part: Type<'a>, step: Step<'a>) -> Vec<Type<'a>> {
    match step {
        _ if part.is_any() => vec![part],
        // TypeScript does not find those of symbols by name.
        Step::Name(name) if name.starts_with("__@") => part
            .properties()
            .iter()
            .filter(|property| property.escaped_name() == name)
            .map(|property| property.r#type())
            .collect(),
        Step::Name(name) => part
            .property(name)
            .map(|property| property.r#type())
            .or_else(|| part.string_index_type())
            .into_iter()
            .collect(),
        Step::ItemAt(name) if !part.is_array() => part
            .property(name)
            .map(|property| property.r#type())
            .or_else(|| part.number_index_type())
            .into_iter()
            .collect(),
        Step::Item if part.is_tuple() => part.arguments().to_vec(),
        Step::Item | Step::ItemAt(_) => part.number_index_type().into_iter().collect(),
        Step::Argument(index) if is_map(part) || is_set(part) => {
            part.arguments().get(index).copied().into_iter().collect()
        }
        Step::Argument(_) => vec![],
        // The methods that every list has are not meant.
        Step::Any if is_list(part) => types_after(part, Step::Item),
        Step::Any => {
            let properties = part.properties().iter().map(|property| property.r#type());
            let others = part.index_infos().iter().map(|info| info.value);
            properties.chain(others).collect()
        }
    }
}

/// The types that a place inside of values can have, one for each part of a union. Empty if there is no such place.
pub fn types_at<'a>(types: &[Type<'a>], path: &[Step<'a>]) -> Vec<Type<'a>> {
    let mut found = types.to_vec();
    for &step in path {
        let next = found.into_iter().flat_map(parts_of);
        let mut after = vec![];
        for each in next.flat_map(|part| types_after(part, step)) {
            if !after.contains(&each) {
                after.push(each);
            }
        }
        found = after;
    }
    found
}

/// Whether a value fits in a place with any of these types. Nobody relies on what is in a place for `never`, such as in `[]`.
pub fn accepts<'a>(places: &[Type<'a>], value: Type<'a>) -> bool {
    value.is_any()
        || places.iter().all(|&place| {
            place == value
                || place.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::NEVER)
                || place.program().is_assignable(value, place)
        })
}

/// Whether a type has a property that cannot be missing.
pub fn needs(r#type: Type, step: &Step) -> bool {
    let (Step::Name(name) | Step::ItemAt(name)) = step else {
        return false;
    };
    parts_of(r#type).into_iter().any(|part| {
        part.property(name)
            .is_some_and(|property| !property.has_flags(symbol_flags::OPTIONAL))
    })
}

/// Whether something relies on how many items a list has, or on their order.
pub fn is_fixed_list(list: Type, is_about_order: bool) -> bool {
    parts_of(list).into_iter().any(|part| {
        if !part.is_tuple() {
            return false;
        }
        let items = part.arguments();
        !is_about_order || items.iter().any(|&item| !accepts(items, item))
    })
}

fn is_readonly(property: Symbol) -> bool {
    property
        .declarations()
        .iter()
        .any(|declaration| declaration.modifier_flags() & modifier_flags::READONLY != 0)
}

/// Whether a type is from JavaScript or the browser. Those that are not lists are never told apart by what they hold.
fn is_built_in(r#type: Type) -> bool {
    r#type.symbol().is_some_and(|symbol| {
        symbol.declarations().iter().any(|declaration| {
            r#type
                .program()
                .metadata(declaration.file)
                .is_default_library
        })
    })
}

/// How far to look into objects that are inside of each other.
const DEPTH: usize = 2;

/// A list, `Map` or `Set` where code that only knows the wide type may put something that the own type does not allow.
/// The properties of objects are left out: most functions that take an object with a wider type only read it,
/// and hardly any type tells that with `readonly`, as it does for lists.
/// If the value `is_new`, nobody else has it, but others can have what is inside of it.
pub fn hides_place<'a>(own: Type<'a>, wide: Type<'a>, is_new: bool) -> Option<Vec<Step<'a>>> {
    find_hidden(own, wide, is_new, DEPTH)
}

fn find_hidden<'a>(
    own: Type<'a>,
    wide: Type<'a>,
    is_new: bool,
    depth: usize,
) -> Option<Vec<Step<'a>>> {
    let program = own.program();
    if depth == 0 || own == wide || wide.has_flags(type_flags::ANY | type_flags::UNKNOWN) {
        return None;
    }
    if own.is_any() || program.is_assignable(wide, own) {
        return None;
    }
    let is_object = |part: &Type<'a>| part.has_flags(type_flags::OBJECT | type_flags::INTERSECTION);
    let wide: Vec<_> = parts_of(wide).into_iter().filter(is_object).collect();
    // Code that finds out which member of a union it has knows the own type again.
    let is_hidden = |own: &Type<'a>| is_object(own) && !wide.contains(own);
    for own in parts_of(own).into_iter().filter(is_hidden) {
        for &wide in &wide {
            // A value with the own type can only be one of the members of a union.
            if !program.is_assignable(own, wide) {
                continue;
            }
            if let Some(found) = find_in_part(own, wide, is_new, depth) {
                return Some(found);
            }
        }
    }
    None
}

fn find_in_part<'a>(
    own: Type<'a>,
    wide: Type<'a>,
    is_new: bool,
    depth: usize,
) -> Option<Vec<Step<'a>>> {
    let look = |step: Step<'a>, is_readonly: bool| {
        let (own, wide) = (types_after(own, step), types_after(wide, step));
        for &wide in &wide {
            if step.is_held() && !is_readonly && !is_new && !own.is_empty() && !accepts(&own, wide)
            {
                return Some(vec![step]);
            }
            for &own in &own {
                if let Some(mut found) = find_hidden(own, wide, false, depth - 1) {
                    found.insert(0, step);
                    return Some(found);
                }
            }
        }
        None
    };
    if is_list(wide) {
        let is_readonly =
            wide.text().starts_with("readonly ") || is_named(wide, &["ReadonlyArray"]);
        return look(Step::Item, is_readonly);
    }
    if is_map(wide) || is_set(wide) {
        let is_readonly = is_named(wide, &["ReadonlyMap", "ReadonlySet"]);
        let count = if is_map(wide) { 2 } else { 1 };
        return (0..count).find_map(|index| look(Step::Argument(index), is_readonly));
    }
    if is_built_in(wide) || !wide.call_signatures().is_empty() {
        return None;
    }
    let is_data = |property: &&Symbol<'a>| {
        !property.has_flags(symbol_flags::METHOD)
            && property
                .r#type()
                .non_nullable()
                .call_signatures()
                .is_empty()
    };
    wide.properties()
        .iter()
        .filter(is_data)
        .find_map(|property| look(Step::Name(property.name()), is_readonly(*property)))
}
