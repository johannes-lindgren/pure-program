//! Writes down what a function of the project does in the way of an effect file.

use std::rc::Rc;

use pure_core::Effect;
use pure_typescript::{File, Memory, Node, SyntaxKind as K, Visit};
use rustc_hash::FxHashSet;

use crate::builtins::Returns;
use crate::callees::{ParameterKey, Target, Value};
use crate::context::Context;
use crate::effects::{
    DeclaredEffect, FunctionEffects, Inside, IsRun, Moment, ParameterEffects, Place, Positions,
    PromiseEffects, ValueEffects, declared_name, has_effect, inside_at, summarized,
};
use crate::errors::is_generator;
use crate::exported::is_name;
use crate::facts::{Analyzer, Circumstances, Functions};
use crate::imports::Imports;
use crate::syntax::{arguments_of, function_around, is_async, is_call, is_indirect, is_within};

/// Leaves out what does not say anything.
pub fn without_empty(entry: &FunctionEffects) -> FunctionEffects {
    fn of_value(value: &ValueEffects) -> ValueEffects {
        match value {
            ValueEffects::Object(object) => ValueEffects::Object(Rc::new(FunctionEffects {
                inside: object.inside.as_ref().map(|inside| {
                    let parts = inside.iter();
                    parts
                        .map(|(name, value)| (name.clone(), of_value(value)))
                        .collect()
                }),
                ..without_empty(object)
            })),
            _ => value.clone(),
        }
    }
    fn of_parameter(parameter: &Rc<ParameterEffects>) -> Rc<ParameterEffects> {
        let of_values = |values: &Positions<ValueEffects>| {
            let values = values.0.iter();
            Positions(values.map(|(&key, value)| (key, of_value(value))).collect())
        };
        Rc::new(ParameterEffects {
            params: parameter.params.as_ref().map(of_values),
            ..(**parameter).clone()
        })
    }
    // If a part of a function is unknown, it can call everything, so "none" would only be confusing.
    let is_telling = |params: &&Positions<Rc<ParameterEffects>>| {
        !has_effect(entry.effects(), &Effect::Unknown)
            || params.0.keys().any(|&place| place != Place::Every)
    };
    let params = entry.params.as_ref().filter(is_telling).map(|params| {
        let params = params.0.iter();
        Positions(
            params
                .map(|(&key, item)| (key, of_parameter(item)))
                .collect(),
        )
    });
    FunctionEffects {
        params,
        returns: entry.returns.as_ref().map(of_value),
        ..entry.clone()
    }
}

/// Whose object it is that a function returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    New,
    Primitive,
    At(Place),
}

pub struct Describer<'a> {
    functions: Rc<Functions<'a>>,
    analyzer: Analyzer<'a>,
    known: Memory<Node<'a>, Rc<FunctionEffects>>,
    /// For the same function, it is the same object.
    entries: Memory<Node<'a>, Rc<FunctionEffects>>,
    /// What was found about what functions pass to their parameters.
    given: Memory<Node<'a>, Positions<ValueEffects>>,
    /// For functions that return functions, what those do.
    results: Memory<Node<'a>, Option<FunctionEffects>>,
    /// What the entry points create on import, which can come from any of their functions.
    left: Option<Left<'a>>,
}

/// The hidden functions that an import left behind.
struct Left<'a> {
    names: FxHashSet<String>,
    imports: Rc<Imports<'a>>,
}

fn unknown_value() -> ValueEffects {
    ValueEffects::Object(Rc::new(FunctionEffects::unknown()))
}

fn harmless() -> FunctionEffects {
    FunctionEffects::of(vec![])
}

fn later() -> Rc<ParameterEffects> {
    Rc::new(ParameterEffects {
        runs: Some(Moment::Later),
        ..ParameterEffects::default()
    })
}

/// Everything inside runs.
fn all_inside() -> Inside<Rc<ParameterEffects>> {
    let run = ParameterEffects {
        runs: Some(Moment::Now),
        ..ParameterEffects::default()
    };
    Inside::from_iter([("*".to_owned(), Rc::new(run))])
}

/// Puts effects together, in a fixed order.
fn unite(effects: impl IntoIterator<Item = DeclaredEffect>) -> Vec<DeclaredEffect> {
    fn order_of(effect: &DeclaredEffect) -> (u8, String) {
        let kind = match effect {
            DeclaredEffect::Named(Effect::Mutates(_)) => 3,
            DeclaredEffect::Named(_) => 0,
            DeclaredEffect::Mutates(_) => 1,
            DeclaredEffect::Escapes(_) => 2,
        };
        (kind, declared_name(effect).into_owned())
    }
    let (mut names, mut places) = (vec![], vec![]);
    for effect in effects {
        match effect {
            DeclaredEffect::Named(effect) => names.push(effect),
            place => places.push(place),
        }
    }
    names.sort();
    names.dedup();
    let names = summarized(names).into_iter().map(DeclaredEffect::Named);
    let mut all: Vec<_> = names.chain(places).collect();
    all.sort_by_cached_key(order_of);
    all.dedup();
    all
}

