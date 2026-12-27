//! Whose object the prototype of a function or class is.

use super::{Written, is_deferred};
use pure_typescript::{Node, SyntaxKind as K, Visit};

use super::fields::run_around;
use super::{Owners, Question, created};
use crate::callees::{Target, extended_by};
use crate::context::Context;
use crate::syntax::{
    arguments_of, assignment_targets, is_class_like, is_function_literal, is_string_literal_like,
    is_within, unwrap,
};

/// What `(a, b)` gives, which is how minified code writes several statements.
fn last_of(expression: Node) -> Node {
    let node = unwrap(expression);
    if node.is(K::BinaryExpression) && node.operator() == K::CommaToken {
        last_of(node.right())
    } else {
        node
    }
}

/// Whether a text is only compared with others, or a part of a list.
pub fn is_compared(node: Node) -> bool {
    let parent = node.outer();
    match parent.kind() {
        K::CaseClause | K::ArrayLiteralExpression => true,
        K::BinaryExpression => matches!(
            parent.operator(),
            K::EqualsEqualsToken
                | K::EqualsEqualsEqualsToken
                | K::ExclamationEqualsToken
                | K::ExclamationEqualsEqualsToken
                | K::InKeyword
        ),
        _ => false,
    }
}

/// Whether this is in `Object.defineProperty(Box, "prototype", { writable: false })`, which leaves the prototype as it is.
fn is_locked(text: Node) -> bool {
    let call = text.outer();
    let is_definition =
        call.is(K::CallExpression) && call.expression().code().ends_with(".defineProperty");
    is_definition
        && call.arguments().get(2).is_some_and(|description| {
            description.is(K::ObjectLiteralExpression)
                && description.properties().iter().all(|property| {
                    property.name().is_some_and(|name| {
                        name.is(K::Identifier)
                            && matches!(name.text(), "writable" | "enumerable" | "configurable")
                    })
                })
        })
}

fn is_static_named(member: Node, name: &str) -> bool {
    member
        .modifiers()
        .iter()
        .any(|modifier| modifier.is(K::StaticKeyword))
        && member
            .name()
            .is_none_or(|own| own.is(K::ComputedPropertyName) || own.code() == name)
}

fn has_static(class: Node, name: &str) -> bool {
    class
        .members()
        .iter()
        .any(|member| is_static_named(member, name))
}

/// Whether a class may have a static property that is not assigned to its name, which it can also have from a class that it extends.
pub fn may_have_static(class: Node, name: &str) -> bool {
    if has_static(class, name) {
        return true;
    }
    // Each class has its own prototype, which cannot be replaced.
    name != "prototype"
        && (extended_by(class).is_some()
            || class
                .members()
                .iter()
                .any(|member| member.is(K::ClassStaticBlockDeclaration)))
}

fn is_function_or_class(declaration: Node) -> bool {
    matches!(
        declaration.kind(),
        K::FunctionDeclaration | K::ClassDeclaration
    )
}

fn is_function_or_class_expression(value: Node) -> bool {
    matches!(value.kind(), K::FunctionExpression | K::ClassExpression)
}

fn is_prototype_of(node: Node) -> bool {
    node.is(K::PropertyAccessExpression)
        && node.name().is_some_and(|name| name.text() == "prototype")
}

