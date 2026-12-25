//! Whose object a call gives.

use crate::syntax::{call_in_place};
use super::{is_deferred, object_of_call, receiver_of};
use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K};

use super::{Owners, Question, created};
use crate::builtins::{Builtin, Returns, objects_at};
use crate::callees::{
    Target, gives_itself, gives_new, passed_at,
    };
use crate::context::Context;
use crate::effects::Place;
use crate::syntax::{arguments_of, is_function_literal, is_indirect, unwrap};

impl<'a> Context<'a> {
    /// What a call of `reduce` can give, and what its callback gets as its first
    /// argument. Without a first value, that starts as an item of the list.
    pub fn results_of_reduce(self, call: Node<'a>) -> Option<Vec<Node<'a>>> {
        let arguments = call.arguments();
        let callback = arguments.first()?;
        if arguments.len() != 2 || !is_function_literal(callback) || is_deferred(callback) {
            return None;
        }
        let callee = self.direct_callee(call)?;
        let is_reduce = self.is_standard_library(callee)
            && matches!(
                &*self.name_of(callee),
                "Array.reduce"
                    | "Array.reduceRight"
                    | "ReadonlyArray.reduce"
                    | "ReadonlyArray.reduceRight"
            );
        is_reduce.then(|| {
            arguments
                .get(1)
                .into_iter()
                .chain(self.returned_by(callback).iter().copied())
                .collect()
        })
    }
}

impl<'a> Question<'a, '_> {
    pub fn owners_of_result(&self, call: Node<'a>) -> Owners<'a> {
        let context = self.context;
        if let Some(callee) = context
            .direct_callee(call)
            .filter(|callee| callee.body().is_none())
        {
            return self.owners_of_builtin(call, context.builtin_in(call, callee).as_deref());
        }
        // What a function creates and returns was created during this run too.
        let targets = context.callee_of(call, self.env.as_ref()).targets;
        if targets.is_empty() {
            return None;
        }
        let method = unwrap(call.expression());
        if method.is(K::PropertyAccessExpression)
            && targets.iter().all(|target| matches!(target, Target::Data))
        {
            let name = method.name()?.text();
            return if gives_new(name) {
                created()
            } else if gives_itself(name) {
                self.owners(method.expression())
            } else {
                None
            };
        }
        let mut all = vec![];
        for target in targets.iter() {
            all.extend(self.owners_of_returned(call, target)?.iter().copied());
        }
        Some(Rc::new(all.into_iter().collect()))
    }

    fn owners_of_returned(&self, call: Node<'a>, target: &Target<'a>) -> Owners<'a> {
        let context = self.context;
        let function = target.function()?;
        let declaration = function.declaration;
        // What `f.bind(null, box)` was given is not among the arguments of the call.
        if function.is_bound || declaration.body().is_none() || declaration.is(K::Constructor) {
            return None;
        }
        // Each call of a generator function gives a new iterator.
        if declaration.asterisk_token().is_some() {
            return created();
        }
        if is_deferred(declaration) {
            return None;
        }
        let returned = context.returned_by(declaration);
        // Without a result, there is no object to change.
        if returned.is_empty() {
            return created();
        }
        // Something that is called where it is written can use what is around it.
        let is_in_place = call_in_place(declaration) == Some(call);
        let own = Self {
            context: context.context_of(declaration.file),
            run: if is_in_place { self.run } else { declaration },
            env: self.env.clone().filter(|_| is_in_place),
            circles: self.circles,
        };
        let mut all = vec![];
        for &source in own.all_owners(returned.iter().copied())?.iter() {
            if source == declaration {
                all.extend(self.owners(object_of_call(call)?)?.iter().copied());
                continue;
            }
            let index = Some(source)
                .filter(|source| source.is(K::Parameter))
                .and_then(|parameter| declaration.parameters().position(parameter));
            let Some(index) = index else {
                if !is_in_place {
                    return None;
                }
                all.push(source);
                continue;
            };
            let passed: Vec<_> = passed_at(call, index)?
                .into_iter()
                .filter(|&argument| !context.is_primitive(argument))
                .collect();
            if !passed.is_empty() {
                all.extend(self.all_owners(passed)?.iter().copied());
            }
        }
        Some(Rc::new(all.into_iter().collect()))
    }

    /// What `new C()` gives is new, unless the constructor returns something else.
    pub fn owners_of_instance(&self, node: Node<'a>) -> Owners<'a> {
        let context = self.context;
        let targets = context.callee_of(node, None).targets;
        let Some(declaration) = targets.first().and_then(Target::declaration) else {
            return created();
        };
        if declaration.body().is_some() {
            let returned = context.returned_by(declaration);
            let is_new = returned.iter().all(|&value| context.is_primitive(value));
            return if is_new { created() } else { None };
        }
        // `new Uint8Array(buffer)` is a window on the buffer, and `new Object(box)` is `box` itself.
        let is_window = context
            .builtin_in(node, declaration)
            .is_some_and(|builtin| {
                matches!(
                    builtin.returns,
                    Some(Returns::Inside | Returns::Place(Place::At(0)))
                )
            });
        match arguments_of(node).first() {
            Some(&first) if is_window => self.owners(first),
            _ => created(),
        }
    }

    fn owners_of_builtin(&self, call: Node<'a>, builtin: Option<&Builtin>) -> Owners<'a> {
        match builtin.and_then(|builtin| builtin.returns.clone()) {
            Some(Returns::New | Returns::Primitive) => return created(),
            Some(Returns::Place(place)) => {
                return self.owners((*objects_at(call, &[place], None).first()?)?);
            }
            Some(Returns::Inside) => {
                let receiver = if is_indirect(call) {
                    None
                } else {
                    receiver_of(call)
                };
                if let Some(receiver) = receiver {
                    let is_window =
                        builtin.is_some_and(|builtin| builtin.name.ends_with(".subarray"));
                    return if is_window {
                        self.owners(receiver)
                    } else {
                        self.owners_inside(receiver, call, None)
                    };
                }
            }
            _ => {}
        }
        self.all_owners(self.context.results_of_reduce(call)?)
    }
}
