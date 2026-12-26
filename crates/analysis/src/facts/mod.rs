//! Tells the core which functions a function calls, and what it does by itself.

mod calls;
mod classes;
mod imports;
mod kept;
mod outside;
mod search;
mod targets;

use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use pure_core::{Effect, FunctionFacts, FunctionId, Host};
use pure_typescript::{Memory, Node, SyntaxKind as K, current_part, is_asking};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use crate::callees::Environment;
use crate::context::Context;
use crate::effects::is_action;
use crate::errors::{Handled, is_plain_async};
use crate::implicit::{HiddenName, Triggers};
use crate::syntax::is_class_like;
use search::Search;

pub use imports::is_imported;
pub use search::is_jsx;

/// Something that runs as a whole, and in which way. For the core, these are all
/// functions: a module is a function that calls each of its statements.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Variant<'a> {
    /// A function, a file, a statement, a class, or an expression that gives a promise.
    pub unit: Node<'a>,
    pub circumstances: Circumstances<'a>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Circumstances<'a> {
    /// For functions without source: `push` on an own array is another function to
    /// the core than `push` on any other.
    pub is_on_own_object: bool,
    /// For functions without source: `JSON.parse` can throw, but not for every argument.
    pub cannot_throw: bool,
    /// For functions with source: whether errors that leave it are caught. Those of promises that nothing waits for are not.
    pub is_throw_caught: bool,
    /// Whether it is handled if the promise that it returns is rejected.
    pub is_promise_caught: bool,
    /// For functions without source: `new Date()` reads the clock, and `new Date(0)` does not.
    pub is_excepted: bool,
    /// Whether the functions inside objects that were passed to the functions around it are reported by their callers.
    pub is_created: bool,
    /// The same for what is passed to this function itself.
    pub is_called: bool,
    /// Whether this function may change the objects that are passed to it, because the caller created those.
    pub may_change: bool,
    /// To find what a function does besides changing its arguments: it may change what is inside of them too, but not `this`.
    pub may_change_inside: bool,
    /// Together with that, it may change `this` as well, and what is inside of it.
    pub may_change_this: bool,
    /// For a class: this is about creating an object with it, instead of defining it.
    pub is_creation: bool,
    /// What this call is a part of, if the function is defined in there and so can use its variables.
    pub run: Option<Node<'a>>,
    /// What its parameters are in this call.
    pub env: Option<Environment<'a>>,
}

impl Circumstances<'_> {
    /// Its caller answers for what it passes and what it created itself.
    pub fn of_caller() -> Self {
        Self {
            is_created: true,
            is_called: true,
            may_change: true,
            ..Self::default()
        }
    }

    fn handled(&self) -> Handled {
        Handled {
            throws: self.is_throw_caught,
            rejects: self.is_promise_caught,
        }
    }

    pub fn with_handled(self, handled: Handled) -> Self {
        Self {
            is_throw_caught: handled.throws,
            is_promise_caught: handled.rejects,
            ..self
        }
    }
}

/// What is known about a function, and where in it that was found, to explain it.
#[derive(Clone, Debug, Default)]
pub struct Facts<'a> {
    /// The first place where each callee is called or passed along.
    pub calls: IndexMap<FunctionId, Node<'a>, FxBuildHasher>,
    /// The callees of which all errors are caught.
    pub caught: IndexSet<FunctionId, FxBuildHasher>,
    /// The first cause of each effect of the function itself. A function without source has none.
    pub effects: IndexMap<Effect, Option<Node<'a>>, FxBuildHasher>,
    /// All effects that are from importing a library, each with that import. There can be more than one `require`.
    pub imported: Vec<(Effect, Node<'a>)>,
    /// If the first cause of an effect is such an import, the first one that is not.
    pub besides_imports: IndexMap<Effect, Node<'a>, FxBuildHasher>,
    /// Whether it was left out because of the time limit.
    pub is_out_of_time: bool,
    /// If those are kept apart, the hidden functions of what it creates.
    pub hidden: Vec<HiddenEffects<'a>>,
    /// The names of the hidden functions that it can run, also only if those are kept apart.
    pub triggers: Triggers,
}

/// What a hidden function does, such as `toString`, if something runs it.
#[derive(Clone, Debug)]
pub struct HiddenEffects<'a> {
    pub name: HiddenName,
    pub site: Node<'a>,
    pub callees: Vec<FunctionId>,
    pub effects: Vec<Effect>,
}

impl<'a> Facts<'a> {
    fn unknown(unit: Node<'a>, is_out_of_time: bool) -> Self {
        Self {
            effects: IndexMap::from_iter([(Effect::Unknown, Some(unit))]),
            is_out_of_time,
            ..Self::default()
        }
    }

    fn has_action(&self) -> bool {
        self.effects.keys().any(is_action)
    }
}