fn with_unknown(entry: FunctionEffects) -> FunctionEffects {
    let unknown = DeclaredEffect::Named(Effect::Unknown);
    let effects = entry.effects().iter().cloned().chain([unknown]);
    FunctionEffects {
        effects: Some(unite(effects)),
        ..entry
    }
}

fn some_if_any<Item>(items: Vec<Item>) -> Option<Vec<Item>> {
    (!items.is_empty()).then_some(items)
}

fn depends_on_call(value: &ValueEffects) -> bool {
    value.object().is_some_and(|object| {
        object.param.is_some() || object.keeps.is_some() || object.keeps_inside.is_some()
    })
}

/// What a function returns, from whose object that is and what calling it does.
fn value_from(owner: Option<Owner>, result: Option<FunctionEffects>) -> Option<ValueEffects> {
    let place = match owner {
        Some(Owner::Primitive) => return Some(ValueEffects::Primitive),
        None => return result.map(|result| ValueEffects::Object(Rc::new(result))),
        Some(Owner::New) => {
            return Some(match result {
                Some(result) => ValueEffects::Object(Rc::new(FunctionEffects {
                    new: Some(true),
                    ..result
                })),
                None => ValueEffects::New,
            });
        }
        Some(Owner::At(place)) => place,
    };
    let itself = FunctionEffects {
        keeps: Some(vec![place]),
        ..harmless()
    };
    let object = match result {
        Some(result) if result == itself => FunctionEffects::default(),
        Some(result) => result,
        None => FunctionEffects::unknown(),
    };
    Some(ValueEffects::Object(Rc::new(FunctionEffects {
        param: Some(place),
        ..object
    })))
}

/// For a function that calls what it gets at these places, and nothing else. `count` is the number of parameters.
fn params_of(
    called: &[usize],
    called_inside: &[usize],
    count: Option<usize>,
    given_at: impl Fn(usize) -> Positions<ValueEffects>,
) -> Positions<Rc<ParameterEffects>> {
    let mut params = Positions::default();
    for &place in called.iter().chain(called_inside) {
        let is_called = called.contains(&place);
        let given = is_called.then(|| given_at(place));
        let parameter = ParameterEffects {
            runs: Some(if is_called {
                Moment::Now
            } else {
                Moment::Later
            }),
            params: given.filter(|given| !given.0.is_empty()),
            inside: called_inside.contains(&place).then(all_inside),
            ..ParameterEffects::default()
        };
        params.0.insert(Place::At(place), Rc::new(parameter));
    }
    if params.0.is_empty() || count.is_none_or(|count| params.0.len() < count) {
        params.0.insert(Place::Every, later());
    }
    params
}

/// All positions that some of these are about.
fn places_in<'p, Item: 'p>(
    all: impl IntoIterator<Item = Option<&'p Positions<Item>>>,
) -> Vec<Place> {
    let mut places: Vec<_> = all
        .into_iter()
        .flatten()
        .flat_map(|positions| positions.0.keys().copied())
        .collect();
    places.sort_unstable();
    places.dedup();
    places
}

fn merge_params(all: &[&FunctionEffects]) -> Positions<Rc<ParameterEffects>> {
    let mut merged = Positions::default();
    for place in places_in(all.iter().map(|entry| entry.params.as_ref())) {
        let Place::At(index) = place else {
            continue;
        };
        let found: Vec<_> = all.iter().map(|entry| entry.parameter_at(index)).collect();
        let is_later = found
            .iter()
            .all(|parameter| parameter.is_some_and(|each| each.runs == Some(Moment::Later)));
        // One that says nothing about what it passes can pass anything.
        let mut given = Positions::default();
        for key in places_in(
            found
                .iter()
                .map(|parameter| parameter.and_then(|each| each.params.as_ref())),
        ) {
            let value_of = |parameter: &Option<&Rc<ParameterEffects>>| {
                let parameter = (*parameter)?;
                match key {
                    Place::At(index) => parameter.given_at(index).cloned(),
                    _ => parameter.params.as_ref()?.0.get(&key).cloned(),
                }
            };
            let values: Option<Vec<_>> = found.iter().map(value_of).collect();
            let value = values.and_then(|values| merge_values(&values));
            given.0.insert(key, value.unwrap_or_else(unknown_value));
        }
        let is_inside_run = found.iter().flatten().any(|parameter| {
            inside_at(parameter.inside.as_ref(), None)
                .is_some_and(|inside| inside.runs == Some(Moment::Now))
        });
        let parameter = ParameterEffects {
            runs: Some(if is_later { Moment::Later } else { Moment::Now }),
            params: Some(given).filter(|given| !given.0.is_empty()),
            inside: is_inside_run.then(all_inside),
            ..ParameterEffects::default()
        };
        merged.0.insert(place, Rc::new(parameter));
    }
    let has_every = |entry: &&FunctionEffects| {
        let params = entry.params.as_ref();
        params.is_some_and(|params| params.0.contains_key(&Place::Every))
    };
    if all.iter().all(has_every) {
        merged.0.insert(Place::Every, later());
    }
    merged
}

