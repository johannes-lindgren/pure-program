//! What a call passes, and what the function that is called does with that.

use super::LazyReceivers;
use crate::builtins::Builtin;
use crate::ownership::receiver_of;
use std::rc::Rc;

use pure_typescript::{Memory, Node, SyntaxKind as K, Type};

use super::{
    Binding, Environment, NamesCalled, ParameterKey, PassedMethod, Target, Targets, Value,
};
use super::{Bindings, DESCRIBED, FunctionTarget};
use crate::context::Context;
use crate::effects::{FunctionEffects, IsRun};
use crate::inherited::is_of_every_function;
use crate::syntax::{arguments_of, is_function_literal, is_indirect, is_javascript, unwrap};

#[derive(Default)]
pub struct PassedMemory<'a> {
    environments: Memory<(Node<'a>, Node<'a>), Option<Environment<'a>>>,
}

/// An argument of a call, and what the function that is called can call of it.
#[derive(Clone, Debug)]
pub struct Passed<'a> {
    pub argument: Node<'a>,
    /// Whether it calls the argument itself.
    pub is_called: bool,
    /// Whether it calls functions inside the object or list that the argument is.
    pub is_inside_called: bool,
    /// Whether it only uses what is inside to describe properties, so that it only runs getters and setters.
    pub is_description: bool,
    /// The methods of the object that it can call.
    pub methods: Vec<PassedMethod<'a>>,
}

/// What can happen to a function that a call passes on to another function that
/// it passes, as in `pipe(random, map(isLow))`: whether one of those calls
/// what it gets. They can also be parameters of the function around the call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Receivers {
    Harmless,
    PassedIn,
    Harmful,
    /// One that is known calls it.
    Certain,
}

/// A part of a call that has functions inside, and what those can be.
pub struct GivenPart<'a> {
    pub data: Node<'a>,
    pub targets: Vec<Target<'a>>,
    /// Whether the callback calls them. Otherwise it was passed in, so that this is up to who did that.
    pub is_by_callback: bool,
}

