//! Whether what is inside of an argument stays there.

use pure_typescript::{Node, SyntaxKind as K, type_flags};

use crate::builtins::Builtin;
use crate::callees::{Target, list_changed_by};
use crate::context::Context;
use crate::effects::Place;
use crate::ownership::is_deferred;
use crate::syntax::{
    arguments_of, assignment_targets, find_ancestor, is_call, is_indirect, is_string_literal_like,
    unwrap,
};

/// Every name that lists, objects, maps, sets, functions, texts and the like get from the language.
const INHERITED: &[&str] = &[
    "__defineGetter__",
    "__defineSetter__",
    "__lookupGetter__",
    "__lookupSetter__",
    "__proto__",
    "add",
    "anchor",
    "apply",
    "arguments",
    "at",
    "big",
    "bind",
    "blink",
    "bold",
    "call",
    "caller",
    "charAt",
    "charCodeAt",
    "clear",
    "codePointAt",
    "compile",
    "concat",
    "constructor",
    "copyWithin",
    "delete",
    "description",
    "difference",
    "dotAll",
    "endsWith",
    "entries",
    "every",
    "exec",
    "fill",
    "filter",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "fixed",
    "flags",
    "flat",
    "flatMap",
    "fontcolor",
    "fontsize",
    "forEach",
    "get",
    "global",
    "has",
    "hasIndices",
    "hasOwnProperty",
    "ignoreCase",
    "includes",
    "indexOf",
    "intersection",
    "isDisjointFrom",
    "isPrototypeOf",
    "isSubsetOf",
    "isSupersetOf",
    "isWellFormed",
    "italics",
    "join",
    "keys",
    "lastIndexOf",
    "length",
    "link",
    "localeCompare",
    "map",
    "match",
    "matchAll",
    "multiline",
    "name",
    "normalize",
    "padEnd",
    "padStart",
    "pop",
    "propertyIsEnumerable",
    "prototype",
    "push",
    "reduce",
    "reduceRight",
    "repeat",
    "replace",
    "replaceAll",
    "reverse",
    "search",
    "set",
    "shift",
    "size",
    "slice",
    "small",
    "some",
    "sort",
    "source",
    "splice",
    "split",
    "startsWith",
    "sticky",
    "strike",
    "sub",
    "substr",
    "substring",
    "sup",
    "symmetricDifference",
    "test",
    "toExponential",
    "toFixed",
    "toLocaleLowerCase",
    "toLocaleString",
    "toLocaleUpperCase",
    "toLowerCase",
    "toPrecision",
    "toReversed",
    "toSorted",
    "toSpliced",
    "toString",
    "toUpperCase",
    "toWellFormed",
    "trim",
    "trimEnd",
    "trimLeft",
    "trimRight",
    "trimStart",
    "unicode",
    "unicodeSets",
    "union",
    "unshift",
    "valueOf",
    "values",
    "with",
];

fn is_inherited(name: &str) -> bool {
    INHERITED.binary_search(&name).is_ok()
}

/// `["tags", "all"]` for `item.tags.all`, where `item` is a parameter or `this`.
fn names_of_part(object: Node<'_>) -> Option<Vec<&str>> {
    let node = unwrap(object);
    match node.kind() {
        K::Identifier | K::ThisKeyword => Some(vec![]),
        K::PropertyAccessExpression => {
            let mut names = names_of_part(node.expression())?;
            names.push(node.name()?.text());
            Some(names)
        }
        _ => None,
    }
}

impl<'a> Context<'a> {
    /// Whether what is inside the arguments of a function was there when it was
    /// called. Not if the function may put another object in there, as in
    /// `item.tags = shared; item.tags.push("b")`, or replaces an argument.
    fn keeps_all_parts(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.tags.keeps_all_parts;
        known.get(declaration, || !self.may_replace_part(declaration, None))
    }

    /// The same for one part. `this.items` stays the same list if something is added to it, or if `this.name` is replaced.
    pub(super) fn keeps_part(self, declaration: Node<'a>, object: Node<'a>) -> bool {
        self.keeps_all_parts(declaration)
            || names_of_part(object)
                .is_some_and(|names| !self.may_replace_part(declaration, Some(&names)))
    }

    fn may_replace_part(self, declaration: Node<'a>, names: Option<&[&str]>) -> bool {
        declaration.walk(|_| true).any(|node| {
            assignment_targets(node)
                .into_iter()
                .any(|target| self.is_stored(node, unwrap(target), names))
                || (is_call(node) && self.may_store(node, names))
        })
    }