fn without_promise(value: &ValueEffects) -> Option<ValueEffects> {
    let ValueEffects::Object(object) = value else {
        return Some(value.clone());
    };
    if object.promise.is_none() {
        return Some(value.clone());
    }
    let own = FunctionEffects {
        promise: None,
        ..(**object).clone()
    };
    (own != FunctionEffects::default()).then(|| ValueEffects::Object(Rc::new(own)))
}

/// What is said about a value besides a promise.
fn object_in(value: Option<ValueEffects>) -> FunctionEffects {
    match value {
        Some(ValueEffects::Object(object)) => FunctionEffects {
            promise: None,
            ..(*object).clone()
        },
        Some(ValueEffects::New) => FunctionEffects {
            new: Some(true),
            ..FunctionEffects::default()
        },
        _ => FunctionEffects::default(),
    }
}

/// A value that can be any of these. `None` if that does not say anything.
fn merge_values(values: &[ValueEffects]) -> Option<ValueEffects> {
    let (first, others) = values.split_first()?;
    if others.iter().all(|value| value == first) {
        return Some(first.clone());
    }
    // Whether the promise can be rejected is worked out for the caller as a whole, or else both can happen.
    let promises: Vec<_> = values
        .iter()
        .filter_map(|value| value.object()?.promise.as_ref())
        .collect();
    if !promises.is_empty() {
        let plain: Option<Vec<_>> = values.iter().map(without_promise).collect();
        let merged = plain.and_then(|plain| merge_values(&plain));
        let can_reject = promises.len() < values.len()
            || promises.iter().any(|promise| !promise.effects.is_empty());
        let promise = PromiseEffects {
            effects: if can_reject {
                vec![Effect::Throws]
            } else {
                vec![]
            },
        };
        return Some(ValueEffects::Object(Rc::new(FunctionEffects {
            promise: Some(promise),
            ..object_in(merged)
        })));
    }
    let objects: Option<Vec<_>> = values.iter().map(ValueEffects::object).collect();
    let objects = objects?;
    let functions: Vec<_> = objects
        .iter()
        .map(|&object| {
            let mut value = (**object).clone();
            if value.effects.is_none() {
                match value.param {
                    Some(param) => {
                        value.effects = Some(vec![]);
                        value.keeps = Some(vec![param]);
                    }
                    None => value.effects = FunctionEffects::unknown().effects,
                }
            }
            value
        })
        .collect();
    let param = functions[0].param;
    let is_same = functions.iter().all(|value| value.param == param);
    let is_new = functions.iter().all(|value| value.new == Some(true));
    Some(ValueEffects::Object(Rc::new(FunctionEffects {
        param: param.filter(|_| is_same),
        new: is_new.then_some(true),
        inside: None,
        ..merge(&functions)
    })))
}

/// What a function does that can be any of these.
pub fn merge(all: &[FunctionEffects]) -> FunctionEffects {
    match all {
        [] => return FunctionEffects::unknown(),
        [only] => return only.clone(),
        _ => {}
    }
    let places = |of: fn(&FunctionEffects) -> &Option<Vec<Place>>| {
        let mut found: Vec<_> = all
            .iter()
            .filter_map(|each| of(each).as_ref())
            .flatten()
            .copied()
            .collect();
        found.sort_unstable();
        found.dedup();
        some_if_any(found)
    };
    let mut rests: Vec<_> = all.iter().filter_map(|each| each.rest).collect();
    rests.sort_unstable();
    rests.dedup();
    let returns: Option<Vec<_>> = all.iter().map(|each| each.returns.clone()).collect();
    let unclear = (rests.len() > 1).then_some(DeclaredEffect::Named(Effect::Unknown));
    let effects = all.iter().flat_map(|each| each.effects().iter().cloned());
    let all_params: Vec<_> = all.iter().collect();
    FunctionEffects {
        effects: Some(unite(effects.chain(unclear))),
        params: all
            .iter()
            .all(|each| each.params.is_some())
            .then(|| merge_params(&all_params)),
        passes_on: places(|each| &each.passes_on),
        passes_on_inside: places(|each| &each.passes_on_inside),
        rest: rests.first().copied(),
        returns: returns.and_then(|returns| merge_values(&returns)),
        keeps: places(|each| &each.keeps),
        keeps_inside: places(|each| &each.keeps_inside),
        ..FunctionEffects::default()
    }
}

