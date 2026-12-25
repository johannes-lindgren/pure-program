//! What calls do with the arguments of the function around them.

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use super::Goal;
use super::flow::{Held, Search, union};
use crate::builtins::{Builtin, Returns, objects_at};
use crate::callees::{Target, list_changed_by, passed_at};
use crate::context::Context;
use crate::effects::{DeclaredEffect, keeps_outside};
use crate::ownership::{is_deferred, object_of_call};
use crate::syntax::{
    arguments_of, callee_of, is_indirect, is_property_or_element, is_within, unwrap,
};

/// Whether a list has nothing in it that can be changed.
fn has_only_primitives(list: Type) -> bool {
    fn may_be_object(r#type: Type) -> bool {
        if r#type.is_union_or_intersection() {
            return r#type.types().iter().any(|&part| may_be_object(part));
        }
        r#type.has_flags(
            type_flags::ANY
                | type_flags::UNKNOWN
                | type_flags::NEVER
                | type_flags::OBJECT
                | type_flags::NON_PRIMITIVE
                | type_flags::INSTANTIABLE,
        )
    }
    (list.is_array() || list.is_tuple())
        && !list.arguments().iter().any(|&part| may_be_object(part))
}

/// Whether something keeps what it gets outside. A function that is described tells more.
pub fn is_kept_outside(builtin: &Builtin) -> bool {
    if builtin.escapes.is_empty() {
        return false;
    }
    if let Some(described) = &builtin.described {
        return keeps_outside(described.effects());
    }
    let effects = builtin.effects.iter().cloned().map(DeclaredEffect::Named);
    let mutated = builtin.mutates.iter();
    let mutated = mutated.map(|&mutates| DeclaredEffect::Mutates { mutates });
    keeps_outside(&effects.chain(mutated).collect::<Vec<_>>())
}

