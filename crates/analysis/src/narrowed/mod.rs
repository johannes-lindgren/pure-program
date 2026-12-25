//! Checks that a function undoes.
//!
//! After `if (user.name !== undefined)`, TypeScript takes `user.name` for a text until something is assigned
//! to it right there. That a function which is called in between removes the name goes unnoticed.
//! So this finds the calls that change such a value, and lets TypeScript check a copy of the file in
//! which it knows about that.

mod changes;
mod copy;
mod references;
mod runs;

use std::collections::BTreeMap;
use std::ops::Range;

use pure_typescript::{File, Node, SyntaxKind as K};

use crate::explain::Analysis;
use crate::syntax::{
    function_around, is_call, is_iteration_statement, is_property_or_element, is_within, unwrap,
};
use crate::widened::places::text_of;
use changes::Change;
pub use changes::NarrowedMemory;
use copy::{Copy, Places, Reset};
use references::{Reference, Root, has_nothing, is_target};

/// A value that is used as if a check still counted.
#[derive(Clone, Debug)]
pub struct Narrowed<'a> {
    pub value: Node<'a>,
    /// Its code, or that of the property that a pattern takes.
    pub code: String,
    /// The type that it can have now.
    pub r#type: String,
    /// What was changed: the value, or something inside of it that tells its type.
    pub changed: String,
    /// Whether the change is inside of the value.
    pub is_inside: bool,
    pub call: Node<'a>,
    /// The code that changes it, which can be the call itself.
    pub site: Node<'a>,
    pub checked: Option<Checked<'a>>,
}

/// Where TypeScript learned more about a value.
#[derive(Clone, Copy, Debug)]
pub enum Checked<'a> {
    Condition(Node<'a>),
    Assignment(Node<'a>),
}

#[derive(Default)]
pub struct NarrowedFile<'a> {
    pub errors: Vec<Narrowed<'a>>,
    /// For each condition that was asked about, whether it is about a value that a call may have changed.
    pub is_needed: Vec<bool>,
}

/// A value, and the calls that may have changed it.
struct Doubted<'a> {
    reference: Reference<'a>,
    changes: Vec<(Node<'a>, Change<'a>)>,
}

/// Whether the code of `after` can run after that of `before`.
fn can_follow<'a>(after: Node<'a>, before: Node<'a>, scope: Node<'a>) -> bool {
    after.start() >= before.end()
        || before
            .ancestors()
            .take_while(|&around| around != scope)
            .any(|around| is_iteration_statement(around) && is_within(after, around))
}

/// Whether a value was there before a call, so that the call can change it.
fn is_before(root: Root<'_>, call: Node<'_>) -> bool {
    match root {
        Root::This(holder) => is_within(call, holder),
        Root::Variable(declaration) => {
            !std::ptr::eq(declaration.file, call.file)
                || declaration.start() < call.start()
                    && !(declaration.is(K::VariableDeclaration) && is_within(call, declaration))
                    && is_within(call, scope_of(declaration))
        }
    }
}

fn scope_of(node: Node<'_>) -> Node<'_> {
    function_around(node).unwrap_or(node.file.root())
}

/// The smallest node with all of this in it.
fn node_around(file: &File, place: Range<u32>) -> Node<'_> {
    let mut node = file.root();
    while let Some(inner) = node
        .children()
        .find(|child| child.start() <= place.start && child.end() >= place.end)
    {
        node = inner;
    }
    node
}