impl<'a> Describer<'a> {
    pub fn new(context: Context<'a>) -> Self {
        let functions = Rc::new(Functions::new(context));
        Self {
            analyzer: Analyzer::new(functions.clone()),
            functions,
            known: Memory::default(),
            entries: Memory::default(),
            given: Memory::default(),
            results: Memory::default(),
            left: None,
        }
    }

    /// For functions that these files export.
    pub fn of_exports(
        context: Context<'a>,
        imports: Rc<Imports<'a>>,
        files: impl Iterator<Item = &'a File>,
    ) -> Self {
        let names = files.flat_map(|file| imports.describe(file).hidden.clone());
        let names: FxHashSet<_> = names.collect();
        Self {
            left: (!names.is_empty()).then_some(Left { names, imports }),
            ..Self::new(context)
        }
    }

    /// Whether it could run one of the hidden functions that the import left behind.
    fn is_hidden_run_by(&self, function: Node<'a>) -> bool {
        self.left.as_ref().is_some_and(|left| {
            let triggers = left.imports.triggers_of(function);
            left.names.iter().any(|name| triggers.can_run(name))
        })
    }

    fn context_for(&self, node: Node<'a>) -> Context<'a> {
        self.functions.context.context_of(node.file)
    }

    fn effects_with(&self, function: Node<'a>, given: Circumstances<'a>) -> Vec<Effect> {
        // The caller answers for what it passes: it may be changed or called, which is written down apart from this.
        self.analyzer.effects_of(self.functions.id_of(
            function,
            Circumstances {
                is_created: true,
                is_called: true,
                may_change: true,
                ..given
            },
        ))
    }

    fn effects_of(&self, function: Node<'a>) -> Vec<Effect> {
        let mut effects = self.effects_with(function, Circumstances::default());
        // An effect file cannot tell that a function is only known for texts and lists of those.
        let context = self.context_for(function);
        let needs_text = function
            .parameters()
            .iter()
            .any(|parameter| context.calls(function, ParameterKey::Result(parameter)));
        let is_unclear = needs_text
            || (effects.contains(&Effect::Throws) && self.loses_errors(function))
            || self.is_hidden_run_by(function);
        if is_unclear && !effects.contains(&Effect::Unknown) {
            effects.push(Effect::Unknown);
        }
        effects
    }

    fn gives_promise(&self, function: Node<'a>) -> bool {
        is_async(function) || self.context_for(function).may_return_promise(function)
    }

    /// Whether an error can come later than the call, and not through a promise that it
    /// returns. An effect file cannot tell that, and `try` around the call would seem to be enough.
    fn loses_errors(&self, function: Node<'a>) -> bool {
        is_generator(function) || {
            let handled = Circumstances {
                is_throw_caught: true,
                is_promise_caught: self.gives_promise(function),
                ..Circumstances::default()
            };
            self.effects_with(function, handled)
                .contains(&Effect::Throws)
        }
    }

    /// Tells errors that are thrown right away apart from a promise that is rejected.
    /// If both can happen, or none, `throws` in the list says so.
    fn with_promise(&self, function: Node<'a>, entry: FunctionEffects) -> FunctionEffects {
        let effects = entry.effects().to_vec();
        let own = object_in(entry.returns.clone());
        let plain = FunctionEffects {
            returns: entry.returns.as_ref().and_then(without_promise),
            ..entry
        };
        if !has_effect(&effects, &Effect::Throws)
            || has_effect(&effects, &Effect::Unknown)
            || is_generator(function)
            || !self.gives_promise(function)
        {
            return plain;
        }
        let can = |handled: Circumstances<'a>| {
            self.effects_with(function, handled)
                .contains(&Effect::Throws)
        };
        let throws = can(Circumstances {
            is_promise_caught: true,
            ..Circumstances::default()
        });
        let rejects = can(Circumstances {
            is_throw_caught: true,
            ..Circumstances::default()
        });
        if throws == rejects {
            return plain;
        }
        let mut effects = effects;
        if !throws {
            effects.retain(|effect| *effect != DeclaredEffect::Named(Effect::Throws));
        }
        let promise = PromiseEffects {
            effects: if rejects {
                vec![Effect::Throws]
            } else {
                vec![]
            },
        };
        FunctionEffects {
            effects: Some(effects),
            returns: Some(ValueEffects::Object(Rc::new(FunctionEffects {
                promise: Some(promise),
                ..own
            }))),
            ..plain
        }
    }

