//! Callbacks that are passed to functions that effect files or the settings
//! describe: what those get, and what happens to what they return.

use std::rc::Rc;

use pure_typescript::{Memory, Node, SyntaxKind as K, Type, symbol_flags, type_flags};

use super::is_generic;
use super::{
    Binding, Bindings, Environment, ObjectPart, Passed, Target, Targets, Value, position_of, unique,
};
use crate::builtins::objects_at;
use crate::context::Context;
use crate::effects::{
    FunctionEffects, IsRun, Moment, ParameterEffects, Place, Same, ValueEffects, inside_at,
    undescribed,
};
use crate::syntax::{
    arguments_of, find_ancestor, is_call, is_function_literal, is_indirect, is_javascript,
    is_property_or_element, unwrap,
};
use pure_core::Effect;

/// A call of a function that is described, which passes a callback.
#[derive(Clone, Debug, PartialEq)]
pub struct DescribedCall<'a> {
    pub context: Context<'a>,
    pub call: Node<'a>,
    pub entry: Rc<FunctionEffects>,
    pub env: Option<Environment<'a>>,
}

/// What a callback can get.
#[derive(Clone, Debug, PartialEq)]
pub enum Given<'a> {
    /// A value that is described, and the call that `param` in it is about.
    Value(DescribedCall<'a>, ValueEffects),
    /// Functions that its caller passed on.
    Passed(Targets<'a>),
    /// Something that is not described.
    Undescribed,
    /// Whatever another caller passes.
    Other,
}

impl Given<'_> {
    pub fn is_value(&self) -> bool {
        matches!(self, Self::Value(..))
    }

    fn is_other(&self) -> bool {
        matches!(self, Self::Other)
    }
}

type AllGiven<'a> = Rc<[Given<'a>]>;

/// What a described function does with a value.
#[derive(Clone)]
struct Handled<'a> {
    run: DescribedCall<'a>,
    parameter: Rc<ParameterEffects>,
}

type CallbackKey<'a> = (
    Node<'a>,
    Same<ParameterEffects>,
    Node<'a>,
    Option<Environment<'a>>,
);

#[derive(Default)]
pub struct DescribedMemory<'a> {
    environments: Memory<CallbackKey<'a>, Option<Environment<'a>>>,
}

/// Far more than a config needs. It ends circles.
const MAX_PARTS: usize = 20;

/// Far more than normal code needs. Functions that pass themselves on would never end.
const MAX_DEPTH: usize = 5;

