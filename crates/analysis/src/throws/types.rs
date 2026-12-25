//! What the types of values say about whether they can become JSON.

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use crate::context::Context;
use crate::syntax::{assignment_targets, unwrap};

/// A bigint, or an object that contains itself, cannot. A type that contains itself allows the latter.
pub fn can_be_json(r#type: Type) -> bool {
    can_be_inside(r#type, &[])
}

fn can_be_inside<'a>(r#type: Type<'a>, around: &[Type<'a>]) -> bool {
    if r#type.is_union_or_intersection() {
        return r#type
            .types()
            .iter()
            .all(|&part| can_be_inside(part, around));
    }
    if r#type.has_flags(
        type_flags::ANY
            | type_flags::UNKNOWN
            | type_flags::BIG_INT_LIKE
            | type_flags::NON_PRIMITIVE
            | type_flags::INSTANTIABLE,
    ) {
        return false;
    }
    if !r#type.has_flags(type_flags::OBJECT) {
        return true;
    }
    if around.contains(&r#type) || around.len() > 20 {
        return false;
    }
    let inside = [around, &[r#type]].concat();
    if r#type.is_array() || r#type.is_tuple() {
        return r#type
            .arguments()
            .iter()
            .all(|&part| can_be_inside(part, &inside));
    }
    if !r#type.call_signatures().is_empty() {
        return true;
    }
    // Nothing of a map or a set gets into JSON, and a date becomes text.
    let is_plain = r#type.symbol().is_some_and(|symbol| {
        matches!(
            symbol.name(),
            "Date" | "Map" | "ReadonlyMap" | "ReadonlySet" | "RegExp" | "Set"
        )
    });
    if is_plain {
        return true;
    }
    let (properties, indexes) = (r#type.properties(), r#type.index_infos());
    // Anything fits the type `{}`.
    if properties.is_empty() && indexes.is_empty() {
        return false;
    }
    properties
        .iter()
        .all(|property| can_be_inside(property.r#type(), &inside))
        && indexes
            .iter()
            .all(|info| can_be_inside(info.value, &inside))
}

impl<'a> Context<'a> {
    /// JavaScript gives no types for parameters. For a function that is only called
    /// by its name, in the same file, the types of what those calls pass count.
    pub(super) fn types_of(self, expression: Node<'a>) -> Vec<Type<'a>> {
        self.types_after(expression, &[])
    }

    fn types_after(self, expression: Node<'a>, seen: &[Node<'a>]) -> Vec<Type<'a>> {
        let r#type = self.type_at(expression);
        let node = unwrap(expression);
        if !r#type.is_any() || !node.is(K::Identifier) {
            return vec![r#type];
        }
        let passed = || {
            let parameter = self
                .symbol_of(node)?
                .value_declaration()
                .filter(|parameter| !seen.contains(parameter))?;
            Some((parameter, self.passed_by_all_calls(parameter)?))
        };
        let Some((parameter, passed)) = passed() else {
            return vec![r#type];
        };
        let next = [seen, &[parameter]].concat();
        passed
            .into_iter()
            .flat_map(|argument| self.types_after(argument, &next))
            .collect()
    }

    /// What all calls pass for a parameter that always holds what it got.
    fn passed_by_all_calls(self, parameter: Node<'a>) -> Option<Vec<Node<'a>>> {
        let is_plain = parameter.is(K::Parameter)
            && parameter.dot_dot_dot_token().is_none()
            && parameter.name()?.is(K::Identifier);
        if !is_plain {
            return None;
        }
        let called = parameter.outer();
        let is_assigned = |reference: Node<'a>| {
            reference
                .ancestors()
                .take_while(|&around| around != called)
                .any(|around| {
                    assignment_targets(around).into_iter().any(|target| {
                        target.pos() <= reference.pos() && reference.end() <= target.end()
                    })
                })
        };
        let references = self.references_to(parameter);
        if references.iter().any(|&reference| is_assigned(reference)) {
            return None;
        }
        let owner = if called.is(K::FunctionDeclaration) {
            called
        } else {
            called.parent().filter(|&variable| {
                variable.is(K::VariableDeclaration) && self.keeps_initial_value(variable)
            })?
        };
        if !called.modifiers().is_empty() {
            return None;
        }
        let index = called.parameters().position(parameter)?;
        let references = self.references_to(owner);
        let uses = references.iter().filter(|name| name.outer() != owner);
        let mut passed = vec![];
        let mut count = 0;
        for &name in uses {
            let call = name.outer();
            let is_clear = call.is(K::CallExpression)
                && call.expression() == name
                && !call
                    .arguments()
                    .iter()
                    .any(|each| each.is(K::SpreadElement));
            if !is_clear {
                return None;
            }
            count += 1;
            passed.extend(call.arguments().get(index));
        }
        (count > 0).then_some(passed)
    }
}
