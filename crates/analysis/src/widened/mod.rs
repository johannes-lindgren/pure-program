//! Finds where a wider type of a value hides something that matters.
//!
//! TypeScript accepts a `Dog[]` as an `Animal[]`, and an object with more properties than
//! its type tells. That is fine for code that only reads. But who puts a cat in the
//! animals puts it in the dogs, and who spreads the object copies the hidden properties.
//! So this follows where a value goes from the place at which it gets a wider type.

pub(crate) mod follow;
pub(crate) mod places;
mod sources;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pure_typescript::{Memory, Node, Symbol, SyntaxKind as K, Type, symbol_flags};

use crate::context::Context;
use crate::explain::Analysis;
use crate::facts::is_jsx;
use crate::mapped::is_added_by_mapper;
use crate::syntax::{is_call, is_class_like};
use follow::{Fact, Followed, Seen, Start, Starts, Use, Value};
use places::{accepts, hides_place, is_fixed_list, needs, parts_of, text_of, types_at};
use sources::Source;

#[derive(Default)]
pub struct WidenedMemory<'a> {
    starts: Starts<'a>,
    /// By the number of the start.
    followed: Memory<u32, Option<Rc<Followed<'a>>>>,
    /// The answers of `followed` that are settled, which are found faster here.
    settled: RefCell<Vec<Option<Rc<Followed<'a>>>>>,
    seen: Cell<Seen>,
}

/// A value that gets a wider type, and what that hides.
#[derive(Clone, Debug)]
pub struct Widened<'a> {
    pub value: Node<'a>,
    pub from: Type<'a>,
    pub to: Type<'a>,
    /// The code that uses it as the wider type.
    pub site: Node<'a>,
    pub harm: Harm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Harm {
    /// Something is put in it that its own type does not allow. `place` is empty for the value itself, or like `.pets`.
    Write { place: String },
    /// Removes a property that the own type always has.
    Remove { place: String },
    /// A list with a fixed number of items gets more, fewer, or others in their place.
    FixedList,
    /// Another function gets it, which may put something in it.
    MayWrite { place: String },
    /// A spread copies properties over earlier ones with the same names.
    Spread { names: Vec<String> },
}

impl Harm {
    pub fn is_spread(&self) -> bool {
        matches!(self, Self::Spread { .. })
    }
}

/// Where a value gets another type.
pub struct Passed<'a> {
    value: Node<'a>,
    to: Type<'a>,
    starts: Vec<Start<'a>>,
}

