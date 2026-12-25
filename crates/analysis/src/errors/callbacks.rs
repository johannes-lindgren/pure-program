//! What happens to the errors of a function that is passed to another one.

use pure_typescript::{Node, SyntaxKind as K, Visit, modifier_flags};
use rustc_hash::FxHashSet;

use super::{
    ErrorUnit, Handled, MAX_DEPTH, Use, is_generator, is_passed_to, may_be_promise, user_of,
};
use crate::callees::Target;
use crate::context::Context;
use crate::syntax::{
    arguments_of, find_ancestor, is_call, is_class_like, is_function_literal, is_indirect,
    is_property_or_element, is_within, unwrap,
};
use crate::time_limit::OnDrop;

/// Whether a name stands for a value here, and is not only the name of something.
pub fn is_read(node: Node) -> bool {
    let parent = node.outer();
    match parent.kind() {
        K::PropertyAccessExpression => parent.expression() == node,
        K::BindingElement => parent.name() != Some(node) && parent.property_name() != Some(node),
        K::Parameter | K::VariableDeclaration | K::PropertyAssignment | K::MethodDeclaration => {
            parent.name() != Some(node)
        }
        _ => true,
    }
}

/// Whether the name `arguments` is anywhere in it.
pub fn mentions_arguments(node: Node) -> bool {
    node.walk(|_| true)
        .any(|part| part.is(K::Identifier) && part.text() == "arguments")
}

/// The parameters that get an argument, so not `this`.
pub fn real_parameters(declaration: Node) -> Vec<Node> {
    let is_real = |parameter: &Node| {
        parameter
            .name()
            .is_none_or(|name| !(name.is(K::Identifier) && name.text() == "this"))
    };
    declaration.parameters().iter().filter(is_real).collect()
}

/// `constructor(private readonly load: () => void) {}`
pub fn is_parameter_property(parameter: Node) -> bool {
    parameter.is(K::Parameter)
        && parameter.modifier_flags() & modifier_flags::PARAMETER_PROPERTY_MODIFIER != 0
        && parameter.outer().is(K::Constructor)
}

/// Whether anything in it could handle an error.
fn may_catch(node: Node) -> bool {
    node.walk(|_| true).any(|part| {
        (part.is(K::TryStatement) && part.catch_clause().is_some())
            || (part.is(K::PropertyAccessExpression)
                && part
                    .name()
                    .is_some_and(|name| matches!(name.text(), "catch" | "then" | "allSettled")))
            // Another function can do it.
            || (is_call(part) && !arguments_of(part).is_empty())
    })
}

/// `if (f)` and `typeof f` do not run it.
fn is_only_tested(Use { child, parent }: Use) -> bool {
    match parent.kind() {
        K::TypeOfExpression => true,
        K::PrefixUnaryExpression => parent.operator() == K::ExclamationToken,
        K::IfStatement | K::WhileStatement => parent.expression() == child,
        K::ConditionalExpression => parent.condition() == child,
        K::BinaryExpression => match parent.operator() {
            K::EqualsEqualsToken
            | K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::ExclamationEqualsEqualsToken => true,
            K::AmpersandAmpersandToken => parent.left() == child,
            _ => false,
        },
        _ => false,
    }
}

/// The declarations of all names in a pattern.
fn add_names<'a>(name: Node<'a>, names: &mut FxHashSet<Node<'a>>) {
    if name.is(K::Identifier) {
        names.insert(name.outer());
        return;
    }
    for element in name.elements().iter() {
        if element.is(K::BindingElement)
            && let Some(name) = element.name()
        {
            add_names(name, names);
        }
    }
}

impl<'a> Context<'a> {
    /// For a function that is passed to a call as this argument, or as a part of it.
    pub fn handled_for_callback(
        self,
        call: Node<'a>,
        argument: Node<'a>,
        callback: Option<Node<'a>>,
        unit: ErrorUnit<'a>,
    ) -> Handled {
        if callback.is_some_and(is_generator) {
            return Handled::NOTHING;
        }
        let targets = self.callee_of(call, None).targets;
        if targets.is_empty() {
            return Handled::NOTHING;
        }
        let of_target = |target| self.handled_by_target(call, argument, target, unit);
        Handled::both(targets.iter().map(of_target))
    }

