//! What an object holds when it is created.

use super::{is_deferred};
use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use super::Question;
use crate::callees::{is_accessor, };
use crate::context::Context;
use crate::syntax::{function_around, unwrap};

/// Whether this is `Object.create(null)`.
pub fn is_without_prototype(value: Node) -> bool {
    value.is(K::CallExpression)
        && value.expression().code() == "Object.create"
        && value.arguments().len() == 1
        && value
            .arguments()
            .first()
            .is_some_and(|first| first.is(K::NullKeyword))
}

/// What an object holds, with this name or at all. `None` if that is not clear.
pub fn contents_of<'a>(value: Node<'a>, name: Option<&str>) -> Option<Vec<Node<'a>>> {
    match value.kind() {
        K::ArrayLiteralExpression => {
            let elements = value.elements();
            let has_spread = elements.iter().any(|each| each.is(K::SpreadElement));
            (!has_spread).then(|| elements.iter().collect())
        }
        K::NewExpression => {
            let class = value.expression();
            let is_map =
                class.is(K::Identifier) && matches!(class.text(), "Map" | "WeakMap");
            (is_map && value.arguments().is_empty() && name.is_none()).then(Vec::new)
        }
        K::ObjectLiteralExpression => {
            let mut contents = vec![];
            for property in value.properties().iter() {
                let own = property
                    .name()
                    .filter(|own| !own.is(K::ComputedPropertyName) && !is_accessor(property))?;
                // `delete box.items` can uncover what it inherits.
                let is_prototype = property.is(K::PropertyAssignment)
                    && matches!(own.code(), "__proto__" | "\"__proto__\"" | "'__proto__'")
                    && property
                        .initializer()
                        .is_none_or(|value| !value.is(K::NullKeyword));
                if is_prototype {
                    return None;
                }
                let is_other = matches!(own.kind(), K::Identifier | K::PrivateIdentifier)
                    && name.is_some_and(|name| name != own.text());
                if is_other {
                    continue;
                }
                match property.kind() {
                    K::PropertyAssignment => contents.extend(property.initializer()),
                    K::ShorthandPropertyAssignment => contents.push(own),
                    _ => {}
                }
            }
            Some(contents)
        }
        _ => is_without_prototype(value).then(Vec::new),
    }
}

impl<'a> Context<'a> {
    /// Whether its type rules out that a value is an object.
    pub fn is_primitive(self, value: Node<'a>) -> bool {
        fn may_be_object(r#type: Type) -> bool {
            const OBJECT: u32 = type_flags::ANY
                | type_flags::UNKNOWN
                | type_flags::OBJECT
                | type_flags::TYPE_PARAMETER
                | type_flags::NON_PRIMITIVE
                | type_flags::INSTANTIABLE;
            if r#type.is_union_or_intersection() {
                r#type.types().iter().any(|&part| may_be_object(part))
            } else {
                r#type.has_flags(OBJECT)
            }
        }
        !may_be_object(self.type_at(value))
    }
}

impl<'a> Question<'a, '_> {
    /// The object in `const create = () => ({ names: [], values: {} })`, for `create()`.
    pub fn record_made_by(&self, call: Node<'a>) -> Option<Node<'a>> {
        let callee = self.context.callee_of(call, self.env.as_ref());
        let [target] = &*callee.targets else {
            return None;
        };
        let declaration = target.declaration()?;
        if !callee.captured.is_empty()
            || declaration.body().is_none()
            || is_deferred(declaration)
        {
            return None;
        }
        match self.context.returned_by(declaration)[..] {
            [value] => Some(unwrap(value)).filter(|value| value.is(K::ObjectLiteralExpression)),
            _ => None,
        }
    }

    /// Whether the function that returns this object creates what it holds here too.
    pub fn is_new_in(&self, record: Node<'a>, content: Node<'a>) -> bool {
        function_around(record).is_some_and(|run| {
            let question = Self {
                context: self.context.context_of(record.file),
                run,
                env: None,
                circles: self.circles,
            };
            question
                .owners(content)
                .is_some_and(|sources| sources.is_empty())
        })
    }
}
