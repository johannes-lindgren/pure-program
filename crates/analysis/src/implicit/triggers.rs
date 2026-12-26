//! Finds which hidden functions a piece of code could run, by their names. That is
//! for the import of a library: a `toString` that is only defined there does
//! nothing as long as no code turns an object into text.

use std::borrow::Cow;

use pure_typescript::{Node, SyntaxKind as K, Type, node_flags, type_flags};
use rustc_hash::FxHashSet;

use super::hidden::is_accessor;
use crate::builtins::{Builtin, Implicit, objects_at};
use crate::context::Context;
use crate::effects::Place;
use crate::ownership::is_deferred;
use crate::syntax::{
    arguments_of, assignment_targets, is_async, is_empty, is_property_or_element, member_name,
    number_set, unwrap,
};

/// What a hidden function is called, or what could run one. A getter and a setter are
/// `get name` and `set name`, to tell them from a method. Reading a method does not run
/// it, and a call is checked where it is. `*` stands for all names.
pub type HiddenName = Cow<'static, str>;

/// Stands for all hidden functions, where it is not known what runs.
pub const ANY: HiddenName = Cow::Borrowed("*");

const ANY_GETTER: &str = "get *";
const ANY_ACCESSOR: [&str; 2] = [ANY_GETTER, "set *"];
/// Without a `toString` of its own, the tag of an object is read.
const CONVERT: [&str; 4] = ["toString", "valueOf", "@toPrimitive", "get @toStringTag"];
/// Of each step, `value` and `done` are read.
const ITERATE: [&str; 7] = [
    "@iterator",
    "@asyncIterator",
    "next",
    "return",
    "throw",
    "get value",
    "get done",
];
const AWAIT: [&str; 1] = ["then"];

pub fn getter_of(name: &str) -> HiddenName {
    format!("get {name}").into()
}

pub fn setter_of(name: &str) -> HiddenName {
    format!("set {name}").into()
}

/// `name` in `get name` and `set name`, with which of the two it is.
fn accessor_in(name: &str) -> Option<(&str, &str)> {
    let kind = name
        .get(..3)
        .filter(|kind| matches!(*kind, "get" | "set"))?;
    Some((kind, name[3..].strip_prefix(' ')?))
}

/// The names of the hidden functions that something can run.
#[derive(Clone, Debug, Default)]
pub struct Triggers(FxHashSet<HiddenName>);

impl Triggers {
    pub fn add(&mut self, other: &Self) {
        self.0.extend(other.0.iter().cloned());
    }

