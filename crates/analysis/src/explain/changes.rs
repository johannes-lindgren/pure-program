//! What only a tag with a list asks for: that a function does not change, or keep, any other arguments than those in the list.

use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};

use super::tags::name_of;
use super::{Analysis, Cause, Explanation, Location, MayChange, code_of, has_action};
use crate::callees::{FunctionTarget, ParameterTarget, Target};
use crate::effect_list::{EffectList, Requirement, Tag, covers};
use crate::effects::Place;
use crate::tags::ArgumentChange;

pub fn explanation_of(change: &ArgumentChange) -> Explanation {
    let (site, code) = (change.site, code_of(change.site));
    if !change.is_certain {
        let problem = format!("may change an argument with `{code}`");
        return Explanation::about(site, problem, Effect::Unknown);
    }
    let effect = Effect::SideEffect;
    Explanation {
        cause: Some(Cause {
            effect: effect.clone(),
            code,
            is_import: false,
            is_change: true,
            is_out_of_time: false,
        }),
        location: Some(Location::of(site)),
        ..Explanation::new(effect)
    }
}

/// The parameters that these places stand for.
fn parameters_at<'a>(target: &FunctionTarget<'a>, places: &[Place], count: usize) -> Vec<Node<'a>> {
    if target.is_bound {
        return vec![];
    }
    let parameters = target
        .declaration
        .parameters()
        .iter()
        .filter(|&parameter| name_of(parameter) != "this")
        .enumerate();
    let is_meant = |&(index, parameter): &(usize, Node<'a>)| {
        // `(...both) => {}` for a function with two parameters gets both of them.
        let last = if parameter.dot_dot_dot_token().is_some() {
            count.max(index + 1)
        } else {
            index + 1
        };
        (index..last).all(|place| places.contains(&Place::At(place)))
    };
    parameters
        .filter(is_meant)
        .map(|(_, parameter)| parameter)
        .collect()
}

impl<'a> Analysis<'a> {
    pub(super) fn explain_places(
        &self,
        node: Node<'a>,
        target: &Target<'a>,
        list: &EffectList,
        may_change: MayChange,
    ) -> Option<Explanation> {
        match target {
            Target::Parameter(parameter) => self.explain_places_of_parameter(parameter, list),
            Target::Function(function) if function.declaration.body().is_none() => {
                self.explain_places_of_builtin(node, function, list)
            }
            Target::Function(function) => {
                self.explain_places_of_function(target, function, list, may_change)
            }
            _ => None,
        }
    }

    fn explain_places_of_parameter(
        &self,
        parameter: &ParameterTarget<'a>,
        list: &EffectList,
    ) -> Option<Explanation> {
        let declaration = parameter.declaration;
        let tags = self.context.tags_of(declaration);
        let required = Requirement {
            tag: Tag::Effects,
            list: Some(std::rc::Rc::new(list.clone())),
        };
        if parameter.is_inside
            || covers(&tags, &required, false)
            || tags.iter().all(|tag| tag.list.is_none())
        {
            return None;
        }
        let problem = format!(
            "may change or keep other arguments, according to the tag of `{}`",
            name_of(declaration)
        );
        Some(Explanation::about(declaration, problem, Effect::SideEffect))
    }

    fn explain_places_of_builtin(
        &self,
        node: Node<'a>,
        function: &FunctionTarget<'a>,
        list: &EffectList,
    ) -> Option<Explanation> {
        let builtin = self.context.builtin_of(function.declaration)?;
        let are_listed = |places: &[Place], listed: &[Place]| {
            places
                .iter()
                .all(|place| !function.is_bound && listed.contains(place))
        };
        let about = |what: &str| {
            let problem = format!("may {what} an argument with `{}`", code_of(node));
            Some(Explanation::about(node, problem, Effect::Unknown))
        };
        if !are_listed(&builtin.mutates, &list.mutates) {
            return about("change");
        }
        let is_stored_fine =
            builtin.mutates.is_empty() || are_listed(&builtin.stores, &list.escapes);
        if is_stored_fine && are_listed(&builtin.escapes, &list.escapes) {
            None
        } else {
            about("keep")
        }
    }

    fn explain_places_of_function(
        &self,
        target: &Target<'a>,
        function: &FunctionTarget<'a>,
        list: &EffectList,
        may_change: MayChange,
    ) -> Option<Explanation> {
        if !has_action(&self.effects_of_target(target, MayChange::Nothing)) {
            return None;
        }
        let (context, declaration) = (self.context, function.declaration);
        let reached = self
            .functions
            .reached_from(self.target_id(function, may_change));
        let change = context.change_of_argument(
            declaration,
            || reached.clone(),
            &parameters_at(function, &list.mutates, list.count),
            list.mutates.contains(&Place::This),
        );
        if let Some(change) = change {
            return Some(explanation_of(&change));
        }
        let mut may_keep = parameters_at(function, &list.escapes, list.count);
        if list.escapes.contains(&Place::This) {
            may_keep.push(declaration);
        }
        let effects = self.effects_of_target(target, may_change);
        let kept = context.arguments_kept_by(declaration, &reached, &effects);
        let (source, site) = kept
            .into_iter()
            .find(|(source, _)| !may_keep.contains(source))?;
        let name = match source.name() {
            Some(name) if source.is(K::Parameter) => code_of(name),
            _ => "this".to_owned(),
        };
        let problem = format!("keeps `{name}` after the call");
        Some(Explanation::about(site, problem, Effect::SideEffect))
    }
}
