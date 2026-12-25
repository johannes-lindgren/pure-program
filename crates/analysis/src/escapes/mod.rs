//! Finds out which of the objects that a function gets are kept after the call: by
//! a variable outside, by a field of `this`, or by another argument. If it is not
//! clear where an object goes, it counts as kept.
//!
//! Returning an object is not keeping it. Neither is passing it to a function of the
//! caller, or using it in a function that runs later, such as the callback of a
//! timer: what that does is a part of the effects already.

mod calls;
mod flow;
mod leaks;
mod links;
mod quiet;

use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use pure_core::Effect;
use pure_typescript::{Memory, Node, SyntaxKind as K};
use rustc_hash::{FxBuildHasher, FxHashSet};

use crate::callees::is_run_in_place;
use crate::context::Context;
use crate::effects::{Place, is_action};
use crate::syntax::function_around;
use leaks::Leak;

type Set<'a> = IndexSet<Node<'a>, FxBuildHasher>;

/// Where an object is kept: in another argument, in `this`, for which the function stands, or anywhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Goal<'a> {
    In(Node<'a>),
    Outside,
}

type Goals<'a> = IndexMap<Goal<'a>, Set<'a>, FxBuildHasher>;

/// What happens to the arguments of a function, and to `this`, for which the function stands.
#[derive(Debug, Default)]
struct Flow<'a> {
    /// For each argument that is kept, where that is, and what in the code keeps it.
    kept: IndexMap<Node<'a>, Goals<'a>, FxBuildHasher>,
    /// The arguments that can be in what it returns.
    returned: Set<'a>,
}

impl Flow<'_> {
    /// It only ever grows.
    fn size(&self) -> usize {
        self.returned.len() + self.kept.values().map(|goals| goals.len()).sum::<usize>()
    }

    fn keeps_outside(&self) -> bool {
        self.kept
            .values()
            .any(|goals| goals.contains_key(&Goal::Outside))
    }
}

#[derive(Default)]
pub struct EscapeMemory<'a> {
    flows: Memory<Node<'a>, Rc<Flow<'a>>>,
    leaks: Memory<Node<'a>, Rc<[Leak<'a>]>>,
}

impl<'a> Context<'a> {
    /// What of a function's arguments is kept after the call, with what in the code
    /// keeps it. Only the functions that it can run count, and without an effect on
    /// anything outside, it can only be kept by the arguments.
    pub fn arguments_kept_by(
        self,
        declaration: Node<'a>,
        reached: &[Node<'a>],
        effects: &[Effect],
    ) -> Vec<(Node<'a>, Node<'a>)> {
        let has_outside = effects.iter().any(is_action);
        let run: FxHashSet<_> = reached.iter().copied().collect();
        let is_run = |site: &&Node<'a>| {
            function_around(**site).is_none_or(|around| {
                around == declaration || run.contains(&around) || is_run_in_place(around)
            })
        };
        let flow = self.flow_of(declaration);
        let kept = flow.kept.iter().filter_map(|(&source, goals)| {
            let site = goals
                .iter()
                .filter(|&(&goal, _)| goal != Goal::Outside || has_outside)
                .flat_map(|(_, sites)| sites)
                .find(is_run)?;
            Some((source, *site))
        });
        kept.collect()
    }

    /// The same as places, for an effect file.
    pub fn escaping_from(
        self,
        declaration: Node<'a>,
        reached: &[Node<'a>],
        effects: &[Effect],
    ) -> Vec<Place> {
        self.arguments_kept_by(declaration, reached, effects)
            .into_iter()
            .map(|(source, _)| {
                declaration
                    .parameters()
                    .position(source)
                    .map_or(Place::This, Place::At)
            })
            .collect()
    }

    /// What a name in an expression stands for.
    fn variable_used(self, node: Node<'a>) -> Option<Node<'a>> {
        debug_assert!(node.is(K::Identifier));
        self.symbol_of(node)?.value_declaration()
    }
}
