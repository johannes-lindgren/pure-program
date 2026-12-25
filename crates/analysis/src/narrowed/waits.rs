//! What other code can change while a function waits at an `await`.
//!
//! Nobody knows what runs in between, so this looks at what the project does with a value anywhere.
//! A value that no code of the project changes is not doubted.

use std::rc::Rc;

use pure_typescript::{Memory, Node, SyntaxKind as K, modifier_flags};

use super::changes::Change;
use super::references::{Reference, Root, holder_of_this, is_target};
use super::{can_follow, scope_of};
use crate::context::Context;
use crate::explain::Analysis;
use crate::ownership::is_deferred;
use crate::syntax::{
    arguments_of, callee_of, function_around, is_async, is_call, is_const, is_function_literal,
    is_within, outermost, unwrap,
};
use crate::widened::places::{Step, parts_of};

/// Functions that call each other are not followed further than this.
const DEPTH: usize = 8;

/// A place in the project that changes a value, or a property of any object.
#[derive(Clone, Debug)]
pub struct Place<'a> {
    /// Where it uses the variable or property.
    node: Node<'a>,
    /// The variable or `this` that it starts with.
    root: Option<Root<'a>>,
    change: Change<'a>,
}

type Places<'a> = Rc<[Place<'a>]>;

#[derive(Default)]
pub struct WaitMemory<'a> {
    variables: Memory<Node<'a>, Places<'a>>,
    /// By what declares the property, with what happens inside of its value or without.
    properties: Memory<(Node<'a>, bool), Places<'a>>,
}

/// Where a function waits: `await` or `for await`.
pub fn is_wait(node: Node) -> bool {
    node.is(K::AwaitExpression) || node.is(K::ForOfStatement) && node.await_modifier().is_some()
}

impl<'a> Analysis<'a> {
    /// For each of these values, how other code can undo what is known about it during a wait.
    pub fn undone_during(
        &self,
        wait: Node<'a>,
        references: &[&Reference<'a>],
    ) -> Vec<Option<Change<'a>>> {
        let find = |reference: &&Reference<'a>| self.undone_while_waiting(wait, reference);
        references.iter().map(find).collect()
    }

