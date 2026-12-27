//! Follows a value through the code: what is put in it, and what copies it.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K, Type};
use rustc_hash::FxHashMap;

use super::Passed;
use super::places::{Step, is_list, is_map, is_set, needs, parts_of, types_at};
use crate::builtins::Returns;
use crate::callees::Target;
use crate::context::Context;
use crate::effect_list::leaves_arguments;
use crate::effects::Place;
use crate::facts::is_jsx;
use crate::ownership::is_pattern_target;
use crate::syntax::{
    arguments_of, assignment_targets, callee_of, is_function_literal, is_indirect, member_name,
    outermost, root_of, unwrap,
};
use crate::tags::is_this_of;

/// Deeper places are not followed. A function that calls itself for what is inside of a tree would go on forever.
const DEPTH: usize = 4;

/// What holds the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root<'a> {
    /// A parameter, or a part of one with a pattern, or a variable.
    Variable(Node<'a>),
    /// `this` in a method.
    This(Node<'a>),
}

/// Where the value is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct State<'a> {
    /// The place in what holds it: `.pets` if that is `{ pets: dogs }`. Empty for the value itself.
    at: Vec<Step<'a>>,
    /// The place in the value, if this is only about a part of it.
    path: Vec<Step<'a>>,
    /// Whether it is another object with the same things inside, such as `[...dogs]`.
    is_copy: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Start<'a> {
    root: Root<'a>,
    state: State<'a>,
}

impl<'a> Start<'a> {
    /// All of what a variable, or an argument, holds.
    pub fn of(variable: Node<'a>) -> Self {
        Self {
            root: Root::Variable(variable),
            state: State::default(),
        }
    }

    /// The same for what is at a place in the value. `None` if that does not get here.
    pub fn part(&self, place: &[Step<'a>], is_new: bool) -> Option<Self> {
        let State { at, path, is_copy } = &self.state;
        if !place
            .iter()
            .zip(path)
            .all(|(&one, &other)| one.matches(other))
        {
            return None;
        }
        // This can be about a part of the value already, such as `name` in `({ name }) => ...`.
        let further = place.get(path.len()..).unwrap_or_default();
        let path = path.get(place.len()..).unwrap_or_default().to_vec();
        Some(Self {
            root: self.root,
            state: State {
                at: [at, further].concat(),
                is_copy: (*is_copy && further.is_empty()) || (is_new && path.is_empty()),
                path,
            },
        })
    }
}

impl<'a> State<'a> {
    fn holds_value(&self) -> bool {
        self.at.is_empty()
    }

    /// What is one step further inside. `None` if the value is not in there, or too deep.
    fn enter(&self, step: Step<'a>) -> Option<Self> {
        let mut next = self.clone();
        if let Some(&first) = self.at.first() {
            next.at.remove(0);
            return first.matches(step).then_some(next);
        }
        next.path.push(step);
        next.is_copy = false;
        (next.path.len() <= DEPTH).then_some(next)
    }

    /// Inside of something new, at this step.
    fn put_in(&self, step: Step<'a>) -> Option<Self> {
        let mut next = self.clone();
        next.at.insert(0, step);
        (next.at.len() <= DEPTH).then_some(next)
    }

    /// A new object with the same things inside.
    fn copied(&self) -> Self {
        Self {
            is_copy: self.is_copy || self.holds_value(),
            ..self.clone()
        }
    }
}

/// Something that code does with the value, or with a place inside of it.
#[derive(Clone, Debug)]
pub struct Fact<'a> {
    pub path: Vec<Step<'a>>,
    pub site: Node<'a>,
    pub r#use: Use<'a>,
}

#[derive(Clone, Debug)]
pub enum Use<'a> {
    /// Puts something in the place.
    Put(Vec<Value<'a>>),
    /// Removes the property at the place.
    Remove,
    /// Changes how many items the list has.
    Resize,
    /// Changes the order of the items.
    Reorder,
    /// Passes it to a function that cannot be read, which takes it as this type.
    Unknown {
        r#as: Option<Type<'a>>,
        /// Whether only what is inside of it is shared.
        is_new: bool,
    },
    /// Copies its properties into an object that already has others.
    Spread { before: Names<'a>, after: Names<'a> },
}

#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    Of(Type<'a>),
    Unclear,
}

/// The properties that are written next to a spread.
#[derive(Clone, Debug, Default)]
pub struct Names<'a> {
    written: Vec<&'a str>,
    spread: Vec<Type<'a>>,
}

impl<'a> Names<'a> {
    pub fn may_have(&self, name: &str) -> bool {
        self.written.contains(&name)
            || self.spread.iter().any(|&r#type| {
                parts_of(r#type)
                    .into_iter()
                    .any(|part| !part.is_any() && part.property(name).is_some())
            })
    }

