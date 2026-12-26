//! Follows the arguments of a function through its code.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use indexmap::IndexMap;
use pure_typescript::{Node, SyntaxKind as K, Visit};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use super::links::Links;
use super::{Flow, Goal, Goals, Set};
use crate::context::Context;
use crate::syntax::{
    assignment_targets, is_call, is_class_like, is_property_or_element, is_within, root_of, unwrap,
};
use crate::tags::is_this_of;

/// Some of the arguments of a function.
pub type Held<'a> = Rc<Set<'a>>;

pub fn union<'a>(sets: impl IntoIterator<Item = Held<'a>>) -> Held<'a> {
    let mut sets = sets.into_iter().filter(|set| !set.is_empty());
    let Some(first) = sets.next() else {
        return Held::default();
    };
    let mut all = first;
    for other in sets {
        if !Rc::ptr_eq(&all, &other) {
            Rc::make_mut(&mut all).extend(other.iter().copied());
        }
    }
    all
}

/// Whether the result of an operator can be one of the objects next to it, as with `??` and `??=`.
pub fn gives_operand(kind: K) -> bool {
    matches!(
        kind,
        K::BarBarToken
            | K::AmpersandAmpersandToken
            | K::QuestionQuestionToken
            | K::BarBarEqualsToken
            | K::AmpersandAmpersandEqualsToken
            | K::QuestionQuestionEqualsToken
    )
}

/// The expressions right inside of a value, such as those in a list.
fn parts_of<'a>(node: Node<'a>, found: &mut Vec<Node<'a>>) {
    for child in node.children() {
        match child.kind() {
            K::ShorthandPropertyAssignment => found.extend(child.name()),
            K::PropertyAssignment => found.extend(child.initializer()),
            K::SpreadAssignment => found.push(child.expression()),
            // A method can use everything around it.
            kind if kind.is_function_like() || kind.is_expression() => found.push(child),
            _ => parts_of(child, found),
        }
    }
}

/// Whether [`Search::visit`] does something with a node.
fn matters(node: Node) -> bool {
    let is_one = matches!(
        node.kind(),
        K::VariableDeclaration
            | K::Parameter
            | K::BindingElement
            | K::ForOfStatement
            | K::CatchClause
            | K::FunctionDeclaration
            | K::ClassDeclaration
    );
    is_one || is_call(node) || !assignment_targets(node).is_empty()
}

/// Functions can call each other. So this starts with nothing, and looks again until nothing new is found.
pub struct Round<'a> {
    found: RefCell<FxHashMap<Node<'a>, Found<'a>>>,
    seen: RefCell<FxHashSet<Node<'a>>>,
    is_same: Cell<bool>,
    /// What the functions that are being searched used so far, from the first to the last.
    used: RefCell<Vec<Vec<Used<'a>>>>,
}

/// A function that another one calls, and the size of what was known of it.
type Used<'a> = (Node<'a>, usize);

#[derive(Clone, Default)]
struct Found<'a> {
    flow: Rc<Flow<'a>>,
    used: Rc<[Used<'a>]>,
}

impl<'a> Round<'a> {
    pub fn visit(&self, context: Context<'a>, declaration: Node<'a>) -> Rc<Flow<'a>> {
        if let Some(known) = context.shared.escapes.flows.known(&declaration) {
            return known;
        }
        let flow = self.find(context, declaration);
        if let Some(used) = self.used.borrow_mut().last_mut() {
            let used_now = (declaration, flow.size());
            if !used.contains(&used_now) {
                used.push(used_now);
            }
        }
        flow
    }

    fn find(&self, context: Context<'a>, declaration: Node<'a>) -> Rc<Flow<'a>> {
        let before = self.found.borrow().get(&declaration).cloned();
        if !self.seen.borrow_mut().insert(declaration) {
            return before.unwrap_or_default().flow;
        }
        // Flows only grow. If those that it used did not, this one is the same too.
        if let Some(Found { flow, used }) = &before
            && used
                .iter()
                .all(|&(other, size)| self.find(context, other).size() == size)
        {
            return flow.clone();
        }
        let own = context.context_of(declaration.file);
        self.used.borrow_mut().push(vec![]);
        let flow = Rc::new(Search::new(own, declaration, self).run());
        let used = self.used.borrow_mut().pop().unwrap_or_default().into();
        if flow.size() != before.unwrap_or_default().flow.size() {
            self.is_same.set(false);
        }
        let found = Found {
            flow: flow.clone(),
            used,
        };
        self.found.borrow_mut().insert(declaration, found);
        flow
    }
}