    fn undone_while_waiting(
        &self,
        wait: Node<'a>,
        reference: &Reference<'a>,
    ) -> Option<Change<'a>> {
        let context = self.context;
        let known = context.known_about(reference);
        if let Root::Variable(variable) = reference.root {
            let is_fixed = reference.steps.is_empty() && is_const(variable);
            let places = (!is_fixed).then(|| self.changes_of_variable(variable));
            for place in places.iter().flat_map(|places| places.iter()) {
                if place.change.undoes(reference, known)
                    && context.can_run_during(wait, place.node, Some(variable))
                {
                    return Some(place.change.clone());
                }
            }
        }
        let is_private = context.is_private_during(wait, reference.root);
        let holders = reference.holders();
        // Nobody else has the object itself, but what is in there can be from somewhere else.
        let first = usize::from(is_private);
        for (index, &holder) in holders.iter().enumerate().skip(first) {
            let next = reference.steps.get(index + 1);
            let is_named = matches!(next, Some(Step::Name(_)));
            for declaration in context.declarations_of_step(holder, reference, index) {
                for place in self
                    .changes_of_property(declaration, next.is_some() && !is_named)
                    .iter()
                {
                    let change = place.change.inside_of(reference, index);
                    let own = match (place.root, reference.root) {
                        (Some(one), other) if one == other => match other {
                            Root::Variable(variable) => Some(variable),
                            Root::This(_) => None,
                        },
                        _ => None,
                    };
                    if change.undoes(reference, known)
                        && context.can_run_during(wait, place.node, own)
                    {
                        return Some(change);
                    }
                }
            }
        }
        None
    }

    /// What the project does with a variable, and with what it holds.
    fn changes_of_variable(&self, variable: Node<'a>) -> Places<'a> {
        let known = &self.context.shared.narrowed.waits.variables;
        known.get(variable, || {
            self.places_of(self.context.uses_of_variable(variable).into_iter(), |_| {
                true
            })
        })
    }

    fn places_of(
        &self,
        nodes: impl Iterator<Item = Node<'a>>,
        is_wanted: impl Fn(&Reference<'a>) -> bool,
    ) -> Places<'a> {
        let references = nodes.filter_map(|node| self.context.reference_of(node));
        references
            .filter(is_wanted)
            .flat_map(|reference| {
                let changes = self.changes_at(&reference);
                changes.into_iter().map(move |change| Place {
                    node: reference.node,
                    root: Some(reference.root),
                    change,
                })
            })
            .collect()
    }

    /// Where the project changes the property of an object that others can have.
    fn changes_of_property(&self, declaration: Node<'a>, is_deep: bool) -> Places<'a> {
        let context = self.context;
        let known = &context.shared.narrowed.waits.properties;
        known.get((declaration, is_deep), || {
            let accesses = context.accesses_of(declaration, is_deep);
            accesses
                .into_iter()
                .flat_map(|access| {
                    let root = context.reference_of(access).map(|reference| reference.root);
                    self.changes_at(&Reference::of_property(access))
                        .into_iter()
                        .map(move |change| Place {
                            node: access,
                            root,
                            change,
                        })
                })
                .collect()
        })
    }
}

impl<'a> Context<'a> {
    /// Whether code that nobody knows about could change a value during a wait.
    pub fn can_be_changed_by_others(self, wait: Node<'a>, reference: &Reference<'a>) -> bool {
        reference.steps.len() > usize::from(self.is_private_during(wait, reference.root))
    }

    fn declarations_of_step(
        self,
        holder: Node<'a>,
        reference: &Reference<'a>,
        index: usize,
    ) -> Vec<Node<'a>> {
        let Step::Name(name) = reference.steps[index] else {
            return vec![];
        };
        // The type has a private field under another name.
        let access = holder.outer();
        let private = Some(access)
            .filter(|access| access.is(K::PropertyAccessExpression))
            .and_then(Node::name)
            .filter(|name| name.is(K::PrivateIdentifier))
            .and_then(|name| self.symbol_at(name));
        let symbols: Vec<_> = match private {
            Some(field) => vec![field],
            None => parts_of(self.type_at(holder))
                .into_iter()
                .filter_map(|part| part.property(name))
                .collect(),
        };
        let mut found = vec![];
        for symbol in symbols {
            for &declaration in symbol.declarations() {
                if !found.contains(&declaration) {
                    found.push(declaration);
                }
            }
        }
        found
    }

    /// Where the project uses a property: only where something is assigned to it, or also what is done with its value.
    fn accesses_of(self, declaration: Node<'a>, is_deep: bool) -> Vec<Node<'a>> {
        let Some(name) = declaration.name() else {
            return vec![];
        };
        let is_it = |name: Node<'a>| {
            self.symbol_at(name)
                .is_some_and(|symbol| symbol.declarations().contains(&declaration))
        };
        let access_of = |own: Node<'a>| {
            let access = own.outer();
            let is_access = access.is(K::PropertyAccessExpression) && access.name() == Some(own);
            let is_wanted = is_access
                && (is_deep
                    || is_target(access)
                    || outermost(access).outer().is(K::DeleteExpression))
                && is_it(own)
                && !self.context_of(own.file).is_of_new_object(access);
            is_wanted.then_some(access)
        };
        if name.is(K::PrivateIdentifier) {
            return declaration
                .outer()
                .walk(|_| true)
                .filter(|node| node.is(K::PrivateIdentifier) && node.text() == name.text())
                .filter_map(access_of)
                .collect();
        }
        let files =
            self.program.code_files().iter().filter(|file| {
                !file.is_declaration_file() && file.text.as_str().contains(name.text())
            });
        files
            .flat_map(|&file| {
                let identifiers = self.identifiers_in(file);
                identifiers.get(name.text()).cloned().unwrap_or_default()
            })
            .filter_map(access_of)
            .collect()
    }

    /// Whether code changes an object that it has just created, so that it cannot be one that others know already.
    fn is_of_new_object(self, access: Node<'a>) -> bool {
        let scope = scope_of(access);
        let object = access.expression();
        let is_built = unwrap(object).is(K::ThisKeyword) && scope.is(K::Constructor);
        is_built && holder_of_this(unwrap(object)) == Some(scope)
            || self.is_created_by(scope, object)
    }

    /// Whether only code that uses this variable can get at the object in it before the end of a wait.
    fn is_private_during(self, wait: Node<'a>, root: Root<'a>) -> bool {
        let Root::Variable(variable) = root else {
            return false;
        };
        let is_exported = variable.combined_modifier_flags() & modifier_flags::EXPORT != 0;
        if is_exported || !variable.is(K::VariableDeclaration) || self.has_assignments(variable) {
            return false;
        }
        let Some(value) = variable.initializer() else {
            return false;
        };
        let scope = scope_of(variable);
        self.is_created_by(scope, value)
            && self.uses_of_variable(variable).into_iter().all(|node| {
                let whole = outermost(node);
                let user = whole.outer();
                let is_own = match user.kind() {
                    K::PropertyAccessExpression | K::ElementAccessExpression => {
                        user.expression() == whole
                    }
                    K::SpreadAssignment
                    | K::SpreadElement
                    | K::TypeOfExpression
                    | K::TypeQuery
                    | K::PrefixUnaryExpression
                    | K::ExpressionStatement => true,
                    K::VariableDeclaration => {
                        !user.name().is_some_and(|name| name.is(K::Identifier))
                    }
                    _ => false,
                };
                // What gets the object only later cannot change it now.
                is_own
                    || scope_of(wait) == scope
                        && scope_of(node) == scope
                        && !can_follow(wait, node, scope)
            })
    }

    /// Whether code can run while a function waits. `own` is the variable that both use, if there is one.
    fn can_run_during(self, wait: Node<'a>, node: Node<'a>, own: Option<Node<'a>>) -> bool {
        let scope = scope_of(wait);
        let around = scope_of(node);
        // The same function could run twice at once, but that is rarely meant to happen.
        if around == scope {
            return false;
        }
        if is_within(node, scope) {
            // Each run of the function has its own variables, so only what runs apart from it counts.
            return own.is_none_or(|own| !is_within(own, scope))
                || self.runs_apart(node, wait, DEPTH);
        }
        // Code before the function, that ran before anything could call it.
        let is_done = is_within(scope, around)
            && node.end() <= scope.start()
            && !can_follow(node, scope, around);
        !is_done
    }

    /// Whether code in a function inside of another one can run while that one waits, and not only when it calls it.
    fn runs_apart(self, node: Node<'a>, wait: Node<'a>, depth: usize) -> bool {
        let scope = scope_of(wait);
        let Some(function) = function_around(node).filter(|&function| function != scope) else {
            return false;
        };
        if depth == 0 {
            return true;
        }
        let further = |place: Node<'a>| self.runs_apart(place, wait, depth - 1);
        // What runs after an `await` of its own does so while others wait, unless they wait for it.
        let is_late = self.is_after_await(node, function);
        let is_early = |place: Node<'a>| scope_of(place) != scope || can_follow(wait, place, scope);
        if function.is(K::FunctionDeclaration) || is_kept_in_variable(function) {
            let holder = if function.is(K::FunctionDeclaration) {
                function
            } else {
                outermost(function).outer()
            };
            return self.uses_of_variable(holder).into_iter().any(|place| {
                let whole = outermost(place);
                let user = whole.outer();
                let is_called = is_call(user) && callee_of(user) == whole;
                if !is_called {
                    return is_early(place);
                }
                let is_awaited = outermost(user).outer().is(K::AwaitExpression);
                further(place) || is_late && !is_awaited && is_early(place)
            });
        }
        if !is_function_literal(function) {
            return true;
        }
        let whole = outermost(function);
        let user = whole.outer();
        if !is_early(function) {
            return false;
        }
        let runs_now = is_call(user)
            && !is_deferred(function)
            && (callee_of(user) == whole
                || arguments_of(user)
                    .iter()
                    .position(|&argument| argument == whole)
                    .is_some_and(|index| self.runs_now(user, index)));
        if !runs_now {
            return true;
        }
        further(user) || is_late && is_async(function)
    }
}

/// `const reset = () => { ... }`
fn is_kept_in_variable(function: Node) -> bool {
    let user = outermost(function).outer();
    user.is(K::VariableDeclaration) && is_const(user)
}