    /// Whether there always is another value for the name.
    pub fn replaces(&self, name: &str) -> bool {
        self.written.contains(&name)
            || self.spread.iter().any(|&r#type| {
                let parts = r#type.members();
                parts.into_iter().all(|part| needs(part, &Step::Name(name)))
            })
    }
}

/// The parameters of a call are the ones of the signature that it uses, with the types of this call.
fn type_of_parameter<'a>(context: Context<'a>, call: Node<'a>, index: usize) -> Option<Type<'a>> {
    let parameters = context.program.resolved_signature(call).parameters();
    let is_rest = |parameter: pure_typescript::Symbol<'a>| {
        parameter
            .declarations()
            .first()
            .is_some_and(|each| each.is(K::Parameter) && each.dot_dot_dot_token().is_some())
    };
    let last = parameters.len().checked_sub(1)?;
    if index >= last && is_rest(parameters[last]) {
        let list = parameters[last].r#type().apparent();
        return if list.is_tuple() {
            list.arguments().get(index - last).copied()
        } else {
            list.number_index_type()
        };
    }
    parameters.get(index).map(|parameter| parameter.r#type())
}

impl<'a> Context<'a> {
    /// The variables that a value gets to.
    pub fn starts_in_pattern(self, name: Node<'a>) -> Vec<Start<'a>> {
        let mut starts = vec![];
        self.add_starts(name, State::default(), &mut starts);
        starts
    }

    fn add_starts(self, name: Node<'a>, state: State<'a>, starts: &mut Vec<Start<'a>>) {
        if name.is(K::Identifier) {
            starts.push(Start {
                root: Root::Variable(name.outer()),
                state,
            });
            return;
        }
        let is_list = name.is(K::ArrayBindingPattern);
        for element in name.elements().iter() {
            let Some(inner) = Some(element)
                .filter(|element| element.is(K::BindingElement))
                .and_then(Node::name)
            else {
                continue;
            };
            let next = if element.dot_dot_dot_token().is_some() {
                Some(state.copied())
            } else if is_list {
                state.enter(Step::Item)
            } else {
                let key = element.property_name().unwrap_or(inner);
                state.enter(Step::of_name(self, key))
            };
            if let Some(next) = next {
                self.add_starts(inner, next, starts);
            }
        }
    }

    /// Everything that a call passes, with where it gets to.
    pub fn passed_by_call(self, call: Node<'a>) -> Vec<Passed<'a>> {
        // With these, it is not clear which argument is which.
        if is_indirect(call) || callee_of(call).is(K::ImportKeyword) {
            return vec![];
        }
        let offset = usize::from(call.is(K::TaggedTemplateExpression));
        let mut passed = vec![];
        for (index, argument) in arguments_of(call).into_iter().enumerate() {
            if argument.is(K::SpreadElement) {
                break;
            }
            if is_function_literal(unwrap(argument)) || self.is_primitive(argument) {
                continue;
            }
            let Some(to) = type_of_parameter(self, call, index + offset) else {
                continue;
            };
            if to == self.type_at(argument) {
                continue;
            }
            passed.push(Passed {
                value: argument,
                to,
                // The use of an argument is that it is passed here.
                starts: vec![Start::of(argument)],
            });
        }
        passed
    }

    pub fn passed_by_jsx(self, element: Node<'a>) -> Vec<Passed<'a>> {
        let targets = self.rendered_by(element, None).targets;
        let mut starts = vec![];
        for target in targets.iter().filter_map(Target::declaration) {
            if let Some(name) = target
                .body()
                .and_then(|_| target.parameters().first())
                .and_then(Node::name)
            {
                self.add_starts(name, State::default(), &mut starts);
            }
        }
        if starts.is_empty() {
            return vec![];
        }
        let mut passed = vec![];
        for attribute in element.attributes().properties().iter() {
            if attribute.is(K::JsxSpreadAttribute) {
                let signature = self.program.resolved_signature(element);
                if let Some(props) = signature.parameters().first() {
                    passed.push(Passed {
                        value: attribute.expression(),
                        to: props.r#type(),
                        starts: starts
                            .iter()
                            .filter_map(|start| start.part(&[], true))
                            .collect(),
                    });
                }
                continue;
            }
            let value = attribute
                .initializer()
                .filter(|value| value.is(K::JsxExpression))
                .and_then(Node::try_expression)
                .filter(|&value| !is_function_literal(unwrap(value)) && !self.is_primitive(value));
            let (Some(value), Some(name)) = (value, attribute.name()) else {
                continue;
            };
            let Some(to) = self.program.contextual_type(value) else {
                continue;
            };
            let step = Step::of_name(self, name);
            let starts = starts.iter().filter_map(|start| start.part(&[step], false));
            passed.push(Passed {
                value,
                to,
                starts: starts.collect(),
            });
        }
        passed
    }

    /// What happens to a value that starts here, also in the functions that it is passed to.
    pub fn facts_from(self, start: Start<'a>) -> Vec<Rc<Followed<'a>>> {
        let memory = &self.shared.widened;
        let first = memory.starts.id_of(start);
        let mut found: Vec<Rc<Followed<'a>>> = vec![];
        let mut next = VecDeque::from([first]);
        let mut seen = memory.seen.take();
        seen.clear();
        seen.insert(first);
        while let Some(id) = next.pop_front() {
            // Many calls get to the same functions, so what is known about each is kept.
            if let Some(followed) = self.followed_from(id) {
                next.extend(
                    followed
                        .next
                        .iter()
                        .copied()
                        .filter(|&next| seen.insert(next)),
                );
                if !followed.facts.is_empty() {
                    found.push(followed);
                }
            }
        }
        memory.seen.replace(seen);
        found
    }

    /// `None` if there is no time left to find out.
    fn followed_from(self, id: StartId) -> Option<Rc<Followed<'a>>> {
        let memory = &self.shared.widened;
        let settled = memory.settled.borrow().get(id as usize).cloned().flatten();
        if settled.is_some() {
            return settled;
        }
        let followed = memory.followed.get(id, || {
            let start = memory.starts.with_id(id);
            (!self.is_out_of_time()).then(|| Rc::new(Search::run(self, &start)))
        })?;
        if memory.followed.settled(&id).is_some() {
            let mut settled = memory.settled.borrow_mut();
            let count = settled.len().max(id as usize + 1);
            settled.resize(count, None);
            settled[id as usize] = Some(followed.clone());
        }
        Some(followed)
    }
}

/// A number for a [`Start`], since comparing the places of many of them takes long.
type StartId = u32;

#[derive(Default)]
pub struct Starts<'a> {
    ids: RefCell<FxHashMap<Start<'a>, StartId>>,
    all: RefCell<Vec<Start<'a>>>,
}

impl<'a> Starts<'a> {
    fn id_of(&self, start: Start<'a>) -> StartId {
        let mut all = self.all.borrow_mut();
        *self
            .ids
            .borrow_mut()
            .entry(start)
            .or_insert_with_key(|start| {
                all.push(start.clone());
                StartId::try_from(all.len() - 1).expect("there are not that many")
            })
    }

    fn with_id(&self, id: StartId) -> Start<'a> {
        self.all.borrow()[id as usize].clone()
    }
}

/// A set of numbers that is emptied often.
#[derive(Default)]
pub struct Seen {
    /// For each number, the round in which it was added last.
    rounds: Vec<u32>,
    round: u32,
}

impl Seen {
    fn clear(&mut self) {
        self.round = self.round.checked_add(1).unwrap_or_else(|| {
            self.rounds.clear();
            1
        });
    }

