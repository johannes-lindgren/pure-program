//! What a function does with what was passed to it, or to a function around it.

use crate::ownership::object_of_call;
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Memory, Node, SyntaxKind as K, Visit};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use super::data::list_changed_by;
use super::passed::Receivers;
use super::{CalledName, NamesCalled, Target, Value};
use crate::builtins::objects_at;
use crate::context::Context;
use crate::effects::Place;
use crate::syntax::{
    arguments_of, assignment_targets, decorators_of, function_around, is_call, is_function_literal,
    is_indirect, is_only_type, is_property_or_element, is_within, unwrap,
};

/// Something that a function can do with a parameter, or with what is in it.
/// It can also be about `this`, for which the function itself stands.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ParameterKey<'a> {
    /// Calling it.
    Itself(Node<'a>),
    /// Calling the functions in the object or list that it is.
    Inside(Node<'a>),
    /// Calling methods of what a method of the parameter gave.
    Result(Node<'a>),
    /// Changing that object.
    Changed(Node<'a>),
    /// Passing it to a function that was passed in too. That can call it, if
    /// it is a function. So this only matters for what is known to be one.
    PassedOn(Node<'a>),
    InsidePassedOn(Node<'a>),
}

impl<'a> ParameterKey<'a> {
    pub fn of(parameter: Node<'a>, is_inside: bool) -> Self {
        if is_inside {
            Self::Inside(parameter)
        } else {
            Self::Itself(parameter)
        }
    }

    fn passed_on(parameter: Node<'a>, is_inside: bool) -> Self {
        if is_inside {
            Self::InsidePassedOn(parameter)
        } else {
            Self::PassedOn(parameter)
        }
    }

    fn is_inside(self) -> bool {
        matches!(self, Self::Inside(_) | Self::Result(_))
    }

    fn all(parameter: Node<'a>) -> [Self; 6] {
        [
            Self::Itself(parameter),
            Self::Inside(parameter),
            Self::Result(parameter),
            Self::Changed(parameter),
            Self::PassedOn(parameter),
            Self::InsidePassedOn(parameter),
        ]
    }
}

/// Whether a function does something.
type Question<'a> = (Node<'a>, Wanted<'a>);

/// What to look for in a function.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Wanted<'a> {
    One(ParameterKey<'a>),
    /// Calling anything that was inside an object or list, for which the function
    /// that passes it has to look inside.
    AnyInside,
}

impl<'a> Wanted<'a> {
    fn has(self, key: ParameterKey<'a>) -> bool {
        match self {
            Self::One(wanted) => wanted == key,
            Self::AnyInside => key.is_inside(),
        }
    }
}

type Set<Item> = IndexSet<Item, FxBuildHasher>;
type Names<'a> = FxHashMap<ParameterKey<'a>, NamesCalled<'a>>;

#[derive(Default)]
pub struct UseMemory<'a> {
    uses: Memory<Node<'a>, Rc<Uses<'a>>>,
    calls: Memory<Question<'a>, bool>,
    receivers: Memory<(Node<'a>, Value<'a>), Receivers>,
}

#[derive(Default)]
struct Uses<'a> {
    called: FxHashSet<ParameterKey<'a>>,
    /// Of what is inside something that was passed, the names of the methods that it calls.
    names: Names<'a>,
    /// This can grow while it is being found.
    more: Rc<MoreUses<'a>>,
}

#[derive(Default)]
struct MoreUses<'a> {
    /// Functions that it calls or passes along, and that can use the same parameters.
    functions: RefCell<Set<Node<'a>>>,
    /// What it passes on to other functions.
    passed_on: RefCell<Vec<Rc<PassedOn<'a>>>>,
    /// Every place that changes an object, or can.
    changes: RefCell<Vec<Change<'a>>>,
}

struct PassedOn<'a> {
    keys: Vec<ParameterKey<'a>>,
    to: Node<'a>,
    r#as: ParameterKey<'a>,
    condition: Condition<'a>,
}

/// When it matters that something is passed on.
#[derive(Clone)]
enum Condition<'a> {
    Always,
    UnlessHarmless(Rc<LazyReceivers<'a>>),
    IfHarmful(Rc<LazyReceivers<'a>>),
}

impl Condition<'_> {
    fn is_met(&self) -> bool {
        match self {
            Self::Always => true,
            Self::UnlessHarmless(receivers) => receivers.get() != Receivers::Harmless,
            Self::IfHarmful(receivers) => {
                matches!(receivers.get(), Receivers::Harmful | Receivers::Certain)
            }
        }
    }
}

/// Finds out only if it is needed what a call can do with the functions that it passes on.
pub(super) struct LazyReceivers<'a> {
    context: Context<'a>,
    call: Node<'a>,
    callee: Value<'a>,
}