    fn add_all(&mut self, names: &[&'static str]) {
        self.0.extend(names.iter().map(|&name| name.into()));
    }

    fn add_any(&mut self) {
        self.0.insert(ANY);
    }

    /// Whether it can run a hidden function with this name.
    pub fn can_run(&self, name: &str) -> bool {
        let has = |name: &str| self.0.contains(name);
        // A method of which the name is not known can be `toString`.
        if name == ANY {
            return self.0.iter().any(|name| accessor_in(name).is_none());
        }
        let is_accessor_run = || {
            accessor_in(name).is_some_and(|(kind, property)| {
                // What calls `box.toString()` also reads it.
                has(&format!("{kind} *")) || (kind == "get" && has(property))
            })
        };
        has(&ANY) || has(name) || is_accessor_run()
    }
}

/// Whether a function with this name is only called by code that [`Context::add_triggers_in`]
/// finds. JavaScript itself uses others in places that are easy to miss, such as
/// `constructor` in `list.map(f)`.
pub fn is_followed(hidden: &str) -> bool {
    let name = accessor_in(hidden)
        .map(|(_, name)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or(hidden);
    let is_used_by_language = matches!(
        name,
        "constructor"
            | "prototype"
            | "length"
            | "index"
            | "lastIndex"
            | "flags"
            | "global"
            | "unicode"
            | "source"
            | "exec"
            | "raw"
            | "message"
            | "cause"
            | "name"
            | "stack"
            | "proxy"
            | "revoke"
    ) || name.starts_with(|first: char| first.is_ascii_digit());
    let is_known_symbol = matches!(
        name,
        "@iterator"
            | "@asyncIterator"
            | "@toPrimitive"
            | "@toStringTag"
            | "@hasInstance"
            | "@dispose"
            | "@asyncDispose"
    );
    !is_used_by_language && (!name.starts_with('@') || is_known_symbol)
}

/// How a function of JavaScript itself uses what it gets.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// It reads properties, so a list or an object without getters is fine.
    Read,
    /// It goes through a list.
    Iterate,
    /// It turns it into something else.
    Convert,
}

/// What one of the functions of JavaScript itself uses, by kind, with the names that each kind can run.
fn kinds_in(
    implicit: &Implicit,
) -> impl Iterator<Item = (Kind, &[Place], &'static [&'static str])> {
    const CONVERT_LOCALE: [&str; 5] = [
        "toString",
        "valueOf",
        "@toPrimitive",
        "get @toStringTag",
        "toLocaleString",
    ];
    const TO_JSON: [&str; 4] = ["toJSON", "toString", "valueOf", "@toPrimitive"];
    const SYMBOLS: [&str; 3] = ["@toStringTag", "@dispose", "@asyncDispose"];
    let kinds: [(Kind, &[Place], &'static [&'static str]); 8] = [
        (Kind::Convert, &implicit.convert, &CONVERT_LOCALE),
        (Kind::Read, &implicit.getters, &ANY_ACCESSOR),
        (Kind::Read, &implicit.species, &ANY_ACCESSOR),
        (Kind::Iterate, &implicit.iterate, &ITERATE),
        (Kind::Convert, &implicit.then, &AWAIT),
        (Kind::Convert, &implicit.to_json, &TO_JSON),
        (Kind::Convert, &implicit.symbols, &SYMBOLS),
        (Kind::Convert, &implicit.traps, &["*"]),
    ];
    kinds
        .into_iter()
        .filter(|(_, places, _)| !places.is_empty())
}

/// A promise waits for what it gets, and for what its callbacks return.
fn is_of_promise(builtin: &Builtin) -> bool {
    let name = &builtin.name;
    name.strip_prefix("new ")
        .unwrap_or(name)
        .starts_with("Promise")
}

/// An object without getters that is written in place, such as `{ get: f }` for `Object.defineProperty`.
fn is_flat(expression: Node) -> bool {
    let object = unwrap(expression);
    object.is(K::ObjectLiteralExpression)
        && object.properties().iter().all(|property| {
            let inner = property
                .is(K::PropertyAssignment)
                .then(|| property.initializer())
                .flatten()
                .filter(|value| unwrap(*value).is(K::ObjectLiteralExpression));
            !is_accessor(property) && !property.is(K::SpreadAssignment) && inner.is_none_or(is_flat)
        })
}

/// `({ size } = box)` and `[first] = list`
fn is_pattern(assigned: Node) -> bool {
    matches!(
        unwrap(assigned).kind(),
        K::ObjectLiteralExpression | K::ArrayLiteralExpression
    )
}

impl Triggers {
    fn add_pattern(&mut self, assigned: Node) {
        if is_pattern(assigned) {
            self.add_all(&ANY_ACCESSOR);
            self.add_all(&ITERATE);
        }
    }
}

