//! Why a function does not do what a tag such as `@noThrow` says.

use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};

use super::{Analysis, EFFECTS, Explanation, MayChange, code_of};
use crate::callees::Target;
use crate::effect_list::{EffectList, Requirement, Tag};
use crate::effects::{is_allowed, is_change};

/// Whether the effect, or what it changes, has a name of its own.
fn is_named(effect: &Effect) -> bool {
    matches!(effect, Effect::Named(_) | Effect::Mutates(_))
}

/// What makes a function not fit its tag, with what says most about it first. Changes of arguments are apart from this.
fn forbidden_by(tag: Tag) -> &'static [Effect] {
    match tag {
        Tag::Pure => &EFFECTS,
        Tag::NoThrow => &[Effect::Throws, Effect::Unknown],
        Tag::NoMutation => &[Effect::Unknown],
        Tag::NoEffect => &[
            Effect::SideEffect,
            Effect::ReadsMutable,
            Effect::ReadsReactive,
            Effect::Unknown,
        ],
        Tag::Effects => &[],
    }
}

impl<'a> Analysis<'a> {
    /// Why a function does not do what a tag says, or `None` if it does.
    pub fn explain_tag(&self, node: Node<'a>, required: &Requirement) -> Option<Explanation> {
        self.limited(node, || self.find_reason_for_tag(node, required))
    }

    fn find_reason_for_tag(&self, node: Node<'a>, required: &Requirement) -> Option<Explanation> {
        let context = self.context;
        let tag = required.tag;
        // A function that was passed in was checked where it was passed, if its parameter has the tag too.
        let mut targets = self.targets_of(node).to_vec();
        targets.retain(|target| {
            !target.parameter().is_some_and(|parameter| {
                !parameter.is_inside && context.is_tagged(parameter.declaration, required, false)
            })
        });
        if targets.is_empty() {
            return None;
        }
        for called in targets.iter().filter_map(Target::declaration) {
            if let Some(outer) = context.outer_callback_in(called, required, node) {
                let problem = format!(
                    "calls `{}`, a parameter without `@{}`",
                    name_of(outer),
                    tag.name()
                );
                return Some(Explanation::about(outer, problem, Effect::Unknown));
            }
            if let Some(callback) = context.callback_beyond(called, required) {
                let problem = "may do more than that, according to its own tag".to_owned();
                return Some(Explanation {
                    calls: vec![name_of(callback).to_owned()],
                    ..Explanation::about(callback, problem, Effect::SideEffect)
                });
            }
        }
        // A constructor does change `this`, but that is new.
        if tag == Tag::Pure && node.is(K::Constructor) {
            return [Tag::NoEffect, Tag::NoThrow, Tag::NoMutation]
                .into_iter()
                .find_map(|tag| self.find_reason_for_tag(node, &Requirement::of(tag)));
        }
        if tag == Tag::Effects {
            let list = required.list.as_deref()?;
            return self.explain_list(node, &targets, list);
        }
        if tag == Tag::NoMutation {
            let found = targets
                .iter()
                .find_map(|target| self.explain_change(node, target));
            if found.is_some() {
                return found;
            }
            // Without objects, there is nothing to change.
            let is_harmless = targets.iter().all(|target| {
                target
                    .declaration()
                    .is_some_and(|called| !context.takes_objects(called))
            });
            if is_harmless {
                return None;
            }
        }
        let may_change = if tag == Tag::NoEffect {
            MayChange::Arguments
        } else {
            MayChange::Nothing
        };
        let mut forbidden = forbidden_by(tag).to_vec();
        // An effect with a name is a side effect, whatever it stands for.
        if let Some(index) = forbidden
            .iter()
            .position(|effect| *effect == Effect::SideEffect)
        {
            let mut named = self.effects_of_all(&targets, may_change);
            named.retain(is_named);
            forbidden.splice(index + 1..index + 1, named);
        }
        let all = self.targets_of(node);
        forbidden
            .iter()
            .find_map(|effect| self.explain_targets(node, &all, effect, may_change))
    }

    fn explain_list(
        &self,
        node: Node<'a>,
        targets: &[Target<'a>],
        list: &EffectList,
    ) -> Option<Explanation> {
        let allowed = list.others();
        // This stands for every change of something that the function did not create.
        let is_any_change_fine = allowed.contains(&Effect::SideEffect);
        let may_change = if is_any_change_fine {
            MayChange::Nothing
        } else if list.mutates.contains(&crate::effects::Place::This) {
            MayChange::AlsoThis
        } else {
            MayChange::Arguments
        };
        let mut found = self.effects_of_all(targets, may_change);
        found.retain(|effect| !is_allowed(&allowed, effect));
        let known = EFFECTS
            .iter()
            .filter(|effect| **effect != Effect::Unknown && found.contains(effect));
        let changes = found.iter().filter(|effect| is_change(effect));
        let first = changes
            .chain(known)
            .chain(found.iter().filter(|effect| is_named(effect)))
            .chain(found.iter().filter(|effect| **effect == Effect::Unknown))
            .next();
        if let Some(first) = first {
            return self.explain_targets(node, &self.targets_of(node), first, may_change);
        }
        if is_any_change_fine {
            return None;
        }
        targets
            .iter()
            .find_map(|target| self.explain_places(node, target, list, may_change))
    }

    /// For `@noMutation`: how a function changes an argument.
    fn explain_change(&self, node: Node<'a>, target: &Target<'a>) -> Option<Explanation> {
        let function = target.function()?;
        let called = function.declaration;
        let changes_any = called.body().is_none()
            && self
                .context
                .builtin_of(called)
                .is_some_and(|builtin| !builtin.mutates.is_empty());
        if changes_any {
            let problem = format!("may change an argument with `{}`", code_of(node));
            return Some(Explanation::about(node, problem, Effect::Unknown));
        }
        let effects = self.effects_of_target(target, MayChange::Nothing);
        if !effects.iter().any(is_change) && !effects.contains(&Effect::Unknown) {
            return None;
        }
        let id = self.target_id(function, MayChange::Nothing);
        let reached = || self.functions.reached_from(id);
        let change = self
            .context
            .change_of_argument(called, reached, &[], false)?;
        Some(super::changes::explanation_of(&change))
    }
}

pub fn name_of(parameter: Node<'_>) -> &str {
    parameter.name().map_or("", Node::code)
}
