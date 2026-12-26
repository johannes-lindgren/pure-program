//! Type guards, whose code TypeScript does not check: `(value: unknown): value is User => true`.
//!
//! Inside of an `if`, TypeScript knows well what a condition says about a value. So this writes
//! the code of each guard in another way, in which there is a branch for each way to return `true`
//! and `false`, and asks TypeScript what the value is there. Nobody sees or runs that code.
//!
//! The guard is checked twice:
//!
//! - Where it returns `true` for any value, that value has to have the type.
//! - Where it returns `false` for a value that has the type, there must be no value left. If there
//!   is, TypeScript wrongly takes such a value for something else in the `else` of the caller.

mod proof;
mod rewrite;

use std::cell::RefCell;
use std::collections::BTreeMap;

use pure_typescript::{Node, SyntaxKind as K, Type, modifier_flags, object_flags, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{around, has_modifier, is_ambient, is_function, is_function_value};
use proof::Proof;
use rewrite::{PROBE, PROMISE, Rewrite};

const NAME: &str = "no-unsafe-type-guard";

/// The names of properties that lead from the value to a part of it.
type Path = Vec<String>;

/// Types with more properties are not made by hand, such as those of the browser.
const MANY_PROPERTIES: usize = 60;
const DEEP: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// `value is User`
    Is,
    /// `asserts value is User`
    Asserts,
    /// `asserts value`, which says that it is like `true`.
    AssertsTrue,
}

/// A function that says something about the type of a value.
struct Guard<'a> {
    kind: Kind,
    /// Such as `value is User`.
    predicate: Node<'a>,
    /// The type in it.
    promised: Option<Node<'a>>,
    /// The parameter, or nothing if it is about `this`.
    parameter: Option<Node<'a>>,
    body: Node<'a>,
    /// Whether nothing looks at the value after a `false`, as in `list.filter((value): value is User => ...)`.
    is_filter: bool,
    /// The parts of the type to look at.
    paths: Vec<Path>,
}

impl<'a> Guard<'a> {
    fn value(&self) -> &'a str {
        self.parameter
            .and_then(Node::name)
            .map_or("this", |name| name.text())
    }
}

