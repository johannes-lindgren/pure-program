//! Finds out whether code may change an object: only if the same run of that code
//! created it. A run is a call of a function, with everything that it calls, or
//! the import of a module.
//!
//! It does not matter whether the object has been handed to others in between:
//! whoever keeps it for later has a side effect of its own.

use std::cell::{Cell, RefCell};
use std::cell::OnceCell;
use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Memory, Node, Symbol};
use rustc_hash::{FxBuildHasher, FxHashMap};

use crate::callees::Environment;
use crate::context::Context;
use crate::syntax::unwrap;
use crate::time_limit::OnDrop;

mod contents;
mod fields;
mod fixed_lists;
mod given;
mod inside;
mod keys;
mod later;
mod nodes;
mod prototypes;
mod references;
mod results;
mod this;
mod written;

pub use fields::run_around;
use inside::Key;
pub use references::Assignments;
pub use this::{is_deferred, object_of_call, receiver_of};
pub use written::{Write, Written, is_pattern_target};

/// What an object was passed as, so that it is up to the caller whether it may be
/// changed: parameters, or for `this` the function itself. If there is nothing,
/// the run created the object.
pub type Sources<'a> = Rc<IndexSet<Node<'a>, FxBuildHasher>>;

/// `None` if the object is, or may be, from somewhere else.
pub type Owners<'a> = Option<Sources<'a>>;

fn created<'a>() -> Owners<'a> {
    Some(Rc::default())
}

/// What an answer is about: a function or module, or one call of it.
#[derive(Clone, PartialEq, Eq, Hash)]
enum About<'a> {
    Run(Node<'a>),
    Call(Environment<'a>),
}

/// What is remembered for one program.
#[derive(Default)]
pub struct ProgramOwners<'a> {
    inherited_names: OnceCell<Rc<[&'a str]>>,
    new_prototypes: Memory<bool, bool>,
}

#[derive(Default)]
pub struct OwnerMemory<'a> {
    /// The answers that do not depend on an assumption.
    answers: Memory<(About<'a>, Node<'a>), Owners<'a>>,
    /// Whether every object with the property of this name gets an own object for it.
    own_objects: Memory<Symbol<'a>, bool>,
    /// What the calls give for a parameter that is the name of a property.
    given_keys: Memory<Node<'a>, Option<Rc<[&'a str]>>>,
    /// Whether a function uses the prototype of what it gets for a parameter.
    uses_prototype: Memory<Node<'a>, bool>,
    fixed_lists: Memory<Node<'a>, bool>,
    replaces_this: Memory<Node<'a>, bool>,
    references: references::ReferenceMemory<'a>,
}

/// To end circles.
struct Circles<'a> {
    /// The expressions that are being looked at, and how deep each of them is.
    active: RefCell<FxHashMap<Node<'a>, usize>>,
    /// The least deep of these that an answer was assumed for.
    assumed: Cell<usize>,
}

#[derive(Clone)]
struct Question<'a, 'c> {
    context: Context<'a>,
    /// The function that is called, or the module that is imported.
    run: Node<'a>,
    /// What the parameters of the run stand for, if this is about one call of it.
    env: Option<Environment<'a>>,
    circles: &'c Circles<'a>,
}

impl<'a> Context<'a> {
    pub fn owners_of(self, run: Node<'a>, expression: Node<'a>) -> Owners<'a> {
        self.owners_in(run, expression, None)
    }

    /// The same for one call of the run.
    pub fn owners_in(
        self,
        run: Node<'a>,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Owners<'a> {
        let circles = Circles {
            active: RefCell::default(),
            assumed: Cell::new(usize::MAX),
        };
        let question = Question {
            context: self,
            run,
            env: env.cloned(),
            circles: &circles,
        };
        question.owners(expression)
    }

    /// Whether a run created an object.
    pub fn is_created_by(self, run: Node<'a>, expression: Node<'a>) -> bool {
        self.owners_of(run, expression)
            .is_some_and(|sources| sources.is_empty())
    }
}

impl<'a> Question<'a, '_> {
    fn owners(&self, expression: Node<'a>) -> Owners<'a> {
        let node = unwrap(expression);
        self.answer_once(node, || self.owners_of_node(node))
    }

    /// Remembers the answer about a node, and ends circles.
    fn answer_once(&self, node: Node<'a>, find: impl FnOnce() -> Owners<'a>) -> Owners<'a> {
        let Circles { active, assumed } = self.circles;
        // A value that comes from itself adds nothing: `var Action = fill(Action || {})`.
        if let Some(&known) = active.borrow().get(&node) {
            assumed.set(assumed.get().min(known));
            return created();
        }
        // With an environment, there is only one run.
        let about = match &self.env {
            Some(env) => About::Call(env.clone()),
            None => About::Run(self.run),
        };
        let answers = &self.context.shared.owners.answers;
        let key = (about, node);
        if let Some(known) = answers.known(&key) {
            return known;
        }
        let before = assumed.get();
        let depth = active.borrow().len();
        assumed.set(usize::MAX);
        active.borrow_mut().insert(node, depth);
        let _done = OnDrop(|| {
            active.borrow_mut().remove(&node);
            assumed.set(assumed.get().min(before));
        });
        let answer = find();
        if assumed.get() >= depth {
            assumed.set(usize::MAX);
            answers.know(key, answer.clone());
        }
        answer
    }

    fn all_owners(&self, expressions: impl IntoIterator<Item = Node<'a>>) -> Owners<'a> {
        let mut all = IndexSet::default();
        let mut is_empty = true;
        for expression in expressions {
            is_empty = false;
            all.extend(self.owners(expression)?.iter().copied());
        }
        (!is_empty).then(|| Rc::new(all))
    }

    fn with_context(&self, context: Context<'a>) -> Self {
        Self {
            context,
            ..self.clone()
        }
    }
}