    /// `false` if it was there already.
    fn insert(&mut self, id: StartId) -> bool {
        let place = id as usize;
        if place >= self.rounds.len() {
            self.rounds.resize(place + 1, 0);
        }
        std::mem::replace(&mut self.rounds[place], self.round) != self.round
    }
}

/// What happens to a value in one function, and where it goes from there.
pub struct Followed<'a> {
    pub facts: Vec<Fact<'a>>,
    next: Vec<StartId>,
}

struct Search<'a> {
    context: Context<'a>,
    facts: Vec<Fact<'a>>,
    next: Vec<Start<'a>>,
}

impl<'a> Search<'a> {
    fn run(context: Context<'a>, start: &Start<'a>) -> Followed<'a> {
        // Functions can be in files of a package.
        let (Root::Variable(node) | Root::This(node)) = start.root;
        let mut search = Search {
            context: context.context_of(node.file),
            facts: vec![],
            next: vec![],
        };
        for used in search.uses_of(start.root) {
            search.follow(used, start.state.clone());
        }
        let Search { facts, next, .. } = search;
        let mut ids: Vec<StartId> = vec![];
        for next in next {
            let id = context.shared.widened.starts.id_of(next);
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        Followed { facts, next: ids }
    }

    fn uses_of(&self, root: Root<'a>) -> Vec<Node<'a>> {
        match root {
            // An argument of a call.
            Root::Variable(value) if value.kind().is_expression() => vec![value],
            Root::Variable(variable) => {
                let references = self.context.references_to(variable);
                let is_use = |reference: &Node<'a>| variable.name() != Some(*reference);
                references.iter().copied().filter(is_use).collect()
            }
            Root::This(function) => function
                .walk(|_| true)
                .filter(|&node| node.is(K::ThisKeyword) && is_this_of(node, function))
                .collect(),
        }
    }

    fn add(&mut self, path: Vec<Step<'a>>, site: Node<'a>, r#use: Use<'a>) {
        self.facts.push(Fact { path, site, r#use });
    }

    fn start_in(&mut self, name: Node<'a>, state: State<'a>) {
        let mut starts = vec![];
        self.context.add_starts(name, state, &mut starts);
        self.next.extend(starts);
    }

    /// Goes from an expression with the value to what uses it.
    fn follow(&mut self, expression: Node<'a>, state: State<'a>) {
        let context = self.context;
        let node = outermost(expression);
        let Some(parent) = node.parent() else { return };
        match parent.kind() {
            K::ConditionalExpression if parent.condition() != node => self.follow(parent, state),
            K::BinaryExpression => self.follow_operator(node, parent, state),
            K::PropertyAccessExpression | K::ElementAccessExpression
                if parent.expression() == node =>
            {
                self.follow_access(node, parent, state);
            }
            K::VariableDeclaration if parent.initializer() == Some(node) => {
                if let Some(name) = parent.name() {
                    self.start_in(name, state);
                }
            }
            K::ForOfStatement if parent.expression() == node => {
                let variable = parent
                    .initializer()
                    .filter(|each| each.is(K::VariableDeclarationList))
                    .and_then(|list| list.declarations().first()?.name());
                let item = self.item_of(node, &state);
                if let (Some(name), Some(item)) = (variable, item) {
                    self.start_in(name, item);
                }
            }
            K::CallExpression | K::NewExpression => {
                if let Some(index) = parent.arguments().position(node) {
                    self.follow_argument(node, parent, index, state);
                }
            }
            K::TemplateSpan if parent.outer().outer().is(K::TaggedTemplateExpression) => {
                let call = parent.outer().outer();
                let mut arguments = arguments_of(call).into_iter();
                if let Some(index) = arguments.position(|argument| argument == node) {
                    // The first parameter gets the texts.
                    self.follow_argument(node, call, index + 1, state);
                }
            }
            K::SpreadElement => {
                let outer = parent.outer();
                if outer.is(K::ArrayLiteralExpression) {
                    if let Some(items) = self.items_of(node, &state) {
                        self.follow(outer, items);
                    }
                } else if let Some(index) = outer.arguments().position(parent)
                    && let Some(item) = self.item_of(node, &state)
                {
                    self.pass_to_code(outer, index, item);
                }
            }
            K::ArrayLiteralExpression => {
                if let Some(next) = state.put_in(Step::Item) {
                    self.follow(parent, next);
                }
            }
            K::SpreadAssignment => {
                let object = parent.outer();
                if state.holds_value() {
                    let all: Vec<_> = object.properties().iter().collect();
                    self.add_spread(&state, node, &all, parent);
                }
                self.follow(object, state.copied());
            }
            K::PropertyAssignment if parent.initializer() == Some(node) => {
                let step = parent
                    .name()
                    .map_or(Step::Any, |name| Step::of_name(context, name));
                if let Some(next) = state.put_in(step) {
                    self.follow(parent.outer(), next);
                }
            }
            K::ShorthandPropertyAssignment => {
                if let Some(next) = state.put_in(Step::Name(node.text())) {
                    self.follow(parent.outer(), next);
                }
            }
            K::JsxSpreadAttribute => {
                let attributes = parent.outer();
                if state.holds_value() {
                    let all: Vec<_> = attributes.properties().iter().collect();
                    self.add_spread(&state, node, &all, parent);
                }
                self.follow_jsx(attributes, state.copied());
            }
            K::JsxExpression if parent.outer().is(K::JsxAttribute) => {
                let attribute = parent.outer();
                let step = attribute
                    .name()
                    .map_or(Step::Any, |name| Step::of_name(context, name));
                if let Some(next) = state.put_in(step) {
                    self.follow_jsx(attribute.outer(), next);
                }
            }
            _ => {}
        }
    }

    fn follow_operator(&mut self, node: Node<'a>, parent: Node<'a>, state: State<'a>) {
        match parent.operator() {
            K::BarBarToken | K::QuestionQuestionToken => self.follow(parent, state),
            K::AmpersandAmpersandToken | K::CommaToken if parent.right() == node => {
                self.follow(parent, state);
            }
            K::EqualsToken | K::BarBarEqualsToken | K::QuestionQuestionEqualsToken
                if parent.right() == node =>
            {
                let target = unwrap(parent.left());
                let variable = Some(target)
                    .filter(|target| target.is(K::Identifier))
                    .and_then(|target| self.context.symbol_of(target)?.value_declaration());
                if let Some(variable) = variable {
                    self.next.push(Start {
                        root: Root::Variable(variable),
                        state: state.clone(),
                    });
                }
                self.follow(parent, state);
            }
            _ => {}
        }
    }

    /// `value.name`, which is read, changed or called.
    fn follow_access(&mut self, node: Node<'a>, access: Node<'a>, state: State<'a>) {
        let whole = outermost(access);
        let user = whole.outer();
        if user.is(K::CallExpression) && user.expression() == whole {
            self.follow_method(node, access, user, state);
            return;
        }
        let step = Step::of_access(self.context, access);
        let is_target = assignment_targets(user)
            .into_iter()
            .any(|target| unwrap(target) == access)
            || is_pattern_target(whole);
        if !is_target {
            if let Some(next) = state.enter(step) {
                self.follow(access, next);
            }
            return;
        }
        // In a copy, or in something that holds the value, this puts another one next to it.
        if state.is_copy || !state.holds_value() {
            return;
        }
        if access.is(K::PropertyAccessExpression)
            && member_name(access) == "length"
            && parts_of(self.context.type_at(node))
                .into_iter()
                .any(is_list)
        {
            self.add(state.path, user, Use::Resize);
            return;
        }
        let mut path = state.path;
        path.push(step);
        let r#use = match user.kind() {
            K::DeleteExpression => Use::Remove,
            K::BinaryExpression if user.left() == whole => {
                let is_plain = matches!(
                    user.operator(),
                    K::EqualsToken
                        | K::QuestionQuestionEqualsToken
                        | K::BarBarEqualsToken
                        | K::AmpersandAmpersandEqualsToken
                );
                // `count += 1` puts the sum there.
                let value = if is_plain { user.right() } else { user };
                if step.is_item() && self.is_from_same(value, node) {
                    self.add_reorder(path, user);
                    return;
                }
                Use::Put(vec![Value::Of(self.context.type_at(value))])
            }
            K::PrefixUnaryExpression | K::PostfixUnaryExpression => {
                Use::Put(vec![Value::Of(self.context.type_at(user))])
            }
            _ => {
                if step.is_item() && self.is_swapped(whole, node) {
                    self.add_reorder(path, whole);
                    return;
                }
                Use::Put(vec![Value::Unclear])
            }
        };
        let site = if user.kind().is_expression() {
            user
        } else {
            whole
        };
        self.add(path, site, r#use);
    }

    fn add_reorder(&mut self, mut path: Vec<Step<'a>>, site: Node<'a>) {
        path.pop();
        self.add(path, site, Use::Reorder);
    }

    /// Whether a value comes out of the same list, so that the list only gets another order.
    fn is_from_same(&self, value: Node<'a>, list: Node<'a>) -> bool {
        let mut node = unwrap(value);
        // `const last = list[index]; list[index] = list[0]; list[0] = last;`
        if node.is(K::Identifier) {
            let variable = self
                .context
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration());
            let Some(value) = variable
                .filter(|variable| variable.is(K::VariableDeclaration))
                .and_then(|variable| self.context.initial_value(variable))
            else {
                return false;
            };
            node = value;
        }
        let is_same = |other: Node<'a>| {
            let (other, list) = (unwrap(other), unwrap(list));
            let root = |node| {
                self.context
                    .symbol_of(root_of(node))
                    .and_then(|symbol| symbol.value_declaration())
            };
            other.code() == list.code()
                && (root(other) == root(list) || root(other).is_none() && root(list).is_none())
        };
        match node.kind() {
            K::ElementAccessExpression => {
                let object = unwrap(node.expression());
                is_same(object) || is_taken_from(object, &["splice", "slice"], &is_same)
            }
            K::CallExpression => {
                is_taken_from(node, &["pop", "shift", "at", "find", "findLast"], &is_same)
            }
            _ => false,
        }
    }

    /// `[list[0], list[1]] = [list[1], list[0]]`
    fn is_swapped(&self, target: Node<'a>, list: Node<'a>) -> bool {
        let assignment = target
            .ancestors()
            .find(|node| node.is(K::BinaryExpression) && node.operator() == K::EqualsToken);
        let values = assignment
            .map(|assignment| unwrap(assignment.right()))
            .filter(|values| values.is(K::ArrayLiteralExpression));
        values.is_some_and(|values| {
            values
                .elements()
                .iter()
                .all(|value| self.is_from_same(value, list))
        })
    }

    /// One thing out of a list, `Set` or `Map`, such as in a loop. For a `Map`, it is a pair.
    fn item_of(&self, collection: Node<'a>, state: &State<'a>) -> Option<State<'a>> {
        self.items_of(collection, state)?.enter(Step::Item)
    }

