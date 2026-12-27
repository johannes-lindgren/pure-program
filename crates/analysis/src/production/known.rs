//! What is known about conditions in the code of a package, from the code alone.

use pure_typescript::{File, Node, SyntaxKind as K, node_flags};
use rustc_hash::FxHashMap;

use super::standard;
use crate::syntax::{
    assignment_targets, find_ancestor, identifier_name, is_called_in_place, is_const, is_first,
    is_iteration_statement, is_property_or_element, is_string_literal_like, member_name, unwrap,
};

/// What a condition is in production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Undefined,
    Boolean(bool),
    Text(String),
    /// An object or function. Which one it is is not known.
    Object,
}

impl Value {
    pub fn is_true(&self) -> bool {
        match self {
            Self::Undefined => false,
            Self::Boolean(value) => *value,
            Self::Text(text) => !text.is_empty(),
            Self::Object => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub value: Value,
    /// Whether it has nothing else in it, so that it can be left out as a whole.
    pub is_only: bool,
}

fn only(value: Value) -> Known {
    Known {
        value,
        is_only: true,
    }
}

fn text(value: &str) -> Known {
    only(Value::Text(value.to_owned()))
}

type ByName<'a> = FxHashMap<&'a str, Vec<Node<'a>>>;

pub struct Facts<'a> {
    /// Everything that gives a name a meaning.
    declarations: ByName<'a>,
    /// Everything that is assigned to, by its name or that of the property.
    assigned: ByName<'a>,
    is_production: bool,
    is_common_js: bool,
}

pub fn is_logical(node: Node) -> bool {
    matches!(
        node.operator_token().kind(),
        K::AmpersandAmpersandToken | K::BarBarToken
    )
}

/// The `name` in `object.name` and `object["name"]`.
pub fn name_of_property(node: Node<'_>) -> Option<&str> {
    match node.kind() {
        K::PropertyAccessExpression => Some(member_name(node)),
        K::ElementAccessExpression => Some(node.argument_expression())
            .filter(|argument| is_string_literal_like(*argument))
            .map(Node::text),
        _ => None,
    }
}

fn names_something(node: Node) -> bool {
    let kind = node.kind();
    kind.is_function_like()
        || matches!(
            kind,
            K::VariableDeclaration
                | K::Parameter
                | K::BindingElement
                | K::ClassDeclaration
                | K::ClassExpression
                | K::ImportClause
                | K::ImportSpecifier
                | K::NamespaceImport
        )
}

fn is_import_of_process(node: Node) -> bool {
    find_ancestor(node, |outer| outer.is(K::ImportDeclaration))
        .and_then(Node::module_specifier)
        .is_some_and(|from| {
            from.is(K::StringLiteral) && matches!(from.text(), "process" | "node:process")
        })
}

/// What `typeof` gives for the names that module systems have. Only a page with a
/// loader of AMD modules has `define`, and those are not in a bundle.
fn type_in_common_js(name: &str) -> Option<&'static str> {
    match name {
        "exports" | "module" => Some("object"),
        "require" => Some("function"),
        "define" => Some("undefined"),
        _ => None,
    }
}

/// Whether every object has this.
fn is_of_all_objects(name: &str) -> bool {
    matches!(
        name,
        "constructor"
            | "hasOwnProperty"
            | "isPrototypeOf"
            | "propertyIsEnumerable"
            | "toLocaleString"
            | "toString"
            | "valueOf"
            | "__proto__"
            | "__defineGetter__"
            | "__defineSetter__"
            | "__lookupGetter__"
            | "__lookupSetter__"
    )
}

fn is_within(node: Node, container: Node) -> bool {
    node.ancestors().any(|outer| outer == container)
}

fn is_later_function(node: Node) -> bool {
    node.kind().is_function_like() && !is_called_in_place(node)
}

/// Whether one place in the code always runs before another.
fn is_before(first: Node, second: Node) -> bool {
    if first.start() >= second.start() {
        return false;
    }
    // A declared function further down can be called earlier. Others do not exist yet, with everything inside them.
    let outer = second
        .ancestors()
        .filter(|&node| is_later_function(node) && !is_within(first, node))
        .last();
    if outer.is_some_and(|outer| outer.is(K::FunctionDeclaration) || outer.start() < first.start())
    {
        return false;
    }
    // The second one can run in an earlier round of a loop, or before a call of this function.
    find_ancestor(first, |node| {
        is_iteration_statement(node) || is_later_function(node)
    })
    .is_none()
}