impl<'a> DescribedCall<'a> {
    /// What a callback gets at this position.
    fn given_to(&self, parameter: &ParameterEffects, index: usize) -> Given<'a> {
        if let Some(given) = parameter.given_at(index) {
            return Given::Value(self.clone(), given.clone());
        }
        let context = self.context;
        let env = self.env.as_ref();
        let at = |places: &Option<Vec<Place>>| {
            let places = places.as_deref().unwrap_or_default();
            objects_at(self.call, places, self.entry.rest)
        };
        let mut passed = vec![];
        for argument in at(&self.entry.passes_on) {
            match argument {
                None => passed.push(Target::Unresolved),
                Some(argument) if context.may_be_passed_function(argument, env) => {
                    passed.extend(context.functions_of(argument, env).iter().cloned());
                }
                Some(_) => {}
            }
        }
        for argument in at(&self.entry.passes_on_inside) {
            match argument {
                None => passed.push(Target::Unresolved),
                Some(argument) => {
                    passed.extend(context.functions_inside(argument, env).iter().cloned());
                }
            }
        }
        if !passed.is_empty() {
            for target in &mut passed {
                if let Target::Parameter(target) = target {
                    target.is_element |= target.is_inside;
                }
            }
            return Given::Passed(passed.into());
        }
        if parameter.runs == Some(Moment::Now) {
            Given::Undescribed
        } else {
            Given::Other
        }
    }

    /// What the call passed at these places. It is `None` if that is not clear.
    pub fn arguments_given(&self, places: &[Place]) -> Vec<Option<Node<'a>>> {
        if !places.contains(&Place::Every) {
            return objects_at(self.call, places, self.entry.rest);
        }
        if is_indirect(self.call) {
            return vec![None];
        }
        arguments_of(self.call)
            .into_iter()
            .map(|argument| (!argument.is(K::SpreadElement)).then_some(argument))
            .collect()
    }

    /// What calling a value does that the described function gave.
    fn value_of(&self, given: &ValueEffects) -> Value<'a> {
        let ValueEffects::Object(entry) = given else {
            return Value::unresolved();
        };
        let context = self.context;
        let env = self.env.as_ref();
        if given.function().is_some() {
            let places = |places: &Option<Vec<Place>>| {
                self.arguments_given(places.as_deref().unwrap_or_default())
            };
            let mut captured = vec![];
            for argument in places(&entry.keeps) {
                match argument {
                    None => captured.push(Target::Unresolved),
                    Some(argument) if context.may_be_passed_function(argument, env) => {
                        captured.extend(context.functions_of(argument, env).iter().cloned());
                    }
                    Some(argument) if context.is_class(argument) => {
                        captured.push(Target::Unresolved);
                    }
                    Some(_) => {}
                }
            }
            for argument in places(&entry.keeps_inside) {
                match argument {
                    None => captured.push(Target::Unresolved),
                    Some(argument) => {
                        captured.extend(context.functions_inside(argument, env).iter().cloned());
                    }
                }
            }
            let declaration = context.declaration_for(entry, self.call.file);
            return Value::new([Target::of(declaration)], unique(captured));
        }
        let passed = entry
            .param
            .map(|place| self.arguments_given(&[place]))
            .unwrap_or_default();
        if passed.is_empty() {
            return Value::unresolved();
        }
        Value::merge(passed.into_iter().map(|argument| match argument {
            Some(argument) => context.evaluate(argument, env),
            None => Value::unresolved(),
        }))
    }

    /// The functions inside of a value that the described function gave.
    fn inside_of(&self, given: &ValueEffects, r#type: Type<'a>) -> Vec<Target<'a>> {
        let ValueEffects::Object(entry) = given else {
            return vec![Target::Unresolved];
        };
        if let (None, Some(place), None) = (&entry.inside, entry.param, &entry.effects) {
            return self
                .arguments_given(&[place])
                .into_iter()
                .flat_map(|argument| match argument {
                    Some(argument) => self
                        .context
                        .functions_inside(argument, self.env.as_ref())
                        .to_vec(),
                    None => vec![Target::Unresolved],
                })
                .collect();
        }
        let mut named = vec![];
        for (name, part) in entry.inside.iter().flatten() {
            let ValueEffects::Object(own) = part else {
                continue;
            };
            if part.function().is_some() || own.param.is_some() {
                named.extend(self.value_of(part).all().iter().cloned());
            }
            if own.inside.is_some() {
                let r#type = r#type
                    .property(name)
                    .map_or(r#type, |property| property.r#type());
                named.extend(self.inside_of(part, r#type));
            }
        }
        let has = |name: &str| {
            entry
                .inside
                .as_ref()
                .is_some_and(|inside| inside.contains_key(name))
        };
        if has("*") {
            return named;
        }
        let context = self.context;
        let is_held =
            |part: Type<'a>| context.is_function_type(part) || context.holds_functions(part, true);
        let is_missing = r#type.is_any()
            || r#type.index_infos().iter().any(|info| is_held(info.value))
            || r#type.properties().iter().any(|property| {
                !has(property.name())
                    && !property.has_flags(symbol_flags::METHOD)
                    && is_held(property.r#type())
            });
        if is_missing {
            named.push(Target::Unresolved);
        }
        named
    }

    /// Whether what a callback gets depends on what was passed in this call.
    fn depends_on_call(&self, parameter: &ParameterEffects) -> bool {
        fn is_about(value: &ValueEffects) -> bool {
            let has =
                |places: &Option<Vec<Place>>| places.as_ref().is_some_and(|all| !all.is_empty());
            value.object().is_some_and(|value| {
                value.param.is_some()
                    || has(&value.keeps)
                    || has(&value.keeps_inside)
                    || value
                        .inside
                        .iter()
                        .flatten()
                        .any(|(_, part)| is_about(part))
            })
        }
        self.entry.passes_on.is_some()
            || self.entry.passes_on_inside.is_some()
            || parameter
                .params
                .iter()
                .any(|params| params.0.values().any(is_about))
    }

    /// What the parameters of a callback are, if it is not written where it is passed.
    fn environment_for(
        &self,
        declaration: Node<'a>,
        parameter: &Rc<ParameterEffects>,
    ) -> Option<Environment<'a>> {
        let depth = self.env.as_ref().map_or(0, Environment::depth);
        let is_too_deep = depth >= MAX_DEPTH;
        // Most descriptions do not depend on what was passed.
        let outer = if is_too_deep || !self.depends_on_call(parameter) {
            None
        } else {
            self.env.clone()
        };
        let known = &self.context.shared.callees.described.environments;
        let key = (
            self.call,
            Same(parameter.clone()),
            declaration,
            outer.clone(),
        );
        known.get(key, || {
            let run = Self {
                env: outer,
                ..self.clone()
            };
            let own = self.context.context_of(declaration.file);
            let bindings: Bindings<'a> = declaration
                .parameters()
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let given = if is_too_deep {
                        Given::Undescribed
                    } else {
                        run.given_to(parameter, index)
                    };
                    let binding = own.binding_of(item, given)?;
                    Some((item, Rc::new(binding)))
                })
                .collect();
            let runs = self.env.as_ref().map(Environment::runs).unwrap_or_default();
            let next = if is_too_deep { 1 } else { depth + 1 };
            (!bindings.is_empty()).then(|| self.context.environment(bindings, next, runs))
        })
    }

    /// A function that is passed to one that is described, with what it gets there.
    pub fn with_given(&self, target: &Target<'a>, parameter: &Rc<ParameterEffects>) -> Target<'a> {
        let is_readable = |function: &&super::FunctionTarget<'a>| {
            function.declaration.body().is_some() && !function.is_bound
        };
        let Some(function) = target.function().filter(is_readable) else {
            return target.clone();
        };
        let declaration = function.declaration;
        let own = self.context.context_of(declaration.file);
        // Then its parameters tell it themselves.
        let is_written_there = (is_function_literal(declaration)
            || declaration.is(K::MethodDeclaration))
            && own
                .handled_by(declaration, self.env.as_ref())
                .iter()
                .flatten()
                .any(|item| item.run.call == self.call);
        if is_written_there {
            return target.clone();
        }
        let Some(env) = self.environment_for(declaration, parameter) else {
            return target.clone();
        };
        let environments = &self.context.shared.callees.environments;
        let around = declaration
            .parent()
            .and_then(|parent| find_ancestor(parent, |node| node.kind().is_function_like()));
        let outer = around.and_then(|around| environments.scoped_to(around, function.env.as_ref()));
        Target::Function(super::FunctionTarget {
            env: Some(match outer {
                Some(outer) => environments.joined(&outer, &env),
                None => env,
            }),
            ..function.clone()
        })
    }

    /// The functions that a callback gets, for one that cannot be read: it could call all of them.
    fn given_to_unread(
        &self,
        target: &Target<'a>,
        parameter: &ParameterEffects,
        argument: Node<'a>,
    ) -> Vec<Target<'a>> {
        let context = self.context;
        match target {
            Target::Unresolved | Target::Data | Target::Pure => return vec![],
            Target::Function(function) if !function.is_bound => {
                let declaration = function.declaration;
                if declaration.body().is_some() || !context.calls_what_it_gets(declaration) {
                    return vec![];
                }
            }
            _ => {}
        }
        let r#type = context.type_at(argument);
        let mut described = vec![];
        for (_, given) in parameter.params.iter().flat_map(|params| &params.0) {
            let ValueEffects::Object(entry) = given else {
                continue;
            };
            if given.function().is_some() || entry.param.is_some() {
                described.extend(self.value_of(given).all().iter().cloned());
            }
            if let Some(inside) = &entry.inside {
                let mut inside = inside.clone();
                inside
                    .entry("*".to_owned())
                    .or_insert(ValueEffects::Primitive);
                let whole = ValueEffects::Object(Rc::new(FunctionEffects {
                    inside: Some(inside),
                    ..FunctionEffects::default()
                }));
                described.extend(self.inside_of(&whole, r#type));
            }
        }
        let has_all = parameter
            .params
            .as_ref()
            .is_some_and(|params| params.0.contains_key(&Place::Every));
        if has_all {
            return described;
        }
        let signatures = r#type.call_signatures();
        let is_missing = signatures.is_empty()
            || signatures.iter().any(|signature| {
                let mut parameters = signature.parameters().iter().enumerate();
                parameters.any(|(index, symbol)| {
                    parameter.given_at(index).is_none()
                        && context.is_function_type(symbol.type_at(argument))
                        && matches!(self.given_to(parameter, index), Given::Undescribed)
                })
            });
        if is_missing {
            described.push(Target::Unresolved);
        }
        described
    }

    /// Everything that runs if the described function does this with what an argument can be.
    fn run_with(
        &self,
        functions: &[Target<'a>],
        parameter: &Rc<ParameterEffects>,
        argument: Node<'a>,
        seen: &[Target<'a>],
    ) -> Vec<Target<'a>> {
        if parameter.runs != Some(Moment::Now) {
            return vec![];
        }
        let returns = parameter
            .returned()
            .filter(|returns| returns.runs == Some(Moment::Now));
        let mut found = vec![];
        for function in functions {
            let is_same = |other: &Target<'a>| match (function, other) {
                (Target::Function(one), Target::Function(other)) => {
                    one.declaration == other.declaration
                }
                (Target::Parameter(one), Target::Parameter(other)) => one == other,
                _ => std::mem::discriminant(function) == std::mem::discriminant(other),
            };
            // One that returns itself could be called forever.
            if parameter.is_undescribed && seen.iter().any(is_same) {
                continue;
            }
            let target = self.with_given(function, parameter);
            let given = self.given_to_unread(&target, parameter, argument);
            found.push(target.clone());
            found.extend(given);
            if let Some(returns) = &returns {
                let seen: Vec<_> = seen.iter().chain([function]).cloned().collect();
                let returned = self.context.returned_from(&target, argument);
                found.extend(self.run_with(&returned, returns, argument, &seen));
            }
        }
        found
    }

    fn run_inside(&self, argument: Node<'a>, parameter: &Rc<ParameterEffects>) -> Vec<Target<'a>> {
        let context = self.context;
        let env = self.env.as_ref();
        let Some(parts) = context.parts_of(argument) else {
            if parameter.is_inside_run() == IsRun::No {
                return vec![];
            }
            let only = parameter
                .inside
                .as_ref()
                .filter(|inside| inside.len() == 1)
                .and_then(|inside| inside.get("*"))
                .filter(|part| part.runs == Some(Moment::Now));
            let part = only.cloned().unwrap_or_else(undescribed);
            let functions = context.functions_inside(argument, env);
            return self.run_with(&functions, &part, argument, &[]);
        };
        let run = |each: &ObjectPart<'a>| {
            let value = each.value;
            let Some(part) = parameter.part(each.name.as_deref()) else {
                return vec![];
            };
            if !each.is_expression() {
                return if part.runs != Some(Moment::Now) {
                    vec![]
                } else if each.is_accessor() {
                    vec![Target::Unresolved]
                } else {
                    self.run_with(&[Target::of(value)], &part, argument, &[])
                };
            }
            if context.is_callable(value) {
                self.run_with(&context.functions_of(value, env), &part, value, &[])
            } else {
                self.run_inside(value, &part)
            }
        };
        parts.iter().flat_map(run).collect()
    }
}