    /// What a function does with its parameters.
    fn places_of(&self, function: Node<'a>, names: Vec<Effect>) -> FunctionEffects {
        let context = self.context_for(function);
        let parameters = function.parameters();
        let at = |is_meant: &dyn Fn(Node<'a>) -> bool| -> Vec<usize> {
            let all = parameters.iter().enumerate();
            all.filter(|&(_, parameter)| is_meant(parameter))
                .map(|(index, _)| index)
                .collect()
        };
        let is_rest = |parameter: Node<'a>| parameter.dot_dot_dot_token().is_some();
        let mut mutates: Vec<_> = at(&|parameter| context.changes(function, parameter))
            .into_iter()
            .map(Place::At)
            .collect();
        if context.changes(function, function) {
            mutates.push(Place::This);
        }
        let calls = |key| context.calls(function, key);
        let called = at(&|parameter| {
            calls(ParameterKey::Itself(parameter))
                || (is_rest(parameter) && calls(ParameterKey::Inside(parameter)))
        });
        let called_inside = at(&|parameter| calls(ParameterKey::Inside(parameter)));
        let is_passed_on = |parameter, is_inside| context.passes_on(function, parameter, is_inside);
        let passed_on = at(&|parameter| {
            is_passed_on(parameter, false) || (is_rest(parameter) && is_passed_on(parameter, true))
        });
        let inside_passed_on = at(&|parameter| is_passed_on(parameter, true));
        let is_any_passed_on = !passed_on.is_empty() || !inside_passed_on.is_empty();
        let id = self.functions.id_of(function, Circumstances::of_caller());
        let reached = self.functions.reached_from(id);
        let escapes = context.escaping_from(function, &reached, &names);
        let mutates = mutates.into_iter().map(DeclaredEffect::Mutates);
        let escapes = escapes.into_iter().map(DeclaredEffect::Escapes);
        let names = names.into_iter().map(DeclaredEffect::Named);
        let places =
            |places: Vec<usize>| some_if_any(places.into_iter().map(Place::At).collect::<Vec<_>>());
        FunctionEffects {
            effects: Some(unite(names.chain(mutates).chain(escapes))),
            params: Some(params_of(
                &called,
                &called_inside,
                Some(parameters.len()),
                |place| {
                    let parameter = parameters.get(place).expect("it is one of these");
                    self.given_by(function, parameter, is_any_passed_on)
                },
            )),
            passes_on: places(passed_on),
            passes_on_inside: places(inside_passed_on),
            rest: parameters.iter().position(is_rest),
            ..FunctionEffects::default()
        }
    }

    /// What a function passes to one of its parameters when it calls that. Only functions matter.
    fn given_by(
        &self,
        function: Node<'a>,
        parameter: Node<'a>,
        is_any_passed_on: bool,
    ) -> Positions<ValueEffects> {
        // A function can pass itself to its callback, or a function that gets the same callback.
        let assumed = || {
            let mut assumed = Positions::default();
            assumed.0.insert(Place::Every, unknown_value());
            assumed
        };
        let find = || {
            let mut found: Vec<(Place, Vec<ValueEffects>)> = vec![];
            if let Some(body) = function.body() {
                body.visit(&mut |node| {
                    if is_call(node) {
                        let mut add = |place: Place, values: Vec<ValueEffects>| match found
                            .iter_mut()
                            .find(|(known, _)| *known == place)
                        {
                            Some((_, known)) => known.extend(values),
                            None => found.push((place, values)),
                        };
                        self.add_given(function, parameter, is_any_passed_on, node, &mut add);
                    }
                    Visit::Continue
                });
            }
            let everywhere = found
                .iter()
                .find(|(place, _)| *place == Place::Every)
                .map(|(_, values)| values.clone())
                .unwrap_or_default();
            let merged = found.into_iter().map(|(place, mut values)| {
                if place != Place::Every {
                    values.extend(everywhere.iter().cloned());
                }
                (place, merge_values(&values).unwrap_or_else(unknown_value))
            });
            Positions(merged.collect())
        };
        self.given.get_or(parameter, assumed, find)
    }