impl<'a> LazyReceivers<'a> {
    pub fn new(context: Context<'a>, call: Node<'a>, callee: &Value<'a>) -> Self {
        Self {
            context,
            call,
            callee: callee.clone(),
        }
    }

    pub fn get(&self) -> Receivers {
        // If this depends on itself, assume the worst.
        let worst = || Receivers::Harmful;
        let key = (self.call, self.callee.clone());
        let known = &self.context.data().callees.uses.receivers;
        known.get_or(key, worst, || {
            self.context.receivers_in(self.call, &self.callee)
        })
    }
}

/// A place in a function where an object is changed, or where another function gets it.
#[derive(Clone, Copy, Debug)]
pub enum Change<'a> {
    Object {
        object: Node<'a>,
        /// Only if this function changes what it gets for that parameter or `this`.
        by: Option<(Node<'a>, Node<'a>)>,
    },
    /// A function that something else calls, so that it is not clear what it gets.
    Callback {
        declaration: Node<'a>,
        site: Node<'a>,
        is_on_new_object: bool,
    },
    /// The fields of the class run too.
    Instance { site: Node<'a> },
}

struct Step<'a> {
    declaration: Node<'a>,
    key: Wanted<'a>,
    from: Option<usize>,
}

impl<'a> Context<'a> {
    /// Whether a function calls something that was passed to it, or to a function
    /// around it, or does something else with it. It can do so through other functions.
    pub fn calls(self, declaration: Node<'a>, key: ParameterKey<'a>) -> bool {
        self.does(declaration, Wanted::One(key))
    }

    pub fn calls_inside(self, declaration: Node<'a>) -> bool {
        self.does(declaration, Wanted::AnyInside)
    }

    /// Whether a function passes this parameter, or what is inside of it, on to a function that was passed in.
    pub fn passes_on(self, declaration: Node<'a>, parameter: Node<'a>, is_inside: bool) -> bool {
        self.calls(declaration, ParameterKey::passed_on(parameter, is_inside))
    }

    /// Whether a function changes the object that is passed for this parameter, or as `this`.
    pub fn changes(self, declaration: Node<'a>, source: Node<'a>) -> bool {
        self.calls(declaration, ParameterKey::Changed(source))
    }

    /// Whether a function changes an argument, or can call a function that is inside of one. A caller that only knows the name of the function reports neither.
    pub fn uses_what_it_gets(self, declaration: Node<'a>) -> bool {
        declaration.body().is_some()
            && (self.uses_arguments(declaration)
                || declaration.parameters().iter().any(|parameter| {
                    self.changes(declaration, parameter)
                        || self.calls(declaration, ParameterKey::Inside(parameter))
                }))
    }