    /// Whether an assignment can put another object in a part of an argument.
    fn is_stored(self, node: Node<'a>, place: Node<'a>, names: Option<&[&str]>) -> bool {
        if place.is(K::Identifier) {
            return self
                .symbol_of(place)
                .and_then(|symbol| symbol.value_declaration())
                .is_some_and(|variable| {
                    find_ancestor(variable, |node| node.is(K::Parameter)).is_some()
                });
        }
        if node.is(K::DeleteExpression) {
            return false;
        }
        let is_other = names.is_some_and(|names| {
            place.is(K::PropertyAccessExpression)
                && place
                    .name()
                    .is_some_and(|name| !names.contains(&name.text()))
        });
        if is_other {
            return false;
        }
        if !node.is(K::BinaryExpression) {
            return !self.is_primitive(place);
        }
        // `sum += item` always puts a text or a number there.
        let may_be_object = matches!(
            node.operator(),
            K::EqualsToken
                | K::BarBarEqualsToken
                | K::AmpersandAmpersandEqualsToken
                | K::QuestionQuestionEqualsToken
        );
        may_be_object && (!self.is_primitive(place) || !self.is_primitive(node.right()))
    }

    fn may_store(self, call: Node<'a>, names: Option<&[&str]>) -> bool {
        // Such as `item.tags.push(tag)`, which leaves everything alone that has a name.
        let is_added_to_list = |builtin: &Builtin| {
            names.is_some()
                && !is_indirect(call)
                && builtin.mutates.iter().all(|place| *place == Place::This)
        };
        let has_object = |is_meant: &dyn Fn(Node<'a>) -> bool| {
            arguments_of(call)
                .into_iter()
                .any(|argument| !self.is_primitive(argument) && is_meant(argument))
        };
        let may_store = |target: &Target<'a>| match target {
            Target::Data => list_changed_by(call).is_some() && has_object(&|_| true),
            Target::Function(target) => {
                let called = target.declaration;
                if called.body().is_some() {
                    let own = self.context_of(called.file);
                    return std::iter::once(called)
                        .chain(called.parameters().iter())
                        .any(|source| own.changes(called, source));
                }
                self.builtin_in(call, called).is_some_and(|builtin| {
                    !builtin.mutates.is_empty()
                        && !is_added_to_list(&builtin)
                        && has_object(&|argument| !builtin.is_callback_at(call, argument))
                })
            }
            _ => false,
        };
        self.callee_of(call, None).targets.iter().any(may_store)
    }

    /// Whether a function can only give what is passed to it, with nothing else put inside of that.
    pub fn gives_back_argument(self, declaration: Node<'a>) -> bool {
        let is_argument = |value: Node<'a>| {
            let node = unwrap(value);
            node.is(K::Identifier)
                && self
                    .symbol_of(node)
                    .and_then(|symbol| symbol.value_declaration())
                    .is_some_and(|parameter| {
                        parameter.is(K::Parameter)
                            && parameter.outer() == declaration
                            && parameter.initializer().is_none()
                    })
        };
        !is_deferred(declaration)
            && self
                .returned_by(declaration)
                .iter()
                .all(|&value| is_argument(value))
            && self.keeps_all_parts(declaration)
    }

    /// Whether a function may use something that every object inherits, other than
    /// to call it: `list.constructor` and `list.push` are not inside of a new list,
    /// and neither is `list[key]`, unless the key is a number.
    pub fn may_use_inherited(self, declaration: Node<'a>) -> bool {
        let is_number = |key: Node<'a>| {
            key.is(K::NumericLiteral)
                || (self.is_primitive(key) && self.type_at(key).has_flags(type_flags::NUMBER_LIKE))
        };
        let is_used = |node: Node<'a>| match node.kind() {
            K::PropertyAccessExpression => {
                let name = node.name().map_or("", |name| name.text());
                let parent = node.outer();
                let is_called = parent.is(K::CallExpression) && parent.expression() == node;
                is_inherited(name)
                    && name != "length"
                    && (matches!(name, "constructor" | "prototype" | "__proto__") || !is_called)
            }
            K::ElementAccessExpression => !is_number(unwrap(node.argument_expression())),
            K::BindingElement => {
                node.outer().is(K::ObjectBindingPattern)
                    && node.dot_dot_dot_token().is_none()
                    && node.property_name().or(node.name()).is_none_or(|name| {
                        if name.is(K::Identifier) || is_string_literal_like(name) {
                            is_inherited(name.text())
                        } else {
                            !name.is(K::NumericLiteral)
                        }
                    })
            }
            _ => false,
        };
        let known = &self.shared.tags.uses_inherited;
        known.get(declaration, || declaration.walk(|_| true).any(is_used))
    }
}