    fn handled_by_target(
        self,
        call: Node<'a>,
        argument: Node<'a>,
        target: &Target<'a>,
        unit: ErrorUnit<'a>,
    ) -> Handled {
        let is_promise = may_be_promise(self.type_at(call));
        if let Some(target) = target
            .function()
            .filter(|target| target.declaration.body().is_some())
        {
            let called = target.declaration;
            let arguments = arguments_of(call);
            let index = arguments.iter().position(|&passed| passed == argument);
            let Some(index) = index.filter(|_| !target.is_bound && !is_indirect(call)) else {
                return Handled::NOTHING;
            };
            if arguments[..=index]
                .iter()
                .any(|each| each.is(K::SpreadElement))
            {
                return Handled::NOTHING;
            }
            let position = if call.is(K::TaggedTemplateExpression) {
                index + 1
            } else {
                index
            };
            let parameters = real_parameters(called);
            let parameter = parameters.get(position).or_else(|| {
                parameters
                    .last()
                    .filter(|last| last.dot_dot_dot_token().is_some())
            });
            let Some(&parameter) = parameter else {
                return if mentions_arguments(called) {
                    Handled::NOTHING
                } else {
                    Handled::EVERYTHING
                };
            };
            let inner = ErrorUnit {
                node: called,
                handled: self.handled_for_callee(call, Some(called), unit),
            };
            return self
                .context_of(called.file)
                .handled_for_parameter(parameter, inner);
        }
        let called = target.declaration();
        let is_later = called
            .and_then(|called| self.builtin_of(called))
            .is_some_and(|builtin| !builtin.later.is_empty());
        let Some(called) = called.filter(|&called| self.is_standard_library(called)) else {
            if is_later {
                return Handled::NOTHING;
            }
            let rejects = is_promise && self.is_rejection_caught(call, unit, false);
            return Handled {
                throws: (!is_promise || rejects) && self.is_error_caught(call, unit),
                rejects,
            };
        };
        let rejects = self.is_rejection_caught(call, unit, false);
        // An error in the function that makes a promise rejects it, but a promise that this function returns is lost.
        if is_promise {
            return Handled {
                throws: rejects,
                rejects: rejects && !call.is(K::NewExpression),
            };
        }
        if is_later {
            return Handled::NOTHING;
        }
        // `list.map(async () => ...)` returns a list of promises, and `list.filter(async () => ...)` loses them.
        let is_list_of_results = matches!(
            &*self.name_of(called),
            "Array.map"
                | "Array.flatMap"
                | "ReadonlyArray.map"
                | "ReadonlyArray.flatMap"
                | "ArrayConstructor.from"
        );
        Handled {
            throws: self.is_error_caught(call, unit),
            rejects: is_list_of_results && self.is_rejection_caught(call, unit, true),
        }
    }