    /// Includes what the callbacks that are written in the function do, but not what the functions do that it calls.
    pub fn changes_made_in(self, declaration: Node<'a>) -> Vec<Change<'a>> {
        self.uses_of(declaration).more.changes.borrow().clone()
    }

    fn does(self, declaration: Node<'a>, key: Wanted<'a>) -> bool {
        // Most functions only do what is in their own code, and then there is no need to remember more. In a
        // circle, what is known of that code can still change.
        let context = self.context_of(declaration.file);
        if let Some(uses) = context.data().callees.uses.uses.settled(&declaration) {
            if uses.called.iter().any(|&other| key.has(other)) {
                return true;
            }
            if uses.more.is_complete_for(key) {
                return false;
            }
        }
        let known = &self.data().callees.uses.calls;
        known.get_with_others((declaration, key), || self.finds_use(declaration, key))
    }

    /// Also gives the same answer for the other functions that this depends on.
    fn finds_use(
        self,
        declaration: Node<'a>,
        key: Wanted<'a>,
    ) -> (bool, Vec<(Question<'a>, bool)>) {
        let known = &self.data().callees.uses.calls;
        // Not a recursive function, because functions can pass a callback on many times.
        let mut steps = vec![Step {
            declaration,
            key,
            from: None,
        }];
        let mut seen = Set::default();
        let mut index = 0;
        while let Some(&Step {
            declaration, key, ..
        }) = steps.get(index)
        {
            let step = index;
            index += 1;
            if !seen.insert((declaration, key)) {
                continue;
            }
            let result = known.known(&(declaration, key));
            if result == Some(false) {
                continue;
            }
            let uses = self.context_of(declaration.file).uses_of(declaration);
            if result == Some(true) || uses.called.iter().any(|&other| key.has(other)) {
                let mut others = vec![];
                let mut found = Some(step);
                while let Some(step) = found.map(|index| &steps[index]) {
                    others.push(((step.declaration, step.key), true));
                    found = step.from;
                }
                return (true, others);
            }
            uses.more.each_function(|other| {
                steps.push(Step {
                    declaration: other,
                    key,
                    from: Some(step),
                });
            });
            uses.more.each_passed(
                |keys| keys.iter().any(|&each| key.has(each)),
                |to, r#as| {
                    steps.push(Step {
                        declaration: to,
                        key: Wanted::One(r#as),
                        from: Some(step),
                    });
                },
            );
        }
        (false, seen.into_iter().map(|step| (step, false)).collect())
    }

    /// The names of the methods that a function calls of what is inside this parameter, also through other functions.
    pub fn names_called(self, declaration: Node<'a>, parameter: Node<'a>) -> NamesCalled<'a> {
        let first = (declaration, ParameterKey::Inside(parameter));
        let mut all = IndexSet::default();
        let mut steps = vec![first];
        let mut seen = FxHashSet::default();
        let mut index = 0;
        while let Some(&step) = steps.get(index) {
            index += 1;
            if !seen.insert(step) {
                continue;
            }
            let (declaration, key) = step;
            let uses = self.context_of(declaration.file).uses_of(declaration);
            if uses.called.contains(&key) {
                let Some(NamesCalled::Some(found)) = uses.names.get(&key) else {
                    return NamesCalled::Any;
                };
                // What another function gets can be a part of the argument.
                for &name in found {
                    all.insert(name);
                    all.insert(if step == first { name } else { name.in_part() });
                }
            }
            uses.more.each_function(|other| steps.push((other, key)));
            uses.more.each_passed(
                |keys| keys.contains(&key),
                |to, r#as| steps.push((to, r#as)),
            );
        }
        NamesCalled::Some(all)
    }

    fn uses_of(self, declaration: Node<'a>) -> Rc<Uses<'a>> {
        let known = &self.data().callees.uses.uses;
        if declaration.body().is_none() {
            return Rc::default();
        }
        if let Some(known) = known.known(&declaration) {
            return known;
        }
        // If finding out what is called here depends on the answer, assume that it calls everything.
        let parameters: Vec<_> = declaration
            .ancestors()
            .filter(|node| node.kind().is_function_like())
            .flat_map(|function| std::iter::once(function).chain(function.parameters().iter()))
            .collect();
        let more = Rc::new(MoreUses::default());
        let called: FxHashSet<_> = parameters
            .iter()
            .flat_map(|&parameter| ParameterKey::all(parameter))
            .collect();
        let assumed = || {
            Rc::new(Uses {
                called: called.clone(),
                names: Names::default(),
                more: more.clone(),
            })
        };
        let find = || {
            if self.is_out_of_time() {
                return assumed();
            }
            let outermost = declaration
                .ancestors()
                .filter(|node| node.kind().is_function_like())
                .last()
                .unwrap_or(declaration);
            let mut search = Search {
                context: self,
                declaration,
                outermost,
                parameters,
                called: FxHashSet::default(),
                names: Names::default(),
                more: more.clone(),
                kept: FxHashSet::default(),
            };
            let is_done = catch_unwind(AssertUnwindSafe(|| search.visit(declaration))).is_ok();
            if !is_done {
                return assumed();
            }
            Rc::new(Uses {
                called: search.called,
                names: search.names,
                more: more.clone(),
            })
        };
        known.get_or(declaration, assumed, find)
    }

    /// The lowest number that an index can be, as far as that is clear: 1 in `for (let i = 1; i < length; i++)`.
    fn lowest_index(self, index: Node<'a>) -> usize {
        let number = |node: Node<'a>| {
            Some(node)
                .filter(|node| node.is(K::NumericLiteral))
                .and_then(|node| node.text().parse().ok())
        };
        let node = unwrap(index);
        if node.is(K::NumericLiteral) {
            return number(node).unwrap_or(0);
        }
        if !node.is(K::Identifier) {
            return 0;
        }
        let variable = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|variable| variable.is(K::VariableDeclaration));
        let Some((variable, first)) =
            variable.and_then(|variable| Some((variable, number(variable.initializer()?)?)))
        else {
            return 0;
        };
        let mut is_only_raised = true;
        let around = function_around(variable).unwrap_or_else(|| variable.file.root());
        around.visit(&mut |node| {
            for target in assignment_targets(node).into_iter().map(unwrap) {
                let is_it = target.is(K::Identifier)
                    && self
                        .symbol_of(target)
                        .and_then(|symbol| symbol.value_declaration())
                        == Some(variable);
                if is_it {
                    is_only_raised &= matches!(
                        node.kind(),
                        K::PostfixUnaryExpression | K::PrefixUnaryExpression
                    ) && node.operator() == K::PlusPlusToken;
                }
            }
            Visit::Continue
        });
        if is_only_raised { first } else { 0 }
    }