fn statement_around(node: Node<'_>) -> Node<'_> {
    node.ancestors()
        .find(|each| each.kind().is_statement() || each.is(K::PropertyDeclaration))
        .unwrap_or(node)
}

impl<'a> Analysis<'a> {
    /// The uses of values in a file that a call has changed since they were checked.
    /// `conditions` are those that seem to be always the same.
    pub fn narrowed_in(&self, file: &'a File, conditions: &[Range<u32>]) -> NarrowedFile<'a> {
        // What a content mapper made is not the text of the file, so there can be no copy of that.
        if file.written.is_some() {
            return NarrowedFile::default();
        }
        self.limited(file.root(), || self.find_narrowed(file, conditions))
    }

    fn find_narrowed(&self, file: &'a File, conditions: &[Range<u32>]) -> NarrowedFile<'a> {
        let program = self.context.program;
        let mut doubted: Vec<_> = self
            .context
            .checked_references(file)
            .into_iter()
            .map(|reference| Doubted {
                reference,
                changes: vec![],
            })
            .collect();
        if doubted.is_empty() {
            return NarrowedFile::default();
        }
        let mut copy = Copy::default();
        for call in file.root().walk(|_| true).filter(|&node| is_call(node)) {
            self.add_doubts(call, &mut doubted, &mut copy);
        }
        if copy.is_empty() {
            return NarrowedFile::default();
        }
        let (text, places) = copy.finish(file);
        let copy = program
            .with_changes(BTreeMap::from([(file.file_name.clone(), text)]))
            .unwrap_or_else(|error| panic!("{error}"));
        let copied = copy
            .file(&file.file_name)
            .expect("a file does not disappear by a change");
        let type_in_copy = |nodes: &[Node<'a>]| -> Vec<Option<String>> {
            let found = places.find(nodes, copied).into_iter();
            let types = found.zip(nodes).map(|(found, &node)| {
                let r#type = copy.type_at(found?).text();
                (r#type != program.type_at(node).text()).then(|| r#type.to_owned())
            });
            types.collect()
        };
        let nodes: Vec<_> = doubted.iter().map(|each| each.reference.node).collect();
        let types = type_in_copy(&nodes);
        let errors = new_errors(program, copy, file, copied, &places);
        let mut found: Vec<Narrowed<'a>> = vec![];
        for place in errors {
            let Some(index) = cause_of(file, place, &doubted, &types) else {
                continue;
            };
            let known = &doubted[index];
            if found.iter().all(|each| each.value != known.reference.node) {
                let r#type = types[index].clone().unwrap_or_default();
                found.extend(self.explain_doubt(known, r#type));
            }
        }
        found.sort_by_key(|each| each.value.start());
        let is_needed = conditions.iter().map(|condition| {
            // For `?.`, that is the code around it.
            let around = node_around(file, condition.clone());
            let mut expressions = around
                .ancestors()
                .filter(|each| each.kind().is_expression());
            let around = expressions.next().unwrap_or(around);
            let values: Vec<_> = around
                .walk(|_| true)
                .filter(|node| node.is(K::Identifier) || is_property_or_element(*node))
                .collect();
            type_in_copy(&values).iter().any(Option::is_some)
        });
        let is_needed = is_needed.collect();
        copy.release();
        NarrowedFile {
            errors: found,
            is_needed,
        }
    }

    /// Finds the values that a call changes, and forgets about them after the call.
    fn add_doubts(&self, call: Node<'a>, doubted: &mut [Doubted<'a>], copy: &mut Copy) {
        let scope = scope_of(call);
        let is_later = |reference: &Reference<'a>| {
            let node = reference.node;
            // In a function that is written after the call, only checks of variables still count.
            (scope_of(node) == scope || node.is(K::Identifier) && is_within(node, scope))
                && is_before(reference.root, call)
                && can_follow(node, call, scope)
        };
        let mut later: Vec<_> = doubted
            .iter_mut()
            .filter(|each| is_later(&each.reference))
            .collect();
        if later.is_empty() {
            return;
        }
        let references: Vec<_> = later.iter().map(|each| &each.reference).collect();
        let changes = self.undone_by(call, &references);
        let mut resets: Vec<Reset> = vec![];
        let mut harmed = vec![];
        for (index, (each, change)) in later.iter().zip(changes).enumerate() {
            let Some(change) = change else { continue };
            let known = self.context.type_at(each.reference.node);
            let code = each.reference.text();
            let is_there = change.steps.len() > each.reference.steps.len() && !has_nothing(known);
            harmed.push((index, change));
            // Nothing can be assigned to `this`.
            if each.reference.steps.is_empty() && matches!(each.reference.root, Root::This(_)) {
                continue;
            }
            if let Some(same) = resets.iter_mut().find(|reset| reset.code == code) {
                same.is_there &= is_there;
            } else {
                resets.push(Reset { code, is_there });
            }
        }
        // A property of something that is forgotten is forgotten too, so the outer one has to come first.
        resets.sort_by_key(|reset| reset.code.len());
        if !resets.is_empty() && copy.add(self.context.program, call, &resets) {
            for (index, change) in harmed {
                later[index].changes.push((call, change));
            }
        }
    }

    fn explain_doubt(&self, doubted: &Doubted<'a>, r#type: String) -> Option<Narrowed<'a>> {
        let Doubted { reference, changes } = doubted;
        let node = reference.node;
        // The last one before it, or the last one of the loop around it.
        let before = changes.iter().rfind(|(call, _)| call.end() <= node.start());
        let (call, change) = before.or(changes.last())?;
        let own = reference.steps.len();
        let is_inside = change.steps.len() > own;
        let changed = if is_inside {
            reference.text() + &text_of(&change.steps[own..])
        } else {
            reference.text_until(change.steps.len())
        };
        Some(Narrowed {
            value: node,
            code: reference.text(),
            r#type,
            checked: self.check_before(*call, reference, &changed),
            changed,
            is_inside,
            call: *call,
            site: change.site,
        })
    }

    /// The last condition or assignment before a call that is about the value.
    fn check_before(
        &self,
        call: Node<'a>,
        reference: &Reference<'a>,
        changed: &str,
    ) -> Option<Checked<'a>> {
        let code = reference.text();
        let mut found = None;
        for node in scope_of(call).walk(|_| true) {
            if node.start() >= call.start()
                || !(node.is(K::Identifier) || is_property_or_element(node))
            {
                continue;
            }
            let Some(other) = self.context.reference_of(node) else {
                continue;
            };
            let text = other.text();
            if other.root != reference.root || (text != code && text != changed) {
                continue;
            }
            if is_target(node) {
                found = Some(Checked::Assignment(node));
            } else if is_tested(node) {
                found = Some(Checked::Condition(node));
            }
        }
        found
    }
}

/// Whether other code only runs if a value is like this.
fn is_tested(node: Node<'_>) -> bool {
    let mut inner = node;
    while let Some(outer) = inner.parent() {
        match outer.kind() {
            K::IfStatement | K::WhileStatement | K::DoStatement | K::SwitchStatement => {
                return outer.expression() == inner;
            }
            K::ConditionalExpression if outer.condition() == inner => return true,
            K::ForStatement => return outer.try_condition() == Some(inner),
            K::BinaryExpression
                if matches!(
                    outer.operator(),
                    K::AmpersandAmpersandToken | K::BarBarToken | K::QuestionQuestionToken
                ) && outer.left() == inner =>
            {
                return true;
            }
            kind if kind.is_expression() && !kind.is_function_like() => {}
            _ => return false,
        }
        inner = outer;
    }
    false
}

/// Where the copy has errors that the file does not have.
fn new_errors<'a>(
    program: &'a pure_typescript::Program<'a>,
    copy: &'a pure_typescript::Program<'a>,
    file: &'a File,
    copied: &'a File,
    places: &Places,
) -> Vec<Range<u32>> {
    let found = copy.type_errors_in(copied);
    if found.is_empty() {
        return vec![];
    }
    let known: Vec<_> = program
        .type_errors_in(file)
        .into_iter()
        .map(|error| (error.pos, error.code))
        .collect();
    found
        .into_iter()
        .filter_map(|error| {
            let start = places.in_file(error.pos)?;
            let end = places.in_file(error.end).unwrap_or(start).max(start);
            (!known.contains(&(start, error.code))).then_some(start..end)
        })
        .collect()
}

/// The value that an error in the copy is about, out of those with another type in there.
fn cause_of(
    file: &File,
    place: Range<u32>,
    doubted: &[Doubted<'_>],
    types: &[Option<String>],
) -> Option<usize> {
    let mut node = node_around(file, place.clone());
    // `radius` in `shape.radius`
    let is_name = node.parent().is_some_and(|parent| {
        parent.is(K::PropertyAccessExpression) && parent.name() == Some(node)
    });
    let is_changed = |index: usize| types[index].is_some() && !doubted[index].changes.is_empty();
    let candidates = || (0..doubted.len()).filter(|&index| is_changed(index));
    let value_at = |index: usize| doubted[index].reference.node;
    if is_name {
        node = unwrap(node.outer().expression());
    }
    let inner = unwrap(node);
    if let Some(index) = (0..doubted.len()).find(|&index| value_at(index) == inner) {
        // If no call changes this very value, only the copy knows less about it than it could.
        return Some(index).filter(|&index| is_changed(index));
    }
    let distance = |index: &usize| value_at(*index).start().abs_diff(place.start);
    let statement = statement_around(node);
    for around in [inner, statement] {
        let within = candidates().filter(|&index| is_within(value_at(index), around));
        if let Some(index) = within.min_by_key(distance) {
            return Some(index);
        }
    }
    // `const name = user.name; name.length`
    let scope = scope_of(node);
    candidates()
        .filter(|&index| {
            let value = value_at(index);
            value.end() <= place.start && is_within(node, scope_of(value))
                || is_within(value, scope)
        })
        .min_by_key(distance)
}
