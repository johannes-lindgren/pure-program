//! Adds functions that run to the facts, each in the right circumstances.

use pure_core::{Effect, FunctionId};
use pure_typescript::{Node, SyntaxKind as K};

use super::search::{Search, is_jsx};
use super::{Circumstances, Facts, HiddenEffects, is_promise_unit};
use crate::callees::{FunctionTarget, ParameterKey, RunBy, Target, Value, is_run_in_place};
use crate::effect_list::{Requirement, Tag};
use crate::effects::{IsRun, Place};
use crate::errors::Handled;
use crate::implicit::{HiddenFunction, ImplicitCall, is_followed};
use crate::ownership::is_deferred;
use crate::syntax::{callee_of, is_property_or_element, is_within};

/// What makes a function run: it is called, or something that is called runs it.
#[derive(Clone, Copy)]
pub struct Use<'a, 'u> {
    pub call: Node<'a>,
    pub is_callback: bool,
    /// For a function that is kept by the one that is called, or passed: which functions those can be.
    pub holders: Option<&'u [Target<'a>]>,
}

/// What a function gets that runs without a call: `item` in `item instanceof Box`, and in `box.item = item` with a setter.
fn value_given_to(node: Node) -> Option<Node> {
    if node.is(K::BinaryExpression) {
        return (node.operator() == K::InstanceOfKeyword).then(|| node.left());
    }
    let parent = node.parent()?;
    (parent.is(K::BinaryExpression) && parent.left() == node && parent.operator() == K::EqualsToken)
        .then(|| parent.right())
}