impl<'a> Context<'a> {
    /// Whether it cannot have hidden functions of its own: a text, or a list of those.
    fn is_without_hidden(self, expression: Node<'a>) -> bool {
        fn is_plain_type(r#type: Type) -> bool {
            const PRIMITIVE: u32 = type_flags::STRING_LIKE
                | type_flags::NUMBER_LIKE
                | type_flags::BOOLEAN_LIKE
                | type_flags::BIG_INT_LIKE
                | type_flags::NULL
                | type_flags::UNDEFINED
                | type_flags::VOID
                | type_flags::ES_SYMBOL_LIKE;
            if r#type.is_union() {
                return r#type.types().iter().all(|&part| is_plain_type(part));
            }
            r#type.has_flags(PRIMITIVE)
                || (is_array_or_tuple(r#type)
                    && r#type.arguments().iter().all(|&part| is_plain_type(part)))
        }
        if self.is_outdated(expression) {
            return false;
        }
        self.is_primitive(expression)
            || self.is_new_bytes(expression)
            || self.gives_primitive(expression, 0)
            || is_plain_type(self.type_at(unwrap(expression)))
    }

    /// `new Uint8Array([1, 2])`, which only holds numbers.
    fn is_new_bytes(self, expression: Node<'a>) -> bool {
        self.is_new_of(expression, |name| {
            let name = name.strip_prefix("Big").unwrap_or(name);
            let rest = ["Int", "Uint", "Float"]
                .iter()
                .find_map(|kind| name.strip_prefix(kind));
            rest.and_then(|rest| rest.strip_suffix("Array"))
                .map(|size| size.strip_suffix("Clamped").unwrap_or(size))
                .is_some_and(|size| {
                    !size.is_empty() && size.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
    }

    /// Whether this is `new` with a class of the language that has such a name.
    pub fn is_new_of(self, expression: Node<'a>, is_meant: impl Fn(&str) -> bool) -> bool {
        let node = unwrap(expression);
        if !node.is(K::NewExpression) {
            return false;
        }
        let class = node.expression();
        class.is(K::Identifier)
            && is_meant(class.text())
            && self.symbol_at(class).is_some_and(|symbol| {
                let declarations = symbol.declarations();
                !declarations.is_empty()
                    && declarations
                        .iter()
                        .all(|&declaration| self.is_standard_library(declaration))
            })
    }

    /// Whether this is a sum, or a call of a function that returns one. `+` gives a text or a number, whatever it gets.
    fn gives_primitive(self, expression: Node<'a>, depth: usize) -> bool {
        let node = unwrap(expression);
        if self.is_primitive(node) {
            return true;
        }
        if node.is(K::BinaryExpression) {
            return node.operator_token().is(K::PlusToken);
        }
        if !node.is(K::CallExpression) || depth >= 3 {
            return false;
        }
        let callee = self
            .direct_callee(node)
            .filter(|&callee| callee.body().is_some() && !is_deferred(callee));
        callee.is_some_and(|callee| {
            let returned = self.returned_by(callee);
            let own = self.context_of(callee.file);
            !returned.is_empty()
                && returned
                    .iter()
                    .all(|&value| own.gives_primitive(value, depth + 1))
        })
    }

    fn is_known_list(self, expression: Node<'a>) -> bool {
        let r#type = self.type_at(unwrap(expression));
        is_array_or_tuple(r#type)
            || r#type.has_flags(type_flags::STRING_LIKE)
            || r#type
                .symbol()
                .is_some_and(|symbol| symbol.name() == "IArguments")
    }

    fn add_conversion(self, values: &[Node<'a>], triggers: &mut Triggers) {
        if !values.iter().all(|&value| self.is_without_hidden(value)) {
            triggers.add_all(&CONVERT);
        }
    }

    /// Adds what a node can run by itself, apart from the functions that it calls.
    pub fn add_triggers_in(self, node: Node<'a>, triggers: &mut Triggers) {
        let kind = node.kind();
        if is_property_or_element(node) {
            self.add_access(node, triggers);
            if kind == K::ElementAccessExpression {
                self.add_conversion(&[node.argument_expression()], triggers);
            }
            return;
        }
        if let Some(set) = number_set(node) {
            return self.add_conversion(&[set], triggers);
        }
        match kind {
            K::ComputedPropertyName => self.add_conversion(&[node.expression()], triggers),
            K::TemplateExpression if !node.outer().is(K::TaggedTemplateExpression) => {
                let parts: Vec<_> = node
                    .template_spans()
                    .iter()
                    .map(|span| span.expression())
                    .collect();
                self.add_conversion(&parts, triggers);
            }
            K::PrefixUnaryExpression | K::PostfixUnaryExpression
                if node.operator() != K::ExclamationToken =>
            {
                self.add_conversion(&[node.operand()], triggers);
            }
            K::BinaryExpression => self.add_operator(node, triggers),
            K::BindingElement => self.add_binding(node, triggers),
            K::SpreadElement if !self.is_known_list(node.expression()) => {
                triggers.add_all(&ITERATE);
            }
            // `for ({ size } of boxes)`
            K::ForInStatement | K::ForOfStatement => {
                let variable = node.initializer();
                if let Some(pattern) =
                    variable.filter(|variable| !variable.is(K::VariableDeclarationList))
                {
                    triggers.add_pattern(pattern);
                }
                if kind == K::ForOfStatement {
                    if !self.is_known_list(node.expression()) {
                        triggers.add_all(&ITERATE);
                    }
                    if node.await_modifier().is_some() {
                        triggers.add_all(&AWAIT);
                    }
                }
            }
            // `{ ...object }` reads each getter.
            K::SpreadAssignment | K::JsxSpreadAttribute
                if !self.is_without_hidden(node.expression()) =>
            {
                triggers.add_all(&[ANY_GETTER]);
            }
            K::AwaitExpression if !self.is_without_hidden(node.expression()) => {
                triggers.add_all(&AWAIT);
            }
            K::YieldExpression => {
                if node.asterisk_token().is_some() {
                    triggers.add_all(&ITERATE);
                }
                triggers.add_all(&AWAIT);
            }
            K::VariableDeclarationList if node.has_flags(node_flags::USING) => {
                triggers.add_all(&["@dispose", "@asyncDispose", "then"]);
            }
            K::ArrayBindingPattern => triggers.add_all(&ITERATE),
            // `class A extends B` reads `B.prototype`, which `is_followed` leaves out.
            _ => {}
        }
    }

    fn add_operator(self, node: Node<'a>, triggers: &mut Triggers) {
        let (left, right) = (node.left(), node.right());
        match node.operator_token().kind() {
            K::InstanceOfKeyword => triggers.add_all(&["@hasInstance"]),
            K::InKeyword => {
                if !left.is(K::PrivateIdentifier) {
                    self.add_conversion(&[left], triggers);
                }
            }
            K::EqualsEqualsToken | K::ExclamationEqualsToken => {
                if !is_empty(left) && !is_empty(right) {
                    self.add_conversion(&[left, right], triggers);
                }
            }
            K::EqualsToken => triggers.add_pattern(left),
            K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsEqualsToken
            | K::AmpersandAmpersandToken
            | K::BarBarToken
            | K::QuestionQuestionToken
            | K::CommaToken
            | K::AmpersandAmpersandEqualsToken
            | K::BarBarEqualsToken
            | K::QuestionQuestionEqualsToken => {}
            _ => self.add_conversion(&[left, right], triggers),
        }
    }

    fn add_binding(self, node: Node<'a>, triggers: &mut Triggers) {
        if node.outer().is(K::ArrayBindingPattern) {
            return triggers.add_all(&ITERATE);
        }
        let name = node
            .property_name()
            .or(node.name())
            .filter(|_| node.dot_dot_dot_token().is_none())
            .and_then(|name| self.hidden_name_of(name));
        triggers.0.insert(getter_of(name.unwrap_or(&ANY)));
    }

    /// A property that is read or set can have a getter or setter.
    fn add_access(self, node: Node<'a>, triggers: &mut Triggers) {
        let is_named = node.is(K::PropertyAccessExpression);
        if is_named
            && node
                .name()
                .is_some_and(|name| name.is(K::PrivateIdentifier))
        {
            return;
        }
        let object = unwrap(node.expression());
        // `Object.prototype.toString`
        let owner = (object.is(K::PropertyAccessExpression) && member_name(object) == "prototype")
            .then(|| unwrap(object.expression()))
            .filter(|owner| owner.is(K::Identifier));
        let is_global = owner
            .and_then(|owner| self.symbol_at(owner))
            .is_some_and(|symbol| {
                symbol
                    .declarations()
                    .iter()
                    .all(|&declaration| self.is_standard_library(declaration))
            });
        if is_global {
            return;
        }
        let name = if is_named {
            Some(member_name(node))
        } else {
            self.accessed_name(node)
                .or_else(|| self.symbol_name_of(node.argument_expression()))
        };
        // `box.toString = f` replaces it. A setter can only have a name of its own.
        let mut access = node;
        while access.outer().kind().is_expression() && unwrap(access.outer()) == node {
            access = access.outer();
        }
        let parent = access.outer();
        let is_replaced = parent.is(K::BinaryExpression)
            && parent.operator_token().is(K::EqualsToken)
            && assignment_targets(parent)
                .into_iter()
                .any(|target| unwrap(target) == node);
        if let Some(name) = name {
            if !is_replaced {
                triggers.0.insert(getter_of(name));
            }
            triggers.0.insert(setter_of(name));
            return;
        }
        let is_index = !is_named
            && self
                .type_at(node.argument_expression())
                .has_flags(type_flags::NUMBER_LIKE);
        if is_index {
            return;
        }
        if is_replaced {
            triggers.0.insert(setter_of(&ANY));
        } else {
            triggers.add_all(&ANY_ACCESSOR);
        }
    }

    /// Adds what one of the functions of JavaScript itself runs in a call.
    pub fn add_triggers_of_builtin(
        self,
        builtin: &Builtin,
        call: Node<'a>,
        triggers: &mut Triggers,
    ) {
        let name = builtin.name.as_str();
        // The getter that it gives can get another name.
        if name.ends_with(".getOwnPropertyDescriptor")
            || name.ends_with(".getOwnPropertyDescriptors")
        {
            return triggers.add_all(&ANY_ACCESSOR);
        }
        let is_plain = |object: Node<'a>| self.is_without_hidden(object);
        // It also reads the getters of what is deeper inside.
        if name == "structuredClone" && !arguments_of(call).into_iter().all(is_plain) {
            return triggers.add_all(&ANY_ACCESSOR);
        }
        let is_definition = matches!(
            name,
            "Object.defineProperty"
                | "Reflect.defineProperty"
                | "ObjectConstructor.defineProperty"
                | "ReflectConstructor.defineProperty"
        );
        if let Some(implicit) = &builtin.implicit {
            for (kind, places, names) in kinds_in(implicit) {
                let objects = objects_at(call, places, builtin.rest);
                let all = |test: &dyn Fn(Node<'a>) -> bool| {
                    objects.iter().all(|object| object.is_some_and(test))
                };
                // What it reads of a description of a property has fixed names.
                if kind == Kind::Read && is_definition && !all(&|object| is_flat(object)) {
                    triggers.add_all(&[
                        "get get",
                        "get set",
                        "get value",
                        "get writable",
                        "get enumerable",
                        "get configurable",
                    ]);
                    continue;
                }
                let is_list = |object: Node<'a>| self.is_known_list(object);
                let is_harmless = match kind {
                    Kind::Read => {
                        all(&|object| is_plain(object) || is_list(object) || is_flat(object))
                    }
                    Kind::Iterate => all(&is_list) || all(&is_plain),
                    Kind::Convert => all(&is_plain),
                };
                if !is_harmless {
                    triggers.add_all(names);
                }
            }
        }
        if is_of_promise(builtin) {
            triggers.add_all(&AWAIT);
        }
    }
}

impl Triggers {
    /// Adds what a function without source runs if it is not known what it gets.
    pub fn add_any_call(&mut self, builtin: Option<&Builtin>) {
        let Some(builtin) = builtin.filter(|builtin| builtin.described.is_none()) else {
            return self.add_any();
        };
        for (_, _, names) in builtin.implicit.iter().flat_map(kinds_in) {
            self.add_all(names);
        }
        if is_of_promise(builtin) {
            self.add_all(&AWAIT);
        }
    }

    /// An async function waits for what it returns.
    pub fn add_function(&mut self, function: Node) {
        if is_async(function) {
            self.add_all(&AWAIT);
        }
    }
}

fn is_array_or_tuple(r#type: Type) -> bool {
    r#type.is_array() || r#type.is_tuple()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_names() {
        let triggers = Triggers(
            ["toString", "get size", "set *"]
                .map(HiddenName::from)
                .into(),
        );
        for name in ["toString", "get toString", "get size", "set size", "*"] {
            assert!(triggers.can_run(name), "{name}");
        }
        for name in ["valueOf", "size", "get valueOf"] {
            assert!(!triggers.can_run(name), "{name}");
        }
        assert!(!Triggers([getter_of("size")].into_iter().collect()).can_run("*"));
        assert!(is_followed("get size") && is_followed("@iterator") && is_followed("get"));
        assert!(!is_followed("get length") && !is_followed("@species") && !is_followed("0"));
    }
}