    /// Adds what one call in a function passes to a parameter.
    fn add_given(
        &self,
        function: Node<'a>,
        parameter: Node<'a>,
        is_any_passed_on: bool,
        call: Node<'a>,
        add: &mut dyn FnMut(Place, Vec<ValueEffects>),
    ) {
        let context = self.context_for(function);
        let targets = context.callee_of(call, None).targets;
        let arguments = arguments_of(call);
        let is_parameter = |target: &Target<'a>| {
            target
                .parameter()
                .is_some_and(|target| target.declaration == parameter && !target.is_inside)
        };
        if targets.iter().any(is_parameter) {
            // What comes from the caller is written down apart from this.
            let is_from_caller = |&argument: &Node<'a>| {
                let expression = if argument.is(K::SpreadElement) {
                    argument.expression()
                } else {
                    argument
                };
                let inside = context.functions_inside(expression, None);
                !inside.is_empty() && inside.iter().all(|target| target.parameter().is_some())
            };
            let spread = arguments
                .iter()
                .position(|argument| argument.is(K::SpreadElement))
                .unwrap_or(arguments.len());
            let unclear = if is_indirect(call) {
                arguments.get(1..).unwrap_or_default()
            } else {
                &arguments[spread..]
            };
            if is_any_passed_on && !unclear.iter().all(is_from_caller) {
                add(Place::Every, vec![unknown_value()]);
            }
            if is_indirect(call) {
                return;
            }
            for (index, &argument) in arguments[..spread].iter().enumerate() {
                if !context.may_be_function(argument) {
                    continue;
                }
                let all = context.evaluate(argument, None).all_in_order();
                if all.iter().any(Target::is_unresolved) && !context.is_callable(argument) {
                    if is_any_passed_on {
                        add(Place::At(index), vec![unknown_value()]);
                    }
                } else if all
                    .iter()
                    .any(|target| !matches!(target, Target::Parameter(_) | Target::Data))
                {
                    let values = all.iter().map(|target| {
                        self.result_for(function, target)
                            .map_or_else(unknown_value, |result| {
                                ValueEffects::Object(Rc::new(result))
                            })
                    });
                    add(Place::At(index), values.collect());
                }
            }
            return;
        }
        for (index, &argument) in arguments.iter().enumerate() {
            let is_meant = !argument.is(K::SpreadElement)
                && context.may_be_function(argument)
                && context
                    .evaluate(argument, None)
                    .targets
                    .iter()
                    .any(is_parameter);
            if !is_meant {
                continue;
            }
            for target in targets.iter().filter_map(Target::function) {
                let called = target.declaration;
                let next = (called.body().is_some() && !target.is_bound && !is_indirect(call))
                    .then(|| called.parameters().get(index))
                    .flatten();
                let passed = match next {
                    Some(next) => Some(self.given_by(called, next, is_any_passed_on)),
                    None => context
                        .effects_in(called)
                        .and_then(|entry| entry.parameter_at(index)?.params.clone()),
                };
                // The places in it are those of the other function.
                for (place, value) in passed.into_iter().flat_map(|passed| passed.0) {
                    let value = if depends_on_call(&value) {
                        unknown_value()
                    } else {
                        value
                    };
                    add(place, vec![value]);
                }
            }
        }
    }

    fn owner_of_result(&self, function: Node<'a>) -> Option<Owner> {
        if !is_plain(function) {
            return None;
        }
        let context = self.context_for(function);
        let returned = context.returned_by(function);
        let mut objects = returned
            .iter()
            .filter(|&&value| !context.is_primitive(value))
            .peekable();
        if objects.peek().is_none() {
            return Some(Owner::Primitive);
        }
        let mut sources: Vec<Node<'a>> = vec![];
        for &value in objects {
            for &source in context.owners_of(function, value)?.iter() {
                if !sources.contains(&source) {
                    sources.push(source);
                }
            }
        }
        match sources[..] {
            [] => Some(Owner::New),
            [source] if source == function => Some(Owner::At(Place::This)),
            [source] => {
                let index = function.parameters().position(source)?;
                Some(Owner::At(Place::At(index)))
            }
            _ => None,
        }
    }

    /// For a function that returns functions, what those do. `None` if that is not known.
    fn result_of(&self, function: Node<'a>) -> Option<FunctionEffects> {
        // A function can return itself, or another one that returns it.
        if !is_plain(function) {
            return None;
        }
        self.results
            .get_or(function, || None, || self.find_result_of(function))
    }

    fn find_result_of(&self, function: Node<'a>) -> Option<FunctionEffects> {
        let context = self.context_for(function);
        let mut results = vec![];
        for &expression in context.returned_by(function).iter() {
            for target in &context.evaluate(expression, None).all_in_order() {
                results.push(self.result_for(function, target)?);
            }
        }
        (!results.is_empty()).then(|| merge(&results))
    }

    fn result_for(&self, outer: Node<'a>, target: &Target<'a>) -> Option<FunctionEffects> {
        let target = match target {
            Target::Pure | Target::Data => return Some(harmless()),
            Target::Unresolved => return None,
            Target::Parameter(target) => {
                let index = outer.parameters().position(target.declaration)?;
                if target.is_element || target.is_from_result {
                    return None;
                }
                let places = Some(vec![Place::At(index)]);
                return Some(if target.is_inside {
                    FunctionEffects {
                        keeps_inside: places,
                        ..harmless()
                    }
                } else {
                    FunctionEffects {
                        keeps: places,
                        ..harmless()
                    }
                });
            }
            Target::Function(target) => target,
        };
        if target.is_bound {
            return None;
        }
        let function = target.declaration;
        if function.body().is_none() {
            return Some((*self.described(function)).clone());
        }
        let is_inside = is_within(function, outer);
        // It could hold something else that was passed to the function around it.
        if !is_inside && !target.is_created && function_around(function).is_some() {
            return None;
        }
        let context = self.context_for(function);
        let inner: Vec<_> = if is_inside {
            let all = function.walk(|_| true);
            all.filter(|node| node.kind().is_function_like() && node.body().is_some())
                .collect()
        } else {
            vec![]
        };
        let kept_at = |is_inside_kept: bool| {
            let is_kept = |parameter: Node<'a>| {
                let is_inside = is_inside_kept || parameter.dot_dot_dot_token().is_some();
                let key = if is_inside {
                    ParameterKey::Inside(parameter)
                } else {
                    ParameterKey::Itself(parameter)
                };
                inner.iter().any(|&function| {
                    context.calls(function, key)
                        || context.passes_on(function, parameter, is_inside)
                })
            };
            let parameters = outer.parameters().iter().enumerate();
            let kept = parameters.filter(|&(_, parameter)| is_kept(parameter));
            some_if_any(kept.map(|(index, _)| Place::At(index)).collect::<Vec<_>>())
        };
        let result = self.result_of(function);
        let effects = self.effects_with(function, Circumstances::default());
        Some(FunctionEffects {
            returns: value_from(self.owner_of_result(function), result),
            keeps: kept_at(false),
            keeps_inside: kept_at(true),
            ..self.places_of(function, effects)
        })
    }

    /// For a function without source, such as one of JavaScript itself.
    fn described(&self, function: Node<'a>) -> Rc<FunctionEffects> {
        let context = self.functions.context;
        if let Some(known) = context.effects_in(function) {
            return known;
        }
        let builtin = context
            .builtin_of(function)
            .filter(|builtin| builtin.implicit.is_none());
        let Some(builtin) = builtin else {
            return Rc::new(FunctionEffects::unknown());
        };
        let mut effects: Vec<_> = builtin
            .effects
            .iter()
            .cloned()
            .map(DeclaredEffect::Named)
            .collect();
        if context.can_throw(Some(&builtin), None) {
            effects.push(DeclaredEffect::Named(Effect::Throws));
        }
        if !builtin.mutates.is_empty() {
            let mutates = builtin.mutates.iter();
            effects.extend(mutates.copied().map(DeclaredEffect::Mutates));
            let stores = builtin.stores.iter();
            effects.extend(stores.copied().map(DeclaredEffect::Escapes));
        }
        let called: Vec<_> = builtin
            .calls
            .iter()
            .chain(&builtin.later)
            .filter_map(|place| match place {
                Place::At(index) => Some(*index),
                _ => None,
            })
            .collect();
        let returns = match builtin.returns {
            Some(Returns::New) => Some(Owner::New),
            Some(Returns::Primitive) => Some(Owner::Primitive),
            Some(Returns::Place(place)) => Some(Owner::At(place)),
            _ => None,
        };
        Rc::new(FunctionEffects {
            effects: Some(unite(effects)),
            params: Some(params_of(&called, &[], None, |_| Positions::default())),
            rest: builtin.rest,
            returns: value_from(returns, None),
            ..FunctionEffects::default()
        })
    }

    fn describe_function(&self, function: Node<'a>) -> Rc<FunctionEffects> {
        // Functions can return each other.
        let unknown = || Rc::new(FunctionEffects::unknown());
        let find = || {
            if function.body().is_some() {
                let effects = self.effects_of(function);
                let returns = value_from(self.owner_of_result(function), self.result_of(function));
                let entry = FunctionEffects {
                    returns,
                    ..self.places_of(function, effects)
                };
                Rc::new(self.with_promise(function, entry))
            } else {
                self.described(function)
            }
        };
        self.known.get_or(function, unknown, find)
    }

    /// Someone who gets one of the objects that the import created could run the hidden functions in it.
    fn guarded(&self, entry: FunctionEffects) -> FunctionEffects {
        let is_shared = || {
            entry.returns != Some(ValueEffects::Primitive)
                || entry.is_run_at(None) != IsRun::No
                || entry.is_inside_run_at(None) != IsRun::No
                || entry.passes_on.is_some()
                || entry.passes_on_inside.is_some()
        };
        if self.left.is_some() && is_shared() {
            with_unknown(entry)
        } else {
            entry
        }
    }

    /// An entry for a function that is called in this way, inside a function of its own.
    pub fn describe_call(&self, caller: Node<'a>, call: Node<'a>) -> FunctionEffects {
        let effects = self.effects_of(caller);
        let entry = if call.is(K::NewExpression) {
            self.describe_constructor(call, effects)
        } else {
            self.describe_plain_call(caller, call, effects)
        };
        self.guarded(entry)
    }

    fn describe_plain_call(
        &self,
        caller: Node<'a>,
        call: Node<'a>,
        effects: Vec<Effect>,
    ) -> FunctionEffects {
        let value = self.functions.context.callee_of(call, None);
        let parts = value.targets.iter().map(|target| match target {
            Target::Function(target) if !target.is_bound => {
                (*self.describe_function(target.declaration)).clone()
            }
            _ => FunctionEffects::unknown(),
        });
        let parts: Vec<_> = parts.collect();
        let is_unclear = parts.contains(&FunctionEffects::unknown());
        let merged = merge(&parts);
        let places = merged.effects().iter();
        let places = places.filter(|effect| !matches!(effect, DeclaredEffect::Named(_)));
        let own = effects.into_iter().map(DeclaredEffect::Named);
        let unknown = is_unclear.then_some(DeclaredEffect::Named(Effect::Unknown));
        let effects = unite(own.chain(unknown).chain(places.cloned()));
        // The result can hold what this function was made with.
        let returns = match &merged.returns {
            Some(ValueEffects::Object(object))
                if object.effects.is_some() && !value.captured.is_empty() =>
            {
                Some(ValueEffects::Object(Rc::new(FunctionEffects {
                    param: object.param,
                    new: object.new,
                    ..FunctionEffects::unknown()
                })))
            }
            returns => returns.clone(),
        };
        let entry = FunctionEffects {
            effects: Some(effects),
            returns,
            ..merged
        };
        self.with_promise(caller, entry)
    }

    fn describe_constructor(&self, call: Node<'a>, effects: Vec<Effect>) -> FunctionEffects {
        let signature = self.functions.context.program.resolved_signature(call);
        let Some(constructor) = signature
            .declaration()
            .filter(|declaration| declaration.is(K::Constructor))
        else {
            let effects = effects.into_iter().map(DeclaredEffect::Named);
            return FunctionEffects::of(unite(effects));
        };
        let context = self.context_for(constructor);
        let returned = context.returned_by(constructor);
        let is_new = constructor.body().is_some()
            && returned.iter().all(|&value| context.is_primitive(value));
        let entry = self.places_of(constructor, effects);
        if is_new { entry } else { with_unknown(entry) }
    }

    /// What the methods of a class do, for each object that is an instance of it.
    pub fn describe_methods(&self, call: Node<'a>) -> Vec<(&'a str, FunctionEffects)> {
        let context = self.functions.context;
        let properties = context.program.type_at(call).properties().iter();
        let found = properties.filter_map(|property| {
            let declarations = property.declarations();
            let is_method = |declaration: &&Node<'a>| declaration.is(K::MethodDeclaration);
            let is_standard = |&declaration: &Node<'a>| context.is_standard_library(declaration);
            let is_meant = is_name(property.name())
                && declarations.iter().any(|each| is_method(&each))
                && !declarations.iter().any(is_standard);
            if !is_meant {
                return None;
            }
            let own: Vec<_> = declarations
                .iter()
                .filter(|each| !is_method(each) || each.body().is_some())
                .collect();
            let entry = match own[..] {
                [&method]
                    if method.is(K::MethodDeclaration)
                        && !self
                            .context_for(method)
                            .is_rewritten(method.file, property.name()) =>
                {
                    let others = self.context_for(method).overrides_of(method);
                    let all = std::iter::once(method).chain(others);
                    let all = all.map(|method| (*self.describe_function(method)).clone());
                    merge(&all.collect::<Vec<_>>())
                }
                // Something else can be assigned to it.
                _ => FunctionEffects::unknown(),
            };
            Some((property.name(), self.guarded(entry)))
        });
        found.collect()
    }

    /// What a function does that a person wrote about. `None` if its code cannot be read.
    fn describe_value(&self, targets: &[Target<'a>]) -> Option<Rc<FunctionEffects>> {
        let functions: Option<Vec<_>> = targets
            .iter()
            .map(|target| {
                let target = target.function()?;
                let is_clear =
                    !target.is_bound && target.env.is_none() && target.declaration.body().is_some();
                is_clear.then_some(target.declaration)
            })
            .collect();
        match functions?[..] {
            [] => None,
            [only] => {
                let describe = || Rc::new(without_empty(&self.describe_function(only)));
                Some(self.entries.get(only, describe))
            }
            ref all => {
                let parts = all
                    .iter()
                    .map(|&each| (*self.describe_function(each)).clone());
                let merged = merge(&parts.collect::<Vec<_>>());
                Some(Rc::new(without_empty(&merged)))
            }
        }
    }
}

fn is_plain(function: Node) -> bool {
    !function.is(K::Constructor) && !is_generator(function) && !is_async(function)
}

impl<'a> Value<'a> {
    fn all_in_order(&self) -> Vec<Target<'a>> {
        self.targets
            .iter()
            .chain(self.captured.iter())
            .cloned()
            .collect()
    }
}

impl<'a> Context<'a> {
    /// What the code of a function in the project does, if this can only be such functions.
    pub fn describe_value(self, node: Node<'a>) -> Option<Rc<FunctionEffects>> {
        let value = self.value_in_code(node, None);
        let is_clear = value.captured.is_empty() && value.targets.iter().all(Target::has_body);
        if !is_clear {
            return None;
        }
        let describer = self
            .shared
            .describer
            .get_or_init(|| Describer::new(self.shared.main()));
        describer.describe_value(&value.targets)
    }
}