impl<'a> Context<'a> {
    /// What a parameter of a callback stands for, if something is known about that.
    fn binding_of(self, parameter: Node<'a>, given: Given<'a>) -> Option<Binding<'a>> {
        if parameter.dot_dot_dot_token().is_some() || given.is_other() {
            return None;
        }
        let itself = || Target::from(super::ParameterTarget::of(parameter, true));
        let r#type = self.type_at(parameter);
        let is_undescribed = matches!(given, Given::Undescribed);
        // Without a description, only a function is a problem. What is inside is reported where it is used.
        if is_undescribed && !r#type.is_any() && !self.is_function_type(r#type) {
            return None;
        }
        if self.is_assigned(parameter) {
            return Some(Binding {
                value: Value::unresolved(),
                inside: [itself()].into(),
                argument: None,
                given: Some([Given::Undescribed].into()),
            });
        }
        let mut value = self.value_of_given(&given, &Value::unresolved());
        if let Some(initializer) = parameter.initializer() {
            value = Value::merge([value, self.evaluate(initializer, None)]);
        }
        let inside = if is_undescribed || self.gets_functions(parameter) {
            [itself()].into()
        } else {
            self.inside_given(&given, r#type, &[itself()]).into()
        };
        Some(Binding {
            value,
            inside,
            argument: None,
            given: Some([given].into()),
        })
    }

    /// What described functions do with a value, by where it is written. An empty place in the list stands for anything else.
    fn handled_by(self, node: Node<'a>, env: Option<&Environment<'a>>) -> Vec<Option<Handled<'a>>> {
        let Some(parent) = node.parent() else {
            return vec![];
        };
        match parent.kind() {
            _ if parent.kind().is_expression() && unwrap(parent) != parent => {
                return self.handled_by(parent, env);
            }
            K::ConditionalExpression if parent.condition() != node => {
                return self.handled_by(parent, env);
            }
            K::BinaryExpression
                if self
                    .branches_of(parent)
                    .is_some_and(|branches| branches.contains(&node)) =>
            {
                return self.handled_by(parent, env);
            }
            K::TemplateSpan => {
                let tagged = parent.outer().outer();
                if tagged.is(K::TaggedTemplateExpression) {
                    return self.handled_in(tagged, node, env);
                }
            }
            K::CallExpression | K::NewExpression if arguments_of(parent).contains(&node) => {
                return self.handled_in(parent, node, env);
            }
            _ => {}
        }

        let part_in = |whole: Node<'a>, name: Option<&str>| {
            self.handled_by(whole, env)
                .into_iter()
                .map(|handled| {
                    let Handled { run, parameter } = handled?;
                    let parameter = parameter.part(name)?;
                    Some(Handled { run, parameter })
                })
                .collect()
        };
        let property = if parent.is(K::PropertyAssignment) {
            Some(parent)
        } else {
            Some(node).filter(|node| node.is(K::MethodDeclaration))
        };
        if let Some(property) = property {
            let holder = property.outer();
            if holder.is(K::ObjectLiteralExpression) {
                let name = property.name().and_then(|name| self.name_written(name));
                return part_in(holder, name);
            }
        }
        if parent.is(K::ArrayLiteralExpression) {
            let index = parent.elements().position(node).unwrap_or_default();
            let is_unclear = parent
                .elements()
                .iter()
                .take(index)
                .any(|each| each.is(K::SpreadElement));
            let name = (!is_unclear).then(|| index.to_string());
            return part_in(parent, name.as_deref());
        }
        let outer = if parent.is(K::ReturnStatement) {
            find_ancestor(parent, |node| node.kind().is_function_like())
        } else {
            Some(parent).filter(|parent| parent.is(K::ArrowFunction) && parent.body() == Some(node))
        };
        match outer {
            Some(outer) if is_function_literal(outer) || outer.is(K::MethodDeclaration) => self
                .handled_by(outer, env)
                .into_iter()
                .map(|handled| {
                    let Handled { run, parameter } = handled?;
                    let parameter = parameter.returned()?;
                    Some(Handled { run, parameter })
                })
                .collect(),
            _ => vec![],
        }
    }

    fn handled_in(
        self,
        call: Node<'a>,
        argument: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Option<Handled<'a>>> {
        let index = position_of(call, argument);
        self.callee_of(call, env)
            .targets
            .iter()
            .map(|target| {
                let entry = self.entry_of(target)?;
                let parameter = index.and_then(|index| entry.parameter_at(index).cloned());
                Some(Handled {
                    parameter: parameter.unwrap_or_else(undescribed),
                    run: DescribedCall {
                        context: self,
                        call,
                        entry,
                        env: env.cloned(),
                    },
                })
            })
            .collect()
    }

    /// Whether a name can stand for another value than it started with.
    pub fn is_assigned(self, declaration: Node<'a>) -> bool {
        self.assigned_variables(declaration.file)
            .contains_key(&declaration)
    }

    /// What a parameter gets, if its function is passed to one that is described. `None` if it is not.
    fn given_for_parameter(
        self,
        parameter: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<AllGiven<'a>> {
        if let Some(bound) = env.and_then(|env| env.get(parameter)) {
            return bound.given.clone();
        }
        let callback = parameter.outer();
        if parameter.dot_dot_dot_token().is_some()
            || !(is_function_literal(callback) || callback.is(K::MethodDeclaration))
        {
            return None;
        }
        let handled = self.handled_by(callback, env);
        if handled.iter().all(Option::is_none) {
            return None;
        }
        // It can be set to something else.
        if self.is_assigned(parameter) {
            return Some([Given::Undescribed].into());
        }
        let index = callback.parameters().position(parameter)?;
        let mut all: Vec<_> = handled
            .iter()
            .map(|item| match item {
                Some(item) => item.run.given_to(&item.parameter, index),
                None => Given::Other,
            })
            .collect();
        // With a name, it can call itself.
        if callback.is(K::FunctionExpression) && callback.name().is_some() {
            all.push(Given::Other);
        }
        (!all.iter().all(Given::is_other)).then(|| all.into())
    }

    /// What is said about a value that comes from a described function. `None` if nothing is.
    pub fn given_for(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<AllGiven<'a>> {
        self.given_for_part(expression, env, 0)
    }

    fn given_for_part(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
        depth: usize,
    ) -> Option<AllGiven<'a>> {
        let node = unwrap(expression);
        if depth > MAX_PARTS {
            return None;
        }
        let next = |part: Node<'a>| self.given_for_part(part, env, depth + 1);
        match node.kind() {
            K::AwaitExpression => next(node.expression()),
            K::CallExpression => {
                let found: Vec<_> = self
                    .callee_of(node, env)
                    .targets
                    .iter()
                    .map(|target| {
                        let Some(entry) = self.entry_of(target) else {
                            return Given::Undescribed;
                        };
                        let Some(given) = entry.result().cloned() else {
                            return Given::Undescribed;
                        };
                        let run = DescribedCall {
                            context: self,
                            call: node,
                            entry,
                            env: env.cloned(),
                        };
                        Given::Value(run, given)
                    })
                    .collect();
                found.iter().any(Given::is_value).then(|| found.into())
            }
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                let name = self.accessed_name(node)?;
                let found = given_inside(&next(node.expression())?, name, depth)?;
                (!self.is_rewritten(node.file, name)).then_some(found)
            }
            K::Identifier => {
                let declaration = self.symbol_of(node)?.value_declaration()?;
                match declaration.kind() {
                    K::Parameter => self.given_for_parameter(declaration, env),
                    K::BindingElement => self.given_for_binding(declaration, env, depth),
                    K::VariableDeclaration
                        if std::ptr::eq(declaration.file, node.file)
                            && self.keeps_initial_value(declaration) =>
                    {
                        next(declaration.initializer()?)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The same for `release` in `const { release } = lock()` and in `({ release }) => ...`.
    fn given_for_binding(
        self,
        element: Node<'a>,
        env: Option<&Environment<'a>>,
        depth: usize,
    ) -> Option<AllGiven<'a>> {
        let pattern = element.outer();
        if element.dot_dot_dot_token().is_some() || self.is_assigned(element) {
            return None;
        }
        let position;
        let name = if pattern.is(K::ArrayBindingPattern) {
            position = pattern.elements().position(element)?.to_string();
            &position
        } else {
            let key = element.property_name().or(element.name())?;
            match key.kind() {
                K::ComputedPropertyName => self.constant_name(key.expression())?,
                K::Identifier
                | K::StringLiteral
                | K::NoSubstitutionTemplateLiteral
                | K::NumericLiteral => key.text(),
                _ => return None,
            }
        };
        let whole = pattern.outer();
        // The default can be used instead.
        if whole.initializer().is_some() && !whole.is(K::VariableDeclaration) {
            return None;
        }
        let all = match whole.kind() {
            K::BindingElement => self.given_for_binding(whole, env, depth + 1),
            K::Parameter => self.given_for_parameter(whole, env),
            _ => self.given_for_part(whole.initializer()?, env, depth + 1),
        };
        let found = given_inside(&all?, name, depth)?;
        (!self.is_rewritten(element.file, name)).then_some(found)
    }

    /// What calling a value does that a described function gave.
    pub fn value_of_given(self, item: &Given<'a>, otherwise: &Value<'a>) -> Value<'a> {
        match item {
            Given::Undescribed => Value::unresolved(),
            Given::Other => otherwise.clone(),
            Given::Passed(targets) => Value::from(targets.clone()),
            Given::Value(run, given) => run.value_of(given),
        }
    }

    /// The functions inside of a value that a described function gave.
    pub fn inside_given(
        self,
        item: &Given<'a>,
        r#type: Type<'a>,
        otherwise: &[Target<'a>],
    ) -> Vec<Target<'a>> {
        match item {
            Given::Undescribed => vec![Target::Unresolved],
            Given::Other => otherwise.to_vec(),
            Given::Passed(targets) => targets.to_vec(),
            Given::Value(run, given) => run.inside_of(given, r#type),
        }
    }

    /// The value of a name or a property that comes from a described function.
    pub fn described_value(
        self,
        node: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<Value<'a>> {
        let declaration = if node.is(K::Identifier) {
            let declaration = self.symbol_of(node)?.value_declaration()?;
            if !matches!(declaration.kind(), K::Parameter | K::BindingElement) {
                return None;
            }
            Some(declaration)
        } else if is_property_or_element(node) {
            None
        } else {
            return None;
        };
        let found = self.given_for(node, env)?;
        let parameter = declaration.filter(|declaration| declaration.is(K::Parameter));
        let itself = match parameter {
            Some(parameter) if self.is_callable(node) || is_generic(self.type_at(node)) => {
                Value::from([super::ParameterTarget::of(parameter, false).into()])
            }
            _ => Value::unresolved(),
        };
        // A value of any type can only be a function that the caller of this function passed.
        let is_of_any_type =
            parameter.is_some() && !self.is_callable(node) && is_generic(self.type_at(node));
        let value = Value::merge(found.iter().map(|item| {
            if matches!(item, Given::Undescribed) && is_of_any_type {
                itself.clone()
            } else {
                self.value_of_given(item, &itself)
            }
        }));
        Some(
            match declaration.and_then(|declaration| declaration.initializer()) {
                Some(initializer) => Value::merge([value, self.evaluate(initializer, env)]),
                None => value,
            },
        )
    }

    /// The functions that a callback returns.
    pub fn returned_from(self, target: &Target<'a>, argument: Node<'a>) -> Vec<Target<'a>> {
        let function = target
            .function()
            .filter(|function| function.declaration.body().is_some() && !function.is_bound);
        let Some(function) = function else {
            let signatures = self.type_at(argument).call_signatures();
            let may_return = signatures.is_empty()
                || signatures.iter().any(|signature| {
                    let returned = signature.return_type();
                    returned.has_flags(type_flags::ANY | type_flags::UNKNOWN)
                        || self.is_function_type(returned)
                });
            return if may_return {
                vec![Target::Unresolved]
            } else {
                vec![]
            };
        };
        let declaration = function.declaration;
        let context = self.context_of(declaration.file);
        let returned = self.returned_by(declaration);
        let mut functions = returned
            .iter()
            .copied()
            .filter(|&value| context.may_be_function(value))
            .peekable();
        if functions.peek().is_some() && declaration.asterisk_token().is_some() {
            return vec![Target::Unresolved];
        }
        functions
            .flat_map(|value| context.functions_of(value, function.env.as_ref()).to_vec())
            .collect()
    }

    /// The functions that run because a call gets this argument, if it is one itself.
    pub fn functions_run(
        self,
        call: Node<'a>,
        callee: &Value<'a>,
        passed: &Passed<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        if !passed.is_called {
            return vec![];
        }
        let argument = passed.argument;
        let functions = self.functions_of(argument, env);
        let index = position_of(call, argument);
        let mut found = vec![];
        for target in callee.targets.iter() {
            let entry = self.entry_of(target).filter(|entry| {
                let places = entry.passes_on.as_deref().unwrap_or_default();
                // Then it can call more than the file says.
                !entry.has(&Effect::Unknown)
                    && !self.is_passed_at(call, entry.rest, argument, places)
            });
            let Some(entry) = entry else {
                found.extend(functions.iter().cloned());
                continue;
            };
            let parameter = index.and_then(|index| entry.parameter_at(index).cloned());
            let run = DescribedCall {
                context: self,
                call,
                entry,
                env: env.cloned(),
            };
            let parameter = parameter.unwrap_or_else(undescribed);
            found.extend(run.run_with(&functions, &parameter, argument, &[]));
        }
        found
    }

    /// The functions inside an argument that a call can run.
    pub fn inside_run(
        self,
        call: Node<'a>,
        callee: &Value<'a>,
        passed: &Passed<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        if !passed.is_inside_called {
            return vec![];
        }
        let argument = passed.argument;
        if passed.is_description {
            return self.accessors_inside(argument);
        }
        let index = position_of(call, argument).filter(|_| !argument.is(K::SpreadElement));
        let mut found = vec![];
        for target in callee.targets.iter() {
            let Some(entry) = self.entry_of(target) else {
                found.extend(self.functions_inside(argument, env).iter().cloned());
                continue;
            };
            let places = entry.passes_on_inside.as_deref().unwrap_or_default();
            let index = index.filter(|_| !self.is_passed_at(call, entry.rest, argument, places));
            let parameter = index.map(|index| {
                let parameter = entry.parameter_at(index).cloned();
                parameter.unwrap_or_else(undescribed)
            });
            let run = DescribedCall {
                context: self,
                call,
                entry,
                env: env.cloned(),
            };
            found.extend(match parameter {
                Some(parameter) => run.run_inside(argument, &parameter),
                None => {
                    let functions = self.functions_inside(argument, env);
                    run.run_with(&functions, &undescribed(), argument, &[])
                }
            });
        }
        found
    }

    /// Whether an argument is passed at one of these places. If that is not clear, it is.
    pub fn is_passed_at(
        self,
        call: Node<'a>,
        rest: Option<usize>,
        argument: Node<'a>,
        places: &[Place],
    ) -> bool {
        if places.is_empty() {
            return false;
        }
        match position_of(call, argument) {
            None => true,
            Some(index) => {
                places.contains(&Place::At(index))
                    || rest.is_some_and(|rest| index > rest && places.contains(&Place::At(rest)))
            }
        }
    }

    /// Whether a function calls an argument, for one that cannot be read.
    pub fn is_assumed_called(
        self,
        call: Node<'a>,
        target: &Target<'a>,
        argument: Node<'a>,
    ) -> bool {
        debug_assert!(is_call(call));
        let builtin = target
            .declaration()
            .and_then(|declaration| self.builtin_in(call, declaration));
        if let Some(builtin) = builtin {
            // If a part of it is unknown, it can call more than the file says. That matters if the settings say what it does otherwise.
            let described = builtin.described.as_ref();
            if let Some(described) = described.filter(|entry| !entry.has(&Effect::Unknown)) {
                return self.is_run_by(call, described, argument);
            }
            // `push` keeps a function that it gets, but does not call it.
            if builtin.effects.is_empty() && !builtin.is_callback_at(call, argument) {
                return false;
            }
            if self.is_closed() && self.may_be_passed_function(argument, None)
                || self.is_hidden_callback(argument)
            {
                return true;
            }
        }
        if self.may_be_callback(argument) {
            return true;
        }
        // In JavaScript, `list` has no type in `list.every(isText)`, so `isText` may just be data.
        let is_method =
            call.is(K::CallExpression) && is_property_or_element(unwrap(call.expression()));
        is_method
            && matches!(target, Target::Parameter(_) | Target::Data)
            && is_javascript(argument.file)
            && self.may_be_function(argument)
            && !self
                .functions_of(argument, None)
                .iter()
                .any(Target::is_unresolved)
    }
}

fn given_inside<'a>(all: &[Given<'a>], name: &str, depth: usize) -> Option<AllGiven<'a>> {
    let find = |item: &Given<'a>| -> Option<Vec<Given<'a>>> {
        let Given::Value(run, given) = item else {
            return None;
        };
        let entry = given.object()?;
        if let Some(part) = inside_at(entry.inside.as_ref(), Some(name)) {
            return Some(vec![Given::Value(run.clone(), part.clone())]);
        }
        let place = entry.param?;
        if entry.inside.is_some() || entry.effects.is_some() {
            return None;
        }
        let inside = |argument: Option<Node<'a>>| {
            let env = run.env.as_ref();
            let found = run.context.given_for_part(argument?, env, depth + 1)?;
            given_inside(&found, name, depth + 1)
        };
        let found = run
            .arguments_given(&[place])
            .into_iter()
            .flat_map(|argument| match inside(argument) {
                Some(found) => found.to_vec(),
                None => vec![Given::Undescribed],
            });
        Some(found.collect())
    };
    let found: Vec<_> = all
        .iter()
        .flat_map(|item| find(item).unwrap_or_else(|| vec![Given::Undescribed]))
        .collect();
    found.iter().any(Given::is_value).then(|| found.into())
}