/// Whether this is about a promise that is passed to something, and not about a function.
fn is_promise_unit(unit: Node) -> bool {
    unit.kind().is_expression() && !unit.kind().is_function_like() && !is_class_like(unit)
}

fn has_body(unit: Node) -> bool {
    !unit.kind().is_function_like() || unit.body().is_some()
}

/// Everything that can run, with a number for each. Finds the facts when they are asked for.
pub struct Functions<'a> {
    pub context: Context<'a>,
    is_hidden_apart: bool,
    ids: RefCell<FxHashMap<Rc<Variant<'a>>, FunctionId>>,
    all: RefCell<Vec<Rc<Variant<'a>>>>,
    facts: Memory<FunctionId, Rc<Facts<'a>>>,
    /// Where a promise is used that nothing is known about.
    foreign_promises: RefCell<FxHashSet<Node<'a>>>,
}

impl<'a> Functions<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self {
            context,
            is_hidden_apart: false,
            ids: RefCell::default(),
            all: RefCell::default(),
            facts: Memory::default(),
            foreign_promises: RefCell::default(),
        }
    }

    /// The same, but the hidden functions of the objects that code creates do not count
    /// as if that code runs them. It is only told which there are, and what could run them.
    pub fn keeping_hidden_apart(context: Context<'a>) -> Self {
        Self {
            is_hidden_apart: true,
            ..Self::new(context)
        }
    }

    pub fn id_of(&self, unit: Node<'a>, given: Circumstances<'a>) -> FunctionId {
        // These only matter to some functions. The others are analyzed once.
        let is_function = unit.kind().is_function_like() && unit.body().is_some();
        let is_described = !has_body(unit);
        let has_variables = (given.is_created || given.is_called)
            && is_function
            && self.context.context_of(unit.file).calls_inside(unit);
        let circumstances = Circumstances {
            is_on_own_object: given.is_on_own_object && is_described,
            cannot_throw: given.cannot_throw && is_described,
            is_throw_caught: given.is_throw_caught
                && ((is_function && !is_plain_async(unit)) || is_promise_unit(unit)),
            is_promise_caught: given.is_promise_caught && is_function,
            is_excepted: given.is_excepted && is_described,
            is_created: given.is_created && has_variables,
            is_called: given.is_called && has_variables,
            may_change: given.may_change && is_function,
            may_change_inside: given.may_change_inside && is_function,
            may_change_this: given.may_change_this && is_function,
            is_creation: given.is_creation && is_class_like(unit),
            run: given.run.filter(|_| is_function),
            env: given.env.filter(|_| is_function),
        };
        let variant = Rc::new(Variant {
            unit,
            circumstances,
        });
        *self
            .ids
            .borrow_mut()
            .entry(variant.clone())
            .or_insert_with(|| {
                let mut all = self.all.borrow_mut();
                all.push(variant);
                FunctionId((all.len() - 1) as u32)
            })
    }

    pub fn unit_of(&self, id: FunctionId) -> Node<'a> {
        self.all.borrow()[id.0 as usize].unit
    }

    pub fn facts_of(&self, id: FunctionId) -> Rc<Facts<'a>> {
        let find = || {
            let variant = self.all.borrow()[id.0 as usize].clone();
            Rc::new(self.facts_or_unknown(&variant))
        };
        // `is_unclear` does not ask this while the facts are being looked for. What it says then
        // only decides how closely a call is looked at.
        self.facts.get_or(
            id,
            || Rc::new(Facts::unknown(self.unit_of(id), false)),
            find,
        )
    }

    /// TypeScript can fail on the JavaScript of a package. That should not stop the check, nor make a function pure.
    fn facts_or_unknown(&self, variant: &Variant<'a>) -> Facts<'a> {
        let unit = variant.unit;
        let find = || {
            let context = self.context.context_of(unit.file);
            // Reading an effect file takes no time.
            let is_described = unit.kind().is_function_like() && context.effects_in(unit).is_some();
            if self.context.is_out_of_time() && !is_described {
                return None;
            }
            let found = self.find_facts(context, variant);
            (is_described || !self.context.is_out_of_time()).then_some(found)
        };
        catch_unwind(AssertUnwindSafe(find))
            .ok()
            .flatten()
            .unwrap_or_else(|| Facts::unknown(unit, self.context.is_out_of_time()))
    }

    fn find_facts(&self, context: Context<'a>, variant: &Variant<'a>) -> Facts<'a> {
        let unit = variant.unit;
        if unit.is(K::SourceFile) {
            return self.facts_of_module(context, unit);
        }
        if !has_body(unit) {
            return facts_of_described(context, unit, &variant.circumstances);
        }
        Search::new(self, context, variant).run()
    }

    /// Whether a function, or one that it calls itself, does something that is unknown
    /// or a side effect. While the facts are being looked for, nothing is known.
    fn is_unclear(&self, id: FunctionId) -> bool {
        let is_active = |id: &FunctionId| self.facts.is_asked(id);
        if is_active(&id) {
            return false;
        }
        let facts = self.facts_of(id);
        facts.has_action()
            || facts.calls.keys().any(|callee| {
                !facts.caught.contains(callee)
                    && !is_active(callee)
                    && self.facts_of(*callee).has_action()
            })
    }

    /// Everything that can run when this runs, which includes itself.
    pub fn reached_from(&self, id: FunctionId) -> Vec<Node<'a>> {
        let mut reached: IndexSet<_, FxBuildHasher> = IndexSet::from_iter([id]);
        let mut next = 0;
        while let Some(&id) = reached.get_index(next) {
            let facts = self.facts_of(id);
            reached.extend(facts.calls.keys().chain(&facts.caught).copied());
            next += 1;
        }
        let units: IndexSet<_, FxBuildHasher> =
            reached.into_iter().map(|id| self.unit_of(id)).collect();
        units.into_iter().collect()
    }

    pub fn is_foreign_promise(&self, node: Node<'a>) -> bool {
        self.foreign_promises.borrow().contains(&node)
    }
}

