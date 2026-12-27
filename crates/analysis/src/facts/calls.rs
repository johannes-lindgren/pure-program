//! What a call in the code of a function runs, and what it changes.

use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};

use super::Circumstances;
use super::outside::Named;
use super::search::Search;
use super::targets::Use;
use crate::builtins::objects_at;
use crate::callees::{
    Environment, RunBy, Target, Value, extended_by, list_changed_by, passed_at,
    takes_this_for_callback,
};
use crate::context::Context;
use crate::effects::Place;
use crate::ownership::object_of_call;
use crate::syntax::{
    arguments_of, callee_of, is_class_like, is_function_literal, is_indirect,
    is_property_or_element, outermost, unwrap,
};

impl<'a> Context<'a> {
    /// Whether this is `new Map` or `new Set`, with the class of the language.
    fn is_new_collection(self, node: Node<'a>) -> bool {
        self.is_new_of(node, |name| matches!(name, "Map" | "Set"))
    }
}

impl<'a> Search<'a, '_> {
    /// Whether this run may change an object.
    pub fn is_own(&self, expression: Node<'a>) -> bool {
        let is_receiver = || {
            let access = outermost(expression).outer();
            is_property_or_element(access)
                && unwrap(access.expression()) == unwrap(expression)
                && outermost(access).outer().is(K::CallExpression)
                && unwrap(callee_of(outermost(access).outer())) == access
        };
        self.is_own_in_run(expression) || self.context.is_change_of_made(expression, is_receiver())
    }

    fn is_own_in_run(&self, expression: Node<'a>) -> bool {
        let Self {
            context,
            declaration,
            run,
            ..
        } = *self;
        let Circumstances {
            may_change,
            may_change_inside,
            may_change_this,
            ref env,
            ..
        } = *self.circumstances;
        let Some(owners) = context.owners_in(run, expression, env.as_ref()) else {
            return may_change_inside
                && declaration.kind().is_function_like()
                && (context.is_inside_argument(declaration, expression)
                    || (may_change_this && context.is_inside_this(declaration, expression)));
        };
        // Something outside may keep it by now.
        if owners.is_empty()
            && run.kind().is_function_like()
            && context.has_escaped_before(run, expression)
        {
            return false;
        }
        let may_change_own =
            may_change && (!may_change_inside || may_change_this || declaration.is(K::Constructor));
        owners.iter().all(|&source| {
            if source == declaration {
                may_change_own
            } else {
                may_change && source.parent() == Some(declaration)
            }
        })
    }

    /// Whether a value has nothing in it that can be changed.
    fn is_fixed(&self, value: Node<'a>) -> bool {
        self.context.is_primitive(value)
            && !self.context.may_hold_object(value)
            && !self.context.is_guessed(value)
    }

    /// Whether changing an object is fine. For some, there is nothing that can be changed.
    pub fn is_changeable(&self, object: Node<'a>) -> bool {
        self.is_own(object) || self.is_fixed(object) || self.context.is_stateless_reg_exp(object)
    }

    /// What a function changes of the objects that a call passes, besides those that this run
    /// created. `None` if that cannot be told.
    fn passed_outside(
        &self,
        call: Node<'a>,
        called: Node<'a>,
        is_bound: bool,
    ) -> Option<Vec<(Node<'a>, Named)>> {
        let context = self.context;
        let own = context.context_of(called.file);
        let parameters = called.parameters();
        // A function of a package can change the prototype of what it gets.
        if own != context
            && !context.gives_new_prototypes(false)
            && arguments_of(call)
                .into_iter()
                .any(|argument| context.may_be_function(argument))
            && parameters.iter().any(|source| own.changes(called, source))
        {
            return None;
        }
        if is_bound {
            let changes_any = own.changes(called, called)
                || parameters.iter().any(|source| own.changes(called, source));
            return (!changes_any).then(Vec::new);
        }
        let mut outside = vec![];
        // `new Box()` creates what is `this` in `function Box() { ... }`.
        if own.changes(called, called) && !call.is(K::NewExpression) {
            let receiver = object_of_call(call)?;
            if !self.is_own(receiver) {
                outside.push((receiver, self.named_outside(receiver)?));
            }
        }
        for (index, parameter) in parameters.iter().enumerate() {
            if parameter.dot_dot_dot_token().is_some() || !own.changes(called, parameter) {
                continue;
            }
            for argument in passed_at(call, index)? {
                if context.may_change_shared_prototype(argument, own, parameter) {
                    return None;
                }
                if !self.is_changeable(argument) {
                    outside.push((argument, self.named_outside(argument)?));
                }
            }
        }
        Some(outside)
    }

    fn named_outside(&self, object: Node<'a>) -> Option<Named> {
        Some(self.changed_outside(object)).filter(|named| named.is_complete)
    }

    /// Whether nothing else has what is inside of the arguments, as in `sums([[1, 2], [3]])`.
    fn passes_only_new(&self, call: Node<'a>) -> bool {
        // Most calls pass nothing with something inside, and then this does not matter.
        call.is(K::CallExpression)
            && unwrap(call.expression()).is(K::Identifier)
            && !is_indirect(call)
            && call.arguments().iter().any(has_inside)
            && call.arguments().iter().all(|value| self.is_new(value))
    }

    fn is_new(&self, value: Node<'a>) -> bool {
        let node = unwrap(value);
        match node.kind() {
            K::ArrayLiteralExpression => node.elements().iter().all(|each| self.is_new(each)),
            K::ObjectLiteralExpression => node.properties().iter().all(|property| {
                property.is(K::PropertyAssignment)
                    && property.name().is_some_and(|name| {
                        !name.is(K::ComputedPropertyName) && name.text() != "__proto__"
                    })
                    && property
                        .initializer()
                        .is_some_and(|value| self.is_new(value))
            }),
            K::NewExpression => {
                self.context.is_new_collection(node)
                    && arguments_of(node).into_iter().all(|each| self.is_new(each))
            }
            _ => {
                let is_plain_call =
                    node.is(K::CallExpression) && unwrap(node.expression()).is(K::Identifier);
                let targets = is_plain_call.then(|| self.context.callee_of(node, None).targets);
                match targets.as_deref() {
                    Some([target]) => {
                        target.function().is_some_and(|target| {
                            !target.is_bound
                                && target.declaration.body().is_some()
                                && self.context.gives_back_argument(target.declaration)
                        }) && arguments_of(node).into_iter().all(|each| self.is_new(each))
                    }
                    _ => self.is_fixed(node),
                }
            }
        }
    }

    pub fn visit_call(&mut self, node: Node<'a>) {
        let context = self.context;
        let env = self.circumstances.env.clone();
        let callee = callee_of(node);
        // Only what a described function gives has to be followed here. The callers report the rest.
        let given = env.as_ref().filter(|env| env.has_given());
        // Rules look at this call without knowing that a function in it may only have some effects.
        if given.is_some()
            && !node.is(K::TaggedTemplateExpression)
            && context.restricted_in(node, given).len() > context.restricted_in(node, None).len()
        {
            self.add_effect(Effect::Unknown, callee);
        }
        let literal = unwrap(callee);
        let value = context.callee_of(node, env.as_ref());
        let created = if node.is(K::NewExpression) {
            Some(callee)
        } else if node.is(K::CallExpression) && callee.is(K::SuperKeyword) {
            let class = node.ancestors().find(|&around| is_class_like(around));
            class.and_then(extended_by)
        } else {
            None
        };
        let fields = created.and_then(|created| context.fields_without_constructor(created));
        if fields.is_some()
            && let Some(class) = created.and_then(|created| context.class_of(created))
        {
            self.add_decorated(class);
        }
        if is_function_literal(literal) {
            context.note_run(literal, RunBy::Call(node));
            let used = Use {
                call: node,
                is_callback: false,
                holders: None,
            };
            self.add_global_this(literal, Some(used), node);
            self.visit_function(literal);
        } else if let Some(fields) = fields {
            let is_caught = context.is_error_caught(node, self.errors);
            for field in fields {
                self.visit_field(field, is_caught);
            }
        } else {
            for target in value.targets.iter() {
                self.add_called(node, callee, target);
            }
            self.add_kept(node, callee, &value);
        }

        // For the hooks in the settings, such as `useMemo`, their entry tells it.
        let settings = context.settings();
        let reactive = settings.reactive.as_ref();
        let is_later = settings.react
            && self.is_trusted_hook(callee, &value.targets)
            && !context.refers_to(
                callee,
                reactive.and_then(|reactive| reactive.functions.as_ref()),
            );
        if !is_later {
            // If only what an import runs tells what is called, that also tells what it calls.
            let is_known = value
                .targets
                .iter()
                .all(|target| target.function().is_some());
            let followed = if context.is_closed() && !is_known {
                context.followed(callee)
            } else {
                None
            };
            let of_library = followed.map(|followed| {
                // What the others call is found in their own code, which this kind of analysis follows.
                let has_no_code = |target: &&Target<'a>| {
                    let declaration = target.declaration();
                    declaration.is_none_or(|called| called.body().is_none())
                };
                let targets = followed.targets.iter().filter(has_no_code).cloned();
                Value::new(targets.collect::<Vec<_>>(), followed.captured.clone())
            });
            self.add_passed(node, of_library.as_ref().unwrap_or(&value), given);
        }
    }

    /// Adds one of the functions that a call can run.
    pub fn add_called(&mut self, node: Node<'a>, callee: Node<'a>, target: &Target<'a>) {
        let context = self.context;
        if matches!(target, Target::Data) {
            let changed = list_changed_by(node);
            if let Some(changed) = changed.filter(|&changed| !self.is_changeable(changed)) {
                let named = self.changed_outside(changed);
                self.add_changes(named, callee);
            }
        }
        let function = target.function();
        let outside = function
            .filter(|target| target.declaration.body().is_some())
            .and_then(|target| self.passed_outside(node, target.declaration, target.is_bound));
        let may_change = outside.is_some();
        // What it changes there is an effect of this run, and not of the function in general.
        for (object, named) in outside.into_iter().flatten() {
            self.add_changes(named, object);
        }
        let builtin = function
            .filter(|target| !target.is_bound)
            .and_then(|target| context.builtin_in(node, target.declaration));
        if self.is_hidden_apart()
            && function
                .is_some_and(|target| !target.is_bound && target.declaration.body().is_none())
        {
            let triggers = &mut self.facts.triggers;
            match builtin.as_deref() {
                Some(builtin) if builtin.described.is_none() => {
                    context.add_triggers_of_builtin(builtin, node, triggers);
                }
                builtin => triggers.add_any_call(builtin),
            }
        }
        let changed = builtin
            .as_ref()
            .filter(|builtin| !builtin.needs_state() || !context.is_bound_to_reg_exp(callee))
            .map(|builtin| objects_at(node, &builtin.mutates, builtin.rest))
            .unwrap_or_default();
        let is_inherits = function.is_some_and(|target| context.is_inherits(target.declaration));
        let foreign: Vec<_> = changed
            .into_iter()
            .filter(|object| {
                !object.is_some_and(|object| {
                    self.is_changeable(object)
                        && (!is_inherits || context.has_prototype_of_owner(self.run, object, node))
                })
            })
            .collect();
        let mut is_all_named = true;
        if let Some(builtin) = &builtin {
            let is_described = builtin.described.is_some();
            for object in &foreign {
                let named = object
                    .map(|object| self.changed_by_builtin(object, builtin, node))
                    .unwrap_or_default();
                is_all_named &= named.is_complete;
                // Name what it changes, and not only the function that does.
                if is_described {
                    self.add_changes(named, object.unwrap_or(callee));
                } else {
                    for target in named.targets {
                        self.add_effect(Effect::Mutates(target), callee);
                    }
                }
            }
        }
        let is_excepted = function
            .zip(builtin.as_ref())
            .is_some_and(|(target, builtin)| {
                context
                    .builtin_of(target.declaration)
                    .is_none_or(|general| general.effects != builtin.effects)
            });
        let circumstances = Circumstances {
            is_on_own_object: builtin.is_some() && is_all_named,
            cannot_throw: !context.can_throw(builtin.as_deref(), Some(node)),
            is_excepted,
            is_called: true,
            may_change,
            may_change_inside: may_change
                && function.is_some_and(|target| {
                    !target.is_bound
                        && self.passes_only_new(node)
                        && !context.may_use_inherited(target.declaration)
                }),
            ..Circumstances::default()
        };
        let used = Use {
            call: node,
            is_callback: false,
            holders: None,
        };
        self.add_callees(
            std::slice::from_ref(target),
            callee,
            &circumstances,
            Some(used),
        );
    }

    /// Adds what the function that is called keeps, unless that was looked at together with it.
    fn add_kept(&mut self, node: Node<'a>, callee: Node<'a>, value: &Value<'a>) {
        let context = self.context;
        let closure = value.targets.first().and_then(Target::function);
        let closure = closure
            .filter(|_| self.is_known_with_kept(value, node))
            .and_then(|closure| Some((closure, closure.env.as_ref()?)));
        let is_seen = |kept: &Target<'a>| {
            closure.is_some_and(|(closure, env)| context.is_only_called_by(closure, env, kept))
        };
        let kept: Vec<_> = value
            .captured
            .iter()
            .filter(|&kept| !is_seen(kept))
            .cloned()
            .collect();
        let used = Use {
            call: node,
            is_callback: false,
            holders: Some(&value.targets),
        };
        self.add_callees(&kept, callee, &Circumstances::default(), Some(used));
    }

    /// Whether this is `list.forEach(set.add, set)`, for a set that this run may change.
    fn is_run_on_own(
        &self,
        node: Node<'a>,
        value: &Value<'a>,
        argument: Node<'a>,
        target: &Target<'a>,
    ) -> bool {
        let context = self.context;
        let builtin_for = |target: &Target<'a>| {
            let function = target.function().filter(|function| !function.is_bound)?;
            (function.declaration.body().is_none()
                && context.is_standard_library(function.declaration))
            .then(|| context.builtin_of(function.declaration))?
        };
        let takes_object = |target: &Target<'a>| {
            builtin_for(target).is_some_and(|builtin| takes_this_for_callback(&builtin.name))
        };
        let [first, object] = arguments_of(node)[..] else {
            return false;
        };
        first == argument
            && !object.is(K::SpreadElement)
            && !is_indirect(node)
            && !value.targets.is_empty()
            && value.targets.iter().all(takes_object)
            && builtin_for(target).is_some_and(|builtin| builtin.mutates == [Place::This])
            && self.is_changeable(object)
    }

    /// Adds what the function that is called runs of what it gets.
    fn add_passed(&mut self, node: Node<'a>, value: &Value<'a>, given: Option<&Environment<'a>>) {
        let context = self.context;
        let plain = Circumstances::default();
        let as_callback = Use {
            call: node,
            is_callback: true,
            holders: None,
        };
        for part in context.given_to_callbacks(node, value) {
            if part.is_by_callback {
                for target in &part.targets {
                    self.add_target(target, part.data, &plain, Some(as_callback));
                }
            }
        }
        // Then the code of the function tells what it calls of the objects that it gets.
        let is_followed = context.is_closed()
            && value.targets.iter().all(|target| {
                let declaration = target.declaration();
                declaration.is_some_and(|called| called.body().is_some())
            });
        for passed in context.passed_by(node, value, given) {
            let argument = passed.argument;
            for method in passed.methods.iter().filter(|_| !is_followed) {
                let may_change = method
                    .object
                    .is_some_and(|object| self.is_changeable(object));
                // It is not known here what the method gets from the function that calls it.
                let uses_given = method.target.declaration().is_some_and(|called| {
                    context.context_of(called.file).uses_what_it_gets(called)
                });
                let circumstances = Circumstances {
                    is_called: !uses_given,
                    is_on_own_object: !uses_given && may_change,
                    may_change: !uses_given && may_change,
                    ..Circumstances::default()
                };
                self.add_target(&method.target, argument, &circumstances, Some(as_callback));
            }
            let inside = context.inside_run(node, value, &passed, given);
            for target in inside.into_iter().filter(|_| !is_followed) {
                self.add_target(&target, argument, &plain, Some(as_callback));
            }
            if !passed.is_called {
                continue;
            }
            let holders = context.evaluate(argument, None).targets;
            let literal = unwrap(argument);
            let functions = context.functions_run(node, value, &passed, given);
            if is_function_literal(literal) {
                self.note_run(literal, false, Some(as_callback));
                self.add_global_this(literal, Some(as_callback), literal);
                self.visit_function(literal);
            }
            for target in &functions {
                if target.declaration() == Some(literal) {
                    continue;
                }
                // `run(arrayOf(isText))` also runs `isText`, but not by itself.
                let is_itself =
                    holders.is_empty() || holders.iter().any(|holder| is_same(holder, target));
                let used = Use {
                    holders: (!is_itself).then_some(&*holders),
                    ..as_callback
                };
                let circumstances = Circumstances {
                    is_on_own_object: self.is_run_on_own(node, value, argument, target),
                    ..Circumstances::default()
                };
                self.add_callees(
                    std::slice::from_ref(target),
                    argument,
                    &circumstances,
                    Some(used),
                );
            }
        }
    }
}

fn is_same<'a>(one: &Target<'a>, other: &Target<'a>) -> bool {
    match (one, other) {
        (Target::Function(one), Target::Function(other)) => one.declaration == other.declaration,
        (Target::Parameter(one), Target::Parameter(other)) => {
            one.declaration == other.declaration && one.is_inside == other.is_inside
        }
        _ => std::mem::discriminant(one) == std::mem::discriminant(other),
    }
}

/// Whether a list or object has another one in it.
fn has_inside(value: Node) -> bool {
    let is_list = |value: Node| {
        matches!(
            unwrap(value).kind(),
            K::ArrayLiteralExpression | K::ObjectLiteralExpression
        )
    };
    let node = unwrap(value);
    match node.kind() {
        K::ArrayLiteralExpression => node.elements().iter().any(is_list),
        K::ObjectLiteralExpression => node.properties().iter().any(|property| {
            property.is(K::PropertyAssignment) && property.initializer().is_some_and(is_list)
        }),
        _ => false,
    }
}
