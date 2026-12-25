//! Objects that JavaScript builds in place: compiled namespaces and enums, and
//! what a CommonJS module exports.

use crate::ownership::is_deferred;
use crate::syntax::call_in_place;
use std::rc::Rc;

use pure_typescript::{Memory, Node, SyntaxKind as K, Visit};

use super::writes::ByName;
use super::{Value, is_assigned_to};
use crate::context::Context;
use crate::syntax::{
    add_to, assignment_targets, function_around, is_function_literal, is_indirect, is_javascript,
    is_string_literal_like, is_within, unwrap,
};

type Members<'a> = ByName<'a, Node<'a>>;

#[derive(Default)]
pub struct NamespaceMemory<'a> {
    members: Memory<Node<'a>, Option<Rc<Members<'a>>>>,
    only_exports: Memory<Node<'a>, Option<Node<'a>>>,
}

fn uses_this(node: Node) -> bool {
    let mut is_used = false;
    node.visit(&mut |node| {
        is_used |= node.is(K::ThisKeyword);
        if is_used {
            Visit::Skip
        } else {
            Visit::Continue
        }
    });
    is_used
}

fn is_empty_object(node: Node) -> bool {
    let node = unwrap(node);
    node.is(K::ObjectLiteralExpression) && node.properties().is_empty()
}

/// Whether this is `node = ...`.
fn is_plain_assignment(parent: Node, node: Node) -> bool {
    parent.is(K::BinaryExpression) && parent.left() == node && parent.operator() == K::EqualsToken
}

/// The function in `(function (util) { ... })(util || (util = {}))`, for a use of the variable after it.
fn body_for<'a>(context: Context<'a>, reference: Node<'a>) -> Option<Node<'a>> {
    let mut node = reference;
    loop {
        let parent = node.parent()?;
        let is_part = parent.is(K::ParenthesizedExpression)
            || (parent.is(K::BinaryExpression) && parent.operator() == K::BarBarToken)
            || (is_plain_assignment(parent, node) && is_empty_object(parent.right()));
        if !is_part {
            break;
        }
        node = parent;
    }
    let call = node.parent()?;
    if !call.is(K::CallExpression)
        || call
            .arguments()
            .iter()
            .any(|each| each.is(K::SpreadElement))
    {
        return None;
    }
    let body = unwrap(call.expression());
    if !is_function_literal(body)
        || call_in_place(body) != Some(call)
        || context.uses_arguments(body)
        || uses_this(body)
    {
        return None;
    }
    let parameter = body.parameters().get(call.arguments().position(node)?)?;
    let is_plain = parameter.dot_dot_dot_token().is_none()
        && parameter.initializer().is_none()
        && parameter.name()?.is(K::Identifier);
    is_plain.then_some(parameter)
}

/// Whether a use of a variable leaves the property with this name of its object as it is, and gives the object to nothing but a caller.
fn is_kept_as_is<'a>(context: Context<'a>, reference: Node<'a>, name: &str) -> bool {
    let parent = reference.outer();
    match parent.kind() {
        K::VariableDeclaration => parent.name() == Some(reference),
        K::ReturnStatement | K::ExportAssignment | K::ExportSpecifier => true,
        K::PropertyAccessExpression if parent.expression() == reference => {
            parent.name().is_none_or(|own| own.text() != name) || !is_assigned_to(parent)
        }
        // `types.PropTypes = types`, and `module.exports = types`.
        K::BinaryExpression
            if parent.operator() == K::EqualsToken && parent.right() == reference =>
        {
            let target = unwrap(parent.left());
            target.is(K::PropertyAccessExpression)
                && (context.is_module_exports(target)
                    || (target.expression().is(K::Identifier)
                        && target.expression().text() == reference.text()))
        }
        _ => false,
    }
}