impl<'a> Question<'a> {
    /// The same for the prototype of a function or class, which is created together
    /// with it. A function can also be the result of a call around it, as in
    /// `const Box = (function () { function Box() {} return Box; })()`.
    pub fn owners_of_prototype(&self, variable: Node<'a>, declaration: Node<'a>) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let mut names = vec![declaration];
        let mut values = vec![];
        let mut index = 0;
        while let Some(&name) = names.get(index) {
            index += 1;
            if !is_within(name, run) {
                return None;
            }
            if name.is(K::VariableDeclaration) {
                let used = if name == declaration {
                    variable
                } else {
                    name.name()?
                };
                let made = context
                    .values_of(used, name)
                    .filter(|made| !made.is_empty())?;
                for value in made.into_iter().map(unwrap) {
                    if is_function_or_class_expression(value) {
                        continue;
                    }
                    let inner = context.created_in_place(value)?;
                    if !names.contains(&inner) {
                        names.push(inner);
                    }
                }
            } else if !is_function_or_class(name)
                || (name.is(K::ClassDeclaration) && has_static(name, "prototype"))
            {
                return None;
            }
            for &reference in context.references_to(name).iter() {
                let writes = match context.written_by(reference) {
                    Written::Nothing => continue,
                    Written::Unknown => {
                        // Under another name, the function can get another prototype, but not one from outside.
                        if context.is_passed_to_unread(reference)
                            || !context.gives_new_prototypes(false)
                        {
                            return None;
                        }
                        continue;
                    }
                    Written::These(writes) => writes,
                };
                for write in writes {
                    if write.name.is_some_and(|name| name != "prototype") {
                        continue;
                    }
                    let value = write.value?;
                    if !context.is_primitive(value) {
                        values.push(value);
                    }
                }
            }
        }
        if values.is_empty() {
            created()
        } else {
            self.all_owners(values)
        }
    }

    /// Whether a call gives a function that is written where it is returned, so that it comes with a prototype of its own.
    pub fn gives_function(&self, call: Node<'a>) -> bool {
        let context = self.context;
        let targets = context.callee_of(call, self.env.as_ref()).targets;
        !targets.is_empty()
            && targets.iter().all(|target| {
                let declaration = target
                    .declaration()
                    .filter(|&each| each.body().is_some() && !is_deferred(each));
                declaration.is_some_and(|declaration| {
                    let returned = context.returned_by(declaration);
                    !returned.is_empty()
                        && returned
                            .iter()
                            .all(|&value| unwrap(value).is(K::FunctionExpression))
                })
            })
            && context.gives_new_prototypes(false)
    }
}

impl<'a> Context<'a> {
    /// The function or class that a call creates and gives back, if the function that is called is written in place.
    pub fn created_in_place(self, value: Node<'a>) -> Option<Node<'a>> {
        if !value.is(K::CallExpression) {
            return None;
        }
        let literal = Some(unwrap(value.expression()))
            .filter(|&literal| is_function_literal(literal) && !is_deferred(literal))?;
        let [returned] = self.returned_by(literal)[..] else {
            return None;
        };
        let returned = Some(last_of(returned)).filter(|returned| returned.is(K::Identifier))?;
        self.symbol_of(returned)?
            .value_declaration()
            .filter(|&declaration| is_within(declaration, literal))
    }

    /// Whether a function is passed to one that cannot be read, but that is known otherwise.
    fn is_passed_to_unread(self, reference: Node<'a>) -> bool {
        let parent = reference.outer();
        matches!(parent.kind(), K::CallExpression | K::NewExpression)
            && arguments_of(parent).contains(&reference)
            && self
                .callee_of(parent, None)
                .targets
                .iter()
                .any(|target| !matches!(target, Target::Parameter(_)) && !target.has_body())
    }

    /// Whether every prototype that the code gives to a function under another name
    /// is a new object, as in `child.prototype = Object.create(parent.prototype)`.
    /// With `by_any_name`, also those that it gives to a function under its own name.
    pub fn gives_new_prototypes(self, by_any_name: bool) -> bool {
        let known = &self.data().owners.new_prototypes;
        // If this depends on itself, assume the worst.
        let find = || {
            let mut is_new = true;
            for file in self.program.code_files() {
                file.root().visit(&mut |node| {
                    is_new = is_new && !self.gives_other_prototype(node, by_any_name);
                    if is_new { Visit::Continue } else { Visit::Skip }
                });
            }
            is_new
        };
        known.get_or(by_any_name, || false, find)
    }

    /// Whether a text is passed to a function that only compares it: `hasName(node, "prototype")`.
    fn is_only_compared_by_callee(self, text: Node<'a>) -> bool {
        let call = text.outer();
        if !call.is(K::CallExpression) || !unwrap(call.expression()).is(K::Identifier) {
            return false;
        }
        let arguments = call.arguments();
        let index = arguments.position(text).filter(|&index| {
            !arguments
                .iter()
                .take(index)
                .any(|each| each.is(K::SpreadElement))
        });
        let function = self
            .symbol_of(unwrap(call.expression()))
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&function| {
                function.is(K::FunctionDeclaration)
                    && function.body().is_some()
                    && !self.has_assignments(function)
                    && !self.uses_arguments(function)
            });
        let parameter = index
            .zip(function)
            .and_then(|(index, function)| function.parameters().get(index))
            .filter(|parameter| {
                parameter.dot_dot_dot_token().is_none()
                    && parameter.name().is_some_and(|name| name.is(K::Identifier))
            });
        parameter.is_some_and(|parameter| {
            self.references_to(parameter).iter().all(|&reference| {
                Some(reference) == parameter.name()
                    || (is_compared(reference) && !reference.outer().is(K::ArrayLiteralExpression))
            })
        })
    }