impl<'a> Search<'a, '_> {
    /// Everything that goes into a call.
    fn passed_to(&self, call: Node<'a>) -> Held<'a> {
        let all = object_of_call(call).into_iter().chain(arguments_of(call));
        union(all.map(|each| self.held_by(each)))
    }

    /// The same, and the function itself.
    fn all_for(&self, call: Node<'a>) -> Held<'a> {
        union([self.passed_to(call), self.held_by(callee_of(call))])
    }

    /// What goes in at one place of a call. If that is not clear, it is everything.
    fn passed_for(
        &self,
        call: Node<'a>,
        called: Node<'a>,
        source: Node<'a>,
        is_bound: bool,
    ) -> (Held<'a>, Option<Vec<Node<'a>>>) {
        let objects = if is_bound {
            None
        } else {
            objects_for(call, called, source)
        };
        let held = match &objects {
            Some(objects) => union(objects.iter().map(|&object| self.held_by(object))),
            None => self.all_for(call),
        };
        (held, objects)
    }

    pub fn held_by_result(&self, call: Node<'a>) -> Held<'a> {
        let callee = callee_of(call);
        let mut all = self.passed_to(call);
        if !is_property_or_element(unwrap(callee)) {
            all = union([all, self.held_by(callee)]);
        }
        if all.is_empty() {
            return all;
        }
        let targets = self.context.callee_of(call, None).targets;
        let of_target = |target: &Target<'a>| {
            let Target::Function(target) = target else {
                return all.clone();
            };
            let called = target.declaration;
            if called.body().is_none() {
                let gives_none = self
                    .context
                    .builtin_in(call, called)
                    .is_some_and(|builtin| match builtin.returns {
                        Some(Returns::Primitive) => true,
                        // A new list with nothing but numbers does not hold what it was made from.
                        Some(Returns::New) if builtin.described.is_none() => {
                            has_only_primitives(self.context.type_at(call))
                                || (builtin.shares.is_empty()
                                    && builtin.stores.is_empty()
                                    && builtin.calls.is_empty())
                        }
                        _ => false,
                    });
                return if gives_none {
                    Held::default()
                } else {
                    all.clone()
                };
            }
            if call.is(K::NewExpression)
                || is_deferred(called)
                || is_within(called, self.declaration)
            {
                return all.clone();
            }
            let flow = self.round.visit(self.context, called);
            let returned = flow.returned.iter();
            union(returned.map(|&source| self.passed_for(call, called, source, target.is_bound).0))
        };
        union(targets.iter().map(of_target))
    }

    pub fn visit_call(&self, call: Node<'a>) {
        let all = self.passed_to(call);
        let targets = self.context.callee_of(call, None).targets;
        for target in targets.iter() {
            let target = match target {
                Target::Data => {
                    if let Some(list) = list_changed_by(call) {
                        let arguments = arguments_of(call).into_iter();
                        let held = union(arguments.map(|argument| self.held_by(argument)));
                        self.store(&held, Some(list), call);
                    }
                    continue;
                }
                Target::Function(target) => target,
                _ => continue,
            };
            let (called, is_bound) = (target.declaration, target.is_bound);
            if called.body().is_none() {
                if let Some(builtin) = self.context.builtin_in(call, called) {
                    self.keep_with_builtin(call, &builtin, is_bound);
                }
                continue;
            }
            if is_within(called, self.declaration) {
                // Its code is a part of this function.
                for parameter in called.parameters().iter() {
                    let (held, _) = self.passed_for(call, called, parameter, is_bound);
                    self.add_name(parameter, &held);
                }
                continue;
            }
            if !all.is_empty() || is_bound {
                self.keep_as_called(call, called, is_bound);
            }
        }
        if !all.is_empty() {
            for argument in arguments_of(call) {
                self.keep_with_callback(argument, &all);
            }
        }
    }

    /// Keeps what the function that is called keeps.
    fn keep_as_called(&self, call: Node<'a>, called: Node<'a>, is_bound: bool) {
        let flow = self.round.visit(self.context, called);
        for (&source, goals) in &flow.kept {
            let (held, _) = self.passed_for(call, called, source, is_bound);
            for &goal in goals.keys() {
                let goal = match goal {
                    Goal::In(goal) if !is_bound => goal,
                    _ => {
                        self.keep(&held, Goal::Outside, call);
                        continue;
                    }
                };
                // The object that `new` makes holds what it got.
                if goal == called && call.is(K::NewExpression) {
                    continue;
                }
                let is_super = call.is(K::CallExpression) && call.expression().is(K::SuperKeyword);
                if goal == called && is_super {
                    self.store(&held, Some(call.expression()), call);
                    continue;
                }
                match self.passed_for(call, called, goal, false).1 {
                    None => self.store(&held, None, call),
                    Some(objects) => {
                        for object in objects {
                            self.store(&held, Some(object), call);
                        }
                    }
                }
            }
        }
    }

    fn keep_with_builtin(&self, call: Node<'a>, builtin: &Builtin, is_bound: bool) {
        if builtin.stores.is_empty() && builtin.escapes.is_empty() {
            return;
        }
        let arguments = arguments_of(call);
        let is_clear = !is_bound
            && !is_indirect(call)
            && !arguments.iter().any(|each| each.is(K::SpreadElement));
        let held = if is_clear {
            let stored = arguments
                .iter()
                .enumerate()
                .filter(|&(index, _)| builtin.is_at(index, &builtin.stores))
                .map(|(_, &argument)| argument);
            let escaped = objects_at(call, &builtin.escapes, builtin.rest);
            let all = stored.chain(escaped.into_iter().flatten());
            union(all.map(|each| self.held_by(each)))
        } else {
            self.all_for(call)
        };
        if held.is_empty() {
            return;
        }
        if is_kept_outside(builtin) {
            self.keep(&held, Goal::Outside, call);
        }
        let objects = if is_bound {
            vec![None]
        } else {
            objects_at(call, &builtin.mutates, builtin.rest)
        };
        for object in objects {
            self.store(&held, object, call);
        }
    }

    /// For `items.forEach(remember)`: it is not known what the callback gets, so that can be everything that is passed along with it.
    fn keep_with_callback(&self, argument: Node<'a>, all: &Held<'a>) {
        let expression = if argument.is(K::SpreadElement) {
            argument.expression()
        } else {
            argument
        };
        if !self.context.may_be_function(expression) {
            return;
        }
        let value = self.context.evaluate(expression, None);
        for target in value.targets.iter().chain(value.captured.iter()) {
            let Some(called) = target.declaration() else {
                continue;
            };
            if is_within(called, self.declaration) {
                for parameter in called.parameters().iter() {
                    self.add_name(parameter, all);
                }
                continue;
            }
            let is_kept = if called.body().is_some() {
                !self.round.visit(self.context, called).kept.is_empty()
            } else {
                self.context.is_keeping(called)
            };
            if is_kept {
                self.keep(all, Goal::Outside, argument);
            }
        }
    }
}

/// The expressions that a call passes for a parameter of the function, or for `this`. `None` if that is not clear.
pub fn objects_for<'a>(
    call: Node<'a>,
    called: Node<'a>,
    source: Node<'a>,
) -> Option<Vec<Node<'a>>> {
    if source == called {
        object_of_call(call).map(|receiver| vec![receiver])
    } else {
        passed_at(call, called.parameters().position(source)?)
    }
}

impl<'a> Context<'a> {
    /// Whether a function without code, such as `push`, keeps something that it gets.
    fn is_keeping(self, declaration: Node<'a>) -> bool {
        self.builtin_of(declaration)
            .is_some_and(|builtin| !builtin.stores.is_empty() || !builtin.escapes.is_empty())
    }
}
