//! What an expression can evaluate to, as far as that can be called.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use indexmap::IndexMap;
use pure_typescript::Node;
use rustc_hash::{FxBuildHasher, FxHashMap, FxHasher};

use super::Given;
use crate::context::Context;
use crate::syntax::is_within;

/// Something that an expression can evaluate to, if that is a function.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target<'a> {
    Function(FunctionTarget<'a>),
    /// It gives the global object, and does nothing else.
    Pure,
    Parameter(ParameterTarget<'a>),
    /// A method that every text, number or list has, of a value that is nothing more than that.
    Data,
    Unresolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FunctionTarget<'a> {
    pub declaration: Node<'a>,
    /// Whether the code that created this function reports what is in the objects
    /// that were passed to the functions around it.
    pub is_created: bool,
    /// Whether it got arguments before this call, from `bind`.
    pub is_bound: bool,
    /// What the parameters of the functions around it stand for, as far as known.
    pub env: Option<Environment<'a>>,
}

/// It was passed to the function that is being analyzed, or to one around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParameterTarget<'a> {
    pub declaration: Node<'a>,
    /// It was in an object or list that was passed.
    pub is_inside: bool,
    /// It is what a method such as `map` takes from that list.
    pub is_element: bool,
    /// That of the method, if one is called: `go` in `robot.go()`.
    pub name: Option<&'a str>,
    /// Whether the name is called on the parameter itself.
    pub is_direct: bool,
    /// It is a method of what such a method gave, as `trim` in `text.slice(1).trim()`.
    /// That is only known if `text` is a text or a list of those.
    pub is_from_result: bool,
    /// That is a new list, which may be changed.
    pub is_new: bool,
}

impl<'a> ParameterTarget<'a> {
    pub fn of(declaration: Node<'a>, is_inside: bool) -> Self {
        Self {
            declaration,
            is_inside,
            is_element: false,
            name: None,
            is_direct: false,
            is_from_result: false,
            is_new: false,
        }
    }
}

impl<'a> From<ParameterTarget<'a>> for Target<'a> {
    fn from(target: ParameterTarget<'a>) -> Self {
        Self::Parameter(target)
    }
}

impl<'a> Target<'a> {
    pub fn of(declaration: Node<'a>) -> Self {
        Self::Function(FunctionTarget {
            declaration,
            is_created: false,
            is_bound: false,
            env: None,
        })
    }

    pub fn function(&self) -> Option<&FunctionTarget<'a>> {
        match self {
            Self::Function(target) => Some(target),
            _ => None,
        }
    }

    pub fn parameter(&self) -> Option<&ParameterTarget<'a>> {
        match self {
            Self::Parameter(target) => Some(target),
            _ => None,
        }
    }

    /// The declaration, if it is a function.
    pub fn declaration(&self) -> Option<Node<'a>> {
        self.function().map(|target| target.declaration)
    }

    pub fn is_unresolved(&self) -> bool {
        matches!(self, Self::Unresolved)
    }

    /// Whether it is a function with code that can be read.
    pub fn has_body(&self) -> bool {
        self.declaration()
            .is_some_and(|declaration| declaration.body().is_some())
    }
}

pub type Targets<'a> = Rc<[Target<'a>]>;

/// What an expression can be.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Value<'a> {
    /// The functions that this can be.
    pub targets: Targets<'a>,
    /// The functions that those keep and may call.
    pub captured: Targets<'a>,
}

impl<'a> Value<'a> {
    pub fn new(targets: impl Into<Targets<'a>>, captured: impl Into<Targets<'a>>) -> Self {
        Self {
            targets: targets.into(),
            captured: captured.into(),
        }
    }

    pub fn from(targets: impl Into<Targets<'a>>) -> Self {
        Self::new(targets, [])
    }

    pub fn nothing() -> Self {
        Self::from([])
    }

    pub fn data() -> Self {
        Self::from([Target::Data])
    }

    pub fn unresolved() -> Self {
        Self::from([Target::Unresolved])
    }

    pub fn of(declaration: Node<'a>) -> Self {
        Self::from([Target::of(declaration)])
    }