    fn gives_other_prototype(self, node: Node<'a>, by_any_name: bool) -> bool {
        // `{ prototype: ... }`, or `"prototype"` as the name of what is set.
        let is_named = node.kind().is_object_literal_element_like()
            && node.name().is_some_and(|name| {
                matches!(name.code(), "prototype" | "\"prototype\"" | "'prototype'")
            });
        if is_named
            || (is_string_literal_like(node)
                && node.text() == "prototype"
                && !is_compared(node)
                && !is_locked(node)
                && !self.is_only_compared_by_callee(node))
        {
            return true;
        }
        let is_function_name = |node: Node<'a>| {
            node.is(K::Identifier)
                && self
                    .symbol_of(node)
                    .and_then(|symbol| symbol.value_declaration())
                    .is_some_and(is_function_or_class)
        };
        assignment_targets(node)
            .into_iter()
            .map(unwrap)
            .filter(|&target| is_prototype_of(target))
            .any(|target| {
                if !by_any_name && is_function_name(unwrap(target.expression())) {
                    return false;
                }
                if !node.is(K::BinaryExpression) || unwrap(node.left()) != target {
                    return !node.is(K::DeleteExpression);
                }
                let value = node.right();
                if !by_any_name && self.is_first_prototype(value) {
                    return false;
                }
                !self.is_created_by(run_around(node), value) && !self.is_primitive(value)
            })
    }

    /// Whether this is `Box.prototype`, or a variable for it, and `Box` still has the prototype that it was created with.
    fn is_first_prototype(self, expression: Node<'a>) -> bool {
        let value_of = |node: Node<'a>| -> Option<Node<'a>> {
            if !node.is(K::Identifier) {
                return None;
            }
            let variable = self
                .symbol_of(node)?
                .value_declaration()
                .filter(|variable| variable.is(K::VariableDeclaration))?;
            let name = variable.name().filter(|name| name.is(K::Identifier))?;
            match self.values_of(name, variable)?[..] {
                [value] => Some(unwrap(value)),
                _ => None,
            }
        };
        let node = unwrap(expression);
        let prototype = if node.is(K::Identifier) {
            value_of(node)
        } else {
            Some(node)
        };
        let owner = prototype
            .filter(|&prototype| is_prototype_of(prototype))
            .map(|prototype| unwrap(prototype.expression()))
            .filter(|owner| owner.is(K::Identifier));
        let Some(owner) = owner else {
            return false;
        };
        // What can set another one: all names that the function has are followed.
        let mut names: Vec<Node<'a>> = vec![];
        let mut next = self
            .symbol_of(owner)
            .and_then(|symbol| symbol.value_declaration());
        while let Some(declaration) = next {
            names.push(declaration);
            if is_function_or_class(declaration) {
                break;
            }
            let value = Some(declaration)
                .filter(|declaration| declaration.is(K::VariableDeclaration))
                .and_then(|declaration| value_of(declaration.name()?));
            if value.is_some_and(is_function_or_class_expression) {
                break;
            }
            next = value.and_then(|value| self.created_in_place(value));
            if next.is_none_or(|next| names.contains(&next)) {
                return false;
            }
        }
        let keeps_prototype = |reference: &Node<'a>| match self.written_by(*reference) {
            Written::Nothing => true,
            Written::Unknown => !self.is_passed_to_unread(*reference),
            Written::These(writes) => writes
                .iter()
                .all(|write| write.name.is_some_and(|name| name != "prototype")),
        };
        !names.is_empty()
            && names.into_iter().all(|name| {
                !name.file.is_declaration_file()
                    && !(is_class_like(name) && has_static(name, "prototype"))
                    && self.references_to(name).iter().all(keeps_prototype)
            })
    }
}