/// Finds the effects of functions, and of everything that those call.
pub struct Analyzer<'a> {
    analyzer: RefCell<pure_core::Analyzer<Source<'a>>>,
    /// The part of the work that the answers are for that are not kept for good.
    part: Cell<u64>,
}

struct Source<'a>(Rc<Functions<'a>>);

impl<'a> Analyzer<'a> {
    pub fn new(functions: Rc<Functions<'a>>) -> Self {
        Self {
            analyzer: RefCell::new(pure_core::Analyzer::new(Source(functions))),
            part: Cell::default(),
        }
    }

    fn ask<Answer>(
        &self,
        id: FunctionId,
        ask: impl FnOnce(&mut pure_core::Analyzer<Source<'a>>) -> Answer,
    ) -> Answer {
        let mut analyzer = self.analyzer.borrow_mut();
        let part = current_part();
        // While another question is open, its answer depends on these facts too. So they are
        // asked for again, and what comes out of them only counts for that question.
        let is_inside = is_asking();
        if self.part.replace(part) != part || is_inside {
            analyzer.forget_others();
        }
        let answer = ask(&mut analyzer);
        if is_inside && !analyzer.is_kept(id) {
            analyzer.forget_others();
        }
        answer
    }

    /// Whether the effects that were last asked for are kept for good.
    pub fn is_kept(&self, id: FunctionId) -> bool {
        self.analyzer.borrow().is_kept(id)
    }

    pub fn effects_of(&self, id: FunctionId) -> Vec<Effect> {
        self.ask(id, |analyzer| {
            let Ok(effects) = analyzer.effects_of(id);
            effects.iter().cloned().collect()
        })
    }

    /// From a function to the one that has the effect by itself. Empty if it does not have the effect.
    pub fn explain(&self, id: FunctionId, effect: &Effect) -> Vec<FunctionId> {
        self.ask(id, |analyzer| {
            let Ok(path) = analyzer.explain(id, effect);
            path
        })
    }
}

impl Host for Source<'_> {
    type Error = Infallible;

    fn facts(&self, id: FunctionId) -> Result<FunctionFacts, Infallible> {
        let facts = self.0.facts_of(id);
        let callees = facts.calls.keys().copied();
        Ok(FunctionFacts {
            callees: callees.filter(|id| !facts.caught.contains(id)).collect(),
            caught: facts.caught.iter().copied().collect(),
            effects: facts.effects.keys().cloned().collect(),
        })
    }

    fn is_kept(&self, id: FunctionId) -> bool {
        self.0.facts.is_kept(&id)
    }
}

/// The facts about a function without source, from the catalog or an effect file.
fn facts_of_described<'a>(
    context: Context<'a>,
    declaration: Node<'a>,
    circumstances: &Circumstances<'a>,
) -> Facts<'a> {
    let Some(builtin) = context.builtin_of(declaration) else {
        return Facts {
            effects: IndexMap::from_iter([(Effect::Unknown, None)]),
            ..Facts::default()
        };
    };
    let own = if circumstances.is_excepted {
        builtin.excepted_effects()
    } else {
        &builtin.effects
    };
    let mut effects = own.to_vec();
    if !builtin.mutates.is_empty() && !circumstances.is_on_own_object {
        effects.push(Effect::SideEffect);
    }
    if !circumstances.cannot_throw && context.can_throw(Some(&builtin), None) {
        effects.push(Effect::Throws);
    }
    Facts {
        effects: effects.into_iter().map(|effect| (effect, None)).collect(),
        ..Facts::default()
    }
}