    pub fn merge(values: impl IntoIterator<Item = Self>) -> Self {
        let mut values = values.into_iter();
        let Some(first) = values.next() else {
            return Self::nothing();
        };
        let mut targets = first.targets.to_vec();
        let mut captured = first.captured.to_vec();
        for value in values {
            targets.extend(value.targets.iter().cloned());
            captured.extend(value.captured.iter().cloned());
        }
        Self::new(targets, unique(captured))
    }

    /// Everything that can run when it is called.
    pub fn all(&self) -> Targets<'a> {
        if self.captured.is_empty() {
            return self.targets.clone();
        }
        unique(self.targets.iter().chain(&*self.captured).cloned()).into()
    }

    pub fn is_unresolved(&self) -> bool {
        self.targets.iter().any(Target::is_unresolved)
    }

    /// Whether nothing at all is known about it.
    pub fn is_unknown(&self) -> bool {
        self.captured.is_empty() && matches!(&*self.targets, [Target::Unresolved])
    }

    /// The same functions, after arguments were bound to them.
    pub fn bound(&self) -> Self {
        let bind = |target: &Target<'a>| match target {
            Target::Function(function) => Target::Function(FunctionTarget {
                is_bound: true,
                ..function.clone()
            }),
            other => other.clone(),
        };
        Self {
            targets: self.targets.iter().map(bind).collect(),
            captured: self.captured.clone(),
        }
    }
}

/// What tells targets apart that would not be analyzed in the same way.
#[derive(PartialEq, Eq, Hash)]
pub(super) enum Key<'a> {
    Function(Node<'a>),
    Parameter(Node<'a>),
    Inside(Node<'a>, Option<&'a str>, Way),
    Pure,
    Data,
    Unresolved,
}

#[derive(PartialEq, Eq, Hash)]
pub(super) enum Way {
    Part,
    Itself,
    Result,
}

pub(super) fn key_of<'a>(target: &Target<'a>) -> Key<'a> {
    match target {
        Target::Function(target) => Key::Function(target.declaration),
        Target::Pure => Key::Pure,
        Target::Data => Key::Data,
        Target::Unresolved => Key::Unresolved,
        Target::Parameter(target) if !target.is_inside => Key::Parameter(target.declaration),
        Target::Parameter(target) => {
            let (name, way) = if target.is_from_result {
                (Some(target.name.unwrap_or_default()), Way::Result)
            } else if target.is_direct {
                (target.name, Way::Itself)
            } else {
                (target.name, Way::Part)
            };
            Key::Inside(target.declaration, name, way)
        }
    }
}

/// Without those that would be analyzed in the same way.
pub fn unique<'a>(targets: impl IntoIterator<Item = Target<'a>>) -> Vec<Target<'a>> {
    let mut by_key: IndexMap<Key<'a>, Target<'a>, FxBuildHasher> = IndexMap::default();
    for target in targets {
        let is_better = matches!(&target, Target::Function(target) if !target.is_created);
        let key = key_of(&target);
        if is_better || !by_key.contains_key(&key) {
            by_key.insert(key, target);
        }
    }
    by_key.into_values().collect()
}

/// What was passed for a parameter: the function that it is, or the functions inside of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding<'a> {
    pub value: Value<'a>,
    pub inside: Targets<'a>,
    /// The argument itself, if the parameter always is that.
    pub argument: Option<BoundArgument<'a>>,
    /// For a parameter of a callback: what the function that calls it says about it.
    pub given: Option<Rc<[Given<'a>]>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoundArgument<'a> {
    pub expression: Node<'a>,
    pub context: Context<'a>,
    pub env: Option<Environment<'a>>,
}

/// What the parameters of functions stand for in one call. [`EnvironmentMemory`] makes sure that
/// equal ones are the same object, so it is only compared by that.
#[derive(Clone, Debug)]
pub struct Environment<'a>(Rc<Known<'a>>);

#[derive(Debug)]
struct Known<'a> {
    bindings: Bindings<'a>,
    /// How many described functions gave each other callbacks to get here.
    depth: usize,
    /// The functions that are called to get here. Each is only followed once, or it could go on forever.
    runs: Runs<'a>,
}

type Runs<'a> = Rc<[Node<'a>]>;

