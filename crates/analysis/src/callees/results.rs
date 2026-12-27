//! What a call runs, and which functions it returns.

use std::rc::Rc;

use pure_typescript::{Node, SignatureKind, SyntaxKind as K, modifier_flags, type_flags};

use super::data::{gives_itself, gives_new, may_give_data};
use super::described::DescribedCall;
use super::{
    Binding, Bindings, BoundArgument, Environment, FunctionTarget, Given, Needs, ParameterKey,
    ParameterTarget, Target, Targets, Value, extended_by, unique,
};
use crate::context::Context;
use crate::syntax::{
    arguments_of, callee_of, find_ancestor, function_around, is_class_like, is_function_literal,
    is_indirect, is_javascript, is_property_or_element, is_string_literal_like, is_within, unwrap,
};

/// Whether this is `Function("return this")`, which only gives the global object when it is called.
pub fn is_global_getter(expression: Node) -> bool {
    let node = unwrap(expression);
    if !matches!(node.kind(), K::CallExpression | K::NewExpression)
        || node.expression().code() != "Function"
    {
        return false;
    }
    let [code] = arguments_of(node)[..] else {
        return false;
    };
    if !is_string_literal_like(code) {
        return false;
    }
    let text = code.text().trim();
    text.strip_suffix(';').unwrap_or(text) == "return this"
}

/// Whether this is `f.call` or `f.apply`.
fn is_call_or_apply(method: Node) -> bool {
    method.is(K::PropertyAccessExpression)
        && method
            .name()
            .is_some_and(|name| matches!(name.text(), "call" | "apply"))
}

fn is_in_prototype(name: &str) -> bool {
    matches!(name, "constructor" | "prototype")
        || name
            .strip_prefix("__")
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(is_word))
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn has_spread(arguments: &[Node]) -> bool {
    arguments.iter().any(|each| each.is(K::SpreadElement))
}