    /// `list[index] = arguments[index]`, for a list that the same function creates.
    fn is_put_in_own_list(self, value: Node<'a>) -> bool {
        let parent = value.outer();
        if !parent.is(K::BinaryExpression)
            || parent.right() != value
            || parent.operator() != K::EqualsToken
            || !parent.outer().is(K::ExpressionStatement)
        {
            return false;
        }
        let place = unwrap(parent.left());
        let list = Some(place)
            .filter(|place| {
                place.is(K::ElementAccessExpression) && place.expression().is(K::Identifier)
            })
            .and_then(|place| self.symbol_of(place.expression())?.value_declaration())
            .filter(|&list| {
                list.is(K::VariableDeclaration) && function_around(list) == function_around(value)
            });
        list.and_then(|list| list.initializer())
            .map(unwrap)
            .is_some_and(|created| match created.kind() {
                K::ArrayLiteralExpression => true,
                K::CallExpression | K::NewExpression => {
                    let callee = created.expression();
                    callee.is(K::Identifier) && callee.text() == "Array"
                }
                _ => false,
            })
    }

    /// Whether a value is kept in a variable that is only returned, or passed to functions that were passed in too.
    pub fn is_only_passed_on(self, value: Node<'a>) -> bool {
        let parent = value.outer();
        // What calls the function or the list gets something unknown, and that is an error by itself.
        if parent.is(K::PropertyAssignment) && parent.outer().outer().is(K::ReturnStatement) {
            return true;
        }
        if parent.is(K::ReturnStatement) || self.is_put_in_own_list(value) {
            return true;
        }
        let is_variable = parent.is(K::VariableDeclaration)
            && parent.initializer() == Some(value)
            && parent.name().is_some_and(|name| name.is(K::Identifier));
        is_variable
            && self.references_to(parent).iter().all(|&reference| {
                let user = reference.outer();
                if user == parent || user.is(K::ReturnStatement) {
                    return true;
                }
                let is_assigned = user.is(K::BinaryExpression)
                    && user.operator() == K::EqualsToken
                    && user.left() == reference;
                if is_assigned {
                    return user.outer().is(K::ExpressionStatement);
                }
                user.is(K::CallExpression)
                    && user.arguments().position(reference).is_some()
                    && is_arguments_element(user.expression())
            })
    }
}

impl<'a> MoreUses<'a> {
    /// Whether other functions do nothing with this.
    fn is_complete_for(&self, key: Wanted<'a>) -> bool {
        self.functions.borrow().is_empty()
            && !self
                .passed_on
                .borrow()
                .iter()
                .any(|passed| passed.keys.iter().any(|&each| key.has(each)))
    }

