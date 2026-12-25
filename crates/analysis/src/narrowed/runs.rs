//! What runs during a call, and not only after it.

use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Memory, Node, SyntaxKind as K};
use rustc_hash::FxBuildHasher;

use crate::callees::{ParameterKey, Target};
use crate::context::Context;
use crate::syntax::{
    arguments_of, callee_of, function_around, is_async, is_call, is_function_literal, is_indirect,
    unwrap,
};

/// More functions are not looked at for one call.
const MANY: usize = 400;

/// Many calls run the same functions, so what those run is kept, for calls that are awaited and others.
pub type RunMemory<'a> = Memory<(Node<'a>, bool), Rc<[Node<'a>]>>;

/// The functions that run before a call is done.
pub struct Run<'a> {
    context: Context<'a>,
    functions: IndexSet<Node<'a>, FxBuildHasher>,
    /// Whether the code after the call waits for its promise.
    is_awaited: bool,
}

impl<'a> Context<'a> {
    /// The function that a field of a class starts with: `logout = () => { this.user = undefined }`.
    /// Something can replace it, so for effects it counts as unknown, but it is very likely what runs.
    pub fn function_written_in_field(self, callee: Node<'a>) -> Option<Node<'a>> {
        let name = Some(callee)
            .filter(|callee| callee.is(K::PropertyAccessExpression))
            .and_then(Node::name)?;
        let field = self
            .symbol_at(name)?
            .value_declaration()
            .filter(|field| field.is(K::PropertyDeclaration))?;
        let value = unwrap(field.initializer()?);
        is_function_literal(value).then_some(value)
    }

    /// Whether a call runs the function at this position right away, as `forEach` does and `setTimeout` does not.
    /// `false` if nobody knows.
    pub fn runs_now(self, call: Node<'a>, index: usize) -> bool {
        if is_indirect(call) {
            return false;
        }
        self.callee_of(call, None)
            .targets
            .iter()
            .filter_map(Target::declaration)
            .any(|declaration| {
                if declaration.body().is_some() {
                    return declaration
                        .parameters()
                        .get(index)
                        .is_some_and(|parameter| {
                            self.calls(declaration, ParameterKey::Itself(parameter))
                        });
                }
                self.builtin_in(call, declaration)
                    .is_some_and(|builtin| builtin.is_at(index, &builtin.calls))
            })
    }

    /// Whether something in a function only runs after it gave back control for the first time.
    pub fn is_after_await(self, node: Node<'a>, function: Node<'a>) -> bool {
        is_async(function)
            && function.body().is_some_and(|body| {
                body.walk(|each| !each.kind().is_function_like())
                    .any(|each| {
                        // The value that is waited for is still found before.
                        each.is(K::AwaitExpression) && each.end() <= node.start()
                    })
            })
    }

    /// The functions with code that a call runs itself, before it is done.
    fn run_by(self, call: Node<'a>) -> Vec<Node<'a>> {
        let callee = unwrap(callee_of(call));
        let mut found = vec![];
        let mut add = |function: Node<'a>| {
            if function.body().is_some() && !found.contains(&function) {
                found.push(function);
            }
        };
        if is_function_literal(callee) {
            add(callee);
        } else {
            let value = self.callee_of(call, None);
            let targets = value.targets.iter().filter_map(Target::declaration);
            targets
                .chain(self.function_written_in_field(callee))
                .for_each(&mut add);
        }
        for (index, argument) in arguments_of(call).into_iter().enumerate() {
            let literal = unwrap(argument);
            let is_literal = is_function_literal(literal);
            if !(is_literal || self.is_callable(argument)) || !self.runs_now(call, index) {
                continue;
            }
            if is_literal {
                add(literal);
            } else {
                let functions = self.functions_of(argument, None);
                let functions = functions.iter().filter_map(Target::declaration);
                functions.for_each(&mut add);
            }
        }
        found
    }

    /// The same for all calls in a function.
    fn run_in(self, function: Node<'a>, is_awaited: bool) -> Rc<[Node<'a>]> {
        let known = &self.shared.narrowed.runs;
        known.get((function, is_awaited), || {
            let context = self.context_of(function.file);
            let parts = function.parameters().iter().chain(function.body());
            parts
                .flat_map(|part| part.walk(|each| !each.kind().is_function_like()))
                .filter(|&node| {
                    is_call(node) && (is_awaited || !context.is_after_await(node, function))
                })
                .flat_map(|call| context.run_by(call))
                .collect()
        })
    }
}

impl<'a> Run<'a> {
    pub fn of(context: Context<'a>, call: Node<'a>) -> Self {
        let is_awaited = call
            .ancestors()
            .take_while(|each| !each.kind().is_function_like())
            .any(|each| each.is(K::AwaitExpression));
        let mut functions: IndexSet<_, FxBuildHasher> = context.run_by(call).into_iter().collect();
        let mut next = 0;
        while let Some(&function) = functions.get_index(next).filter(|_| next < MANY) {
            functions.extend(context.run_in(function, is_awaited).iter().copied());
            next += 1;
        }
        Self {
            context,
            functions,
            is_awaited,
        }
    }

    /// Whether the call runs this code before it is done.
    pub fn has(&self, node: Node<'a>) -> bool {
        self.function_of(node).is_some()
    }

    /// The function that runs with this code in it.
    pub fn function_of(&self, node: Node<'a>) -> Option<Node<'a>> {
        function_around(node).filter(|&function| {
            self.functions.contains(&function)
                && (self.is_awaited || !self.context.is_after_await(node, function))
        })
    }
}