impl<'a> Analysis<'a> {
    /// What goes wrong because of the wider types that a call, JSX or a variable gives to values.
    pub fn widened_in(&self, node: Node<'a>) -> Vec<Widened<'a>> {
        let context = self.context;
        // Such as the call that passes the props of a component in a template of Vue.
        if is_added_by_mapper(node) {
            return vec![];
        }
        if !(is_call(node) || is_jsx(node) || is_typed_variable(node) || is_assignment(node)) {
            return vec![];
        }
        self.limited(node, || {
            let passed = context.passed_in(node);
            passed
                .iter()
                .flat_map(|passed| context.widened_by(passed))
                .collect()
        })
    }
}

/// `const animals: Animal[] = dogs`
fn is_typed_variable(node: Node) -> bool {
    node.is(K::VariableDeclaration) && node.type_node().is_some() && node.initializer().is_some()
}

/// `animals = dogs`
fn is_assignment(node: Node) -> bool {
    node.is(K::BinaryExpression)
        && node.operator() == K::EqualsToken
        && node.left().is(K::Identifier)
}

impl<'a> Context<'a> {
    fn passed_in(self, node: Node<'a>) -> Vec<Passed<'a>> {
        if is_typed_variable(node) {
            let (Some(name), Some(value)) = (node.name(), node.initializer()) else {
                return vec![];
            };
            return vec![Passed {
                value,
                to: self.type_at(name),
                starts: self.starts_in_pattern(name),
            }];
        }
        if is_assignment(node) {
            let symbol = self.symbol_of(node.left());
            let variable = symbol.and_then(|symbol| Some((symbol, symbol.value_declaration()?)));
            return variable
                .map(|(symbol, variable)| Passed {
                    value: node.right(),
                    to: symbol.r#type(),
                    starts: vec![Start::of(variable)],
                })
                .into_iter()
                .collect();
        }
        if is_jsx(node) {
            return self.passed_by_jsx(node);
        }
        self.passed_by_call(node)
    }

    fn widened_by(self, passed: &Passed<'a>) -> Vec<Widened<'a>> {
        if passed.starts.is_empty() {
            return vec![];
        }
        let mut found: Vec<Widened<'a>> = vec![];
        for source in self.sources_of(passed.value) {
            let to = types_at(&[passed.to], &source.place);
            let is_same = to.iter().all(|&to| to == source.from || to.is_any());
            if is_same || source.from.is_any() || !to.iter().any(|&to| self.hides(source.from, to))
            {
                continue;
            }
            for start in &passed.starts {
                let Some(start) = start.part(&source.place, source.is_new) else {
                    continue;
                };
                let followed = self.facts_from(start);
                for fact in followed.iter().flat_map(|followed| &followed.facts) {
                    let Some(harm) = self.harm_of(&source, &to, fact) else {
                        continue;
                    };
                    // One of each kind is enough to see what is wrong.
                    let is_known = found.iter().any(|known| {
                        known.value == source.value && known.harm.is_spread() == harm.is_spread()
                    });
                    if !is_known {
                        found.push(Widened {
                            value: source.value,
                            from: source.from,
                            to: *to.first().unwrap_or(&passed.to),
                            site: fact.site,
                            harm,
                        });
                    }
                }
            }
        }
        found
    }

    /// Whether the wide type says less than the own one. If not, there is no need to look at what happens to the value.
    fn hides(self, own: Type<'a>, wide: Type<'a>) -> bool {
        let (own, wide) = (own.non_nullable(), wide.non_nullable());
        if own == wide {
            return false;
        }
        let shown = parts_of(wide);
        let is_shown = |property: &Symbol<'a>| {
            let name = property.name();
            shown.iter().any(|part| part.property(name).is_some())
        };
        !self.program.is_assignable(wide, own)
            || !parts_of(own)
                .iter()
                .all(|part| part.properties().iter().all(is_shown))
    }

    /// What is wrong with a use of the value, if something is.
    fn harm_of(self, source: &Source<'a>, to: &[Type<'a>], fact: &Fact<'a>) -> Option<Harm> {
        // Code of a package has types that cannot be compared with those of the project.
        let is_comparable =
            |r#type: Type<'a>| std::ptr::eq(r#type.program(), source.from.program());
        let own = types_at(&[source.from], &fact.path);
        let wide = types_at(to, &fact.path);
        match &fact.r#use {
            Use::Put(values) => {
                if own.is_empty() || wide.iter().any(|each| each.is_any()) {
                    return None;
                }
                // Then the code would do the same with the own type, so the wider one is not to blame.
                let is_fine = |&each: &Type<'a>| own.contains(&each) || accepts(&own, each);
                if !wide.is_empty() && wide.iter().all(is_fine) {
                    return None;
                }
                let is_wrong = |value: &Value<'a>| match *value {
                    Value::Of(value) if is_comparable(value) => !accepts(&own, value),
                    // Its type is the one that the place has there.
                    _ => !wide.is_empty(),
                };
                values.iter().any(is_wrong).then(|| Harm::Write {
                    place: text_of(&fact.path),
                })
            }
            Use::Remove => {
                let (name, holder) = fact.path.split_last()?;
                let is_needed = |holders: &[Type<'a>]| {
                    let mut parts = types_at(holders, holder).into_iter();
                    parts.any(|part| needs(part, name))
                };
                (is_needed(&[source.from]) && !is_needed(to)).then(|| Harm::Remove {
                    place: text_of(&fact.path),
                })
            }
            Use::Resize | Use::Reorder => {
                let is_about_order = matches!(fact.r#use, Use::Reorder);
                let is_fixed = |types: &[Type<'a>]| {
                    let mut types = types.iter();
                    types.any(|&list| is_fixed_list(list, is_about_order))
                };
                (is_fixed(&own) && !is_fixed(&wide)).then_some(Harm::FixedList)
            }
            Use::Unknown { r#as, is_new } => {
                let wide = r#as
                    .filter(|&r#as| is_comparable(r#as))
                    .map_or(wide, |r#as| vec![r#as]);
                let mut pairs = own
                    .iter()
                    .flat_map(|&own| wide.iter().map(move |&wide| (own, wide)));
                let place = pairs.find_map(|(own, wide)| hides_place(own, wide, *is_new))?;
                Some(Harm::MayWrite {
                    place: text_of(&[&fact.path[..], &place].concat()),
                })
            }
            Use::Spread { before, after } => {
                if wide.is_empty() || wide.iter().any(|each| each.is_any()) {
                    return None;
                }
                let mut names = vec![];
                let shown: Vec<_> = wide.iter().copied().flat_map(parts_of).collect();
                let parts = own.iter().copied().flat_map(parts_of);
                for hidden in parts.flat_map(|own| own.properties()) {
                    let name = hidden.name();
                    if !names.iter().any(|known| known == name)
                        && self.is_copied(*hidden)
                        && shown.iter().all(|part| part.property(name).is_none())
                        && !after.replaces(name)
                        && before.may_have(name)
                    {
                        names.push(name.to_owned());
                    }
                }
                (!names.is_empty()).then_some(Harm::Spread { names })
            }
        }
    }

    /// Whether a spread copies a property. What a class defines is not a property of the object itself.
    /// The classes of JavaScript and the browser hide theirs too, such as `message` of an `Error`.
    fn is_copied(self, property: Symbol<'a>) -> bool {
        !property.declarations().iter().any(|declaration| {
            let is_built_in_class = || {
                let holder = declaration.outer();
                self.is_default_library(declaration.file)
                    && holder.is(K::InterfaceDeclaration)
                    && holder
                        .name()
                        .and_then(|name| self.symbol_of(name))
                        .is_some_and(|symbol| symbol.has_flags(symbol_flags::VALUE))
            };
            is_built_in_class()
                || matches!(
                    declaration.kind(),
                    K::MethodDeclaration | K::GetAccessor | K::SetAccessor
                ) && is_class_like(declaration.outer())
        })
    }
}