pub type Bindings<'a> = IndexMap<Node<'a>, Rc<Binding<'a>>, FxBuildHasher>;

impl PartialEq for Environment<'_> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Environment<'_> {}

impl Hash for Environment<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.0).hash(state);
    }
}

impl<'a> Environment<'a> {
    pub fn runs(&self) -> Runs<'a> {
        self.0.runs.clone()
    }

    /// The functions that are called to get to a function that is called from here.
    /// `None` if that is one of those.
    pub fn runs_with(caller: Option<&Self>, declaration: Node<'a>) -> Option<Runs<'a>> {
        let runs = caller.map_or(&[][..], |caller| &caller.0.runs);
        (!runs.contains(&declaration)).then(|| runs.iter().copied().chain([declaration]).collect())
    }

    pub fn get(&self, parameter: Node<'a>) -> Option<&Rc<Binding<'a>>> {
        self.0.bindings.get(&parameter)
    }

    pub fn bindings(&self) -> &Bindings<'a> {
        &self.0.bindings
    }

    pub fn depth(&self) -> usize {
        self.0.depth
    }

    /// Whether something in it is what a described function gives, so that it says more than nothing.
    pub fn has_given(&self) -> bool {
        self.bindings()
            .values()
            .any(|binding| binding.given.is_some())
    }
}

impl PartialEq for Known<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.depth == other.depth
            && self.runs == other.runs
            // Also in the same order, which is that in which functions are reported.
            && self.bindings.iter().eq(&other.bindings)
    }
}

impl Known<'_> {
    /// Not of everything in it, but enough to tell most of them apart.
    fn short_hash(&self) -> u64 {
        let mut state = FxHasher::default();
        self.depth.hash(&mut state);
        self.runs.hash(&mut state);
        for (parameter, binding) in &self.bindings {
            parameter.hash(&mut state);
            let argument = binding.argument.as_ref();
            argument
                .map(|argument| (argument.expression, &argument.env))
                .hash(&mut state);
            for target in binding.value.targets.iter().chain(&*binding.inside) {
                key_of(target).hash(&mut state);
            }
        }
        state.finish()
    }
}

/// All environments, by their short hash.
#[derive(Default)]
pub struct EnvironmentMemory<'a> {
    all: RefCell<FxHashMap<u64, Vec<Environment<'a>>>>,
}

impl<'a> EnvironmentMemory<'a> {
    /// It is the same object each time for the same content. Answers are remembered by that,
    /// and how large a circle of questions is depends on how many different ones there are.
    pub fn of(&self, bindings: Bindings<'a>, depth: usize, runs: Runs<'a>) -> Environment<'a> {
        let known = Known {
            bindings,
            depth,
            runs,
        };
        let mut all = self.all.borrow_mut();
        let alike = all.entry(known.short_hash()).or_default();
        if let Some(same) = alike.iter().find(|other| *other.0 == known) {
            return same.clone();
        }
        let new = Environment(Rc::new(known));
        alike.push(new.clone());
        new
    }

    /// What a function can use of what is known, so without what only another
    /// function gets.
    pub fn scoped_to(
        &self,
        declaration: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<Environment<'a>> {
        let env = env?;
        let entries: Bindings<'a> = env
            .bindings()
            .iter()
            .filter(|(parameter, _)| is_within(declaration, parameter.outer()))
            .map(|(&parameter, binding)| (parameter, binding.clone()))
            .collect();
        if entries.is_empty() {
            return None;
        }
        if entries.len() == env.bindings().len() {
            return Some(env.clone());
        }
        Some(self.of(entries, env.depth(), env.runs()))
    }

    /// What is known in both.
    pub fn joined(&self, outer: &Environment<'a>, inner: &Environment<'a>) -> Environment<'a> {
        let mut all = outer.bindings().clone();
        for (&parameter, binding) in inner.bindings() {
            all.insert(parameter, binding.clone());
        }
        let (runs, inner_runs) = (outer.runs(), inner.runs());
        let others = inner_runs.iter().filter(|run| !runs.contains(run));
        let runs = runs.iter().chain(others).copied().collect();
        self.of(all, inner.depth(), runs)
    }
}