    // Finding out more about these can add others, so nothing stays borrowed.
    fn each_function(&self, mut run: impl FnMut(Node<'a>)) {
        let mut index = 0;
        loop {
            let next = self.functions.borrow().get_index(index).copied();
            let Some(function) = next else { break };
            run(function);
            index += 1;
        }
    }

    fn each_passed(
        &self,
        is_meant: impl Fn(&[ParameterKey<'a>]) -> bool,
        mut run: impl FnMut(Node<'a>, ParameterKey<'a>),
    ) {
        let mut index = 0;
        loop {
            let next = self.passed_on.borrow().get(index).cloned();
            let Some(passed) = next else { break };
            if is_meant(&passed.keys) && passed.condition.is_met() {
                run(passed.to, passed.r#as);
            }
            index += 1;
        }
    }
}

pub fn is_arguments_element(node: Node) -> bool {
    node.is(K::ElementAccessExpression)
        && node.expression().is(K::Identifier)
        && node.expression().text() == "arguments"
}

/// Whether a function is an argument of a call, or called where it is written. It counts as a part of the function around it.
pub fn is_run_in_place(node: Node) -> bool {
    if !is_function_literal(node) {
        return false;
    }
    let mut expression = node;
    while expression.outer().kind().is_expression() && unwrap(expression.outer()) == node {
        expression = expression.outer();
    }
    let parent = expression.outer();
    matches!(parent.kind(), K::CallExpression | K::NewExpression)
        && (parent.expression() == expression || parent.arguments().position(expression).is_some())
}

/// Goes through a function to find what it uses.
struct Search<'a> {
    context: Context<'a>,
    declaration: Node<'a>,
    outermost: Node<'a>,
    parameters: Vec<Node<'a>>,
    called: FxHashSet<ParameterKey<'a>>,
    names: Names<'a>,
    more: Rc<MoreUses<'a>>,
    /// The functions that a call does not run, but only keeps.
    kept: FxHashSet<Node<'a>>,
}

fn keys_of<'a>(targets: &[Target<'a>]) -> Vec<ParameterKey<'a>> {
    let parameters = targets.iter().filter_map(Target::parameter);
    parameters
        .flat_map(|target| {
            let parameter = target.declaration;
            if target.is_from_result {
                vec![
                    ParameterKey::Inside(parameter),
                    ParameterKey::Result(parameter),
                ]
            } else {
                vec![ParameterKey::of(parameter, target.is_inside)]
            }
        })
        .collect()
}

fn result_keys_of<'a>(targets: &[Target<'a>]) -> Vec<ParameterKey<'a>> {
    let parameters = targets.iter().filter_map(Target::parameter);
    parameters
        .map(|target| ParameterKey::Result(target.declaration))
        .collect()
}