impl<'a> Context<'a> {
    /// What the parameters of a function are in one call, if functions that can be
    /// read are passed to it: `create` in `const create = (build) => build().add(1)`
    /// does more with some functions than with others.
    pub fn environment_of(self, call: Node<'a>, declaration: Node<'a>) -> Option<Environment<'a>> {
        self.shared
            .callees
            .passed
            .environments
            .get((call, declaration), || {
                self.find_environment(call, declaration)
            })
    }

    fn find_environment(self, call: Node<'a>, declaration: Node<'a>) -> Option<Environment<'a>> {
        let arguments = call.arguments();
        if !call.is(K::CallExpression)
            || is_indirect(call)
            || arguments.iter().any(|each| each.is(K::SpreadElement))
        {
            return None;
        }
        let is_meant = |binding: &Binding<'a>| {
            let targets = &binding.value.targets;
            !targets.is_empty() && targets.iter().all(Target::has_body)
        };
        let passed: Vec<_> = arguments
            .iter()
            .map(|argument| Binding {
                value: if self.may_be_passed_function(argument, None) {
                    self.evaluate(argument, None)
                } else {
                    Value::nothing()
                },
                inside: self.functions_inside(argument, None),
                argument: None,
                given: None,
            })
            .collect();
        if !passed.iter().any(is_meant) {
            return None;
        }
        let called = self.context_of(declaration.file);
        let known: Bindings<'a> = declaration
            .parameters()
            .iter()
            .enumerate()
            .map(|(index, parameter)| {
                let binding = called.binding_for(parameter, index, &passed, None);
                (parameter, Rc::new(binding))
            })
            .filter(|(_, binding)| is_meant(binding))
            .collect();
        (!known.is_empty()).then(|| self.environment(known, 0, Rc::default()))
    }

    /// Tells which arguments of a call are functions that run during the call. If the
    /// function that is called cannot be read, assume that it calls all of them.
    pub fn passed_by(
        self,
        call: Node<'a>,
        callee: &Value<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Passed<'a>> {
        let receivers = LazyReceivers::new(self, call, callee);
        let targets = &callee.targets;
        let describe = |(index, argument): (usize, Node<'a>)| {
            let is_any_called = |is_inside: bool| {
                targets.iter().any(|target| {
                    self.is_called_by(target, call, argument, index, is_inside, env, &receivers)
                })
            };
            let methods = targets
                .iter()
                .filter_map(Target::function)
                .flat_map(|target| self.methods_passed(target, call, argument, index, &receivers))
                .collect();
            // `f.apply(object, [a, b])` passes what is in the list.
            if argument.is(K::SpreadElement) || (is_indirect(call) && !self.is_callable(argument)) {
                return Passed {
                    argument,
                    methods,
                    is_called: false,
                    is_inside_called: is_any_called(false) || is_any_called(true),
                    is_description: false,
                };
            }
            Passed {
                argument,
                methods,
                is_called: is_any_called(false) && self.may_be_passed_function(argument, env),
                is_inside_called: is_any_called(true),
                is_description: targets
                    .iter()
                    .all(|target| self.is_only_described_by(call, target, index)),
            }
        };
        arguments_of(call)
            .into_iter()
            .enumerate()
            .map(describe)
            .collect()
    }

    /// Whether it is known that an argument is a function, or has some inside.
    fn is_known_function(
        self,
        argument: Node<'a>,
        is_inside: bool,
        env: Option<&Environment<'a>>,
    ) -> bool {
        if argument.is(K::SpreadElement) {
            return self.holds_functions(self.type_at(argument.expression()), false);
        }
        let is_known = |targets: &[Target<'a>]| targets.iter().any(|each| !each.is_unresolved());
        if is_inside {
            return is_known(&self.functions_inside(argument, env));
        }
        self.may_be_passed_function(argument, env)
            && (is_known(&self.functions_of(argument, env)) || self.is_callable(argument))
    }

    /// Whether a function that is called can call an argument, or something inside of it.
    #[allow(clippy::too_many_arguments)]
    fn is_called_by(
        self,
        target: &Target<'a>,
        call: Node<'a>,
        argument: Node<'a>,
        index: usize,
        is_inside: bool,
        env: Option<&Environment<'a>>,
        receivers: &LazyReceivers<'a>,
    ) -> bool {
        let is_known_and_received = || {
            let is_unknown = || {
                self.functions_inside(argument, env)
                    .iter()
                    .any(Target::is_unresolved)
            };
            if is_inside
                && is_javascript(argument.file)
                && receivers.get() == Receivers::Certain
                && is_unknown()
            {
                return true;
            }
            self.is_known_function(argument, is_inside, env)
                && (receivers.get() != Receivers::Harmless)
        };
        let function = match target {
            Target::Pure if is_inside => return self.is_object_of_functions(argument),
            Target::Function(function) => function,
            _ => return !is_inside && self.is_assumed_called(call, target, argument),
        };
        let declaration = function.declaration;
        if let Some(described) = self.effects_in(declaration) {
            let places = if is_inside {
                &described.passes_on_inside
            } else {
                &described.passes_on
            };
            let places = places.as_deref().unwrap_or_default();
            if self.is_passed_at(call, described.rest, argument, places) && is_known_and_received()
            {
                return true;
            }
        }
        if is_inside && self.is_called_inside(call, declaration, argument) {
            return true;
        }
        if declaration.body().is_none() {
            return !is_inside && self.is_assumed_called(call, target, argument);
        }
        if self.is_only_in_arguments(function, call, index)
            && (self
                .context_of(declaration.file)
                .uses_one_of_arguments(declaration)
                || is_known_and_received())
        {
            return true;
        }
        self.parameters_getting(function, call, index)
            .into_iter()
            .any(|parameter| {
                // The arguments that a rest parameter collects are inside a list.
                let is_in_list = is_inside || parameter.dot_dot_dot_token().is_some();
                self.calls(declaration, ParameterKey::of(parameter, is_in_list))
                    || (self.passes_on(declaration, parameter, is_in_list)
                        && is_known_and_received())
            })
    }

    /// The parameters that can get the argument at this position.
    fn parameters_getting(
        self,
        target: &FunctionTarget<'a>,
        call: Node<'a>,
        index: usize,
    ) -> Vec<Node<'a>> {
        if target.is_bound {
            target.declaration.parameters().iter().collect()
        } else {
            self.parameters_for(target.declaration, call, index)
        }
    }

    fn methods_passed(
        self,
        target: &FunctionTarget<'a>,
        call: Node<'a>,
        argument: Node<'a>,
        index: usize,
        receivers: &LazyReceivers<'a>,
    ) -> Vec<PassedMethod<'a>> {
        let declaration = target.declaration;
        if declaration.body().is_none() {
            return if self.is_called_inside(call, declaration, argument) {
                self.methods_inside(argument, &NamesCalled::Any)
            } else {
                vec![]
            };
        }
        let parameters = self.parameters_getting(target, call, index);
        let called = self.context_of(declaration.file);
        let is_passed_on = parameters
            .iter()
            .any(|&parameter| called.passes_on(declaration, parameter, true));
        if is_passed_on && (receivers.get() != Receivers::Harmless) {
            return self.methods_inside(argument, &NamesCalled::Any);
        }
        self.methods_called(argument, declaration, &parameters)
    }

    /// Whether a function only passes what is inside an argument to functions such as `Object.defineProperty`.
    fn is_only_described_by(self, call: Node<'a>, target: &Target<'a>, index: usize) -> bool {
        let Some(function) = target.function() else {
            return false;
        };
        let declaration = function.declaration;
        if declaration.body().is_none()
            || function.is_bound
            || self.is_only_in_arguments(function, call, index)
        {
            return false;
        }
        let called = self.context_of(declaration.file);
        self.parameters_for(declaration, call, index)
            .into_iter()
            .all(|parameter| {
                let is_described = match &called.names_called(declaration, parameter) {
                    NamesCalled::Any => false,
                    NamesCalled::Some(names) => names.iter().all(|name| name.name == DESCRIBED),
                };
                is_described && !called.passes_on(declaration, parameter, true)
            })
    }

    /// The methods of an argument that a function can call, if it gets that for one of these parameters.
    pub fn methods_called(
        self,
        argument: Node<'a>,
        declaration: Node<'a>,
        parameters: &[Node<'a>],
    ) -> Vec<PassedMethod<'a>> {
        let called = self.context_of(declaration.file);
        parameters
            .iter()
            .flat_map(|&parameter| {
                if !called.calls(declaration, ParameterKey::Inside(parameter)) {
                    return vec![];
                }
                let names = called.names_called(declaration, parameter);
                let methods = self.methods_inside(argument, &names);
                let is_result_used = called.calls(declaration, ParameterKey::Result(parameter));
                if (is_result_used && !self.may_hold_only_data(argument, &methods, None))
                    || (methods.is_empty() && self.lacks_method(argument, &names))
                {
                    vec![PassedMethod::unresolved()]
                } else {
                    methods
                }
            })
            .collect()
    }

    /// Whether a function calls a method that an object in JavaScript does not have here, so that
    /// it has to come from code that is not understood: `copy[name] = object[name]`.
    fn lacks_method(self, argument: Node<'a>, names: &NamesCalled<'a>) -> bool {
        let node = unwrap(argument);
        if !is_javascript(node.file) || !self.functions_inside(node, None).is_empty() {
            return false;
        }
        if self.is_unread_collection(node) {
            return match names {
                NamesCalled::Any => true,
                NamesCalled::Some(names) => names
                    .iter()
                    .any(|name| matches!(name.name, "entries" | "forEach" | "get" | "values")),
            };
        }
        if self.is_list(node) {
            return self.holds_others(node, 0);
        }
        let NamesCalled::Some(names) = names else {
            return false;
        };
        let r#type = self.type_at(node);
        self.object_literal_of(node).is_none()
            && (!r#type.is_any() || node.is(K::CallExpression))
            && !self.is_primitive(node)
            && !self.is_callable(node)
            && names.iter().any(|name| {
                !name.is_of_part
                    && name.name != DESCRIBED
                    && !is_of_every_function(name.name)
                    && r#type.property(name.name).is_none()
            })
    }

    pub fn receivers_in(self, call: Node<'a>, callee: &Value<'a>) -> Receivers {
        // A function that was made in another one can have more functions than are known here.
        let is_closed = callee.targets.iter().all(|target| {
            target.function().is_some_and(|function| {
                let is_known = |parameter: Node<'a>| {
                    let env = function.env.as_ref();
                    env.is_some_and(|env| env.get(parameter).is_some())
                };
                function
                    .declaration
                    .ancestors()
                    .skip(1)
                    .filter(|outer| outer.kind().is_function_like())
                    .flat_map(|outer| outer.parameters().iter())
                    .all(is_known)
            })
        });
        if !is_closed {
            return Receivers::Harmful;
        }
        let mut targets = callee.captured.to_vec();
        for argument in arguments_of(call) {
            if self.may_be_passed_function(argument, None) && !argument.is(K::SpreadElement) {
                targets.extend(self.functions_of(argument, None).iter().cloned());
            }
            targets.extend(self.functions_inside(argument, None).iter().cloned());
        }
        let mut found = Receivers::Harmless;
        for target in &targets {
            match target {
                Target::Parameter(_) if found == Receivers::Harmless => found = Receivers::PassedIn,
                Target::Parameter(_) => {}
                Target::Function(function) => {
                    if self.calls_what_it_gets(function.declaration) {
                        return Receivers::Certain;
                    }
                }
                _ => found = Receivers::Harmful,
            }
        }
        found
    }

    /// What a method such as `forEach` takes from a list and gives to a function that
    /// calls it, as in `[log].forEach(run)`. For a function that is written in the
    /// call itself, `list_of_callback` tells what its parameter stands for.
    pub fn given_to_callbacks(self, call: Node<'a>, callee: &Value<'a>) -> Vec<GivenPart<'a>> {
        let arguments = arguments_of(call);
        let is_callback = |argument: Node<'a>| {
            callee.targets.iter().any(|target| match target {
                Target::Parameter(_) => self.is_assumed_called(call, target, argument),
                Target::Function(function) => self
                    .builtin_in(call, function.declaration)
                    .is_some_and(|builtin| {
                        builtin.described.is_none() && builtin.is_callback_at(call, argument)
                    }),
                _ => false,
            })
        };
        let callbacks: Vec<_> = arguments
            .iter()
            .copied()
            .filter(|&argument| {
                !is_function_literal(unwrap(argument))
                    && self.may_be_function(argument)
                    && is_callback(argument)
            })
            .collect();
        if callbacks.is_empty() {
            return vec![];
        }
        let receivers: Vec<Targets<'a>> = callbacks
            .iter()
            .map(|&callback| self.functions_of(callback, None))
            .collect();
        let mut receivers = receivers.iter().flat_map(|targets| targets.iter());
        let is_called = receivers.clone().any(|target| {
            target
                .declaration()
                .is_some_and(|declaration| self.calls_what_it_gets(declaration))
        });
        if !is_called && !receivers.any(|target| target.parameter().is_some()) {
            return vec![];
        }

        let receiver = if is_indirect(call) {
            None
        } else {
            receiver_of(call)
        };
        let others = arguments
            .into_iter()
            .filter(|argument| !callbacks.contains(argument));
        receiver
            .into_iter()
            .chain(others)
            .filter_map(|data| {
                let mut known = vec![];
                if Some(data) != receiver && self.may_be_passed_function(data, None) {
                    known.extend(self.functions_of(data, None).iter().cloned());
                }
                known.extend(self.functions_inside(data, None).iter().cloned());
                known.retain(|target| !target.is_unresolved());
                // For data without a type, it would only be a guess that there are functions in it.
                let is_typed = || {
                    self.is_object_of_functions(data)
                        || contents_of_type(self.type_at(data)).iter().any(|&part| {
                            self.is_function_type(part) || self.holds_functions(part, false)
                        })
                };
                if known.is_empty() {
                    if !is_typed() {
                        return None;
                    }
                    known.push(Target::Unresolved);
                }
                Some(GivenPart {
                    data,
                    targets: known,
                    is_by_callback: is_called,
                })
            })
            .collect()
    }

    pub fn calls_what_it_gets(self, declaration: Node<'a>) -> bool {
        if declaration.body().is_none() {
            // What it keeps can be called later, which only this kind of analysis always finds,
            // but not for `{ get() { ... } }`.
            let finds_kept = |builtin: &Builtin| {
                let describes = builtin.implicit.as_ref().is_some_and(|implicit| {
                    let mut kept = builtin.stores.iter();
                    kept.any(|place| implicit.getters.contains(place))
                });
                builtin.stores.is_empty() || (self.is_closed() && !describes)
            };
            let standard = self
                .builtin_of(declaration)
                .filter(|builtin| builtin.described.is_none() && finds_kept(builtin));
            if let Some(builtin) = standard {
                return !(builtin.calls.is_empty() && builtin.later.is_empty());
            }
            let has = |places: &Option<Vec<_>>| places.as_ref().is_some_and(|all| !all.is_empty());
            return self.effects_in(declaration).is_none_or(|described| {
                described.is_run_at(None) != IsRun::No
                    || described.is_inside_run_at(None) != IsRun::No
                    || has(&described.passes_on)
                    || has(&described.passes_on_inside)
            });
        }
        declaration.parameters().iter().any(|parameter| {
            [false, true].into_iter().any(|is_inside| {
                self.calls(declaration, ParameterKey::of(parameter, is_inside))
                    || self.passes_on(declaration, parameter, is_inside)
            })
        })
    }

    /// Whether an effect file says that a function calls what is inside this argument.
    pub fn is_called_inside(
        self,
        call: Node<'a>,
        declaration: Node<'a>,
        argument: Node<'a>,
    ) -> bool {
        self.effects_in(declaration)
            .is_some_and(|described| self.is_inside_run(call, &described, argument))
    }

    pub fn is_run_by(self, call: Node<'a>, entry: &FunctionEffects, argument: Node<'a>) -> bool {
        match entry.is_run_at(position_of(call, argument)) {
            IsRun::Yes => true,
            IsRun::No => false,
            IsRun::Maybe => self.may_be_callback(argument),
        }
    }

    pub fn is_inside_run(
        self,
        call: Node<'a>,
        entry: &FunctionEffects,
        argument: Node<'a>,
    ) -> bool {
        match entry.is_inside_run_at(position_of(call, argument)) {
            IsRun::Yes => true,
            IsRun::No => false,
            IsRun::Maybe => self.is_object_of_functions(argument),
        }
    }
}

/// What is in a promise, a set or a map, for which there is no property.
pub fn contents_of_type<'a>(r#type: Type<'a>) -> &'a [Type<'a>] {
    if r#type.is_reference() {
        r#type.arguments()
    } else {
        &[]
    }
}

/// The position of the parameter that gets an argument. `None` if that is not clear.
pub fn position_of<'a>(call: Node<'a>, argument: Node<'a>) -> Option<usize> {
    let arguments = arguments_of(call);
    let index = arguments.iter().position(|&each| each == argument)?;
    if is_indirect(call)
        || arguments[..=index]
            .iter()
            .any(|each| each.is(K::SpreadElement))
    {
        return None;
    }
    // A tag gets the text first.
    Some(index + usize::from(call.is(K::TaggedTemplateExpression)))
}
