//! The functions in the object or list that an expression stands for or comes from.

use crate::ownership::is_deferred;
use pure_typescript::{Node, SyntaxKind as K};

use super::data::call_with;
use super::{
    Binding, BoundArgument, Environment, ParameterTarget, Target, Value, is_run_in_place, unique,
};
use crate::context::Context;
use crate::syntax::{
    find_ancestor, is_function_literal, is_indirect, is_property_or_element, root_of, unwrap,
};

pub fn is_loop_variable(declaration: Node) -> bool {
    declaration.outer().outer().is(K::ForOfStatement)
}

/// The whole declaration that a part of a pattern is in.
fn declaration_around(element: Node) -> Node {
    let mut node = element;
    while node.is(K::BindingElement) {
        node = node.outer().outer();
    }
    node
}

/// Whether a method of lists calls its first argument with each of what is in there.
fn is_for_each_element(name: &str) -> bool {
    matches!(
        name,
        "every"
            | "filter"
            | "find"
            | "findIndex"
            | "findLast"
            | "findLastIndex"
            | "flatMap"
            | "forEach"
            | "map"
            | "some"
    )
}

fn unresolved<'a>() -> Vec<Target<'a>> {
    vec![Target::Unresolved]
}

impl<'a> Context<'a> {
    /// The functions inside what is passed for a parameter, without those of its default.
    fn inside_of_parameter(
        self,
        node: Node<'a>,
        declaration: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        // The function may add others to it itself.
        let with_added = |mut targets: Vec<Target<'a>>| {
            if self.adds_functions_to(declaration) {
                targets.push(Target::Unresolved);
            }
            targets
        };
        if let Some(bound) = env.and_then(|env| env.get(declaration)) {
            return with_added(bound.inside.to_vec());
        }
        if let Some(always) = self.argument_in_place(declaration) {
            if self.gets_others(node, declaration) {
                return unresolved();
            }
            return self.functions_inside(always, env).to_vec();
        }
        if let Some(list) = self.list_of_callback(declaration) {
            return self.functions_inside(list, env).to_vec();
        }
        if let Some(source) = self.untyped_source_of(declaration) {
            let of_result = |target: &Target<'a>| {
                target.parameter().map_or(Target::Unresolved, |target| {
                    Target::Parameter(ParameterTarget {
                        is_from_result: true,
                        ..ParameterTarget::of(target.declaration, true)
                    })
                })
            };
            let inside = self.functions_inside(source, env);
            return inside.iter().map(of_result).collect();
        }
        with_added(vec![ParameterTarget::of(declaration, true).into()])
    }

    /// Whether functions are added to what a variable holds, that a name for it can have too.
    fn gets_others(self, node: Node<'a>, declaration: Node<'a>) -> bool {
        self.gets_functions(declaration)
            && !self.is_untouched(node)
            && !self.is_fixed_list(declaration)
    }

    /// The functions inside of something, or that it can be itself, as `list[0]`.
    pub fn functions_behind(
        self,
        node: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        let given = self
            .given_for(node, env)
            .filter(|given| given.iter().any(|item| item.is_value()));
        if let Some(given) = given {
            let root = root_of(node);
            let holder = Some(root)
                .filter(|root| root.is(K::Identifier))
                .and_then(|root| self.symbol_of(root)?.value_declaration());
            if holder.is_some_and(|holder| self.gets_functions(holder)) {
                return unresolved();
            }
            let r#type = self.type_at(node);
            return given
                .iter()
                .flat_map(|item| self.inside_given(item, r#type, &[Target::Unresolved]))
                .collect();
        }
        if let Some(branches) = self.branches_of(node) {
            return branches
                .into_iter()
                .flat_map(|branch| self.functions_inside(branch, env).to_vec())
                .collect();
        }
        if is_property_or_element(node) {
            return match self.exported_object(node) {
                Some((own, value)) => own.functions_inside(value, None).to_vec(),
                None => self.functions_inside(node.expression(), env).to_vec(),
            };
        }
        match node.kind() {
            K::CallExpression => self.functions_behind_call(node, env),
            K::Identifier => self.functions_behind_name(node, env),
            _ => unresolved(),
        }
    }

    fn functions_behind_call(
        self,
        call: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        let parts = self
            .direct_callee(call)
            .filter(|callee| callee.body().is_none())
            .and_then(|callee| self.passed_on_by(call, callee));
        if let Some(parts) = parts {
            let of_part = |part: Node<'a>| {
                if self.is_callable(part) {
                    self.evaluate(part, env).all().to_vec()
                } else {
                    self.functions_inside(part, env).to_vec()
                }
            };
            return parts.into_iter().flat_map(of_part).collect();
        }
        let value = self.evaluate(call, env);
        if value.is_data_or_result() {
            return value
                .targets
                .iter()
                .filter(|target| !matches!(target, Target::Data))
                .cloned()
                .collect();
        }
        self.functions_in_result(call, env)
            .unwrap_or_else(unresolved)
    }

    fn functions_behind_name(
        self,
        node: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        let variable = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some(variable) = variable
            .filter(|&variable| variable.is(K::VariableDeclaration) || !self.is_changed(variable))
        else {
            return unresolved();
        };
        // `[parse]` in `const [parse] = parsers` or `({ parse }) => ...`.
        let declaration = declaration_around(variable);
        if declaration.is(K::Parameter) {
            let by_default = declaration
                .initializer()
                .map(|value| self.functions_inside(value, env));
            let inside = self.inside_of_parameter(node, declaration, env);
            return match by_default.filter(|targets| !targets.is_empty()) {
                Some(by_default) => unique(inside.into_iter().chain(by_default.iter().cloned())),
                None => inside,
            };
        }
        if !declaration.is(K::VariableDeclaration) {
            return unresolved();
        }
        if is_loop_variable(declaration) {
            let list = declaration.outer().outer().expression();
            return self.functions_inside(list, env).to_vec();
        }
        let is_fixed =
            self.keeps_initial_value(declaration) && !self.gets_others(node, declaration);
        let Some(initializer) = declaration.initializer().filter(|_| is_fixed) else {
            return unresolved();
        };
        self.functions_inside(initializer, env).to_vec()
    }

    /// What is inside of what a function returns, if it can be read, and if that is
    /// only what was passed to it: `add` in `const add = (to, from) => { ...; return to; }`.
    fn functions_in_result(
        self,
        call: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<Vec<Target<'a>>> {
        let callee = self.evaluate_callee(call, env);
        let has_spread = || {
            call.arguments()
                .iter()
                .any(|each| each.is(K::SpreadElement))
        };
        if callee.targets.is_empty()
            || !callee.captured.is_empty()
            || is_indirect(call)
            || has_spread()
        {
            return None;
        }
        let find = || {
            let found: Vec<_> = callee
                .targets
                .iter()
                .flat_map(|target| self.functions_returned(call, target, env))
                .collect();
            let is_passed = found
                .iter()
                .all(|target| matches!(target, Target::Parameter(_) | Target::Data));
            is_passed.then(|| {
                unique(
                    found
                        .into_iter()
                        .filter(|target| !matches!(target, Target::Data)),
                )
                .into()
            })
        };
        let memory = &self.data().callees.contents.returned;
        let found = memory.get_or((env.cloned(), call), || None, find)?;
        Some(found.to_vec())
    }

    fn functions_returned(
        self,
        call: Node<'a>,
        target: &Target<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        let function = target.function().filter(|target| {
            let declaration = target.declaration;
            !target.is_bound
                && declaration.body().is_some()
                && !declaration.is(K::Constructor)
                && !is_deferred(declaration)
        });
        let Some(function) = function else {
            return unresolved();
        };
        let declaration = function.declaration;
        let called = self.context_of(declaration.file);
        let passed: Vec<_> = call
            .arguments()
            .iter()
            .map(|argument| Binding {
                argument: Some(BoundArgument {
                    expression: argument,
                    context: self,
                    env: env.cloned(),
                }),
                ..self.binding_of_argument(argument, env)
            })
            .collect();
        // What it adds to an argument is not known here.
        let has_inside = passed.iter().any(|binding| !binding.inside.is_empty());
        if has_inside
            && declaration
                .parameters()
                .iter()
                .any(|parameter| called.changes(declaration, parameter))
        {
            return unresolved();
        }
        let Some(inner) = called.environment_in(function, &passed, None, env) else {
            return unresolved();
        };
        self.returned_by(declaration)
            .iter()
            .flat_map(|&value| {
                let own = if called.may_be_function(value) {
                    called.evaluate(value, Some(&inner))
                } else {
                    Value::nothing()
                };
                // A function that comes from there can use what is around it.
                if own.targets.iter().any(|target| target.function().is_some()) {
                    return unresolved();
                }
                called.functions_inside(value, Some(&inner)).to_vec()
            })
            .collect()
    }

    /// What an argument can be, and what is inside of it.
    pub fn binding_of_argument(
        self,
        argument: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Binding<'a> {
        Binding {
            value: if self.may_be_function(argument) {
                self.evaluate(argument, env)
            } else {
                Value::nothing()
            },
            inside: self.functions_inside(argument, env),
            argument: None,
            given: None,
        }
    }

    /// Whether the callback that has this parameter is called by a standard function. The ones of `new Promise` are harmless.
    pub fn is_given_by_library(self, parameter: Node<'a>) -> bool {
        let callback = parameter.outer();
        if !is_function_literal(callback) || !is_run_in_place(callback) {
            return false;
        }
        find_ancestor(callback.outer(), |node| {
            matches!(node.kind(), K::CallExpression | K::NewExpression)
        })
        .is_some_and(|call| {
            call.is(K::CallExpression)
                && unwrap(call.expression()) != callback
                && self.calls_standard(call, |_| true)
        })
    }

    /// For `item` in `list.map((item) => ...)`, this is `list`.
    pub fn list_of_callback(self, parameter: Node<'a>) -> Option<Node<'a>> {
        let callback = parameter.outer();
        let (call, argument) = call_with(callback)?;
        let method = call.expression();
        if call.arguments().first() != Some(argument) || !method.is(K::PropertyAccessExpression) {
            return None;
        }
        // `reduce` passes the result so far first.
        let is_meant: fn(&str) -> bool = match callback.parameters().position(parameter) {
            Some(0) => is_for_each_element,
            Some(1) => |name| matches!(name, "reduce" | "reduceRight"),
            _ => return None,
        };
        let is_element = self.calls_standard(call, |name| {
            let name = name.strip_prefix("Readonly").unwrap_or(name);
            name.strip_prefix("Array.").is_some_and(is_meant)
        });
        is_element.then(|| method.expression())
    }

    /// The same if `list` has no type, and `text` for `(match) => ...` in
    /// `text.replace(pattern, (match) => ...)`. Only for a text or a list of those,
    /// the callback gets nothing else than what is in there.
    pub fn untyped_source_of(self, parameter: Node<'a>) -> Option<Node<'a>> {
        let callback = parameter.outer();
        if parameter.dot_dot_dot_token().is_some() {
            return None;
        }
        let (call, argument) = call_with(callback)?;
        let method = call.expression();
        if !method.is(K::PropertyAccessExpression) || !self.type_at(method).is_any() {
            return None;
        }
        let name = method.name()?.text();
        let place = call.arguments().position(argument);
        let is_at = |index: usize| callback.parameters().position(parameter) == Some(index);
        let is_meant = match (place, name) {
            (Some(0), "sort" | "toSorted") => true,
            // `reduce` passes the result so far first.
            (Some(0), "reduce" | "reduceRight") => is_at(1),
            (Some(0), name) => is_at(0) && is_for_each_element(name),
            (Some(1), "replace" | "replaceAll") => true,
            _ => false,
        };
        is_meant.then(|| method.expression())
    }
}