/// Whether this only runs if that is missing: `if (!Array.isArray) { Array.isArray = isArray; }`
fn is_replacement_for(place: Node, target: Node) -> bool {
    let is_around = |node: Node| {
        node.is(K::ParenthesizedExpression)
            || (node.is(K::BinaryExpression)
                && node.operator_token().is(K::AmpersandAmpersandToken))
    };
    let mut node = place;
    while node.outer().is(K::ParenthesizedExpression) {
        node = node.outer();
    }
    node = node.outer();
    if !node.is(K::PrefixUnaryExpression) || node.operator() != K::ExclamationToken {
        return false;
    }
    while is_around(node.outer()) {
        node = node.outer();
    }
    let parent = node.outer();
    parent.is(K::IfStatement)
        && parent.expression() == node
        && is_within(target, parent.then_statement())
}

impl<'a> Facts<'a> {
    pub fn of(file: &'a File, is_production: bool, is_common_js: bool) -> Self {
        let (mut declarations, mut assigned) = (ByName::default(), ByName::default());
        for node in file.root().walk(|_| true) {
            if names_something(node)
                && let Some(name) = identifier_name(node)
            {
                declarations.entry(name).or_default().push(node);
            }
            for target in assignment_targets(node).into_iter().map(unwrap) {
                let name = if target.is(K::Identifier) {
                    Some(target.text())
                } else {
                    name_of_property(target)
                };
                if let Some(name) = name {
                    assigned.entry(name).or_default().push(target);
                }
            }
        }
        Self {
            declarations,
            assigned,
            is_production,
            is_common_js,
        }
    }

    fn declarations(&self, name: &str) -> &[Node<'a>] {
        self.declarations.get(name).map_or(&[], Vec::as_slice)
    }

    fn assigned(&self, name: &str) -> &[Node<'a>] {
        self.assigned.get(name).map_or(&[], Vec::as_slice)
    }

    /// Whether a name does not stand for something that the file declares around this place.
    fn is_free(&self, name: Node<'a>) -> bool {
        self.declarations(name.text()).iter().all(|&declaration| {
            if is_import_of_process(declaration) {
                return true;
            }
            // A function is known outside of itself.
            let from = if matches!(declaration.kind(), K::Parameter | K::BindingElement) {
                declaration
            } else {
                declaration.outer()
            };
            let scope = find_ancestor(from, |node| node.kind().is_function_like());
            scope.is_some_and(|scope| !is_within(name, scope))
        })
    }

    /// Whether something is assigned to a variable with this name.
    fn is_assigned(&self, name: &str) -> bool {
        self.assigned(name)
            .iter()
            .any(|target| target.is(K::Identifier))
    }

    /// Whether it may already have happened at this place.
    fn is_assigned_before(&self, name: Node<'a>) -> bool {
        self.assigned(name.text())
            .iter()
            .any(|&target| target.is(K::Identifier) && !is_before(name, target))
    }

