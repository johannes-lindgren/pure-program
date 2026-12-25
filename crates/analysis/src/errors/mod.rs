//! Finds out whether an error can leave a function. An error that a promise is
//! rejected with counts too: the type of a promise does not show that either.

mod callbacks;
mod names;
mod never;
mod promises;

use std::cell::RefCell;

use pure_typescript::{Memory, Node, SyntaxKind as K, modifier_flags};
use rustc_hash::{FxHashMap, FxHashSet};

pub use never::initializer_of;
pub use promises::{is_certainly_promise, may_be_promise};

use crate::context::Context;
use crate::syntax::{callee_of, is_async, is_call, is_function_literal, unwrap};

/// What happens to an error of a function, where the function is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handled {
    /// Whether an error that it throws is caught.
    pub throws: bool,
    /// Whether it is handled if the promise that it returns is rejected.
    pub rejects: bool,
}

/// What runs as a whole, and what is known to be handled outside of it.
#[derive(Clone, Copy, Debug)]
pub struct ErrorUnit<'a> {
    pub node: Node<'a>,
    pub handled: Handled,
}

impl Handled {
    pub const NOTHING: Self = Self {
        throws: false,
        rejects: false,
    };
    const EVERYTHING: Self = Self {
        throws: true,
        rejects: true,
    };

    /// What is handled in all of these.
    pub fn both(all: impl IntoIterator<Item = Self>) -> Self {
        all.into_iter().fold(Self::EVERYTHING, |one, other| Self {
            throws: one.throws && other.throws,
            rejects: one.rejects && other.rejects,
        })
    }

    /// An error in an `async` function does not leave it in another way than as a promise.
    fn is_error_of(self, node: Node) -> bool {
        if node.kind().is_function_like() && is_plain_async(node) {
            self.rejects
        } else {
            self.throws
        }
    }
}

/// How many functions may pass something to each other before it counts as not handled.
const MAX_DEPTH: usize = 6;

#[derive(Default)]
pub struct ErrorMemory<'a> {
    /// What is being looked at, since functions can pass a parameter to each other in a circle.
    active: RefCell<FxHashMap<Node<'a>, Handled>>,
    /// Only answers that did not depend on what was being looked at.
    answers: Memory<(Node<'a>, Handled), Handled>,
    /// The promises with a name that are being looked at.
    followed: RefCell<FxHashSet<Node<'a>>>,
}

/// What an expression is used in, apart from syntax that does not change its value.
#[derive(Clone, Copy)]
struct Use<'a> {
    child: Node<'a>,
    parent: Node<'a>,
}

fn user_of(expression: Node) -> Use {
    let inner = unwrap(expression);
    let mut child = expression;
    while child.outer().kind().is_expression() && unwrap(child.outer()) == inner {
        child = child.outer();
    }
    Use {
        child,
        parent: child.outer(),
    }
}

/// Whether something is passed to this call, and not called by it.
fn is_passed_to<'a>(call: Node<'a>, child: Node<'a>) -> bool {
    is_call(call) && callee_of(call) != child
}

/// An error in an `async` generator goes to the loop that reads it.
pub fn is_plain_async(declaration: Node) -> bool {
    is_async(declaration) && !is_generator(declaration)
}

pub fn is_generator(declaration: Node) -> bool {
    declaration.asterisk_token().is_some()
}

/// A generator runs where it is read. That is only clear if it happens at the call.
fn is_read_in_place(call: Node) -> bool {
    let Use { child, parent } = user_of(call);
    (parent.is(K::ForOfStatement) && parent.expression() == child) || parent.is(K::SpreadElement)
}

impl<'a> Context<'a> {
    /// Whether an error at this place is caught before it leaves the unit, or outside of that.
    pub fn is_error_caught(self, node: Node<'a>, unit: ErrorUnit<'a>) -> bool {
        let mut child = node;
        while child != unit.node {
            let Some(parent) = child.parent() else {
                return false;
            };
            if parent.is(K::TryStatement)
                && parent.try_block() == child
                && parent.catch_clause().is_some()
            {
                return true;
            }
            // This runs with the constructor, and not where the class is.
            if parent != unit.node
                && parent.is(K::PropertyDeclaration)
                && parent.initializer() == Some(child)
                && parent.modifier_flags() & modifier_flags::STATIC == 0
            {
                return unit.node.is(K::Constructor)
                    && unit.node.parent() == parent.parent()
                    && unit.handled.throws;
            }
            // A part of the unit can be a callback that is written in place.
            if parent.kind().is_function_like() && parent != unit.node {
                return self.handled_for_function(parent, unit).is_error_of(parent);
            }
            child = parent;
        }
        unit.handled.is_error_of(unit.node)
    }

    /// For a function that is written in a call, and that call.
    fn handled_for_function(self, declaration: Node<'a>, unit: ErrorUnit<'a>) -> Handled {
        if !is_function_literal(declaration) {
            return Handled::NOTHING;
        }
        let Use { child, parent } = user_of(declaration);
        if !is_call(parent) {
            Handled::NOTHING
        } else if callee_of(parent) == child {
            self.handled_for_callee(parent, Some(declaration), unit)
        } else {
            self.handled_for_callback(parent, child, Some(declaration), unit)
        }
    }

    /// For the function that a call runs.
    pub fn handled_for_callee(
        self,
        call: Node<'a>,
        declaration: Option<Node<'a>>,
        unit: ErrorUnit<'a>,
    ) -> Handled {
        if declaration.is_some_and(is_generator) {
            return Handled {
                throws: is_read_in_place(call) && self.is_error_caught(call, unit),
                rejects: false,
            };
        }
        let rejects = self.is_rejection_caught(call, unit, false);
        // The functions of JavaScript itself that return a promise do not throw otherwise.
        let is_rejection_only = declaration
            .is_some_and(|declaration| self.is_standard_library(declaration))
            && may_be_promise(self.type_at(call));
        Handled {
            throws: if is_rejection_only {
                rejects
            } else {
                self.is_error_caught(call, unit)
            },
            rejects,
        }
    }

    /// For a function without source, of which it is not known in which way its errors leave it.
    pub fn is_handled_for(self, call: Node<'a>, called: Node<'a>, handled: Handled) -> bool {
        if let Some(errors) = self.builtin_of(called).and_then(|builtin| builtin.errors) {
            return (handled.throws || !errors.throws) && (handled.rejects || !errors.rejects);
        }
        handled.throws
            && (handled.rejects
                || self.is_standard_library(called)
                || !may_be_promise(self.type_at(call)))
    }
}