impl<'a> Context<'a> {
    pub(super) fn flow_of(self, declaration: Node<'a>) -> Rc<Flow<'a>> {
        let flows = &self.shared.escapes.flows;
        flows.get_with_others(declaration, || self.find_flow(declaration))
    }

    /// Also gives those of the functions that it calls.
    fn find_flow(self, declaration: Node<'a>) -> (Rc<Flow<'a>>, Vec<(Node<'a>, Rc<Flow<'a>>)>) {
        let round = Round {
            found: RefCell::default(),
            seen: RefCell::default(),
            is_same: Cell::new(true),
            used: RefCell::default(),
        };
        let flow = loop {
            round.is_same.set(true);
            round.seen.borrow_mut().clear();
            let flow = round.visit(self, declaration);
            if round.is_same.get() || self.is_out_of_time() {
                break flow;
            }
        };
        // Without enough time, the function is unknown, which includes this.
        let others = if self.is_out_of_time() {
            vec![]
        } else {
            let found = round.found.into_inner().into_iter();
            found.map(|(each, found)| (each, found.flow)).collect()
        };
        (flow, others)
    }
}

pub struct Search<'a, 'r> {
    pub context: Context<'a>,
    pub declaration: Node<'a>,
    pub round: &'r Round<'a>,
    kept: RefCell<IndexMap<Node<'a>, Goals<'a>, FxBuildHasher>>,
    /// The arguments that can be in each variable, and in `this`, for which the function stands.
    holders: RefCell<FxHashMap<Node<'a>, Held<'a>>>,
    is_same: Cell<bool>,
    /// The answers so far, which count until a variable holds something new. Without these, `f(g(h(x)))` would take forever.
    held: RefCell<FxHashMap<Node<'a>, Held<'a>>>,
    /// The variables in an expression, which are always the same.
    variables: RefCell<FxHashMap<Node<'a>, Held<'a>>>,
    links: OnceCell<Links<'a>>,
    thrown: RefCell<Vec<Node<'a>>>,
}

impl<'a, 'r> Search<'a, 'r> {
    fn new(context: Context<'a>, declaration: Node<'a>, round: &'r Round<'a>) -> Self {
        Self {
            context,
            declaration,
            round,
            kept: RefCell::default(),
            holders: RefCell::default(),
            is_same: Cell::new(true),
            held: RefCell::default(),
            variables: RefCell::default(),
            links: OnceCell::new(),
            thrown: RefCell::default(),
        }
    }

    fn run(self) -> Flow<'a> {
        let declaration = self.declaration;
        let Some(body) = declaration.body() else {
            return Flow::default();
        };
        // Not everything matters, and this goes through it more than once.
        let mut nodes = vec![];
        for part in declaration.parameters().iter().chain([body]) {
            part.visit(&mut |node| {
                if node.kind().is_type_node() {
                    return Visit::Skip;
                }
                if node.is(K::ThrowStatement) {
                    self.thrown.borrow_mut().push(node.expression());
                }
                if matters(node) {
                    nodes.push(node);
                }
                Visit::Continue
            });
        }
        self.add(declaration, &[declaration].into_iter().collect());
        for parameter in declaration.parameters().iter() {
            self.add_name(parameter, &Rc::new([parameter].into_iter().collect()));
        }
        loop {
            self.is_same.set(true);
            for &node in &nodes {
                self.visit(node);
            }
            if self.is_same.get() || self.context.is_out_of_time() {
                break;
            }
        }
        let mut returned = Set::default();
        for &expression in self.context.returned_by(declaration).iter() {
            returned.extend(self.held_by(expression).iter().copied());
        }
        let mut kept = self.kept.into_inner();
        // A constructor returns `this`, and what it puts there is a part of that.
        if declaration.is(K::Constructor) {
            kept.retain(|_, goals| {
                goals.shift_remove(&Goal::In(declaration));
                !goals.is_empty()
            });
            kept.shift_remove(&declaration);
        }
        Flow { kept, returned }
    }