impl<'a> Search<'a, '_> {
    /// Adds everything that can run when this expression is called.
    pub fn add_callees(
        &mut self,
        targets: &[Target<'a>],
        site: Node<'a>,
        circumstances: &Circumstances<'a>,
        used: Option<Use<'a, '_>>,
    ) {
        let settings = self.context.settings();
        let is_tracked = settings
            .reactive
            .as_ref()
            .is_some_and(|reactive| self.context.refers_to(site, reactive.functions.as_ref()));
        if is_tracked || (settings.react && self.is_trusted_hook(site, targets)) {
            return self.add_effect(Effect::ReadsReactive, site);
        }
        for target in targets {
            self.add_target(target, site, circumstances, used);
        }
    }

    /// What a person wrote about a hook says more than its name.
    pub fn is_trusted_hook(&self, expression: Node<'a>, targets: &[Target<'a>]) -> bool {
        self.context.is_foreign_hook(expression, targets)
            && self.context.find_written(expression).is_none()
    }

    /// Assumes that what was passed to this function is pure, if the function that passes it reports it.
    pub fn add_target(
        &mut self,
        target: &Target<'a>,
        site: Node<'a>,
        circumstances: &Circumstances<'a>,
        used: Option<Use<'a, '_>>,
    ) {
        // Nothing checks what a function that was passed does to this promise, unless its parameter has a tag.
        if target.is_unresolved()
            || (is_promise_unit(self.unit)
                && self.is_from_caller(target)
                && !self.is_rejection_handled(site, used))
        {
            self.add_effect(Effect::Unknown, site);
        }
        match target {
            Target::Parameter(parameter) => {
                let is_own = parameter.declaration.parent() == Some(self.declaration);
                let is_reported = if self.context.is_closed() {
                    // The function that passes it goes by the same.
                    is_own
                        && !parameter.is_inside
                        && self.circumstances.is_called
                        && self.context.calls(
                            self.declaration,
                            ParameterKey::Itself(parameter.declaration),
                        )
                } else if is_own {
                    self.circumstances.is_called
                } else {
                    self.circumstances.is_created
                        && !is_within(parameter.declaration, self.declaration)
                };
                if self.context.is_closed() && is_reported {
                    self.note_passed(parameter.declaration, used);
                }
                if self.context.is_closed() && !is_reported {
                    self.add_passed_in_import(target, site, circumstances, used);
                } else if parameter.is_inside && !parameter.is_element && !is_reported {
                    self.add_effect(Effect::Unknown, site);
                }
            }
            Target::Function(target) => {
                // Unless it is called right here, there is no telling what it gets.
                let is_apart = self.is_hidden_apart()
                    && target.declaration.body().is_none()
                    && (!circumstances.is_called || target.is_bound);
                if is_apart {
                    let builtin = self.context.builtin_of(target.declaration);
                    self.facts.triggers.add_any_call(builtin.as_deref());
                }
                self.add_function(target, site, circumstances, used);
            }
            _ => {}
        }
    }

    /// Adds what a parameter, or something inside of it, can be in all calls that run.
    fn add_passed_in_import(
        &mut self,
        target: &Target<'a>,
        site: Node<'a>,
        circumstances: &Circumstances<'a>,
        used: Option<Use<'a, '_>>,
    ) {
        let context = self.context;
        let is_shown = site.is(K::SpreadElement)
            || (site.kind().is_expression()
                && context.evaluate_open(site, None).all().contains(target));
        let passed = if is_shown {
            context.followed(site)
        } else if let Target::Parameter(parameter) = target
            && !parameter.is_inside
        {
            context.passed_in_import(parameter.declaration)
        } else {
            None
        };
        let Some(passed) = passed else {
            return self.add_effect(Effect::Unknown, site);
        };
        for target in passed.targets.iter().chain(&*passed.captured) {
            // What a function of JavaScript changes and converts depends on the call.
            match used.filter(|used| !used.is_callback && used.holders.is_none()) {
                Some(used) => self.add_called(used.call, site, target),
                None => self.add_target(target, site, circumstances, used),
            }
        }
    }

    fn add_function(
        &mut self,
        target: &FunctionTarget<'a>,
        site: Node<'a>,
        circumstances: &Circumstances<'a>,
        used: Option<Use<'a, '_>>,
    ) {
        let called = target.declaration;
        self.note_run(called, target.is_bound, used);
        if !target.is_bound {
            self.add_global_this(called, used, site);
        }
        // As a part of this function, it can change this function's variables.
        let given = self
            .context
            .scoped_env(called, target.env.as_ref())
            .filter(|env| env.has_given());
        if given.is_none() && is_run_in_place(called) && is_within(called, self.declaration) {
            return self.visit_function(called);
        }
        // A function that is defined in this one gets what this one gets.
        let is_shared = self.circumstances.is_created && self.circumstances.is_called;
        let handled = self.handled_for(called, site, used);
        let all = Circumstances {
            is_created: target.is_created || is_shared,
            env: given.or_else(|| circumstances.env.clone()),
            run: self
                .run_with(called)
                .filter(|&run| run != called)
                .or(circumstances.run),
            ..circumstances.clone()
        }
        .with_handled(handled);
        let id = self
            .specific_id(called, &all, used)
            .unwrap_or_else(|| self.functions.id_of(called, all));
        let is_caught = called.body().is_none()
            && match used {
                Some(used) => self.context.is_handled_for(used.call, called, handled),
                None => handled.throws,
            };
        self.add_call_with(id, is_caught, site);
    }

    /// A function that is called without an object gets the global one, except in strict code.
    pub fn add_global_this(&mut self, called: Node<'a>, used: Option<Use<'a, '_>>, site: Node<'a>) {
        let call = used.filter(|used| !used.is_callback && used.holders.is_none());
        if self.context.is_closed()
            && self
                .context
                .may_get_global(called, call.map(|used| used.call))
        {
            self.add_effect(Effect::Unknown, site);
        }
    }

    /// Notes the calls of what this function got. The function that passes it reports the effects.
    fn note_passed(&self, parameter: Node<'a>, used: Option<Use<'a, '_>>) {
        match self.context.passed_in_import(parameter) {
            None => self.context.note_unclear(self.declaration),
            Some(passed) => {
                for target in passed.targets.iter().chain(&*passed.captured) {
                    match target.function() {
                        Some(target) => self.note_run(target.declaration, target.is_bound, used),
                        None => self.context.note_unclear(self.declaration),
                    }
                }
            }
        }
    }

    pub fn note_run(&self, called: Node<'a>, is_bound: bool, used: Option<Use<'a, '_>>) {
        if !self.context.is_closed() {
            return;
        }
        let used = used.filter(|used| used.holders.is_none() && !is_bound);
        let Some(used) = used else {
            return self.context.note_run(called, RunBy::Other);
        };
        if !used.is_callback {
            return self.context.note_run(called, RunBy::Call(used.call));
        }
        let value = self
            .context
            .callee_of(used.call, self.circumstances.env.as_ref());
        // If only what an import runs tells what is called there, that also tells who calls this.
        let is_known = value.targets.iter().all(|by| by.function().is_some());
        let followed = if is_known {
            None
        } else {
            self.context.followed(callee_of(used.call))
        };
        if followed.is_some() {
            self.context.note_visited(called);
        }
        for by in &*followed.unwrap_or(value).targets {
            let run = match by.function().filter(|by| !by.is_bound) {
                Some(by) if by.declaration.body().is_some() => RunBy::Passed(by.declaration),
                Some(by) if self.context.is_standard_library(by.declaration) => RunBy::BuiltIn,
                _ => RunBy::Other,
            };
            self.context.note_run(called, run);
        }
    }

    /// The run that a function is a part of, if it is written in there.
    fn run_with(&self, called: Node<'a>) -> Option<Node<'a>> {
        (is_within(called, self.run) && !is_deferred(called)).then_some(self.run)
    }

    /// What happens to the errors of a function that is used in this way.
    fn handled_for(&self, called: Node<'a>, site: Node<'a>, used: Option<Use<'a, '_>>) -> Handled {
        let (context, errors) = (self.context, self.errors);
        let Some(Use {
            call,
            is_callback,
            holders,
        }) = used
        else {
            // `await` calls `then` later, and rejects its promise with the error.
            let is_then = called.is(K::MethodDeclaration)
                && called.name().is_some_and(|name| name.code() == "then");
            if is_then {
                return Handled {
                    throws: site.kind().is_expression()
                        && context.is_rejection_caught(site, errors, false),
                    rejects: false,
                };
            }
            return Handled {
                throws: context.is_error_caught(site, errors),
                rejects: called.is(K::GetAccessor)
                    && is_property_or_element(site)
                    && context.is_rejection_caught(site, errors, false),
            };
        };
        if !call.is(K::TaggedTemplateExpression) && context.cannot_run(call) {
            return Handled {
                throws: true,
                rejects: true,
            };
        }
        let called = holders.is_none().then_some(called);
        let handled = if is_callback {
            context.handled_for_callback(call, site, called, errors)
        } else {
            context.handled_for_callee(call, called, errors)
        };
        match holders {
            Some(holders) => context.handled_for_kept(holders, handled),
            None => handled,
        }
    }

    /// A function that calls what it gets can do something that is not known. Then
    /// it is looked at again for this call, with the functions that are passed here.
    fn specific_id(
        &self,
        called: Node<'a>,
        circumstances: &Circumstances<'a>,
        used: Option<Use<'a, '_>>,
    ) -> Option<FunctionId> {
        // Within such a call, others are not looked at in this way, since functions that call each other could go on forever.
        let used = used.filter(|used| {
            self.circumstances.env.is_none()
                && !self.context.is_closed()
                && !used.is_callback
                && circumstances.is_called
                && called.body().is_some()
        })?;
        let functions = self.functions;
        if !functions.is_unclear(functions.id_of(called, circumstances.clone())) {
            return None;
        }
        let env = self.context.environment_of(used.call, called)?;
        let id = functions.id_of(
            called,
            Circumstances {
                env: Some(env),
                ..circumstances.clone()
            },
        );
        (!functions.is_unclear(id)).then_some(id)
    }

    /// For a function that another one returned: whether it does nothing else than
    /// calling others, with what was passed to that other function. What it keeps
    /// and calls is then a part of it, together with what those functions get.
    pub fn is_known_with_kept(&mut self, value: &Value<'a>, call: Node<'a>) -> bool {
        if value.captured.is_empty() || self.circumstances.env.is_some() {
            return false;
        }
        let [Target::Function(target)] = &*value.targets else {
            return false;
        };
        let called = target.declaration;
        if target.env.is_none() || target.is_bound || called.body().is_none() {
            return false;
        }
        let used = Use {
            call,
            is_callback: false,
            holders: None,
        };
        let circumstances = Circumstances {
            is_called: true,
            env: target.env.clone(),
            run: self.run_with(called),
            ..Circumstances::default()
        }
        .with_handled(self.handled_for(called, call, Some(used)));
        let id = self.functions.id_of(called, circumstances);
        if self.functions.is_unclear(id) {
            return false;
        }
        self.note_run(called, false, Some(used));
        self.add_call(id, call);
        true
    }

    /// Whether this is a function that was passed to one around the unit, or that calls one.
    fn is_from_caller(&self, target: &Target<'a>) -> bool {
        let no_throw = Requirement::of(Tag::NoThrow);
        match target {
            Target::Parameter(parameter) => {
                let declaration = parameter.declaration;
                !is_within(declaration, self.unit)
                    && !self.context.is_tagged(declaration, &no_throw, true)
            }
            Target::Function(target) => self
                .context
                .outer_callback_in(target.declaration, &no_throw, self.unit)
                .is_some(),
            _ => false,
        }
    }

    fn is_rejection_handled(&self, site: Node<'a>, used: Option<Use<'a, '_>>) -> bool {
        let (context, errors) = (self.context, self.errors);
        used.is_some_and(|used| {
            if used.is_callback {
                context
                    .handled_for_callback(used.call, site, None, errors)
                    .rejects
            } else {
                context.is_rejection_caught(used.call, errors, false)
            }
        })
    }

    /// `set run(f) { f(); }`: nothing passes the function on in a call, so nothing else reports what it does.
    fn calls_given(&self, called: Node<'a>) -> bool {
        // While an import runs, its own code tells what it calls.
        !self.context.is_closed()
            && called.body().is_some()
            && !called.parameters().is_empty()
            && self
                .context
                .context_of(called.file)
                .calls_what_it_gets(called)
    }

    pub fn add_implicit_calls(&mut self, node: Node<'a>) {
        let context = self.context;
        for found in context.hidden_functions_in(node) {
            if !self.is_hidden_apart() || found.names.is_empty() {
                self.add_hidden(&found, found.is_then());
                continue;
            }
            for name in &found.names {
                if !is_followed(name) {
                    self.add_hidden(&found, name == "then");
                    continue;
                }
                let own = Facts {
                    triggers: std::mem::take(&mut self.facts.triggers),
                    hidden: std::mem::take(&mut self.facts.hidden),
                    ..Facts::default()
                };
                let mut outer = std::mem::replace(&mut self.facts, own);
                self.add_hidden(&found, name == "then");
                outer.triggers = std::mem::take(&mut self.facts.triggers);
                outer.hidden = std::mem::take(&mut self.facts.hidden);
                let found = std::mem::replace(&mut self.facts, outer);
                self.facts.hidden.push(HiddenEffects {
                    name: name.clone(),
                    site: node,
                    callees: found.calls.into_keys().collect(),
                    effects: found.effects.into_keys().collect(),
                });
            }
        }
        for call in context.implicit_calls_in(node) {
            self.add_implicit_call(node, call);
        }
    }

    /// Adds what a hidden function does.
    fn add_hidden(&mut self, found: &HiddenFunction<'a>, is_then: bool) {
        let context = self.context;
        let value = context.hidden_value(found);
        for target in value.targets.iter().chain(value.captured.iter()) {
            // The object is new, but what a setter gets may not be.
            let may_change = target.declaration().is_some_and(|called| {
                let own = context.context_of(called.file);
                called
                    .parameters()
                    .iter()
                    .all(|parameter| !own.changes(called, parameter))
            });
            // There is no telling what a setter gets. `then` gets functions that JavaScript makes.
            if !is_then
                && target
                    .declaration()
                    .is_some_and(|called| self.calls_given(called))
            {
                self.add_effect(Effect::Unknown, found.site);
            }
            let circumstances = Circumstances {
                may_change,
                ..Circumstances::default()
            };
            self.add_target(target, found.site, &circumstances, None);
        }
    }

    fn add_implicit_call(&mut self, node: Node<'a>, call: ImplicitCall<'a>) {
        let context = self.context;
        let site = call.object.unwrap_or(node);
        let called = call
            .declaration
            .filter(|&called| !context.keeps_arguments(node, called));
        let Some(called) = called else {
            return self.add_effect(Effect::Unknown, site);
        };
        if !node.is(K::AwaitExpression) && self.calls_given(called) {
            self.add_effect(Effect::Unknown, site);
        }
        let own = context.context_of(called.file);
        let given = value_given_to(node);
        let may_change = (!own.changes(called, called)
            || call.object.is_some_and(|object| self.is_own(object)))
            && called.parameters().iter().all(|parameter| {
                !own.changes(called, parameter)
                    || given.is_some_and(|given| self.is_changeable(given))
            });
        let circumstances = Circumstances {
            may_change,
            ..Circumstances::default()
        };
        let site = if is_property_or_element(node) {
            node
        } else {
            site
        };
        self.add_target(&Target::of(called), site, &circumstances, None);
    }

    /// What JSX does is what the function does that it stands for, if the settings say which one that is.
    pub fn add_jsx(&mut self, node: Node<'a>) {
        let context = self.context;
        if context.settings().jsx.is_none() {
            return;
        }
        let is_element = is_jsx(node);
        let site = if is_element { node.tag_name() } else { node };
        let Some(entry) = context.find_jsx(node) else {
            return self.add_effect(Effect::Unknown, site);
        };
        for effect in entry.names() {
            self.add_effect(effect, site);
        }
        // The props are a new object.
        if entry.mutated().iter().any(|&place| place != Place::At(1)) {
            self.add_effect(Effect::SideEffect, site);
        }
        if !is_element {
            return;
        }
        let env = self.circumstances.env.as_ref();
        let plain = Circumstances::default();
        if entry.is_run_at(Some(0)) != IsRun::No {
            let rendered = context.rendered_by(node, env);
            for target in &rendered.targets {
                self.add_target(target, site, &plain, None);
            }
            for &created in &rendered.classes {
                self.add_class(created, site);
            }
        }
        if entry.is_run_at(Some(1)) != IsRun::No || entry.is_inside_run_at(Some(1)) != IsRun::No {
            for target in context.functions_in_props(node, env) {
                self.add_target(&target, site, &plain, None);
            }
        }
    }
}