    /// For a function that another one gave: `arrayOf(isText)` runs `isText`, which can
    /// only be seen in the function that `arrayOf` returned.
    pub fn handled_for_kept(self, holders: &[Target<'a>], handled: Handled) -> Handled {
        Handled::both(holders.iter().map(|holder| match holder.function() {
            Some(holder) if !holder.is_bound && holder.declaration.body().is_some() => {
                let node = holder.declaration;
                let context = self.context_of(node.file);
                context.handled_for_outer(ErrorUnit { node, handled })
            }
            _ => Handled::NOTHING,
        }))
    }

    /// For what a function uses from the functions around it.
    fn handled_for_outer(self, unit: ErrorUnit<'a>) -> Handled {
        let mut found = vec![];
        unit.node.visit(&mut |node| {
            if node.kind().is_type_node() {
                return Visit::Skip;
            }
            if node.is(K::ThisKeyword) {
                found.push(Handled::NOTHING);
            }
            let variable = Some(node)
                .filter(|&node| node.is(K::Identifier) && is_read(node))
                .and_then(|node| self.symbol_of(node)?.value_declaration())
                .filter(|&variable| {
                    !is_within(variable, unit.node)
                        && variable
                            .ancestors()
                            .skip(1)
                            .any(|parent| parent.kind().is_function_like())
                        && self.may_be_function(node)
                });
            if let Some(variable) = variable {
                let is_made_there = || {
                    variable.is(K::FunctionDeclaration)
                        || is_class_like(variable)
                        || (variable.is(K::VariableDeclaration)
                            && variable
                                .initializer()
                                .is_some_and(|value| is_function_literal(unwrap(value))))
                };
                if find_ancestor(variable, |node| node.is(K::Parameter)).is_some() {
                    found.push(self.handled_for_use(node, unit));
                } else if !is_made_there() {
                    found.push(Handled::NOTHING);
                }
            }
            Visit::Continue
        });
        Handled::both(found)
    }

    /// For a function that was passed for this parameter: what happens to its errors everywhere it is used.
    fn handled_for_parameter(self, parameter: Node<'a>, unit: ErrorUnit<'a>) -> Handled {
        let state = unit.handled;
        if state == Handled::NOTHING && !may_catch(unit.node) {
            return Handled::NOTHING;
        }
        // It is kept in `this`.
        if is_parameter_property(parameter) || mentions_arguments(unit.node) {
            return Handled::NOTHING;
        }
        let memory = &self.shared.errors;
        if let Some(answer) = memory.answers.known(&(parameter, state)) {
            return answer;
        }
        let known = memory.active.borrow().get(&parameter).copied();
        // Going around does not add an error. With other surroundings, it has to be looked at again.
        if known == Some(state) {
            return Handled::EVERYTHING;
        }
        if known.is_some() || memory.active.borrow().len() >= MAX_DEPTH {
            return Handled::NOTHING;
        }
        memory.active.borrow_mut().insert(parameter, state);
        let _done = OnDrop(|| {
            memory.active.borrow_mut().remove(&parameter);
        });
        let mut names = FxHashSet::default();
        if let Some(name) = parameter.name() {
            add_names(name, &mut names);
        }
        let mut found = vec![];
        unit.node.visit(&mut |node| {
            if node.kind().is_type_node() {
                return Visit::Skip;
            }
            let is_it = node.is(K::Identifier)
                && is_read(node)
                && self
                    .symbol_of(node)
                    .and_then(|symbol| symbol.value_declaration())
                    .is_some_and(|declaration| names.contains(&declaration));
            if is_it {
                found.push(self.handled_for_use(node, unit));
            }
            Visit::Continue
        });
        let result = Handled::both(found);
        if memory.active.borrow().len() == 1 {
            memory.answers.know((parameter, state), result);
        }
        result
    }

    /// For one place where a function is used that has this name, or that is inside of what has it.
    fn handled_for_use(self, name: Node<'a>, unit: ErrorUnit<'a>) -> Handled {
        let mut used = user_of(name);
        while is_property_or_element(used.parent) && used.parent.expression() == used.child {
            let access = used.parent;
            let outer = user_of(access);
            let is_standard = access.is(K::PropertyAccessExpression)
                && self.symbol_of(access).is_some_and(|property| {
                    property
                        .declarations()
                        .iter()
                        .any(|&declaration| self.is_standard_library(declaration))
                });
            if is_standard && !(is_call(outer.parent) && is_indirect(outer.parent)) {
                return if is_call(outer.parent) || self.may_be_function(access) {
                    Handled::NOTHING
                } else {
                    Handled::EVERYTHING
                };
            }
            used = outer;
        }
        let Use { child, parent } = used;
        if is_passed_to(parent, child) {
            return self.handled_for_callback(parent, child, None, unit);
        }
        if is_call(parent) {
            return Handled {
                throws: self.is_error_caught(parent, unit),
                rejects: self.is_rejection_caught(parent, unit, false),
            };
        }
        if is_only_tested(used) || !self.may_be_function(child) {
            Handled::EVERYTHING
        } else {
            Handled::NOTHING
        }
    }

    /// Whether the function that makes a promise can reject it by calling what it gets for that.
    pub fn may_reject(self, call: Node<'a>) -> bool {
        let targets = self.callee_of(call, None).targets;
        let is_promise = matches!(&*targets, [Target::Function(target)]
            if self.is_standard_library(target.declaration)
                && &*self.name_of(target.declaration) == "new PromiseConstructor");
        let Some(&argument) = arguments_of(call).first().filter(|_| is_promise) else {
            return false;
        };
        let executors = self.evaluate(argument, None).targets;
        executors.iter().any(|executor| {
            let Some(executor) = executor
                .function()
                .filter(|executor| !executor.is_bound && executor.declaration.body().is_some())
            else {
                return true;
            };
            let declaration = executor.declaration;
            let parameters = real_parameters(declaration);
            let is_rest = parameters
                .first()
                .is_some_and(|first| first.dot_dot_dot_token().is_some());
            if is_rest || mentions_arguments(declaration) {
                return true;
            }
            let Some(&second) = parameters.get(1) else {
                return false;
            };
            let own = self.context_of(declaration.file);
            second.name().is_none_or(|name| !name.is(K::Identifier))
                || declaration.walk(|_| true).any(|node| {
                    node.is(K::Identifier)
                        && second.name() != Some(node)
                        && own
                            .symbol_of(node)
                            .and_then(|symbol| symbol.value_declaration())
                            == Some(second)
                })
        })
    }
}
