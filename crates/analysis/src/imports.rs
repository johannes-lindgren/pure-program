//! What the import of a library does. A module can create objects with a `toString` or
//! getter that has an effect, but as long as no code uses those objects, nothing happens.
//! So these functions only count if the import also has code that could run one with that name.

use std::collections::BTreeSet;
use std::rc::Rc;

use pure_core::{Effect, FunctionId};
use pure_typescript::{File, Memory, Node};
use rustc_hash::FxHashSet;

use crate::context::Context;
use crate::effects::{Reason, effect_name, is_action, is_allowed, summarized};
use crate::explain::Analysis;
use crate::facts::{Circumstances, Functions, HiddenEffects};
use crate::implicit::Triggers;

#[derive(Clone, Debug)]
pub struct Imported<'a> {
    pub effects: Vec<Effect>,
    /// The names of the hidden functions with an effect that did not run.
    pub hidden: Vec<String>,
    /// Why it has the effects that matter for an import.
    pub reasons: Vec<Reason>,
    /// All hidden functions that it creates, and whether they ran.
    created: Vec<(HiddenEffects<'a>, bool)>,
}

pub struct Imports<'a> {
    functions: Rc<Functions<'a>>,
    analysis: Analysis<'a>,
    known: Memory<Node<'a>, Rc<Imported<'a>>>,
}

/// What was found on the way through everything that can run, without the hidden functions.
#[derive(Default)]
struct Found<'a> {
    hidden: Vec<HiddenEffects<'a>>,
    triggers: Triggers,
}

impl<'a> Imports<'a> {
    pub fn new(context: Context<'a>) -> Self {
        let functions = Rc::new(Functions::keeping_hidden_apart(context));
        Self {
            analysis: Analysis::of(context, functions.clone()),
            functions,
            known: Memory::default(),
        }
    }

    fn walk(
        &self,
        roots: Vec<FunctionId>,
        seen: &mut FxHashSet<FunctionId>,
        found: &mut Found<'a>,
    ) {
        let mut waiting = roots;
        while let Some(id) = waiting.pop() {
            if !seen.insert(id) {
                continue;
            }
            let facts = self.functions.facts_of(id);
            found.hidden.extend(facts.hidden.iter().cloned());
            found.triggers.add(&facts.triggers);
            waiting.extend(facts.calls.keys().chain(&facts.caught));
        }
    }

    fn effects_of(&self, hidden: &HiddenEffects<'a>) -> Vec<Effect> {
        let called = hidden.callees.iter();
        let called = called.flat_map(|&id| self.analysis.effects_of_id(id));
        hidden.effects.iter().cloned().chain(called).collect()
    }

    /// Whether a hidden function has an effect, or creates another one that has.
    fn has_effect(&self, first: &HiddenEffects<'a>) -> bool {
        let mut seen = FxHashSet::default();
        let mut waiting = vec![first.clone()];
        while let Some(next) = waiting.pop() {
            if self.effects_of(&next).iter().any(is_action) {
                return true;
            }
            let mut found = Found::default();
            self.walk(next.callees, &mut seen, &mut found);
            waiting.append(&mut found.hidden);
        }
        false
    }

    pub fn describe(&self, file: &'a File) -> Rc<Imported<'a>> {
        let root = file.root();
        self.known.get(root, || Rc::new(self.find(root)))
    }

    fn find(&self, root: Node<'a>) -> Imported<'a> {
        let id = self.functions.id_of(root, Circumstances::of_caller());
        let mut effects = self.analysis.effects_of_id(id);
        let mut seen = FxHashSet::default();
        let mut found = Found::default();
        let mut roots = vec![id];
        let mut all_roots = vec![id];
        let mut created = vec![];
        // What runs can run others in turn.
        while !roots.is_empty() {
            self.walk(std::mem::take(&mut roots), &mut seen, &mut found);
            let Found { hidden, triggers } = &mut found;
            let (run, left): (Vec<_>, Vec<_>) = std::mem::take(hidden)
                .into_iter()
                .partition(|hidden| triggers.can_run(&hidden.name));
            *hidden = left;
            for hidden in run {
                effects.extend(self.effects_of(&hidden));
                all_roots.extend(&hidden.callees);
                roots.extend(&hidden.callees);
                created.push((hidden, true));
            }
        }
        effects.sort();
        effects.dedup();
        let all = effects.clone();
        let mut effects = summarized(effects);
        effects.sort_by(|a, b| effect_name(a).cmp(&effect_name(b)));
        let left = found.hidden.iter().filter(|hidden| self.has_effect(hidden));
        let hidden: BTreeSet<_> = left.map(|hidden| hidden.name.to_string()).collect();
        let reasons = effects.iter().filter(|effect| is_action(effect));
        let reasons = reasons.filter_map(|effect| self.reason_for(effect, &all, &all_roots));
        Imported {
            reasons: reasons.collect(),
            effects,
            hidden: hidden.into_iter().collect(),
            created: {
                created.extend(found.hidden.into_iter().map(|hidden| (hidden, false)));
                created
            },
        }
    }

    /// The names of the hidden functions that did not run in `other`, an analysis of nothing but
    /// what the import does. Code that imports the file can run them, so their effects are those from here.
    pub fn hidden_left_by(&self, other: &Imported<'a>, file: &'a File) -> Vec<String> {
        let own = self.describe(file);
        let is_harmless = |hidden: &HiddenEffects<'a>| {
            let mut same = own
                .created
                .iter()
                .filter(|(each, _)| each.site == hidden.site && each.name == hidden.name)
                .peekable();
            same.peek().is_some() && same.all(|(each, _)| !self.has_effect(each))
        };
        let left = other
            .created
            .iter()
            .filter(|(hidden, has_run)| !has_run && !is_harmless(hidden));
        let names: BTreeSet<_> = left.map(|(hidden, _)| hidden.name.to_string()).collect();
        names.into_iter().collect()
    }

    /// `effect` can stand for several among `all`, see [`summarized`].
    fn reason_for(&self, effect: &Effect, all: &[Effect], roots: &[FunctionId]) -> Option<Reason> {
        let found = all.iter().find(|each| *each == effect).or_else(|| {
            let allowed = std::slice::from_ref(effect);
            all.iter().find(|each| is_allowed(allowed, each))
        })?;
        let reason = |&id| self.analysis.reason_of(id, found);
        Some(Reason {
            effect: effect.clone(),
            ..roots.iter().find_map(reason)?
        })
    }

    /// The names of the hidden functions that a function could run.
    pub fn triggers_of(&self, function: Node<'a>) -> Triggers {
        let mut seen = FxHashSet::default();
        let mut found = Found::default();
        let mut roots = vec![self.functions.id_of(function, Circumstances::of_caller())];
        while !roots.is_empty() {
            self.walk(std::mem::take(&mut roots), &mut seen, &mut found);
            let hidden = std::mem::take(&mut found.hidden);
            roots.extend(hidden.into_iter().flat_map(|hidden| hidden.callees));
        }
        found.triggers
    }
}