    fn add(&self, variable: Node<'a>, sources: &Set<'a>) {
        let mut holders = self.holders.borrow_mut();
        let known = holders.entry(variable).or_default();
        if sources.iter().all(|source| known.contains(source)) {
            return;
        }
        Rc::make_mut(known).extend(sources.iter().copied());
        self.is_same.set(false);
        self.held.borrow_mut().clear();
    }

    /// Adds to all variables in the name of a parameter or variable.
    pub fn add_name(&self, declaration: Node<'a>, sources: &Held<'a>) {
        if sources.is_empty() {
            return;
        }
        let Some(name) = declaration.name() else {
            return;
        };
        if name.is(K::Identifier) {
            return self.add(declaration, sources);
        }
        for element in name.elements().iter() {
            if element.is(K::BindingElement) {
                self.add_name(element, sources);
            }
        }
    }

    pub fn keep(&self, sources: &Set<'a>, goal: Goal<'a>, site: Node<'a>) {
        let mut kept = self.kept.borrow_mut();
        for &source in sources {
            // An object that holds itself is not kept by anything else.
            if goal != Goal::In(source) {
                let goals = kept.entry(source).or_default();
                goals.entry(goal).or_default().insert(site);
            }
        }
    }

    fn holds(&self, variable: Node<'a>) -> Held<'a> {
        self.holders
            .borrow()
            .get(&variable)
            .cloned()
            .unwrap_or_default()
    }

    fn is_own_this(&self, node: Node<'a>) -> bool {
        node.is(K::ThisKeyword) && is_this_of(node, self.declaration)
    }

    fn variables_in(&self, expression: Node<'a>) -> Held<'a> {
        if let Some(known) = self.variables.borrow().get(&expression) {
            return known.clone();
        }
        let found = Rc::new(self.find_variables_in(expression));
        let mut variables = self.variables.borrow_mut();
        variables.insert(expression, found.clone());
        found
    }

    fn find_variables_in(&self, expression: Node<'a>) -> Set<'a> {
        let mut found = Set::default();
        for node in expression.walk(|_| true) {
            if self.is_own_this(node) {
                found.insert(self.declaration);
            }
            if node.is(K::Identifier) {
                let variable = self.context.variable_used(node);
                found.extend(variable.filter(|&variable| is_within(variable, self.declaration)));
            }
        }
        found
    }

    /// The arguments that a value can be, or can lead to.
    pub fn held_by(&self, expression: Node<'a>) -> Held<'a> {
        let node = unwrap(expression);
        if let Some(known) = self.held.borrow().get(&node) {
            return known.clone();
        }
        let found = self.find_held_by(node);
        self.held.borrow_mut().insert(node, found.clone());
        found
    }

    fn find_held_by(&self, node: Node<'a>) -> Held<'a> {
        if node.kind().is_function_like() || is_class_like(node) {
            return self.held_inside(node);
        }
        if self.context.is_primitive(node) {
            return Held::default();
        }
        if is_property_or_element(node) {
            return self.held_by(node.expression());
        }
        if is_call(node) {
            return self.held_by_result(node);
        }
        match node.kind() {
            K::Identifier => {
                let parameters = self.declaration.parameters();
                let is_other = || {
                    parameters
                        .iter()
                        .filter_map(|parameter| parameter.name())
                        .any(|name| name.code() == "arguments")
                };
                if node.text() == "arguments" && !is_other() {
                    return Rc::new(parameters.iter().collect());
                }
                let variable = self.context.variable_used(node);
                variable
                    .map(|variable| self.holds(variable))
                    .unwrap_or_default()
            }
            K::ThisKeyword | K::SuperKeyword => {
                if is_this_of(node, self.declaration) {
                    self.holds(self.declaration)
                } else {
                    Held::default()
                }
            }
            K::ConditionalExpression => union([
                self.held_by(node.when_true()),
                self.held_by(node.when_false()),
            ]),
            K::BinaryExpression => match node.operator() {
                K::CommaToken | K::EqualsToken => self.held_by(node.right()),
                kind if gives_operand(kind) => {
                    union([self.held_by(node.left()), self.held_by(node.right())])
                }
                // The others give a text or a number.
                _ => Held::default(),
            },
            _ => {
                let mut parts = vec![];
                parts_of(node, &mut parts);
                union(parts.into_iter().map(|part| self.held_by(part)))
            }
        }
    }

    /// What a function or a class can use, although it was not passed to it.
    fn held_inside(&self, node: Node<'a>) -> Held<'a> {
        let variables = self.variables_in(node);
        let outer = variables
            .iter()
            .filter(|&&variable| !is_within(variable, node));
        union(outer.map(|&variable| self.holds(variable)))
    }

    /// Puts something in an object.
    pub fn store(&self, sources: &Set<'a>, object: Option<Node<'a>>, site: Node<'a>) {
        if sources.is_empty() {
            return;
        }
        let declaration = self.declaration;
        let Some(object) = object else {
            return self.keep(sources, Goal::Outside, site);
        };
        // What holds that object, or is another name for it, leads to this too.
        let variables = self.variables_in(object);
        if variables.contains(&declaration) {
            self.add(declaration, sources);
        }
        let links = self
            .links
            .get_or_init(|| self.context.links_in(declaration));
        let others = variables
            .iter()
            .copied()
            .filter(|&variable| variable != declaration);
        for variable in links.connected(others) {
            self.add(variable, sources);
        }
        let node = unwrap(object);
        // In a constructor, this is a part of the object that it makes.
        if node.is(K::SuperKeyword) || self.is_own_this(node) {
            return self.keep(sources, Goal::In(declaration), site);
        }
        let Some(owners) = self.context.owners_of(declaration, object) else {
            let goal = if self.is_own_this(root_of(object)) {
                Goal::In(declaration)
            } else {
                self.context
                    .parameter_around(declaration, object)
                    .map_or(Goal::Outside, Goal::In)
            };
            return self.keep(sources, goal, site);
        };
        for &owner in owners.iter() {
            let is_own = owner == declaration || owner.parent() == Some(declaration);
            let goal = if is_own {
                Goal::In(owner)
            } else {
                Goal::Outside
            };
            self.keep(sources, goal, site);
        }
    }

    fn assign(&self, target: Node<'a>, sources: &Held<'a>, site: Node<'a>) {
        let place = unwrap(target);
        if is_property_or_element(place) {
            return self.store(sources, Some(place.expression()), site);
        }
        let variable = place
            .is(K::Identifier)
            .then(|| self.context.variable_used(place))
            .flatten()
            .filter(|&variable| is_within(variable, self.declaration));
        match variable {
            Some(variable) => self.add(variable, sources),
            None => self.keep(sources, Goal::Outside, site),
        }
    }

    fn visit(&self, node: Node<'a>) {
        match node.kind() {
            K::VariableDeclaration | K::Parameter | K::BindingElement => {
                if let Some(value) = node.initializer() {
                    self.add_name(node, &self.held_by(value));
                }
            }
            K::ForOfStatement => {
                let variables = node
                    .initializer()
                    .filter(|variables| variables.is(K::VariableDeclarationList));
                if let Some(variables) = variables {
                    let held = self.held_by(node.expression());
                    for variable in variables.declarations().iter() {
                        self.add_name(variable, &held);
                    }
                }
            }
            // An error is thrown to whoever catches it, which can be this function.
            K::CatchClause => {
                if let Some(variable) = node.variable_declaration() {
                    let thrown = self.thrown.borrow();
                    let held = thrown.iter().map(|&error| self.held_by(error));
                    self.add_name(variable, &union(held));
                }
            }
            K::FunctionDeclaration | K::ClassDeclaration if node != self.declaration => {
                self.add(node, &self.held_inside(node));
            }
            _ if is_call(node) => self.visit_call(node),
            _ => {}
        }
        let targets = assignment_targets(node);
        if targets.is_empty() {
            return;
        }
        let value = match node.kind() {
            K::BinaryExpression => {
                let kind = node.operator();
                (kind == K::EqualsToken || gives_operand(kind)).then(|| node.right())
            }
            K::ForOfStatement => Some(node.expression()),
            _ => None,
        };
        let held = value.map(|value| self.held_by(value)).unwrap_or_default();
        for target in targets {
            self.assign(target, &held, node);
        }
    }
}
