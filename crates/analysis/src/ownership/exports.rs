//! What a CommonJS module has in its exports: `module.exports.sync` after `module.exports = find`.

use pure_typescript::{Node, SyntaxKind as K};

use super::written::{Write, Written, uses_this};
use super::{Owners, Question};
use crate::callees::{is_marking_exports, is_name_of_property};
use crate::context::Context;
use crate::inherited::is_inherited;
use crate::syntax::{is_function_literal, is_property_or_element, outermost, unwrap};

/// Whether this is `value` in `module.exports = value`, or in `exports = module.exports = value`.
fn assigned_to(place: Node) -> Option<Node> {
    let assignment = place.outer();
    let is_assigned = assignment.is(K::BinaryExpression)
        && assignment.operator() == K::EqualsToken
        && assignment.left() == place;
    is_assigned.then(|| last_assigned(assignment.right()))
}

fn last_assigned(value: Node) -> Node {
    let mut value = unwrap(value);
    while value.is(K::BinaryExpression) && value.operator() == K::EqualsToken {
        value = unwrap(value.right());
    }
    value
}

impl<'a> Question<'a> {
    /// Whether everything that the module puts under a name of its exports is its own.
    pub(super) fn owners_in_exports(&self, exports: Node<'a>, name: &'a str) -> Owners<'a> {
        let values = self.context.values_in_exports(exports, name)?;
        self.all_owners(values)
    }
}

impl<'a> Context<'a> {
    /// All values that a module puts under a name of its exports. `None` if other code
    /// can put something there, or if that is not clear.
    pub fn values_in_exports(self, exports: Node<'a>, name: &'a str) -> Option<Vec<Node<'a>>> {
        // Without a value of its own, this would be what every object has.
        if is_inherited(name) {
            return None;
        }
        // `exports` stays the first object when something else is assigned to `module.exports`.
        let is_first = exports.is(K::Identifier);
        let names = self.identifiers_in(exports.file);
        let named = |name: &str| names.get(name).cloned().unwrap_or_default();
        let mut writes: Vec<Write<'a>> = vec![];
        let mut called = vec![];
        for (is_module, node) in
            [("exports", false), ("module", true)]
                .into_iter()
                .flat_map(|(name, is_module)| {
                    named(name).into_iter().map(move |node| (is_module, node))
                })
        {
            if is_name_of_property(node) || !self.is_of_module(node) {
                continue;
            }
            let mut place = outermost(node);
            if is_module {
                let access = place.outer();
                if access.is(K::TypeOfExpression) {
                    continue;
                }
                if !is_property_or_element(access) || access.expression() != place {
                    return None;
                }
                match self.accessed_name(access)? {
                    "exports" => place = outermost(access),
                    _ => continue,
                }
            }
            if let Some(value) = assigned_to(place) {
                // `module.exports = exports = {}`
                if !is_first || !is_module {
                    writes.extend(self.values_in_object(value)?);
                }
                continue;
            }
            if is_marking_exports(place) {
                continue;
            }
            match self.written_by(unwrap(place)) {
                Written::Nothing => {}
                Written::Unknown => called.push(self.name_called(place)?),
                Written::These(more) => writes.extend(more),
            }
        }
        let values_of = |name: &'a str| {
            let is_it = |write: &&Write<'a>| write.name.is_none_or(|own| own == name);
            let values = writes.iter().filter(is_it).map(|write| write.value);
            let values: Option<Vec<_>> = values.map(|value| value.map(last_assigned)).collect();
            // Before the first value, TypeScript sets all exports to `void 0`.
            values.map(|mut values| {
                values.retain(|value| !value.is(K::VoidExpression));
                values
            })
        };
        // `exports.lookup(name)` gets the exports as `this`.
        for name in called {
            let functions = values_of(name)?;
            if functions.is_empty() || !functions.into_iter().all(|each| self.ignores_this(each)) {
                return None;
            }
        }
        values_of(name)
    }

    /// `lookup` in `exports.lookup(name)`.
    fn name_called(self, object: Node<'a>) -> Option<&'a str> {
        let access = object.outer();
        let is_called = is_property_or_element(access)
            && access.expression() == object
            && outermost(access).outer().is(K::CallExpression)
            && outermost(access).outer().expression() == outermost(access);
        self.accessed_name(access).filter(|_| is_called)
    }

    /// Whether this is a function in the same file without `this`.
    fn ignores_this(self, function: Node<'a>) -> bool {
        if is_function_literal(function) {
            return !uses_this(function);
        }
        let declaration = Some(function)
            .filter(|function| function.is(K::Identifier))
            .and_then(|name| self.symbol_of(name)?.value_declaration());
        declaration.is_some_and(|declaration| {
            declaration.is(K::FunctionDeclaration)
                && declaration.body().is_some()
                && !uses_this(declaration)
                && !self.has_assignments(declaration)
        })
    }

    /// What an object that a module exports has from the start.
    fn values_in_object(self, value: Node<'a>) -> Option<Vec<Write<'a>>> {
        if self.is_exports(value) {
            return Some(vec![]);
        }
        if is_function_literal(value) {
            // By its name, a function can change itself.
            return value.name().is_none().then(Vec::new);
        }
        if !value.is(K::ObjectLiteralExpression) {
            return None;
        }
        // A method can change the object with `this`.
        let properties = value.properties().iter();
        let written = properties.map(|property| {
            let is_plain = property.is(K::PropertyAssignment) && !uses_this(property);
            let name = property.name().filter(|_| is_plain)?;
            Some(Write {
                name: Some(
                    self.name_written(name)
                        .filter(|&name| name != "__proto__")?,
                ),
                ..Write::of(property.initializer()?)
            })
        });
        written.collect()
    }
}