    /// Asking for a function or a `var` never throws, also not before it has its value.
    pub fn is_always_there(&self, name: &str) -> bool {
        let is_there = |node: &Node<'a>| {
            node.is(K::FunctionDeclaration)
                || (node.is(K::VariableDeclaration)
                    && node.outer().is(K::VariableDeclarationList)
                    && !node.outer().has_flags(node_flags::BLOCK_SCOPED))
        };
        self.declarations
            .get(name)
            .is_some_and(|declarations| declarations.iter().all(is_there))
    }

    /// Whether this is the `module` of Node.js.
    pub fn is_untouched_module(&self, node: Node<'a>) -> bool {
        node.is(K::Identifier)
            && node.text() == "module"
            && self.is_free(node)
            && !self.is_assigned("module")
    }

    /// Whether the file may have assigned something else than a function to a name, before this place asks for it.
    fn may_take_away(&self, name: &str, place: Node<'a>) -> bool {
        self.assigned(name).iter().any(|&target| {
            let parent = target.outer();
            let is_function = parent.is(K::BinaryExpression)
                && parent.left() == target
                && parent.operator_token().is(K::EqualsToken)
                && unwrap(parent.right()).kind().is_function_like();
            !is_before(place, target) && !is_replacement_for(place, target) && !is_function
        })
    }

    /// `Array.isArray` or `[].map`, if the file leaves it as it is.
    fn is_standard_member(&self, node: Node<'a>) -> bool {
        let Some(name) = name_of_property(node) else {
            return false;
        };
        let owner = unwrap(node.expression());
        if owner.is(K::ArrayLiteralExpression) {
            return owner.elements().is_empty()
                && standard::has_member("Array.prototype", name)
                && !self.may_take_away(name, node);
        }
        let is_prototype = name_of_property(owner) == Some("prototype");
        let object = if is_prototype {
            unwrap(owner.expression())
        } else {
            owner
        };
        if !object.is(K::Identifier) {
            return false;
        }
        let object_name = object.text();
        let whole = if is_prototype {
            format!("{object_name}.prototype")
        } else {
            object_name.to_owned()
        };
        let has_other_prototype = || {
            self.assigned("prototype").iter().any(|target| {
                is_property_or_element(*target) && unwrap(target.expression()).code() == object_name
            })
        };
        standard::has_member(&whole, name)
            && self.is_free(object)
            && !self.is_assigned(object_name)
            && !has_other_prototype()
            && !self.may_take_away(name, node)
    }

    /// The value of an expression with `process.env.NODE_ENV` in it. If more is in it, only whether it counts as true.
    pub fn value_of(&self, expression: Node<'a>) -> Option<Known> {
        self.find_value(expression, &[])
    }

    fn find_value(&self, expression: Node<'a>, seen: &[Node<'a>]) -> Option<Known> {
        let node = unwrap(expression);
        if self.is_production && self.is_node_env(node) {
            return Some(text("production"));
        }
        if node.is(K::TypeOfExpression) {
            return self.type_of(unwrap(node.expression())).map(text);
        }
        if self.is_missing_in_exports(node) {
            return Some(only(Value::Undefined));
        }
        if self.is_standard_member(node) || (self.is_common_js && self.is_module_exports(node)) {
            return Some(only(Value::Object));
        }
        match node.kind() {
            K::Identifier if self.is_common_js && matches!(node.text(), "exports" | "module") => {
                (self.is_free(node) && !self.is_assigned_before(node)).then(|| only(Value::Object))
            }
            K::PrefixUnaryExpression if node.operator() == K::ExclamationToken => {
                let operand = self.find_value(node.operand(), seen)?;
                Some(Known {
                    value: Value::Boolean(!operand.value.is_true()),
                    ..operand
                })
            }
            K::BinaryExpression if is_logical(node) => self.logical(node, seen),
            K::BinaryExpression => self.comparison(node, seen),
            K::Identifier => self.variable(node, seen),
            _ => None,
        }
    }

    fn type_of(&self, name: Node<'a>) -> Option<&'static str> {
        let is_name = name.is(K::Identifier);
        if is_name
            && let Some(found) = standard::type_of(name.text())
            && self.is_free(name)
            && !self.may_take_away(name.text(), name)
        {
            return Some(found);
        }
        let is_symbol = || {
            let rest = name.code().strip_prefix("Symbol");
            rest.is_some_and(|rest| {
                !rest.starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_')
            })
        };
        if matches!(name.code(), "Symbol.iterator" | "Symbol.asyncIterator")
            && name.is(K::PropertyAccessExpression)
            && self.is_free(name.expression())
            && !self.may_take_away("Symbol", name)
        {
            return Some("symbol");
        }
        if self.is_standard_member(name) && !is_symbol() {
            return Some("function");
        }
        if !self.is_common_js {
            return None;
        }
        if self.is_missing_in_exports(name) {
            return Some("undefined");
        }
        if self.is_module_exports(name) {
            return Some("object");
        }
        if !is_name || !self.is_free(name) || self.is_assigned_before(name) {
            return None;
        }
        type_in_common_js(name.text())
    }

    fn logical(&self, node: Node<'a>, seen: &[Node<'a>]) -> Option<Known> {
        let left = self.find_value(node.left(), seen);
        let right = self.find_value(node.right(), seen);
        let is_or = node.operator_token().is(K::BarBarToken);
        if let Some(left) = &left {
            if left.value.is_true() == is_or {
                return Some(left.clone());
            }
            if let Some(right) = right {
                return Some(Known {
                    is_only: left.is_only && right.is_only,
                    ..right
                });
            }
            return None;
        }
        right
            .filter(|right| right.value.is_true() == is_or)
            .map(|_| Known {
                value: Value::Boolean(is_or),
                is_only: false,
            })
    }

    fn comparison(&self, node: Node<'a>, seen: &[Node<'a>]) -> Option<Known> {
        let is_equal = match node.operator_token().kind() {
            K::EqualsEqualsToken | K::EqualsEqualsEqualsToken => true,
            K::ExclamationEqualsToken | K::ExclamationEqualsEqualsToken => false,
            _ => return None,
        };
        let sides = [node.left(), node.right()].map(unwrap);
        // Which of the two it is does not matter here.
        match sides.map(|side| self.is_nullish(side)) {
            [true, true] => return None,
            [false, false] => {}
            [is_left, _] => {
                let other = self.find_value(sides[usize::from(is_left)], seen)?;
                let is_there =
                    other.is_only && !matches!(other.value, Value::Boolean(_) | Value::Undefined);
                return is_there.then(|| only(Value::Boolean(!is_equal)));
            }
        }
        let [left, right] = sides.map(|side| {
            if is_string_literal_like(side) {
                Some(text(side.text()))
            } else {
                self.find_value(side, seen)
            }
        });
        let (left, right) = (left?, right?);
        // `exports` and `module.exports` are the same object, but another one than `module`.
        let are_objects = left.value == Value::Object && right.value == Value::Object;
        (!are_objects && left.is_only && right.is_only)
            .then(|| only(Value::Boolean((left.value == right.value) == is_equal)))
    }

    fn variable(&self, node: Node<'a>, seen: &[Node<'a>]) -> Option<Known> {
        let name = node.text();
        let &[declaration] = self.declarations(name) else {
            return None;
        };
        if seen.contains(&declaration) || !declaration.is(K::VariableDeclaration) {
            return None;
        }
        let known =
            self.find_value(declaration.initializer()?, &[seen, &[declaration]].concat())?;
        // Before it is set, a `var` is undefined, which counts as false too.
        let is_kept = || {
            is_const(declaration)
                || (!self.is_assigned(name)
                    && (!known.value.is_true() || is_before(declaration, node)))
        };
        (known.is_only && is_kept()).then_some(known)
    }

    /// `exports.nodeName` before anything ran, when a module has nothing in its exports.
    fn is_missing_in_exports(&self, node: Node<'a>) -> bool {
        if !self.is_common_js
            || !name_of_property(node).is_some_and(|name| !is_of_all_objects(name))
        {
            return false;
        }
        let owner = unwrap(node.expression());
        let is_exports = if owner.is(K::Identifier) {
            owner.text() == "exports" && self.is_free(owner)
        } else {
            self.is_module_exports(owner)
        };
        is_exports && is_first(node, None)
    }

    fn is_nullish(&self, node: Node<'a>) -> bool {
        node.is(K::NullKeyword)
            || (node.is(K::Identifier) && node.text() == "undefined" && self.is_free(node))
    }

    /// `module.exports` is an object, until something else is assigned to it.
    fn is_module_exports(&self, node: Node<'a>) -> bool {
        name_of_property(node) == Some("exports")
            && self.is_untouched_module(unwrap(node.expression()))
            && self
                .assigned("exports")
                .iter()
                .all(|&target| target.is(K::Identifier) || is_before(node, target))
    }

    fn is_node_env(&self, node: Node<'a>) -> bool {
        if name_of_property(node) != Some("NODE_ENV") {
            return false;
        }
        let env = unwrap(node.expression());
        if name_of_property(env) != Some("env") {
            return false;
        }
        let process = unwrap(env.expression());
        if process.is(K::Identifier) {
            return process.text() == "process" && self.is_free(process);
        }
        if name_of_property(process) != Some("process") {
            return false;
        }
        let owner = unwrap(process.expression());
        owner.is(K::Identifier) && owner.text() == "globalThis" && self.is_free(owner)
    }
}