/// The function with the code of an overload.
fn implementation(overload: Node<'_>) -> Option<Node<'_>> {
    let name = overload.name()?.code();
    overload
        .outer()
        .children()
        .skip_while(|&other| other != overload)
        .skip(1)
        .take_while(|other| {
            other.kind() == overload.kind()
                && other.name().is_some_and(|other| other.code() == name)
        })
        .find(|other| other.body().is_some())
}

impl<'a> Check<'_, 'a> {
    /// All type guards of the file. They are checked together, since each time needs a new program.
    pub fn type_guards(&self) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        // Without this, everything can be `undefined` without a type that says so.
        if !self.options.has_strict_null_checks {
            return;
        }
        if !self.types.program.can_change(self.file) {
            return;
        }
        let mut guards: Vec<Guard<'a>> = self
            .file
            .root()
            .walk(|_| true)
            .filter(|node| node.is(K::TypePredicate))
            .filter_map(|predicate| self.guard(predicate))
            .collect();
        // The code of one can have another one in it, or be that of several overloads. Those have to wait.
        while !guards.is_empty() {
            let mut end = 0;
            let (now, later) = guards.into_iter().partition(|guard| {
                let body = guard.body.range();
                let is_free = body.start >= end;
                if is_free {
                    end = body.end;
                }
                is_free
            });
            self.check_guards(now);
            guards = later;
        }
    }

    fn guard(&self, predicate: Node<'a>) -> Option<Guard<'a>> {
        let function = predicate.outer();
        if !is_function(function)
            || function.type_node() != Some(predicate)
            || is_ambient(function)
            || has_modifier(function, modifier_flags::ABSTRACT)
        {
            return None;
        }
        let with_code = if function.body().is_some() {
            function
        } else {
            implementation(function)?
        };
        let name = predicate.parameter_name();
        let parameter = if name.is(K::Identifier) {
            let position = function.parameters().iter().position(|parameter| {
                parameter
                    .name()
                    .is_some_and(|found| found.is(K::Identifier) && found.text() == name.text())
            })?;
            let found = with_code.parameters().get(position)?;
            found.name().filter(|name| name.is(K::Identifier))?;
            Some(found)
        } else {
            None
        };
        let promised = predicate.type_node();
        let kind = match (predicate.asserts_modifier(), promised) {
            (None, _) => Kind::Is,
            (Some(_), Some(_)) => Kind::Asserts,
            (Some(_), None) => Kind::AssertsTrue,
        };
        let mut paths = vec![];
        if let Some(promised) = promised {
            self.add_paths(self.types.at(promised), &[], &mut paths);
        }
        Some(Guard {
            kind,
            predicate,
            promised,
            parameter,
            body: with_code.body()?,
            is_filter: self.is_filter(function),
            paths,
        })
    }

    fn is_filter(&self, function: Node<'a>) -> bool {
        if !is_function_value(function) {
            return false;
        }
        let (call, argument) = around(function);
        call.is(K::CallExpression)
            && call.arguments().first() == Some(argument)
            && self.types.is_search_in_array(call)
            && self
                .types
                .called_method(call)
                .is_some_and(|(_, name)| matches!(name.as_str(), "filter" | "find" | "findLast"))
    }

    /// The properties of a type, and those of their types.
    fn add_paths(&self, r#type: Type<'a>, before: &[String], paths: &mut Vec<Path>) {
        if r#type.is_union_or_intersection() {
            for &part in r#type.types() {
                self.add_paths(part, before, paths);
            }
            return;
        }
        if before.len() >= DEEP || !self.is_plain_object(r#type) {
            return;
        }
        let properties = r#type.properties();
        if properties.len() > MANY_PROPERTIES || paths.len() > MANY_PROPERTIES * 2 {
            return;
        }
        for property in properties {
            // Such as `Symbol.iterator`.
            if property.escaped_name().starts_with("__@") {
                continue;
            }
            let path = [before, &[property.name().to_owned()]].concat();
            if !paths.contains(&path) {
                paths.push(path.clone());
            }
            self.add_paths(property.r#type(), &path, paths);
        }
    }

    /// Not a list, a function, or something of JavaScript itself.
    fn is_plain_object(&self, r#type: Type<'a>) -> bool {
        r#type.has_flags(type_flags::OBJECT)
            && !r#type.is_tuple()
            && !r#type.is_array()
            && r#type.call_signatures().is_empty()
            && (r#type.has_object_flags(object_flags::MAPPED)
                || !r#type
                    .symbol()
                    .is_some_and(|symbol| self.types.is_built_in(symbol)))
    }

    fn check_guards(&self, guards: Vec<Guard<'a>>) {
        let mut text = String::new();
        let mut position = 0;
        let probes = RefCell::default();
        let mut known = vec![];
        for (index, guard) in guards.into_iter().enumerate() {
            let Some(rewrite) = Rewrite::new(self.types, &guard, index, &probes) else {
                self.report(
                    NAME,
                    guard.predicate,
                    format!(
                        "Nothing checks `{}`, because `{}` can stand for something else in the code.",
                        guard.predicate.written_code(),
                        guard.value()
                    ),
                );
                known.push(None);
                continue;
            };
            text += self.file.text.slice(position, guard.body.start());
            text += &rewrite.body();
            position = guard.body.end();
            known.push(Some(guard));
        }
        let probes = probes.into_inner();
        if probes.is_empty() {
            return;
        }
        text += self.file.text.slice(position, u32::MAX);
        text += rewrite::DECLARATIONS;
        let name = &self.file.file_name;
        let program = self
            .types
            .program
            .with_changes(BTreeMap::from([(name.clone(), text)]))
            .unwrap_or_else(|error| panic!("{error}"));
        let file = program
            .file(name)
            .expect("a file does not disappear by a change");
        let mut calls = vec![None; probes.len()];
        let mut promised = vec![None; known.len()];
        for node in file.root().walk(|_| true) {
            if !node.is(K::CallExpression) || !node.expression().is(K::Identifier) {
                continue;
            }
            let number = |node: Node<'_>| node.text().parse::<usize>().ok();
            match node.expression().text() {
                PROBE => {
                    let first = node.arguments().first().and_then(number);
                    if let Some(place) = first.and_then(|index| calls.get_mut(index)) {
                        *place = Some(node);
                    }
                }
                PROMISE => {
                    let index = node.arguments().first().and_then(number);
                    if let Some(place) = index.and_then(|index| promised.get_mut(index)) {
                        *place = node.type_arguments().first();
                    }
                }
                _ => {}
            }
        }
        for (index, guard) in known.iter().enumerate() {
            let Some(guard) = guard else { continue };
            // Without an answer, nothing is proven.
            let unknown = || Some("TypeScript cannot tell what this checks.".to_owned());
            let message = promised[index].map_or_else(unknown, |promised| {
                let proof = Proof {
                    program,
                    guard,
                    promised: program.type_at(promised),
                };
                probes
                    .iter()
                    .zip(&calls)
                    .filter(|(probe, _)| probe.guard == index)
                    .find_map(|(probe, call)| {
                        call.map_or_else(unknown, |call| proof.mistake_at(probe, call))
                    })
            });
            if let Some(message) = message {
                self.report(NAME, guard.predicate, message);
            }
        }
        program.release();
    }
}
