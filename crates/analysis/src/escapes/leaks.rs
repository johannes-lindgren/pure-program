//! Objects that something outside may keep before the function that created them is done.

use std::rc::Rc;

use pure_typescript::{Node, Visit};
use rustc_hash::FxHashMap;

use super::calls::{is_kept_outside, objects_for};
use super::{Goal, Set};
use crate::builtins::objects_at;
use crate::callees::Target;
use crate::context::Context;
use crate::ownership::object_of_call;
use crate::syntax::{arguments_of, function_around, is_call, is_iteration_statement, is_within};
use pure_typescript::SyntaxKind as K;

pub struct Leak<'a> {
    /// The variables that can lead to an object that is kept by something outside.
    variables: Set<'a>,
    site: Node<'a>,
}

/// Whether code only runs before other code does.
fn is_before<'a>(
    node: Node<'a>,
    other: Node<'a>,
    declaration: Node<'a>,
    variables: &Set<'a>,
) -> bool {
    if node.end() > other.start() {
        return false;
    }
    node.ancestors()
        .skip(1)
        .take_while(|&around| around != declaration)
        .all(|around| {
            // It can run at any time.
            if around.kind().is_function_like() {
                return false;
            }
            // In the next round, it comes after it, unless each round has an object of its own.
            !is_iteration_statement(around)
                || !is_within(other, around)
                || variables
                    .iter()
                    .all(|&variable| is_within(variable, around))
        })
}

impl<'a> Context<'a> {
    /// Whether something outside may keep an object by the time that a function
    /// changes it. Then others notice the change, although the function created the
    /// object. This is about functions of which only an entry tells that they keep
    /// what they get. All others have a side effect in any case.
    pub fn has_escaped_before(self, declaration: Node<'a>, object: Node<'a>) -> bool {
        let known = &self.shared.escapes.leaks;
        let all = known.get(declaration, || self.find_leaks(declaration).into());
        if all.is_empty() {
            return false;
        }
        let variables = self.mentioned_in(declaration, object);
        all.iter().any(|leak| {
            variables
                .iter()
                .any(|variable| leak.variables.contains(variable))
                && !is_before(object, leak.site, declaration, &leak.variables)
        })
    }

    fn find_leaks(self, declaration: Node<'a>) -> Vec<Leak<'a>> {
        let Some(body) = declaration.body() else {
            return vec![];
        };
        let is_done_before = self.calls_nothing(declaration);
        let mut found = vec![];
        let mut run: FxHashMap<Node<'a>, bool> = FxHashMap::default();
        body.visit(&mut |node| {
            let kind = node.kind();
            if kind.is_type_node() || (is_done_before && kind.is_function_like()) {
                return Visit::Skip;
            }
            if is_call(node) {
                let objects = self.leaked_by(declaration, node);
                let mut may_run = || {
                    let inner = function_around(node).unwrap_or(declaration);
                    *run.entry(inner)
                        .or_insert_with(|| self.is_maybe_run(declaration, inner))
                };
                if !objects.is_empty() && may_run() {
                    found.push((objects, node));
                }
            }
            Visit::Continue
        });
        if found.is_empty() {
            return vec![];
        }
        let links = self.links_in(declaration);
        let leak_of = |(objects, site): (Vec<Node<'a>>, Node<'a>)| Leak {
            variables: links.connected(
                objects
                    .into_iter()
                    .flat_map(|object| self.mentioned_in(declaration, object)),
            ),
            site,
        };
        found.into_iter().map(leak_of).collect()
    }

    fn keeps_any_outside(self, declaration: Node<'a>) -> bool {
        if declaration.body().is_some() {
            return self.flow_of(declaration).keeps_outside();
        }
        self.builtin_of(declaration).is_some_and(|builtin| {
            !builtin.escapes.is_empty()
                && (builtin.described.is_none() || is_kept_outside(&builtin))
        })
    }

    /// What a call passes to a function that keeps it outside.
    fn leaked_by(self, declaration: Node<'a>, call: Node<'a>) -> Vec<Node<'a>> {
        let arguments = arguments_of(call);
        let all: Vec<_> = arguments
            .iter()
            .copied()
            .chain(object_of_call(call))
            .collect();
        if all.iter().all(|&argument| self.is_primitive(argument)) {
            return vec![];
        }
        // `list.forEach(save)`. What a function that is written here does is looked at as well.
        let is_passed_on = arguments.iter().any(|&argument| {
            let expression = if argument.is(K::SpreadElement) {
                argument.expression()
            } else {
                argument
            };
            self.may_be_function(expression)
                && self
                    .evaluate(expression, None)
                    .targets
                    .iter()
                    .filter_map(Target::declaration)
                    .any(|called| !is_within(called, declaration) && self.keeps_any_outside(called))
        });
        if is_passed_on {
            return all;
        }
        let targets = self.callee_of(call, None).targets;
        let of_target = |target: &Target<'a>| {
            let Target::Function(target) = target else {
                return vec![];
            };
            let called = target.declaration;
            if called.body().is_none() {
                let builtin = self.builtin_in(call, called).filter(|builtin| {
                    !builtin.escapes.is_empty()
                        && (builtin.described.is_none() || is_kept_outside(builtin))
                });
                let Some(builtin) = builtin else {
                    return vec![];
                };
                if target.is_bound {
                    return all.clone();
                }
                let objects = objects_at(call, &builtin.escapes, builtin.rest);
                let objects: Option<Vec<_>> = objects.into_iter().collect();
                return objects.unwrap_or_else(|| all.clone());
            }
            let flow: Rc<_> = self.flow_of(called);
            let mut leaked = vec![];
            for (&source, goals) in &flow.kept {
                if !goals.contains_key(&Goal::Outside) {
                    continue;
                }
                let objects = if target.is_bound {
                    None
                } else {
                    objects_for(call, called, source)
                };
                leaked.extend(objects.unwrap_or_else(|| all.clone()));
            }
            leaked
        };
        targets.iter().flat_map(of_target).collect()
    }
}