impl<'a> Search<'a> {
    /// If it is not known which function an argument is, it can be one that was
    /// passed in under another name, as in `let result = value`.
    fn passed_on_keys(&self, argument: Node<'a>, targets: &[Target<'a>]) -> Vec<ParameterKey<'a>> {
        let mut keys: Vec<_> = targets
            .iter()
            .filter_map(Target::parameter)
            .map(|target| ParameterKey::passed_on(target.declaration, target.is_inside))
            .collect();
        if targets.iter().any(Target::is_unresolved) {
            let expression = if argument.is(K::SpreadElement) {
                argument.expression()
            } else {
                argument
            };
            let mut add = |owner: Node<'a>| {
                keys.push(ParameterKey::PassedOn(owner));
                keys.push(ParameterKey::InsidePassedOn(owner));
            };
            match self.context.owners_of(self.declaration, expression) {
                Some(owners) => owners.iter().copied().for_each(&mut add),
                None => self.parameters.iter().copied().for_each(&mut add),
            }
        }
        keys
    }

    fn add_called(&mut self, targets: &[Target<'a>]) {
        self.called.extend(keys_of(targets));
        for target in targets {
            match target {
                Target::Parameter(target) if target.is_inside => {
                    let key = ParameterKey::Inside(target.declaration);
                    let Some(name) = target.name else {
                        self.names.insert(key, NamesCalled::Any);
                        continue;
                    };
                    let known = match self.names.entry(key) {
                        Entry::Occupied(entry) => entry.into_mut(),
                        Entry::Vacant(entry) => entry.insert(NamesCalled::of(&[])),
                    };
                    if let NamesCalled::Some(names) = known {
                        names.insert(CalledName::of(name));
                        // `box.run()` does not call `box.run.run`.
                        if !target.is_direct {
                            names.insert(CalledName::of(name).in_part());
                        }
                    }
                }
                Target::Function(target)
                    if target.declaration != self.outermost
                        && is_within(target.declaration, self.outermost) =>
                {
                    self.more.functions.borrow_mut().insert(target.declaration);
                }
                _ => {}
            }
        }
    }

    fn changed_keys(&self, object: Node<'a>) -> Vec<ParameterKey<'a>> {
        let owners = self.context.owners_of(self.declaration, object);
        let owners = owners.iter().flat_map(|owners| owners.iter().copied());
        owners.map(ParameterKey::Changed).collect()
    }

    fn add_change(&self, change: Change<'a>) {
        self.more.changes.borrow_mut().push(change);
    }

    fn add_changed(&mut self, object: Node<'a>) {
        self.add_change(Change::Object { object, by: None });
        self.called.extend(self.changed_keys(object));
    }

    fn add_passed_on(
        &self,
        keys: Vec<ParameterKey<'a>>,
        to: Node<'a>,
        r#as: ParameterKey<'a>,
        condition: Condition<'a>,
    ) {
        if keys.is_empty() {
            return;
        }
        self.more.passed_on.borrow_mut().push(Rc::new(PassedOn {
            keys,
            to,
            r#as,
            condition,
        }));
    }

    /// An object that another function gets, for a parameter or as `this`.
    fn add_passed(&self, object: Node<'a>, by: Node<'a>, source: Node<'a>) {
        self.add_change(Change::Object {
            object,
            by: Some((by, source)),
        });
        let keys = self.changed_keys(object);
        self.add_passed_on(keys, by, ParameterKey::Changed(source), Condition::Always);
    }

    fn add_callbacks(&self, targets: &[Target<'a>], site: Node<'a>, is_on_new_object: bool) {
        for declaration in targets.iter().filter_map(Target::declaration) {
            self.add_change(Change::Callback {
                declaration,
                site,
                is_on_new_object,
            });
        }
    }

    fn visit_call(&mut self, call: Node<'a>) {
        let context = self.context;
        let callee = context.callee_of(call, None);
        if call.is(K::NewExpression) {
            self.add_change(Change::Instance { site: call });
        }
        self.add_callbacks(&callee.captured, call, false);
        let is_indirect = is_indirect(call);
        let unclear: Vec<_> = callee
            .targets
            .iter()
            .filter(|target| is_indirect || target.function().is_some_and(|target| target.is_bound))
            .cloned()
            .collect();
        self.add_callbacks(&unclear, call, false);
        for target in callee.targets.iter() {
            if matches!(target, Target::Data)
                && let Some(changed) = list_changed_by(call)
            {
                self.add_changed(changed);
            }
            let builtin = target
                .declaration()
                .and_then(|declaration| context.builtin_in(call, declaration));
            let Some(builtin) = builtin else { continue };
            let objects = objects_at(call, &builtin.mutates, builtin.rest);
            for object in objects.into_iter().flatten() {
                if !context.is_stateless_reg_exp(object) {
                    self.add_changed(object);
                }
            }
        }
        self.add_called(&callee.all());
        let receivers = Rc::new(LazyReceivers::new(context, call, &callee));
        if let Some(receiver) = object_of_call(call) {
            for target in callee.targets.iter().filter(|target| target.has_body()) {
                if let Some(declaration) = target.declaration() {
                    self.add_passed(receiver, declaration, declaration);
                }
            }
        }
        for given in context.given_to_callbacks(call, &callee) {
            if given.is_by_callback {
                self.add_called(&given.targets);
            }
            let keys = self.passed_on_keys(given.data, &given.targets);
            self.called.extend(keys);
        }
        for (index, argument) in arguments_of(call).into_iter().enumerate() {
            let values = if context.may_be_passed_function(argument, None) {
                context.functions_of(argument, None)
            } else {
                [].into()
            };
            let inside = context.functions_inside(argument, None);
            let part = Argument {
                call,
                argument,
                index,
                values: &values,
                inside: &inside,
                receivers: &receivers,
            };
            self.add_callbacks(&values, argument, false);
            self.add_callbacks(&inside, argument, false);
            for target in callee.targets.iter() {
                if target.has_body() {
                    self.visit_argument(target, &part);
                } else {
                    self.visit_argument_of_unread(target, &part);
                }
            }
            // It is simpler, and safe, to assume that other functions which are passed do run.
            if !self.is_only_kept(call, &callee, index) {
                let functions: Vec<_> = values
                    .iter()
                    .filter(|value| value.function().is_some())
                    .cloned()
                    .collect();
                self.add_called(&functions);
            }
        }
    }

    /// What a function that cannot be read does with an argument.
    fn visit_argument_of_unread(&mut self, target: &Target<'a>, part: &Argument<'a, '_>) {
        let context = self.context;
        let &Argument {
            call,
            argument,
            values,
            inside,
            ..
        } = part;
        // A function that was passed in too can do anything with it, also if this code does not know that it is a function.
        if target.parameter().is_some() {
            let keys = self.passed_on_keys(argument, &[values, inside].concat());
            self.called.extend(keys);
        }
        if context.is_assumed_called(call, target, argument) {
            self.add_called(values);
        }
        let Some(declaration) = target.declaration() else {
            return;
        };
        if context.is_called_inside(call, declaration, argument) {
            self.add_called(inside);
        }
        let Some(described) = context.effects_in(declaration) else {
            return;
        };
        let is_at = |places: &Option<Vec<Place>>| {
            places
                .as_ref()
                .is_some_and(|places| context.is_passed_at(call, described.rest, argument, places))
        };
        // The callers of this function cannot see what else is passed here.
        let is_harmful = matches!(
            part.receivers.get(),
            Receivers::Harmful | Receivers::Certain
        );
        for (places, targets) in [
            (&described.passes_on, values),
            (&described.passes_on_inside, inside),
        ] {
            if !is_at(places) {
                continue;
            }
            if is_harmful {
                self.add_called(targets);
            }
            let keys = self.passed_on_keys(argument, targets);
            self.called.extend(keys);
        }
    }

    /// What a function that can be read gets.
    fn visit_argument(&mut self, target: &Target<'a>, part: &Argument<'a, '_>) {
        let context = self.context;
        let &Argument {
            call,
            argument,
            index,
            values,
            inside,
            receivers,
        } = part;
        let Some(target) = target.function() else {
            return;
        };
        let to = target.declaration;
        if context.is_only_in_arguments(target, call, index) {
            if matches!(receivers.get(), Receivers::Harmful | Receivers::Certain) {
                self.add_called(values);
                self.add_called(inside);
            }
            let keys = self.passed_on_keys(argument, values);
            self.called.extend(keys);
            let keys = self.passed_on_keys(argument, inside);
            self.called.extend(keys);
        }
        let both = [inside, values].concat();
        let is_spread = argument.is(K::SpreadElement) || is_indirect(call);
        let all = if is_spread { &both[..] } else { values };
        for parameter in context.parameters_for(to, call, index) {
            let is_rest = parameter.dot_dot_dot_token().is_some();
            let itself = ParameterKey::of(parameter, is_rest);
            let itself_on = ParameterKey::passed_on(parameter, is_rest);
            let of_inside = ParameterKey::Inside(parameter);
            let inside_on = ParameterKey::InsidePassedOn(parameter);
            let unless_harmless = Condition::UnlessHarmless(receivers.clone());
            // Then the callers of this function cannot see what calls it.
            let if_harmful = Condition::IfHarmful(receivers.clone());
            for (keys, r#as, condition) in [
                (keys_of(all), itself, Condition::Always),
                (keys_of(inside), of_inside, Condition::Always),
                (
                    result_keys_of(&both),
                    ParameterKey::Result(parameter),
                    Condition::Always,
                ),
                (
                    self.passed_on_keys(argument, all),
                    itself_on,
                    unless_harmless.clone(),
                ),
                (
                    self.passed_on_keys(argument, inside),
                    inside_on,
                    unless_harmless,
                ),
                (keys_of(all), itself_on, if_harmful.clone()),
                (keys_of(inside), inside_on, if_harmful),
            ] {
                self.add_passed_on(keys, to, r#as, condition);
            }
            self.add_passed(argument, to, parameter);
        }
    }

    /// Whether the function that is called does not run an argument, but can only
    /// keep it. If it returns a function that runs it, evaluating the call finds that.
    fn is_only_kept(&mut self, call: Node<'a>, callee: &Value<'a>, index: usize) -> bool {
        let context = self.context;
        let arguments = arguments_of(call);
        let argument = unwrap(arguments[index]);
        if self.kept.contains(&argument) {
            return true;
        }
        if !callee.captured.is_empty()
            || callee.targets.is_empty()
            || is_indirect(call)
            || arguments.iter().any(|each| each.is(K::SpreadElement))
        {
            return false;
        }
        let is_kept_as = |to: Node<'a>, parameter: Node<'a>| {
            parameter.dot_dot_dot_token().is_none()
                && parameter.name().is_some_and(|name| name.is(K::Identifier))
                && ![false, true].into_iter().any(|is_inside| {
                    context.calls(to, ParameterKey::of(parameter, is_inside))
                        || context.passes_on(to, parameter, is_inside)
                })
        };
        let is_kept = callee.targets.iter().all(|target| {
            let to = target
                .function()
                .filter(|function| !function.is_bound && target.has_body())
                .map(|function| function.declaration)
                .filter(|&to| to != self.declaration);
            to.is_some_and(|to| {
                let parameters = context.parameters_for(to, call, index);
                parameters
                    .into_iter()
                    .all(|parameter| is_kept_as(to, parameter))
            })
        });
        if is_kept {
            self.kept.insert(argument);
        }
        is_kept
    }

    /// In JavaScript, `arguments` can stand for any parameter.
    fn add_arguments(&mut self, node: Node<'a>) {
        let parent = node.outer();
        let is_length = parent.is(K::PropertyAccessExpression)
            && parent.name().is_some_and(|name| name.text() == "length");
        if is_length {
            return;
        }
        let is_element = parent.is(K::ElementAccessExpression) && parent.expression() == node;
        let is_only_passed = is_element && self.context.is_only_passed_on(parent);
        let first = if is_element {
            self.context.lowest_index(parent.argument_expression())
        } else {
            0
        };
        for parameter in self.declaration.parameters().iter().skip(first) {
            self.called.insert(ParameterKey::PassedOn(parameter));
            self.called.insert(ParameterKey::InsidePassedOn(parameter));
            if !is_only_passed {
                let inside = ParameterKey::Inside(parameter);
                self.called.insert(ParameterKey::Itself(parameter));
                self.called.insert(inside);
                self.names.insert(inside, NamesCalled::Any);
            }
        }
    }

    fn visit(&mut self, node: Node<'a>) {
        if is_only_type(node.kind()) {
            return;
        }
        let context = self.context;
        let is_other_function = node.kind().is_function_like()
            && node != self.declaration
            && (!is_run_in_place(node) || self.kept.contains(&node));
        if is_other_function {
            for decorator in decorators_of(node) {
                self.visit(decorator);
            }
            return;
        }
        if is_call(node) {
            self.visit_call(node);
        }
        if node.is(K::Decorator) {
            self.add_called(&context.functions_of(node.expression(), None));
        }
        for hidden in context.hidden_functions_in(node) {
            let targets = context.hidden_value(&hidden).all();
            self.add_called(&targets);
            self.add_callbacks(&targets, node, true);
        }
        for implicit in context.implicit_calls_in(node) {
            let Some(to) = implicit.declaration else {
                continue;
            };
            let targets = [Target::of(to)];
            self.add_called(&targets);
            if let Some(object) = implicit.object {
                self.add_passed(object, to, to);
            }
            // A setter also gets a value.
            self.add_callbacks(&targets, node, implicit.object.is_some());
        }
        for target in assignment_targets(node).into_iter().map(unwrap) {
            if is_property_or_element(target) {
                self.add_changed(target.expression());
            }
        }
        for iterator in context.iterators_used_in(node) {
            self.add_changed(iterator);
        }
        if node.is(K::Identifier) && node.text() == "arguments" {
            self.add_arguments(node);
        }
        for child in node.children() {
            self.visit(child);
        }
    }
}

/// An argument of a call, and the functions that it and what is inside of it can be.
struct Argument<'a, 'v> {
    call: Node<'a>,
    argument: Node<'a>,
    index: usize,
    values: &'v [Target<'a>],
    inside: &'v [Target<'a>],
    receivers: &'v Rc<LazyReceivers<'a>>,
}
