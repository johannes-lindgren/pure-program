//! What all calls of a function give it.

use super::is_deferred;
use crate::syntax::call_in_place;
use indexmap::IndexMap;
use pure_typescript::{Node, SyntaxKind as K, modifier_flags};
use rustc_hash::FxBuildHasher;

use crate::callees::Target;
use crate::context::Context;
use crate::syntax::{assignment_targets, function_around, is_function_literal, unwrap};

/// Whether something else is put in this place, also by `[list[0]] = pair` or `delete`.
fn is_replaced(place: Node) -> bool {
    place.ancestors().any(|node| {
        assignment_targets(node)
            .into_iter()
            .any(|target| unwrap(target) == place)
    })
}

impl<'a> Context<'a> {
    /// Whether every call passes a new list of new objects, as in
    /// `createClass(Box, [{ key: "size", get }])`. Nothing else has those objects.
    pub fn gets_new_objects(self, parameter: Node<'a>) -> bool {
        self.gets_new_objects_after(parameter, &[])
    }

    fn gets_new_objects_after(self, parameter: Node<'a>, seen: &[Node<'a>]) -> bool {
        if seen.contains(&parameter) {
            return true;
        }
        let next = [seen, &[parameter]].concat();
        let is_new = |value: Node<'a>| {
            let node = unwrap(value);
            if node.is(K::ArrayLiteralExpression) {
                let mut elements = node.elements().iter();
                return elements.all(|element| unwrap(element).is(K::ObjectLiteralExpression));
            }
            self.is_primitive(node)
                || (node.is(K::Identifier)
                    && self
                        .symbol_of(node)
                        .and_then(|symbol| symbol.value_declaration())
                        .is_some_and(|declaration| {
                            declaration.is(K::Parameter)
                                && self.gets_new_objects_after(declaration, &next)
                        }))
        };
        // Another module could pass something else, and this function could put something else in the list.
        self.is_only_listed(parameter, &[])
            && self
                .arguments_for(parameter, false)
                .is_some_and(|passed| passed.into_iter().flatten().all(is_new))
    }

    /// Whether a function only reads the items of a list, or passes it on to one that does.
    fn is_only_listed(self, parameter: Node<'a>, seen: &[Node<'a>]) -> bool {
        if seen.contains(&parameter) {
            return true;
        }
        let next = [seen, &[parameter]].concat();
        self.references_to(parameter).iter().all(|&reference| {
            if parameter.name() == Some(reference) {
                return true;
            }
            let parent = reference.outer();
            match parent.kind() {
                K::PropertyAccessExpression => {
                    parent.expression() == reference
                        && parent.name().is_some_and(|name| name.text() == "length")
                        && !is_replaced(parent)
                }
                K::ElementAccessExpression => {
                    parent.expression() == reference
                        && self.is_index(parent.argument_expression())
                        && !is_replaced(parent)
                }
                K::IfStatement => true,
                K::BinaryExpression => {
                    parent.operator() == K::AmpersandAmpersandToken && parent.left() == reference
                }
                K::CallExpression => {
                    let arguments = parent.arguments();
                    let has_spread = arguments.iter().any(|each| each.is(K::SpreadElement));
                    let to = arguments
                        .position(reference)
                        .filter(|_| !has_spread)
                        .and_then(|index| {
                            self.direct_callee(parent)
                                .filter(|&called| {
                                    called.body().is_some() && !self.uses_arguments(called)
                                })?
                                .parameters()
                                .get(index)
                        });
                    to.is_some_and(|to| {
                        to.name().is_some_and(|name| name.is(K::Identifier))
                            && to.dot_dot_dot_token().is_none()
                            && self.context_of(to.file).is_only_listed(to, &next)
                    })
                }
                _ => false,
            }
        })
    }

    /// What every call passes for a parameter, if the function is only called and,
    /// unless that matters, exported. It is `None` for a call without the argument.
    pub fn arguments_for(
        self,
        parameter: Node<'a>,
        may_be_exported: bool,
    ) -> Option<Vec<Option<Node<'a>>>> {
        let declaration = parameter.outer();
        if !parameter.name()?.is(K::Identifier)
            || parameter.dot_dot_dot_token().is_some()
            || parameter.initializer().is_some()
            || self.uses_arguments(declaration)
            || self.has_assignments(parameter)
        {
            return None;
        }
        let owner = if declaration.is(K::FunctionDeclaration) {
            declaration
        } else if is_function_literal(declaration) {
            self.variable_with(declaration)?
        } else {
            return None;
        };
        let name = owner.name().filter(|name| name.is(K::Identifier))?;
        let is_exported = owner.combined_modifier_flags() & modifier_flags::EXPORT != 0;
        if (owner.is(K::VariableDeclaration) && !self.keeps_initial_value(owner))
            || self.has_assignments(owner)
            || (!may_be_exported && is_exported)
        {
            return None;
        }
        let index = declaration.parameters().position(parameter)?;
        let mut passed = vec![];
        for &reference in self.references_to(owner).iter() {
            if reference == name {
                continue;
            }
            let parent = reference.outer();
            // Who imports it calls it in another run, which does not own the object.
            if may_be_exported && matches!(parent.kind(), K::ExportSpecifier | K::ExportAssignment)
            {
                continue;
            }
            let is_clear = parent.is(K::CallExpression)
                && parent.expression() == reference
                && !parent
                    .arguments()
                    .iter()
                    .take(index + 1)
                    .any(|each| each.is(K::SpreadElement));
            if !is_clear {
                return None;
            }
            passed.push(parent.arguments().get(index));
        }
        Some(passed)
    }

    /// `f` in `var f = function () { ... }`, also if another function gives it: `var f = (function () { return function () { ... }; })()`.
    fn variable_with(self, literal: Node<'a>) -> Option<Node<'a>> {
        let mut value = literal;
        if literal.outer().is(K::ReturnStatement) {
            let maker = function_around(literal)
                .filter(|&maker| !is_deferred(maker) && self.returned_by(maker).len() == 1)?;
            value = call_in_place(maker)?;
        }
        while value.outer().is(K::ParenthesizedExpression) {
            value = value.outer();
        }
        Some(value.outer()).filter(|variable| variable.is(K::VariableDeclaration))
    }

    /// Whether every call passes a function or class that comes with a prototype of its own.
    pub fn gets_own_functions(self, parameter: Node<'a>) -> bool {
        self.gets_own_after(parameter, &[])
    }

    fn gets_own_after(self, parameter: Node<'a>, seen: &[Node<'a>]) -> bool {
        if seen.contains(&parameter) {
            return false;
        }
        let next = [seen, &[parameter]].concat();
        self.arguments_for(parameter, true).is_some_and(|passed| {
            passed.into_iter().all(|argument| {
                argument.is_some_and(|argument| {
                    self.is_own_function(argument, &|other| self.gets_own_after(other, &next))
                })
            })
        })
    }

    /// Whether this is a function or class that is written in the file. Another object can have the prototype of something shared.
    fn is_own_function(
        self,
        expression: Node<'a>,
        is_own_parameter: &dyn Fn(Node<'a>) -> bool,
    ) -> bool {
        let node = unwrap(expression);
        if matches!(node.kind(), K::FunctionExpression | K::ClassExpression)
            || self.created_in_place(node).is_some()
        {
            return true;
        }
        if !node.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| std::ptr::eq(declaration.file, node.file));
        declaration.is_some_and(|declaration| match declaration.kind() {
            K::Parameter => is_own_parameter(declaration),
            K::FunctionDeclaration | K::ClassDeclaration => self.is_never_replaced(declaration),
            K::VariableDeclaration => declaration
                .initializer()
                .filter(|_| self.keeps_initial_value(declaration))
                .map(unwrap)
                .is_some_and(|value| {
                    !value.is(K::Identifier) && self.is_own_function(value, is_own_parameter)
                }),
            _ => false,
        })
    }

    /// Whether a function can change the prototype of an argument that is not a
    /// function with a prototype of its own, as in `addMethod(Object.create(Array))`.
    pub fn may_change_shared_prototype(
        self,
        argument: Node<'a>,
        called: Context<'a>,
        parameter: Node<'a>,
    ) -> bool {
        // For what this function was passed itself, its callers look at it.
        !self.is_own_function(argument, &|_| true) && called.uses_prototype(parameter)
    }

    /// Whether a function uses the prototype of what it is passed, or passes it on to one that does.
    fn uses_prototype(self, parameter: Node<'a>) -> bool {
        let known = &self.shared.owners.uses_prototype;
        known.get_with_others(parameter, || self.finds_prototype_use(parameter))
    }

    /// Also answers it for the parameters of other functions that this depends on.
    fn finds_prototype_use(self, parameter: Node<'a>) -> (bool, Vec<(Node<'a>, bool)>) {
        let known = &self.shared.owners.uses_prototype;
        let mut reached: IndexMap<Node<'a>, Context<'a>, FxBuildHasher> = IndexMap::default();
        reached.insert(parameter, self);
        let mut answer = false;
        let mut index = 0;
        while let Some((&each, &own)) = reached.get_index(index) {
            index += 1;
            answer = known.known(&each).unwrap_or_else(|| {
                own.references_to(each).iter().any(|&reference| {
                    let parent = reference.outer();
                    if parent.is(K::PropertyAccessExpression) {
                        return parent.expression() == reference
                            && parent.name().is_some_and(|name| name.text() == "prototype");
                    }
                    if parent.is(K::CallExpression) {
                        let targets = own.callee_of(parent, None).targets;
                        let mut called = targets.iter().filter_map(Target::declaration);
                        if called.any(|called| own.is_inherits(called)) {
                            return true;
                        }
                        for to in own.parameters_with(parent, reference) {
                            reached.entry(to).or_insert_with(|| own.context_of(to.file));
                        }
                    }
                    false
                })
            });
            if answer {
                break;
            }
        }
        // If not, none of the functions that this one reaches uses it either.
        let others = reached.into_keys().filter(|_| !answer);
        (answer, others.map(|each| (each, false)).collect())
    }

    /// The parameters that get an argument of a call.
    fn parameters_with(self, call: Node<'a>, argument: Node<'a>) -> Vec<Node<'a>> {
        let Some(index) = call.arguments().position(argument) else {
            return vec![];
        };
        let targets = self.callee_of(call, None).targets;
        targets
            .iter()
            .filter(|target| target.has_body())
            .filter_map(|target| target.declaration()?.parameters().get(index))
            .filter(|parameter| parameter.name().is_some_and(|name| name.is(K::Identifier)))
            .collect()
    }
}