    /// A new list of what is inside of a collection.
    fn items_of(&self, collection: Node<'a>, state: &State<'a>) -> Option<State<'a>> {
        if !state.holds_value() {
            return Some(state.clone());
        }
        let parts = parts_of(self.context.type_at(collection));
        if parts.iter().any(|&part| is_map(part)) {
            let value = state.enter(Step::Argument(1))?;
            return value.put_in(Step::Item)?.put_in(Step::Item);
        }
        if parts.iter().any(|&part| is_set(part)) {
            return state.enter(Step::Argument(0))?.put_in(Step::Item);
        }
        Some(state.copied())
    }

    /// `value.name(...)`
    fn follow_method(
        &mut self,
        object: Node<'a>,
        access: Node<'a>,
        call: Node<'a>,
        state: State<'a>,
    ) {
        let context = self.context;
        let callee = context.callee_of(call, None);
        let mut is_standard = false;
        for target in callee.targets.iter() {
            match target {
                Target::Data => is_standard = true,
                Target::Function(function) if function.declaration.body().is_some() => {
                    self.next.push(Start {
                        root: Root::This(function.declaration),
                        state: state.clone(),
                    });
                }
                Target::Function(function) => {
                    is_standard |= context.is_standard_library(function.declaration);
                }
                _ => {}
            }
        }
        let name = member_name(access);
        if !is_standard || access.is(K::ElementAccessExpression) || is_indirect(call) {
            // `box.items(...)`, for a function in an object.
            return;
        }
        // What is inside of a collection that only holds the value is not changed here.
        let can_change = state.holds_value() && !state.is_copy;
        let parts = parts_of(context.type_at(object));
        if parts.iter().any(|&part| is_list(part)) {
            if can_change {
                self.add_change_of_list(object, call, name, &state.path);
            }
            self.follow_list(object, call, name, &state);
        } else if parts.iter().any(|&part| is_map(part)) {
            if can_change && name == "set" {
                for (index, value) in call.arguments().iter().take(2).enumerate() {
                    self.add_put(&state.path, Step::Argument(index), call, &[value]);
                }
            }
            self.follow_collection(call, name, 1, &state);
        } else if parts.iter().any(|&part| is_set(part)) {
            if can_change && name == "add" {
                let values: Vec<_> = call.arguments().iter().collect();
                self.add_put(&state.path, Step::Argument(0), call, &values);
            }
            self.follow_collection(call, name, 0, &state);
        }
    }

    fn add_put(&mut self, path: &[Step<'a>], step: Step<'a>, site: Node<'a>, values: &[Node<'a>]) {
        if values.is_empty() {
            return;
        }
        let value_of = |value: &Node<'a>| {
            if value.is(K::SpreadElement) {
                let list = self.context.type_at(value.expression()).apparent();
                return list.number_index_type().map_or(Value::Unclear, Value::Of);
            }
            Value::Of(self.context.type_at(*value))
        };
        let values = values.iter().map(value_of).collect();
        self.add([path, &[step]].concat(), site, Use::Put(values));
    }

    fn add_change_of_list(
        &mut self,
        list: Node<'a>,
        call: Node<'a>,
        name: &str,
        path: &[Step<'a>],
    ) {
        let skipped = match name {
            "push" | "unshift" => 0,
            "splice" => 2,
            "fill" => 0,
            "pop" | "shift" => usize::MAX,
            "reverse" | "sort" | "copyWithin" => {
                self.add(path.to_vec(), call, Use::Reorder);
                return;
            }
            _ => return,
        };
        let mut added: Vec<_> = call.arguments().iter().skip(skipped).collect();
        if name == "fill" {
            added.truncate(1);
        } else {
            self.add(path.to_vec(), call, Use::Resize);
        }
        added.retain(|&value| !self.is_from_same(value, list));
        self.add_put(path, Step::Item, call, &added);
    }

    /// What a method of a list gives, and passes to a function.
    fn follow_list(&mut self, list: Node<'a>, call: Node<'a>, name: &str, state: &State<'a>) {
        match name {
            "at" | "find" | "findLast" | "pop" | "shift" => {
                if let Some(item) = state.enter(Step::Item) {
                    self.follow(call, item);
                }
            }
            "filter" | "slice" | "concat" | "toSorted" | "toReversed" | "toSpliced" | "with"
            | "splice" | "values" => self.follow(call, state.copied()),
            "sort" | "reverse" | "fill" | "copyWithin" => self.follow(call, state.clone()),
            _ => {}
        }
        // The positions of the items, and of the list itself.
        let (items, whole): (&[usize], usize) = match name {
            "every" | "filter" | "find" | "findIndex" | "findLast" | "findLastIndex"
            | "flatMap" | "forEach" | "map" | "some" => (&[0], 2),
            "reduce" | "reduceRight" => (&[0, 1], 3),
            "sort" | "toSorted" => (&[0, 1], usize::MAX),
            _ => return,
        };
        let callback = call.arguments().first();
        // Without another start, `reduce` starts with the first item.
        let starts_with_item = !name.starts_with("reduce") || call.arguments().len() == 1;
        if let Some(callback) = callback {
            let item = state.enter(Step::Item);
            for &index in items {
                if let Some(item) = item.clone().filter(|_| index > 0 || starts_with_item) {
                    self.pass_to_callback(callback, index, &item, list);
                }
            }
            self.pass_to_callback(callback, whole, state, list);
        }
    }

    /// The same for a `Map` or `Set`. `argument` is the one with its values.
    fn follow_collection(
        &mut self,
        call: Node<'a>,
        name: &str,
        argument: usize,
        state: &State<'a>,
    ) {
        let Some(value) = state.enter(Step::Argument(argument)) else {
            return;
        };
        match name {
            "get" => self.follow(call, value),
            "values" => {
                if let Some(list) = value.put_in(Step::Item) {
                    self.follow(call, list);
                }
            }
            "entries" => {
                let pairs = value
                    .put_in(Step::Item)
                    .and_then(|pair| pair.put_in(Step::Item));
                if let Some(pairs) = pairs {
                    self.follow(call, pairs);
                }
            }
            "forEach" => {
                if let Some(callback) = call.arguments().first() {
                    self.pass_to_callback(callback, 0, &value, call);
                    self.pass_to_callback(callback, 2, state, call);
                }
            }
            "set" | "add" => self.follow(call, state.clone()),
            _ => {}
        }
    }

    /// Something that a built-in function passes to a callback.
    fn pass_to_callback(
        &mut self,
        callback: Node<'a>,
        index: usize,
        state: &State<'a>,
        site: Node<'a>,
    ) {
        for target in self.context.functions_of(callback, None).iter() {
            match target.declaration() {
                Some(declaration) if declaration.body().is_some() => {
                    self.start_in_parameter(declaration, index, state);
                }
                Some(declaration) if self.context.is_standard_library(declaration) => {}
                // It is not known what else could take more parameters than its type says.
                _ if index == 0 => {
                    let signature = self.context.type_at(callback).call_signatures().first();
                    let r#as = signature
                        .and_then(|signature| signature.parameters().get(index))
                        .map(|parameter| parameter.r#type());
                    self.add_unknown(state, r#as, site.outer());
                }
                _ => {}
            }
        }
    }

    fn start_in_parameter(&mut self, function: Node<'a>, index: usize, state: &State<'a>) {
        let mut parameters = function.parameters().iter().filter(|&parameter| {
            !parameter
                .name()
                .is_some_and(|name| name.is(K::Identifier) && name.text() == "this")
        });
        let mut position = 0;
        let found = parameters.find(|parameter| {
            let is_rest = parameter.dot_dot_dot_token().is_some();
            position += 1;
            position - 1 == index || is_rest
        });
        let Some((parameter, name)) = found.and_then(|found| Some((found, found.name()?))) else {
            return;
        };
        let state = if parameter.dot_dot_dot_token().is_some() {
            state.put_in(Step::Item)
        } else {
            Some(state.clone())
        };
        if let Some(state) = state {
            self.start_in(name, state);
        }
    }

    fn add_unknown(&mut self, state: &State<'a>, r#as: Option<Type<'a>>, site: Node<'a>) {
        // What holds the value has that type, and not the value itself.
        let r#as = if state.holds_value() {
            r#as
        } else {
            let types: Vec<_> = r#as.into_iter().collect();
            let found = types_at(&types, &state.at);
            let Some(&found) = found.first() else { return };
            Some(found)
        };
        self.add(
            state.path.clone(),
            site,
            Use::Unknown {
                r#as,
                is_new: state.is_copy,
            },
        );
    }

    fn follow_argument(&mut self, node: Node<'a>, call: Node<'a>, index: usize, state: State<'a>) {
        let context = self.context;
        if is_indirect(call) {
            self.add_unknown(&state, None, call);
            return;
        }
        let r#as = || type_of_parameter(context, call, index);
        let callee = context.callee_of(call, None);
        for target in callee.targets.iter() {
            match target {
                Target::Function(function) if function.is_bound => {
                    self.add_unknown(&state, r#as(), call);
                }
                Target::Function(function) if function.declaration.body().is_some() => {
                    self.start_in_parameter(function.declaration, index, &state);
                }
                Target::Function(function) => {
                    let builtin = context.builtin_in(call, function.declaration);
                    let Some(builtin) = builtin else {
                        self.add_unknown(&state, r#as(), call);
                        continue;
                    };
                    match &*builtin.name {
                        "ObjectConstructor.assign" => {
                            self.follow_assign(node, call, index, &state);
                            continue;
                        }
                        "ArrayConstructor.from" if index == 0 => {
                            if let Some(items) = self.items_of(node, &state) {
                                self.follow(call, items);
                            }
                        }
                        "ObjectConstructor.values" => {
                            let list = state
                                .enter(Step::Any)
                                .and_then(|value| value.put_in(Step::Item));
                            if let Some(list) = list {
                                self.follow(call, list);
                            }
                        }
                        "ObjectConstructor.entries" => {
                            let list = state
                                .enter(Step::Any)
                                .and_then(|value| value.put_in(Step::Item)?.put_in(Step::Item));
                            if let Some(list) = list {
                                self.follow(call, list);
                            }
                        }
                        _ => {}
                    }
                    if builtin.is_at(index, &builtin.mutates) {
                        self.add_unknown(&state, r#as(), call);
                    }
                    if builtin.returns == Some(Returns::Place(Place::At(index))) {
                        self.follow(call, state.clone());
                    }
                }
                Target::Parameter(parameter) => {
                    let tags = context.tags_of(parameter.declaration);
                    let is_tagged = !parameter.is_inside && leaves_arguments(&tags);
                    if !is_tagged {
                        self.add_unknown(&state, r#as(), call);
                    }
                }
                Target::Unresolved => self.add_unknown(&state, r#as(), call),
                Target::Data | Target::Pure => {}
            }
        }
    }

    /// `f(...values)`, for functions that can be read.
    fn pass_to_code(&mut self, call: Node<'a>, index: usize, state: State<'a>) {
        if is_indirect(call) {
            return;
        }
        let callee = self.context.callee_of(call, None);
        for function in callee.targets.iter().filter_map(Target::declaration) {
            if function.body().is_some() {
                for position in index..function.parameters().len().max(index + 1) {
                    self.start_in_parameter(function, position, &state);
                }
            }
        }
    }

    /// `Object.assign(target, ...sources)`
    fn follow_assign(&mut self, node: Node<'a>, call: Node<'a>, index: usize, state: &State<'a>) {
        let arguments = call.arguments();
        if index > 0 {
            if state.holds_value() {
                let all: Vec<_> = arguments.iter().collect();
                self.add_spread(state, node, &all, node);
            }
            self.follow(call, state.copied());
            return;
        }
        if state.holds_value() && !state.is_copy {
            for source in arguments.iter().skip(1) {
                for part in parts_of(self.context.type_at(source)) {
                    if part.is_any() {
                        continue;
                    }
                    for property in part.properties() {
                        let path = [&state.path[..], &[Step::Name(property.name())]].concat();
                        let value = Value::Of(property.r#type());
                        self.add(path, call, Use::Put(vec![value]));
                    }
                }
            }
        }
        self.follow(call, state.clone());
    }

    /// `parts` are everything in the object or element, of which `part` spreads the value.
    fn add_spread(
        &mut self,
        state: &State<'a>,
        site: Node<'a>,
        parts: &[Node<'a>],
        part: Node<'a>,
    ) {
        let Some(position) = parts.iter().position(|&each| each == part) else {
            return;
        };
        let names_in = |parts: &[Node<'a>]| {
            let mut names = Names::default();
            for &part in parts {
                match part.kind() {
                    K::SpreadAssignment | K::JsxSpreadAttribute => {
                        names.spread.push(self.context.type_at(part.expression()));
                    }
                    K::PropertyAssignment
                    | K::ShorthandPropertyAssignment
                    | K::MethodDeclaration
                    | K::GetAccessor
                    | K::JsxAttribute => {
                        let name = part.name().map(|name| Step::of_name(self.context, name));
                        if let Some(Step::Name(name) | Step::ItemAt(name)) = name {
                            names.written.push(name);
                        }
                    }
                    kind if kind.is_expression() => {
                        names.spread.push(self.context.type_at(part));
                    }
                    _ => {}
                }
            }
            names
        };
        let (before, after) = (
            names_in(&parts[..position]),
            names_in(&parts[position + 1..]),
        );
        self.add(state.path.clone(), site, Use::Spread { before, after });
    }

    fn follow_jsx(&mut self, attributes: Node<'a>, state: State<'a>) {
        let element = attributes.outer();
        if !is_jsx(element) {
            return;
        }
        let rendered = self.context.rendered_by(element, None);
        for function in rendered.targets.iter().filter_map(Target::declaration) {
            if function.body().is_some() {
                self.start_in_parameter(function, 0, &state);
            }
        }
    }
}

/// Whether this calls one of these methods of a list that is meant.
fn is_taken_from<'a>(call: Node<'a>, names: &[&str], is_meant: &impl Fn(Node<'a>) -> bool) -> bool {
    call.is(K::CallExpression) && {
        let method = unwrap(call.expression());
        method.is(K::PropertyAccessExpression)
            && names.contains(&member_name(method))
            && is_meant(method.expression())
    }
}
