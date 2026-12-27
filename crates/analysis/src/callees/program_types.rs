//! What the types in a whole program tell about the values of properties.

use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{
    Memory, Node, Once, SyntaxKind as K, Type, Visit, modifier_flags, type_flags,
};
use rustc_hash::{FxBuildHasher, FxHashSet};

use super::evaluate::is_open;
use super::is_accessor;
use super::writes::{ReplacingWrite, UnclearWrites};
use crate::context::Context;
use crate::syntax::{is_call, is_function_literal, unwrap};

/// What is known about a program as a whole.
#[derive(Default)]
pub struct ProgramMemory<'a> {
    pub writes: Once<UnclearWrites<'a>>,
    types: Once<TypesOfProgram<'a>>,
    bound: Once<BoundFunctions<'a>>,
    values_under: Memory<Rc<str>, Option<Rc<[Node<'a>]>>>,
    /// The objects with `...box` in them, by the names that such a `box` has.
    pub copying: Memory<Rc<str>, Rc<[Node<'a>]>>,
}

type Types<'a> = IndexSet<Type<'a>, FxBuildHasher>;

#[derive(Default)]
pub struct TypesOfProgram<'a> {
    /// The types of `rest` in `const { name, ...rest } = item`.
    rests: Types<'a>,
    /// The types of what is created by code that is not in this program, such as
    /// `new Image()`. Something that looks the same can get those.
    created: Types<'a>,
}

#[derive(Default)]
pub struct BoundFunctions<'a> {
    /// The functions of which something uses `bind`.
    known: FxHashSet<Node<'a>>,
    /// Whether that can be any function: `<F extends Function>(run: F) => run.bind(box)`.
    is_any: bool,
}

impl<'a> BoundFunctions<'a> {
    pub fn may_have(&self, function: Node<'a>) -> bool {
        self.is_any || self.known.contains(&function)
    }
}

fn is_rest_of_object(element: Node) -> bool {
    element.is(K::BindingElement)
        && element.outer().is(K::ObjectBindingPattern)
        && element
            .outer()
            .elements()
            .iter()
            .any(|each| each.dot_dot_dot_token().is_some())
}

/// Whether a private field is only used to call it, so that it never gets another function and nothing else gets this one.
fn is_only_called(field: Node) -> bool {
    let Some(name) = field.name() else {
        return false;
    };
    let mut is_only_called = true;
    field.outer().visit(&mut |node| {
        if node.is(K::PrivateIdentifier) && node != name && node.text() == name.text() {
            let access = node.outer();
            let call = access.outer();
            is_only_called &= access.is(K::PropertyAccessExpression)
                && call.is(K::CallExpression)
                && call.expression() == access;
        }
        if is_only_called {
            Visit::Continue
        } else {
            Visit::Skip
        }
    });
    is_only_called
}

impl<'a> Context<'a> {
    /// This asks TypeScript for the type of each call in the program, so only few questions should need it.
    fn types_in_program(self) -> &'a TypesOfProgram<'a> {
        let whole = &self.data().callees.whole;
        whole.types.get(|| self.collect(Self::add_types))
    }

    pub fn bound_functions(self) -> &'a BoundFunctions<'a> {
        let whole = &self.data().callees.whole;
        whole.bound.get(|| self.collect(Self::add_bound))
    }

    fn collect<Found: Default>(self, add: impl Fn(Self, Node<'a>, &mut Found)) -> Found {
        let mut found = Found::default();
        for file in self.program.code_files() {
            file.root().visit(&mut |node| {
                add(self, node, &mut found);
                Visit::Continue
            });
        }
        found
    }

    fn add_types(self, node: Node<'a>, found: &mut TypesOfProgram<'a>) {
        if node.is(K::BindingElement)
            && node.dot_dot_dot_token().is_some()
            && node.outer().is(K::ObjectBindingPattern)
        {
            found.rests.insert(self.type_at(node));
        }
        if is_call(node) && !node.is(K::TaggedTemplateExpression) {
            let r#type = self.type_at(node);
            let is_from_elsewhere = r#type.symbol().is_some_and(|symbol| {
                let mut declarations = symbol.declarations().iter();
                declarations.any(|declaration| declaration.file.is_declaration_file())
            });
            if is_from_elsewhere {
                found.created.insert(r#type);
            }
        }
    }