impl<'a> Context<'a> {
    fn declaration_named(self, node: Node<'a>) -> Option<Node<'a>> {
        if node.is(K::Identifier) {
            self.symbol_of(node)?.value_declaration()
        } else {
            None
        }
    }

    /// What a namespace of TypeScript has under this name. That is compiled to
    /// `var util; (function (util) { util.parse = ... })(util || (util = {}));`
    pub fn member_of_namespace(self, object: Node<'a>, name: &str) -> Option<Value<'a>> {
        let node = unwrap(object);
        if !is_javascript(node.file) {
            return None;
        }
        let found = self.declaration_named(node)?;
        let own = self.context_of(found.file);
        let variable = if found.is(K::Parameter) {
            own.namespace_of(found)?
        } else {
            found
        };
        if !variable.is(K::VariableDeclaration) {
            return None;
        }
        let known = &self.shared.callees.namespaces.members;
        let members = known.get(variable, || own.namespace_members(variable).map(Rc::new))?;
        match members.get(name)?[..] {
            [value] => Some(own.evaluate(value, None)),
            _ => None,
        }
    }

    /// The variable that a parameter stands for in such a function.
    fn namespace_of(self, parameter: Node<'a>) -> Option<Node<'a>> {
        let function = parameter.outer();
        let index = function.parameters().position(parameter)?;
        let node = unwrap(call_in_place(function)?.arguments().get(index)?);
        let is_choice = node.is(K::BinaryExpression) && node.operator() == K::BarBarToken;
        self.declaration_named(if is_choice { unwrap(node.left()) } else { node })
    }

    /// Whether a variable gets what is passed, as in `var Level = ((Level) => { ...; return Level; })(Level || {})`.
    fn gives_argument(self, value: Node<'a>, variable: Node<'a>) -> bool {
        let call = unwrap(value);
        if !call.is(K::CallExpression) || call.arguments().len() != 1 {
            return false;
        }
        let body = unwrap(call.expression());
        let Some(argument) = call.arguments().first().map(unwrap) else {
            return false;
        };
        if !is_function_literal(body)
            || call_in_place(body) != Some(call)
            || body.parameters().len() != 1
            || is_deferred(body)
        {
            return false;
        }
        let is_choice = argument.is(K::BinaryExpression)
            && argument.operator() == K::BarBarToken
            && is_empty_object(argument.right());
        let is_it = |node: Node<'a>, declaration: Option<Node<'a>>| {
            let found = self.declaration_named(unwrap(node));
            found.is_some() && found == declaration
        };
        is_choice
            && is_it(argument.left(), Some(variable))
            && matches!(self.returned_by(body)[..], [returned]
                if is_it(returned, body.parameters().first()))
    }

    /// Whether a value is no function that can change its object with `this`.
    fn is_without_this(self, value: Node<'a>) -> bool {
        let node = unwrap(value);
        if let Some(branches) = self.branches_of(node) {
            return branches
                .into_iter()
                .all(|branch| self.is_without_this(branch));
        }
        if is_function_literal(node)
            || node.kind().is_literal_expression()
            || self.is_primitive(node)
        {
            return !uses_this(node);
        }
        self.declaration_named(node).is_some_and(|declaration| {
            declaration.is(K::FunctionDeclaration)
                && !uses_this(declaration)
                && !self.is_changed(declaration)
        })
    }

    /// Whether this only reads or sets a property with a fixed name.
    fn add_property(self, reference: Node<'a>, found: &mut Members<'a>) -> bool {
        let access = reference.outer();
        if !access.is(K::PropertyAccessExpression) || access.expression() != reference {
            return false;
        }
        let parent = access.outer();
        if !is_plain_assignment(parent, access) {
            return !is_assigned_to(access);
        }
        let Some(name) = access
            .name()
            .filter(|_| self.is_without_this(parent.right()))
        else {
            return false;
        };
        add_to(found, name.text(), parent.right());
        true
    }

    /// The same for `Level[Level["Low"] = 0] = "Low"`, which is how an enum is compiled.
    fn add_enum_member(self, reference: Node<'a>, found: &mut Members<'a>) -> bool {
        let access = reference.outer();
        if !access.is(K::ElementAccessExpression) || access.expression() != reference {
            return false;
        }
        let parent = access.outer();
        if !is_plain_assignment(parent, access) || !parent.right().kind().is_literal_expression() {
            return false;
        }
        let key = unwrap(access.argument_expression());
        if is_string_literal_like(key) {
            add_to(found, key.text(), parent.right());
            return true;
        }
        // A number is not the name of anything that is asked for here.
        key.is(K::BinaryExpression)
            && key.right().is(K::NumericLiteral)
            && key.operator() == K::EqualsToken
    }

    /// Everything that is put in a namespace, or `None` if something else is done with its object.
    fn namespace_members(self, variable: Node<'a>) -> Option<Members<'a>> {
        let initializer = variable.initializer();
        let is_clear = variable.name()?.is(K::Identifier)
            && initializer
                .is_none_or(|value| is_empty_object(value) || self.gives_argument(value, variable));
        if !is_clear {
            return None;
        }
        let mut found = Members::default();
        for &reference in self.references_to(variable).iter() {
            let parent = reference.outer();
            if parent == variable
                || parent.is(K::ExportSpecifier)
                || self.add_property(reference, &mut found)
            {
                continue;
            }
            let parameter = body_for(self, reference)?;
            for &inner in self.references_to(parameter).iter() {
                let is_plain = inner.outer() == parameter
                    || inner.outer().is(K::ReturnStatement)
                    || self.add_property(inner, &mut found)
                    || self.add_enum_member(inner, &mut found);
                if !is_plain {
                    return None;
                }
            }
            let function = parameter.outer();
            let is_other = !self.returned_by(function).is_empty()
                && initializer.is_some_and(|value| Some(unwrap(value)) != call_in_place(function));
            if is_other {
                return None;
            }
        }
        // `util || (util = {})` has two uses of the variable.
        for values in found.values_mut() {
            let mut seen = rustc_hash::FxHashSet::default();
            values.retain(|&value| seen.insert(value));
        }
        Some(found)
    }

    pub fn object_from(
        self,
        expression: Node<'a>,
        name: &str,
        seen: &[Node<'a>],
    ) -> Option<(Context<'a>, Node<'a>)> {
        let node = unwrap(expression);
        if seen.contains(&node) || seen.len() > 10 {
            return None;
        }
        let seen = [seen, &[node]].concat();
        let from = |part: Node<'a>| self.context_of(part.file).object_from(part, name, &seen);

        match node.kind() {
            K::ObjectLiteralExpression => {
                return self.is_made_by_function(node).then_some((self, node));
            }
            K::CallExpression => {
                let callee = node.expression();
                let is_require = callee.is(K::Identifier) && callee.text() == "require";
                if is_require && let Some(file) = self.required_module(node) {
                    return from(self.only_export(file)?);
                }
                if !node.arguments().is_empty() || is_indirect(node) {
                    return None;
                }
                let callee = self.direct_callee(node)?;
                let is_plain = callee.body().is_some()
                    && callee.parameters().is_empty()
                    && !is_deferred(callee)
                    && !callee.is(K::Constructor)
                    && !self.uses_arguments(callee);
                return match self.returned_by(callee)[..] {
                    [returned] if is_plain => from(returned),
                    _ => None,
                };
            }
            K::PropertyAccessExpression => {
                return self.object_from(self.only_assigned(node)?, name, &seen);
            }
            K::Identifier => {}
            _ => return None,
        }
        if let Some(required) = self.required_module(node) {
            return from(self.only_export(required)?);
        }
        let symbol = self.symbol_of(node)?;
        if let [exported] = *symbol.declarations() {
            // `import types from "./types"`
            if exported.is(K::ExportAssignment) {
                return from(exported.expression());
            }
            // The same for a CommonJS module, of which TypeScript finds `module.exports = types`.
            if exported.is(K::BinaryExpression) && self.is_module_exports(unwrap(exported.left())) {
                return from(self.only_export(exported.file.root())?);
            }
        }
        let declaration = symbol.value_declaration()?;
        // `export default mod.exports`
        if declaration.is(K::PropertyAccessExpression) {
            return from(declaration);
        }
        if !declaration.is(K::VariableDeclaration) || !self.keeps_initial_value(declaration) {
            return None;
        }
        let initializer = declaration.initializer()?;
        let own = self.context_of(declaration.file);
        // Changing what another module made is a side effect.
        own.references_to(declaration)
            .iter()
            .all(|&reference| is_kept_as_is(self, reference, name))
            .then(|| from(initializer))?
    }

    /// Whether an object is written in a function, and that function and its own functions do not use `this`.
    fn is_made_by_function(self, object: Node<'a>) -> bool {
        let Some(outer) = function_around(object) else {
            return false;
        };
        if function_around(outer).is_some() || uses_this(outer) {
            return false;
        }
        object.properties().iter().all(|property| {
            let Some(key) = property
                .name()
                .filter(|key| !key.is(K::ComputedPropertyName))
            else {
                return false;
            };
            let value = match property.kind() {
                K::MethodDeclaration => return true,
                K::PropertyAssignment => property.initializer().map(unwrap),
                K::ShorthandPropertyAssignment => Some(key),
                _ => None,
            };
            let Some(value) = value else {
                return false;
            };
            if is_function_literal(value) || value.kind().is_literal_expression() {
                return true;
            }
            let declaration = if property.is(K::ShorthandPropertyAssignment) {
                self.program
                    .shorthand_value_symbol(property)
                    .and_then(|symbol| symbol.value_declaration())
            } else {
                self.declaration_named(value)
            };
            declaration.is_some_and(|declaration| {
                is_within(declaration, outer)
                    || (declaration.is(K::FunctionDeclaration)
                        && std::ptr::eq(declaration.file, object.file)
                        && !uses_this(declaration))
            })
        })
    }

    /// The value of `module.exports`, if that is set once.
    pub fn only_export(self, file: Node<'a>) -> Option<Node<'a>> {
        self.shared.callees.namespaces.only_exports.get(file, || {
            let mut values = vec![];
            file.visit(&mut |node| {
                for target in assignment_targets(node) {
                    let target = unwrap(target);
                    if self.is_exports(target) {
                        let is_plain =
                            node.is(K::BinaryExpression) && unwrap(node.left()) == target;
                        values.push(is_plain.then(|| node.right()));
                    }
                }
                Visit::Continue
            });
            match values[..] {
                [value] => value,
                _ => None,
            }
        })
    }

    /// The value of `mod.exports` in what bundlers write: `var mod = { exports: {} }; mod.exports = create();`
    fn only_assigned(self, node: Node<'a>) -> Option<Node<'a>> {
        let declaration =
            self.declaration_named(unwrap(node.expression()))
                .filter(|&declaration| {
                    declaration.is(K::VariableDeclaration) && self.keeps_initial_value(declaration)
                })?;
        let initial = unwrap(declaration.initializer()?);
        let is_empty = initial.is(K::ObjectLiteralExpression)
            && initial.properties().iter().all(|property| {
                property.is(K::PropertyAssignment)
                    && property.initializer().is_some_and(is_empty_object)
            });
        if !is_empty {
            return None;
        }
        let name = node.name()?.text();
        let mut values = vec![];
        for &reference in self.references_to(declaration).iter() {
            let access = reference.outer();
            if access == declaration {
                continue;
            }
            let is_it = access.is(K::PropertyAccessExpression)
                && access.expression() == reference
                && access.name()?.text() == name;
            if !is_it {
                return None;
            }
            let user = access.outer();
            if is_plain_assignment(user, access) {
                values.push(user.right());
            } else if is_assigned_to(access)
                || !matches!(
                    user.kind(),
                    K::ExportAssignment | K::PropertyAccessExpression | K::VariableDeclaration
                )
            {
                return None;
            }
        }
        match values[..] {
            [value] => Some(value),
            _ => None,
        }
    }

    /// The object that an expression always refers to, if nothing in its file changes it.
    pub fn object_literal_of(self, expression: Node<'a>) -> Option<Node<'a>> {
        let node = unwrap(expression);
        if node.is(K::ObjectLiteralExpression) {
            return Some(node);
        }
        let is_access = node.is(K::PropertyAccessExpression);
        if !is_access && !node.is(K::Identifier) {
            return None;
        }
        let variable = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| declaration.is(K::VariableDeclaration));
        let Some(variable) = variable else {
            if !is_access {
                return None;
            }
            // Not `api.box` with `import * as api`, which is a variable of that module.
            let object = self.object_literal_of(node.expression())?;
            let property = self.property_of(object, node.name()?.text())?;
            return self.object_literal_of(property);
        };
        if self.is_changed(variable) {
            return None;
        }
        // A variable cannot be needed for its own value, except in code that is being edited.
        let value = self
            .initial_value(variable)
            .filter(|&value| !is_within(node, value))?;
        self.object_literal_of(value)
    }
}