impl<'a> Context<'a> {
    /// What a call returns, if that is a function. With a name, that member of what it returns.
    pub fn evaluate_result(
        self,
        call: Node<'a>,
        env: Option<&Environment<'a>>,
        member: Option<&str>,
    ) -> Value<'a> {
        let callee = self.evaluate_callee(call, env);
        let arguments = arguments_of(call);
        let passed: Vec<_> = arguments
            .iter()
            .map(|&argument| {
                let is_plain = !argument.is(K::SpreadElement) && !is_indirect(call);
                Binding {
                    argument: is_plain.then(|| BoundArgument {
                        expression: argument,
                        context: self,
                        env: env.cloned(),
                    }),
                    ..self.binding_of_argument(argument, env)
                }
            })
            .collect();
        Value::merge(callee.targets.iter().map(|target| match target {
            Target::Function(function) if member.is_none() || target.has_body() => {
                self.result_of_function(call, &callee, function, &passed, env, member)
            }
            _ if member.is_some() => Value::unresolved(),
            _ => self.result_of_data(call, target, env),
        }))
    }

    /// What a method of a text, a number or a list gives, and of what was passed if that is all that it is.
    fn result_of_data(
        self,
        call: Node<'a>,
        target: &Target<'a>,
        env: Option<&Environment<'a>>,
    ) -> Value<'a> {
        let parameter = target.parameter().filter(|target| target.is_inside);
        if parameter.is_none() && !matches!(target, Target::Data) {
            return Value::unresolved();
        }
        let needs = Needs::default();
        // Data has no other methods than those, except for symbols, so then this is never reached.
        let is_other_method = parameter
            .and_then(|target| target.name)
            .is_some_and(|name| !may_give_data(name) && !is_in_prototype(name));
        if !is_other_method && !self.gives_data(call, env, &needs) {
            return Value::unresolved();
        }
        let itself = match parameter {
            None => Target::Data,
            Some(target) => {
                let is_other = target.declaration.initializer().is_some_and(|initializer| {
                    !self.context_of(initializer.file).is_data(initializer)
                });
                if is_other {
                    return Value::unresolved();
                }
                let name = target.name.unwrap_or_default();
                Target::Parameter(ParameterTarget {
                    name: None,
                    is_from_result: true,
                    is_new: gives_new(name) || (target.is_new && gives_itself(name)),
                    ..*target
                })
            }
        };
        let needed = needs.into_inner().into_iter().map(|declaration| {
            Target::Parameter(ParameterTarget {
                is_from_result: true,
                ..ParameterTarget::of(declaration, true)
            })
        });
        Value::from(std::iter::once(itself).chain(needed).collect::<Targets>())
    }

    fn result_of_function(
        self,
        call: Node<'a>,
        callee: &Value<'a>,
        target: &FunctionTarget<'a>,
        passed: &[Binding<'a>],
        env: Option<&Environment<'a>>,
        member: Option<&str>,
    ) -> Value<'a> {
        let declaration = target.declaration;
        if declaration.body().is_none() {
            return self.result_without_body(call, callee, declaration, passed, env);
        }
        let is_plain = !declaration.is(K::Constructor)
            && declaration.asterisk_token().is_none()
            && declaration.combined_modifier_flags() & modifier_flags::ASYNC == 0;
        // While an import runs, what all calls pass is followed instead, see `closed.rs`.
        if !is_plain || self.is_closed() {
            return Value::unresolved();
        }
        let spread = if is_indirect(call) {
            Some(0)
        } else {
            call.arguments()
                .iter()
                .position(|each| each.is(K::SpreadElement))
        };
        self.context_of(declaration.file)
            .value_returned_by(target, passed, spread, env, member)
    }

    fn result_without_body(
        self,
        call: Node<'a>,
        callee: &Value<'a>,
        declaration: Node<'a>,
        passed: &[Binding<'a>],
        env: Option<&Environment<'a>>,
    ) -> Value<'a> {
        if let Some(described) = self.effects_in(declaration) {
            let Some(returns) = described.result().cloned() else {
                return Value::unresolved();
            };
            let run = DescribedCall {
                context: self,
                call,
                entry: described,
                env: env.cloned(),
            };
            let value = self.value_of_given(&Given::Value(run, returns), &Value::unresolved());
            return Value::merge([value, Value::new([], callee.captured.clone())]);
        }
        let method = unwrap(callee_of(call));
        let is_bind = method.is(K::PropertyAccessExpression)
            && self.name_of(declaration).ends_with("Function.bind");
        if !is_bind {
            return match self.passed_on_by(call, declaration) {
                Some(_) if !self.is_closed() => self.inside(call, env),
                _ => Value::unresolved(),
            };
        }
        let arguments = arguments_of(call);
        let bound = self.evaluate(method.expression(), env);
        // `Object.assign.bind()` is the same function. Of the one for a regular expression, calls
        // see what `this` is.
        let is_standard = |target: &Target<'a>| {
            target.declaration().is_some_and(|declaration| {
                declaration.body().is_none() && self.is_standard_library(declaration)
            })
        };
        let is_test = |target: &Target<'a>| {
            let builtin = target.declaration().and_then(|it| self.builtin_of(it));
            builtin.is_some_and(|builtin| builtin.needs_state())
        };
        let is_same = arguments.is_empty()
            || (self.binds_stateless_reg_exp(call) && bound.targets.iter().all(is_test));
        if is_same && bound.targets.iter().all(is_standard) {
            return bound;
        }
        let mut kept = vec![];
        for (&argument, binding) in arguments.iter().zip(passed) {
            if self.may_be_callback(argument) {
                kept.extend(binding.value.all().iter().cloned());
            }
            if self.is_object_of_functions(argument) {
                kept.extend(binding.inside.iter().cloned());
            }
        }
        for target in bound.targets.iter().filter(|target| target.has_body()) {
            let Some(declaration) = target.declaration() else {
                continue;
            };
            let parameters: Vec<_> = declaration.parameters().iter().collect();
            for &argument in arguments.iter().skip(1) {
                let methods = self.methods_called(argument, declaration, &parameters);
                kept.extend(methods.into_iter().map(|method| method.target));
            }
        }
        Value::merge([bound.bound(), Value::new([], kept)])
    }

    /// What the parameters of a function stand for in one call. `None` if this is inside
    /// of another call of the same function, because that could go on forever.
    pub fn environment_in(
        self,
        target: &FunctionTarget<'a>,
        passed: &[Binding<'a>],
        spread: Option<usize>,
        caller: Option<&Environment<'a>>,
    ) -> Option<Environment<'a>> {
        let runs = Environment::runs_with(caller, target.declaration)?;
        let mut bindings: Bindings<'a> = target
            .env
            .as_ref()
            .map(|env| env.bindings().clone())
            .unwrap_or_default();
        for (index, parameter) in target.declaration.parameters().iter().enumerate() {
            let binding = self.binding_for(parameter, index, passed, spread);
            bindings.insert(parameter, Rc::new(binding));
        }
        Some(self.environment(bindings, 0, runs))
    }

    fn value_returned_by(
        self,
        target: &FunctionTarget<'a>,
        passed: &[Binding<'a>],
        spread: Option<usize>,
        caller: Option<&Environment<'a>>,
        member: Option<&str>,
    ) -> Value<'a> {
        let declaration = target.declaration;
        let Some(env) = self.environment_in(target, passed, spread, caller) else {
            return Value::unresolved();
        };
        let value_of = |expression: Node<'a>| match member {
            Some(name) => self
                .object_literal_of(expression)
                .and_then(|object| self.property_of(object, name))
                .filter(|&value| is_function_literal(unwrap(value)))
                .map_or_else(Value::unresolved, |value| self.evaluate(value, Some(&env))),
            None if self.is_data_in(expression, Some(&env)) => Value::data(),
            None => self.evaluate(expression, Some(&env)),
        };
        let returned = self.returned_by(declaration);
        let returned = Value::merge(returned.iter().map(|&expression| value_of(expression)));
        // Without a value to return, there is nothing to call.
        if returned.targets.is_empty() {
            return Value::unresolved();
        }

        let is_outermost = function_around(declaration).is_none();
        let mut kept = vec![];
        let mut with_kept = |returned: &Target<'a>| {
            let own = returned
                .function()
                .filter(|own| is_within(own.declaration.outer(), declaration));
            let Some(own) = own else {
                return returned.clone();
            };
            kept.extend(self.kept_by(own.declaration, &env));
            Target::Function(FunctionTarget {
                is_created: own.is_created
                    || target.is_created
                    || is_outermost
                    || !self.uses_others(own.declaration, &env),
                env: Some(env.clone()),
                ..own.clone()
            })
        };
        let targets: Vec<_> = returned.targets.iter().map(&mut with_kept).collect();
        let captured: Vec<_> = returned.captured.iter().map(&mut with_kept).collect();
        Value::new(targets, unique(captured.into_iter().chain(kept)))
    }

    /// The functions of an environment that a function in it can call or pass on.
    fn kept_by(self, function: Node<'a>, env: &Environment<'a>) -> Vec<Target<'a>> {
        let mut kept = vec![];
        for (&parameter, binding) in env.bindings() {
            let calls = |key: ParameterKey<'a>| self.calls(function, key);
            if calls(ParameterKey::Itself(parameter)) {
                kept.extend(binding.value.all().iter().cloned());
            }
            if calls(ParameterKey::Inside(parameter)) {
                kept.extend(binding.inside.iter().cloned());
                let argument = binding.argument.as_ref();
                let methods = argument.map_or_else(Vec::new, |argument| {
                    let names = self.names_called(function, parameter);
                    argument.context.methods_inside(argument.expression, &names)
                });
                kept.extend(methods.iter().map(|method| method.target.clone()));
                let is_data = || {
                    argument.is_some_and(|argument| {
                        argument.context.may_hold_only_data(
                            argument.expression,
                            &methods,
                            argument.env.as_ref(),
                        )
                    })
                };
                if calls(ParameterKey::Result(parameter)) && !is_data() {
                    kept.push(Target::Unresolved);
                }
            }
            let known = |targets: &Targets<'a>| -> Vec<_> {
                let targets = targets.iter().filter(|target| !target.is_unresolved());
                targets.cloned().collect()
            };
            if self.passes_on(function, parameter, false) {
                kept.extend(known(&binding.value.all()));
            }
            if self.passes_on(function, parameter, true) {
                kept.extend(known(&binding.inside));
            }
        }
        kept
    }

    /// Whether a function looks inside an argument of a function around it of which this is not known.
    fn uses_others(self, declaration: Node<'a>, env: &Environment<'a>) -> bool {
        declaration
            .ancestors()
            .filter(|&outer| outer != declaration && outer.kind().is_function_like())
            .any(|outer| {
                outer.parameters().iter().any(|parameter| {
                    env.get(parameter).is_none()
                        && self.calls(declaration, ParameterKey::Inside(parameter))
                })
            })
    }

    /// What a parameter stands for. `spread` is the first argument that can be for any parameter after it.
    pub fn binding_for(
        self,
        parameter: Node<'a>,
        index: usize,
        passed: &[Binding<'a>],
        spread: Option<usize>,
    ) -> Binding<'a> {
        let of = |value: Value<'a>, inside: Targets<'a>| Binding {
            value,
            inside,
            argument: None,
            given: None,
        };
        let spread = spread.filter(|&spread| index >= spread);
        if spread.is_some() || parameter.dot_dot_dot_token().is_some() {
            let rest = passed.iter().skip(spread.unwrap_or(index));
            let inside: Targets<'a> = unique(rest.flat_map(|binding| {
                let mut targets = binding.value.all().to_vec();
                targets.extend(binding.inside.iter().cloned());
                targets
            }))
            .into();
            let value = match spread {
                Some(_) => Value::from(inside.clone()),
                None => Value::nothing(),
            };
            return of(value, inside);
        }
        if self.is_changed(parameter) {
            return of(Value::unresolved(), [Target::Unresolved].into());
        }
        let binding = passed
            .get(index)
            .cloned()
            .unwrap_or_else(|| of(Value::nothing(), [].into()));
        let Some(initializer) = parameter.initializer() else {
            return binding;
        };
        // The default can be used instead of the argument.
        let value = if self.may_be_passed_function(initializer, None) {
            Value::merge([binding.value, self.evaluate(initializer, None)])
        } else {
            binding.value
        };
        let by_default = self.functions_inside(initializer, None);
        let inside = binding.inside.iter().chain(&*by_default).cloned().collect();
        of(value, inside)
    }

    /// What a call runs, without the arguments of this call.
    pub fn callee_of(self, call: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        if env.is_some() {
            return self.evaluate_callee(call, env);
        }
        self.evaluation()
            .callees
            .get(call, || self.evaluate_callee(call, None))
    }

    pub fn evaluate_callee(self, call: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        if call.is(K::NewExpression) {
            return self.constructor_called(call, env);
        }
        let expression = callee_of(call);
        // `super()`, for a class of a library.
        if expression.is(K::SuperKeyword)
            && let Some(base) = find_ancestor(call, is_class_like).and_then(extended_by)
        {
            let is_of_library = || {
                self.class_of(base)
                    .is_none_or(|class| class.file.is_declaration_file())
            };
            if self.written_value(base).is_some() || is_of_library() {
                return self.constructor_of(base);
            }
        }
        if is_global_getter(expression) {
            return Value::from([Target::Pure]);
        }
        let value = self.evaluate(expression, env);
        let method = unwrap(expression);
        // `f.call(object, x)` runs `f`.
        if is_call_or_apply(method) {
            // Without a type, it may be a function or an object that has such a method.
            if self
                .type_at(method.expression())
                .has_flags(type_flags::ANY | type_flags::UNKNOWN)
            {
                if self.is_standard_replaced(method) {
                    return Value::unresolved();
                }
                let own = self.evaluate(method.expression(), env);
                let is_known = !own.is_unresolved()
                    && value.targets.first().is_some_and(Target::is_unresolved);
                return if is_known {
                    own
                } else {
                    Value::merge([own, value])
                };
            }
            let is_of_function = |declaration: Node<'a>| {
                let name = self.name_of(declaration);
                self.is_standard_library(declaration)
                    && (name.ends_with("Function.call") || name.ends_with("Function.apply"))
            };
            if value
                .targets
                .first()
                .and_then(Target::declaration)
                .is_some_and(is_of_function)
            {
                return self.evaluate(method.expression(), env);
            }
        }
        if let [Target::Function(target)] = &*value.targets
            && let Some(applied) = self.applied_by_reflect(call, target.declaration, env)
        {
            return applied;
        }
        let is_clear = !matches!(&*value.targets, [Target::Unresolved])
            || self.is_reassignable(expression)
            || self.is_of_any_key(method)
            || (is_property_or_element(method)
                && (self.is_replaced_by_others(method) || self.is_of_other_this(method)))
            || self.replaced_import(method, None).is_some();
        if is_clear {
            return value;
        }
        // Covers calls through types, and picks the right overload.
        self.declared_values(expression, &self.declarations_called(call))
    }

    /// `Reflect.apply(f, object, list)` runs `f`.
    fn applied_by_reflect(
        self,
        call: Node<'a>,
        declaration: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<Value<'a>> {
        let arguments = arguments_of(call);
        let (&applied, given) = arguments.split_first()?;
        if has_spread(&arguments)
            || declaration.body().is_some()
            || !self.is_standard_library(declaration)
            || &*self.name_of(declaration) != "Reflect.apply"
        {
            return None;
        }
        let value = self.evaluate(applied, env);
        // `bind` runs nothing, whatever it gets, and what it gives is not known.
        let is_bind = !value.targets.is_empty()
            && value.targets.iter().all(|target| {
                matches!(target, Target::Function(bind)
                    if self.is_standard_library(bind.declaration)
                        && self.name_of(bind.declaration).ends_with("Function.bind"))
            });
        if is_bind {
            return Some(value.bound());
        }
        // It does not show which arguments those are, so nothing in them may be a function.
        let has_functions = given.iter().any(|&argument| {
            !self.functions_inside(argument, env).is_empty()
                || self.may_be_passed_function(argument, env)
        });
        if has_functions {
            return None;
        }
        let is_known = value
            .targets
            .iter()
            .all(|target| matches!(target, Target::Function(_) | Target::Parameter(_)));
        is_known.then(|| value.bound())
    }

    /// What `new Box()` runs.
    fn constructor_called(self, call: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        let expression = call.expression();
        let node = unwrap(expression);
        if let Some(written) = self.written_value(expression) {
            return written;
        }
        if self.replaced_import(node, None).is_some() {
            return Value::unresolved();
        }
        if self.is_reassignable(expression) {
            let always = Some(node)
                .filter(|node| node.is(K::Identifier))
                .and_then(|node| self.symbol_of(node)?.value_declaration())
                .filter(|declaration| declaration.is(K::Parameter))
                .and_then(|parameter| self.argument_in_place(parameter));
            return always.map_or_else(Value::unresolved, |always| self.evaluate(always, env));
        }
        // The type of `flag ? Box : Object` may only tell about one of them.
        if let Some(branches) = self.branches_of(node).filter(|all| all.len() > 1) {
            let is_standard = |branch: Node<'a>| {
                let signatures = self.type_of(branch).signatures(SignatureKind::Construct);
                self.declaration_of(signatures.first().copied())
                    .is_some_and(|declared| self.is_standard_library(declared))
            };
            if !branches.into_iter().all(is_standard) {
                return Value::unresolved();
            }
        }
        // `var Box = (function () { function Box() { ... } return Box; })()`
        if is_javascript(call.file) && self.class_of(expression).is_none() {
            let value = self.evaluate(expression, env);
            // `Date()` is another function than `new Date()`, so this is only for functions that can be read.
            if value.targets.iter().all(Target::has_body) {
                return value;
            }
        }
        self.declared_values(expression, &self.declarations_called(call))
    }
}