    fn add_bound(self, node: Node<'a>, found: &mut BoundFunctions<'a>) {
        // `run.bind` and `run[key]`
        let is_bind = match node.kind() {
            K::PropertyAccessExpression => node.name().is_some_and(|name| name.text() == "bind"),
            K::ElementAccessExpression => {
                self.accessed_name(node).is_none_or(|name| name == "bind")
            }
            _ => false,
        };
        if is_bind {
            let r#type = self.type_at(node.expression());
            found.is_any |= r#type.is_type_parameter();
            let mut parts = vec![r#type];
            if r#type.is_union_or_intersection() {
                parts.extend(r#type.types());
            }
            let signatures = parts.into_iter().flat_map(|part| part.call_signatures());
            let functions = signatures
                .filter_map(|signature| signature.declaration())
                .filter(|declaration| declaration.kind().is_function_like());
            found.known.extend(functions);
        }
    }

    /// Every value that an object of this program can have under a name, or `None` if
    /// it can get one in a way that does not show: from a prototype, a getter, a copy
    /// of another object, or under a name that is computed.
    pub fn values_under(self, name: &str) -> Option<Rc<[Node<'a>]>> {
        let known = &self.data().callees.whole.values_under;
        known.get(name.into(), || self.find_values_under(name).map(Into::into))
    }

    fn find_values_under(self, name: &str) -> Option<Vec<Node<'a>>> {
        let writes = self.unclear_writes();
        let may_have_at = |expression: Node<'a>| may_have(self.type_at(expression), name);
        let mut values = vec![];
        for &member in writes.methods.get(name).into_iter().flatten() {
            let is_static = || member.combined_modifier_flags() & modifier_flags::STATIC != 0;
            let is_value = match member.kind() {
                K::PropertyDeclaration => !is_static(),
                K::PropertyAssignment => true,
                _ => false,
            };
            if !is_value {
                return None;
            }
            // All objects with that prototype share it.
            let holder = member.outer().parent();
            let is_shared = holder.is_some_and(|holder| {
                holder.is(K::BinaryExpression)
                    || (holder.is(K::PropertyAssignment)
                        && holder.name().is_some_and(|name| !name.is(K::Identifier)))
            });
            if is_shared {
                return None;
            }
            values.extend(member.initializer());
        }
        for write in writes.by_name.get(name).into_iter().flatten() {
            let object = write.target?.expression();
            let value = write.value?;
            let r#type = self.type_at(object);
            if self.is_prototype(object)
                || self.is_function_type(r#type)
                || !r#type.construct_signatures().is_empty()
            {
                return None;
            }
            values.push(value);
        }
        // `constructor(readonly items: string[])`
        let is_hidden = |node: &Node<'a>| {
            let parent = node.outer();
            (parent.is(K::Parameter)
                && parent.modifier_flags() & modifier_flags::PARAMETER_PROPERTY_MODIFIER != 0
                && parent.outer().is(K::Constructor))
                || is_rest_of_object(parent)
        };
        let names = writes.names.get(name);
        if names.is_some_and(|names| names.iter().any(is_hidden)) {
            return None;
        }
        let is_listed = |write: &ReplacingWrite<'a>| {
            write.value.is_some_and(|value| self.is_primitive(value))
                || write.target.is_some_and(|target| {
                    (target.is(K::ElementAccessExpression)
                        && self.is_place_in_list(target.argument_expression()))
                        || !may_have_at(target.expression())
                })
        };
        if !writes.unnamed.iter().all(is_listed) {
            return None;
        }
        let is_other_copy = |copy: &super::writes::Copy<'a>| match (&copy.names, copy.target) {
            (Some(names), _) => !names.contains(&name),
            (None, Some(target)) => copy.sources.as_ref().is_some_and(|sources| {
                !sources.iter().any(|&source| may_have_at(source)) && !may_have_at(target)
            }),
            (None, None) => false,
        };
        if !writes.copies.iter().all(is_other_copy)
            || writes
                .base_expressions
                .iter()
                .any(|&base| may_have_at(base))
        {
            return None;
        }
        let may_get = |&literal: &Node<'a>| {
            literal.properties().iter().any(|property| {
                property.is(K::SpreadAssignment) && may_have_at(property.expression())
            }) || self
                .program
                .contextual_type(literal)
                .is_some_and(|wanted| may_have(wanted, name))
                || may_have_at(literal)
        };
        let types = self.types_in_program();
        let is_unclear = writes.spreads.iter().any(may_get)
            || types.rests.iter().any(|&rest| may_have(rest, name))
            || types.created.iter().any(|&created| may_have(created, name));
        (!is_unclear).then_some(values)
    }

    /// The function in `#reset = () => { ... }`.
    pub fn private_function(self, name: Node<'a>) -> Option<Node<'a>> {
        let field = self.symbol_at(name)?.value_declaration()?;
        let is_private = field.is(K::PropertyDeclaration)
            && field
                .name()
                .is_some_and(|name| name.is(K::PrivateIdentifier));
        if !is_private {
            return None;
        }
        let value = unwrap(field.initializer()?);
        (is_only_called(field) && is_function_literal(value)).then_some(value)
    }

    /// Whether the function in a field of a class is only ever called on the object that it was created for.
    pub fn is_only_in_its_object(self, field: Node<'a>) -> bool {
        let Some(key) = field
            .name()
            .filter(|name| matches!(name.kind(), K::Identifier | K::PrivateIdentifier))
        else {
            return false;
        };
        let writes = self.unclear_writes();
        let name = key.text();
        if field.combined_modifier_flags() & modifier_flags::STATIC != 0
            || writes.by_name.contains_key(name)
            || writes.taken.contains_key(name)
        {
            return false;
        }
        if key.is(K::PrivateIdentifier) {
            return is_only_called(field);
        }
        let holder = field.parent();
        let is_shared =
            |homes: &super::homes::Homes<'a>| homes.contains(&None) || homes.contains(&holder);
        if writes.has_unknown_prototype || is_shared(&writes.bases) || is_shared(&writes.lists) {
            return false;
        }
        let may_have = |&source: &Node<'a>| {
            let r#type = self.type_at(source);
            is_open(r#type) || r#type.property(name).is_some()
        };
        writes.copies.iter().all(|copy| {
            copy.names.is_some()
                || copy
                    .sources
                    .as_ref()
                    .is_some_and(|sources| !sources.iter().any(may_have))
        })
    }

    /// Whether nothing gives a property with this name a getter or setter, or keeps it from being set.
    pub fn is_plain_property(self, name: &str) -> bool {
        let writes = self.unclear_writes();
        let has_unclear_copy = || {
            let mut copies = writes.copies.iter();
            copies.any(|copy| copy.target.is_none() && copy.names.is_none())
        };
        let changes = [
            "freeze",
            "defineProperties",
            "__defineGetter__",
            "__defineSetter__",
        ];
        !changes.iter().any(|each| writes.names.contains_key(each))
            && !writes
                .methods
                .get(name)
                .is_some_and(|members| members.iter().any(|&member| is_accessor(member)))
            && !writes
                .by_name
                .get(name)
                .is_some_and(|writes| writes.iter().any(|write| write.target.is_none()))
            && !(has_unclear_copy() && !writes.unnamed.is_empty())
    }
}

/// Whether something can have this property, as far as its type tells.
pub fn may_have(r#type: Type, name: &str) -> bool {
    if r#type.is_union_or_intersection() {
        return r#type.types().iter().any(|&part| may_have(part, name));
    }
    is_open(r#type)
        || r#type.has_flags(type_flags::NON_PRIMITIVE)
        || r#type.property(name).is_some()
        || r#type.string_index_type().is_some()
}
