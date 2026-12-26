//! What importing a module does besides what the config accepts.

use std::cell::RefCell;
use std::rc::Rc;

use pure_core::{Effect, FunctionId};
use pure_typescript::Node;
use rustc_hash::FxHashSet;

use super::{Analysis, Explanation};
use crate::effect_files::fits;
use crate::effects::{is_action, is_allowed};
use crate::facts::{Facts, is_imported};

/// The only effects that importing something may have.
#[derive(Clone, Debug)]
pub struct AcceptedImport {
    /// As written in the import, where `*` stands for any text.
    pub path: String,
    pub effects: Vec<Effect>,
}

/// Effects that are accepted at some point, in order.
type Accepted = Rc<Vec<Effect>>;

/// Code from which everything that it reaches is accepted, if these effects are.
type Clean = FxHashSet<(FunctionId, Accepted)>;

/// For each list of imports in the config.
#[derive(Default)]
pub(super) struct AllClean(RefCell<Vec<(Rc<[AcceptedImport]>, Clean)>>);

struct Step<'a> {
    id: FunctionId,
    accepted: Accepted,
    /// The index of the step before this one.
    from: usize,
    /// If this is an effect of an import, that one.
    cause: Option<Node<'a>>,
}

fn accepted_for(accepted: &Accepted, imports: &[AcceptedImport], specifier: Node) -> Accepted {
    let mut entries = imports
        .iter()
        .filter(|import| fits(&import.path, specifier.text()))
        .peekable();
    if entries.peek().is_none() {
        return accepted.clone();
    }
    let effects = entries.flat_map(|import| &import.effects);
    ordered(accepted.iter().chain(effects))
}

fn ordered<'e>(effects: impl Iterator<Item = &'e Effect>) -> Accepted {
    let mut effects: Vec<_> = effects.cloned().collect();
    effects.sort();
    effects.dedup();
    Rc::new(effects)
}

impl<'a> Analysis<'a> {
    /// Whether nothing is known about the library, so there is no telling what would be accepted.
    fn is_missing(&self, specifier: Node<'a>) -> bool {
        self.problem_at(specifier)
            .is_some_and(|problem| problem.missing.is_some())
    }

    /// Where code has an effect by itself that is not accepted.
    fn cause_in(
        &self,
        facts: &Facts<'a>,
        effect: &Effect,
        accepted: &Accepted,
        imports: &[AcceptedImport],
    ) -> Option<Option<Node<'a>>> {
        let cause = *facts.effects.get(effect)?;
        if !cause.is_some_and(is_imported) && !is_allowed(accepted, effect) {
            return Some(cause);
        }
        let is_left = |specifier: Node<'a>| {
            !is_allowed(&accepted_for(accepted, imports, specifier), effect)
                || (*effect == Effect::Unknown && self.is_missing(specifier))
        };
        let mut imported = facts.imported.iter();
        let imported = imported.find(|(other, specifier)| other == effect && is_left(*specifier));
        let own = || {
            let own = facts.besides_imports.get(effect).copied();
            own.filter(|_| !is_allowed(accepted, effect))
        };
        imported
            .map(|(_, specifier)| *specifier)
            .or_else(own)
            .map(Some)
    }

    /// What the top-level statement around a node does besides what is accepted: for all of
    /// it, and for some imports. An import can also be further away, in a file that this one imports.
    pub fn import_effects_besides(
        &self,
        node: Node<'a>,
        accepted: &[Effect],
        imports: &Rc<[AcceptedImport]>,
    ) -> Vec<(Effect, Option<Explanation>)> {
        self.limited(node, || {
            let mut all_clean = self.all_clean.0.borrow_mut();
            let known = all_clean
                .iter()
                .position(|(others, _)| Rc::ptr_eq(others, imports));
            let index = known.unwrap_or_else(|| {
                all_clean.push((imports.clone(), Clean::default()));
                all_clean.len() - 1
            });
            let clean = &mut all_clean[index].1;
            let found = self.import_id_of(node).map(|id| {
                let accepted = ordered(accepted.iter());
                self.search_besides(id, accepted, imports, clean)
            });
            found.unwrap_or_default()
        })
    }

    fn actions_of(&self, id: FunctionId) -> Vec<Effect> {
        let mut effects = self.analyzer.effects_of(id);
        effects.retain(is_action);
        effects
    }

    /// Goes through everything that can run, with what is closest first.
    fn search_besides(
        &self,
        first: FunctionId,
        accepted: Accepted,
        imports: &[AcceptedImport],
        clean: &mut Clean,
    ) -> Vec<(Effect, Option<Explanation>)> {
        let possible = self.actions_of(first);
        // What is not kept for good can only be used for this question.
        let is_kept = self.analyzer.is_kept(first);
        let mut found: Vec<(Effect, Step<'a>)> = vec![];
        let mut seen = FxHashSet::from_iter([(first, accepted.clone())]);
        let mut steps = vec![Step {
            id: first,
            accepted,
            from: 0,
            cause: None,
        }];
        let mut next = 0;
        while found.len() < possible.len()
            && let Some(Step { id, accepted, .. }) = steps.get(next)
        {
            let (id, accepted) = (*id, accepted.clone());
            let facts = self.functions.facts_of(id);
            for effect in facts.effects.keys().filter(|effect| is_action(effect)) {
                if found.iter().any(|(other, _)| other == effect) {
                    continue;
                }
                if let Some(cause) = self.cause_in(&facts, effect, &accepted, imports) {
                    let step = Step {
                        id,
                        accepted: accepted.clone(),
                        from: next,
                        cause,
                    };
                    found.push((effect.clone(), step));
                }
            }
            for (&callee, &site) in &facts.calls {
                let accepted = if is_imported(site) {
                    accepted_for(&accepted, imports, site)
                } else {
                    accepted.clone()
                };
                let key = (callee, accepted);
                if clean.contains(&key) || seen.contains(&key) {
                    continue;
                }
                // Something unknown can be a library without effects, which is never accepted.
                let matters = |effect: &Effect| {
                    (*effect == Effect::Unknown || !is_allowed(&key.1, effect))
                        && !found.iter().any(|(other, _)| other == effect)
                };
                if self.actions_of(callee).iter().any(matters) {
                    seen.insert(key.clone());
                    steps.push(Step {
                        id: callee,
                        accepted: key.1,
                        from: next,
                        cause: None,
                    });
                }
            }
            next += 1;
        }
        if found.is_empty() && is_kept {
            clean.extend(seen);
        }
        found.sort_by_key(|(effect, _)| possible.iter().position(|other| other == effect));
        found
            .into_iter()
            .map(|(effect, step)| {
                let mut path = vec![step.id];
                let mut index = step.from;
                while index != 0 {
                    index = steps[index].from;
                    path.push(steps[index].id);
                }
                path.reverse();
                let explanation = self.explain_path(&path, &effect, step.cause);
                (effect, explanation)
            })
            .collect()
    }
}
