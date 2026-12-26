//! Classes: methods without their object, and objects that only look like they are of a class.

use pure_typescript::{Node, Symbol, SyntaxKind as K, Type, modifier_flags, type_flags};
use rustc_hash::FxHashSet;

use crate::Errors;
use crate::check::Check;
use crate::syntax::{
    around, binary_operator, has_modifier, has_written_parameter, inside, is_access, is_ambient,
    is_function_value, is_pattern, is_plain_assignment, logical_operator,
};
use crate::types::{MOST_INSIDE, all_parts, class_of, intersected, itself_or_base, literal_names};

/// Built-in objects whose functions do not need them as `this`.
const FREE: [&str; 14] = [
    "Array", "Atomics", "Date", "Intl", "JSON", "Math", "Number", "Object", "Proxy", "Reflect",
    "RegExp", "String", "Symbol", "console",
];

/// The types of these objects, and of lists.
const FREE_TYPES: [&str; 12] = [
    "Array",
    "ArrayConstructor",
    "Atomics",
    "Console",
    "DateConstructor",
    "JSON",
    "Math",
    "NumberConstructor",
    "ObjectConstructor",
    "ProxyConstructor",
    "StringConstructor",
    "SymbolConstructor",
];

/// Whether a method is only called, compared or tested here, and not taken from its object.
fn is_safe_use(node: Node<'_>) -> bool {
    let (outer, part) = around(node);
    match outer.kind() {
        K::IfStatement
        | K::ForStatement
        | K::SwitchStatement
        | K::WhileStatement
        | K::PostfixUnaryExpression
        | K::PropertyAccessExpression
        | K::ElementAccessExpression
        | K::DeleteExpression
        | K::TypeOfExpression
        | K::VoidExpression => true,
        K::PrefixUnaryExpression => matches!(
            outer.operator(),
            K::ExclamationToken | K::PlusPlusToken | K::MinusMinusToken
        ),
        K::CallExpression => outer.expression() == part,
        K::ConditionalExpression => outer.condition() == part,
        K::TaggedTemplateExpression => outer.tag() == part,
        K::NonNullExpression | K::AsExpression | K::TypeAssertionExpression => is_safe_use(outer),
        K::BinaryExpression => match outer.operator_token().kind() {
            K::EqualsEqualsToken
            | K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::ExclamationEqualsEqualsToken
            | K::InstanceOfKeyword => true,
            // `this.run = super.run` gives the method to the same object.
            K::EqualsToken => {
                let is_of = |access: Node<'_>, kind: K| {
                    is_access(access) && inside(access.expression()).is(kind)
                };
                outer.left() == part
                    || is_of(node, K::SuperKeyword) && is_of(inside(outer.left()), K::ThisKeyword)
            }
            K::AmpersandAmpersandToken if outer.left() == part => true,
            K::AmpersandAmpersandToken | K::BarBarToken | K::QuestionQuestionToken => {
                is_safe_use(outer)
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether a function needs the object that it belongs to.
fn needs_this(symbol: Symbol<'_>) -> bool {
    let Some(declaration) = symbol.value_declaration() else {
        return false;
    };
    let function = match declaration.kind() {
        K::MethodDeclaration | K::MethodSignature => declaration,
        K::PropertyAssignment | K::PropertyDeclaration => match declaration.initializer() {
            Some(value) if value.is(K::FunctionExpression) => value,
            _ => return false,
        },
        _ => return false,
    };
    let first = function.parameters().first();
    let is_free = first.is_some_and(|parameter| {
        crate::syntax::is_this_parameter(parameter)
            && parameter
                .type_node()
                .is_some_and(|node| node.is(K::VoidKeyword))
    });
    !is_free
}

/// Values that are certainly no objects.
fn is_primitive(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        K::StringLiteral
            | K::NoSubstitutionTemplateLiteral
            | K::TemplateExpression
            | K::NumericLiteral
            | K::BigIntLiteral
            | K::TrueKeyword
            | K::FalseKeyword
            | K::NullKeyword
            | K::PrefixUnaryExpression
            | K::PostfixUnaryExpression
            | K::TypeOfExpression
            | K::VoidExpression
    )
}

/// Values that get a type from where they are, unlike `a ? b : c`, whose parts get it.
fn is_site(node: Node<'_>) -> bool {
    !is_function_value(node)
        && !matches!(
            node.kind(),
            K::ConditionalExpression | K::SpreadElement | K::OmittedExpression
        )
        && !is_primitive(node)
        && logical_operator(node).is_none()
        && binary_operator(node) != Some(K::CommaToken)
}

/// The values in a node that can have to fit to another type.
fn values_in<'a>(node: Node<'a>, found: &mut Vec<Node<'a>>) {
    match node.kind() {
        K::ArrayLiteralExpression if !is_pattern(node) => found.extend(node.elements().iter()),
        K::ArrowFunction => found.extend(node.body().filter(|body| !body.is(K::Block))),
        K::BinaryExpression => {
            let operator = node.operator_token().kind();
            if logical_operator(node).is_some() {
                found.extend([node.left(), node.right()]);
            } else if is_plain_assignment(operator) || operator == K::CommaToken {
                found.push(node.right());
            }
        }
        K::CallExpression | K::NewExpression => found.extend(node.arguments().iter()),
        K::ConditionalExpression => found.extend([node.when_true(), node.when_false()]),
        K::PropertyAssignment
        | K::PropertyDeclaration
        | K::VariableDeclaration
        | K::Parameter
        | K::BindingElement => found.extend(node.initializer()),
        K::ShorthandPropertyAssignment if !is_pattern(node.outer()) => found.extend(node.name()),
        K::ReturnStatement
        | K::YieldExpression
        | K::JsxExpression
        | K::AsExpression
        | K::SatisfiesExpression
        | K::TypeAssertionExpression => found.extend(node.try_expression()),
        _ => {}
    }
}

/// A pair of types that is being compared, which can contain itself.
type Active<'a> = Vec<(Type<'a>, Type<'a>)>;

impl<'a> Check<'_, 'a> {
    /// `const user: User = { name }` for a class `User`, whose methods the object does not have.
    pub fn expected_types(&self) {
        let are_classes_off =
            self.is_off(const { Errors::one("no-unsafe-class-instance-assignment") });
        if are_classes_off && self.is_off(const { Errors::one("no-unsafe-method") }) {
            return;
        }
        let mut all = Vec::new();
        for node in self.file.root().walk(|_| true) {
            values_in(node, &mut all);
        }
        const OBJECTS: u32 =
            type_flags::OBJECT | type_flags::UNION_OR_INTERSECTION | type_flags::INSTANTIABLE;
        let sites: Vec<Node<'a>> = all
            .into_iter()
            .map(inside)
            .filter(|&value| {
                let is_function = is_function_value(value) && has_written_parameter(value);
                (is_site(value) || is_function) && {
                    let r#type = self.types.at(value);
                    r#type.has_flags(OBJECTS) && !r#type.has_flags(type_flags::PRIMITIVE)
                }
            })
            .collect();
        let program = self.types.program;
        program.prepare_contextual_types(sites.iter().copied());
        for value in sites {
            let Some(expected) = program.contextual_type(value) else {
                continue;
            };
            self.narrowed_methods(value, expected);
            if are_classes_off || is_function_value(value) {
                continue;
            }
            let is_object = value.is(K::ObjectLiteralExpression);
            let is_written = is_object || value.is(K::ArrayLiteralExpression);
            let from = self.types.at(value);
            if let Some(class) = self.missing_class(from, expected, is_written, &mut vec![]) {
                let name = class.text();
                self.report(
                    "no-unsafe-class-instance-assignment",
                    value,
                    if is_object {
                        format!("This object is not made by the class `{name}`, so `instanceof` does not work, and its methods can be missing. Use `new {name}(...)`.")
                    } else {
                        format!("This only looks like a `{name}`, but it is not made by that class, so `instanceof` does not work.")
                    },
                );
            }
        }
    }

    /// The class that a value is not made by, though its type says so.
    fn missing_class(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        is_written: bool,
        active: &mut Active<'a>,
    ) -> Option<Type<'a>> {
        let (from, to) = (resolved(from)?, resolved(to)?);
        if from == to
            || from.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::NEVER)
            || !contains_class(to, &mut FxHashSet::default(), 0)
            || active.contains(&(from, to))
        {
            return None;
        }
        active.push((from, to));
        let found = self.missing_class_in(from, to, is_written, active);
        active.pop();
        found
    }

    fn missing_class_in(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        is_written: bool,
        active: &mut Active<'a>,
    ) -> Option<Type<'a>> {
        let program = self.types.program;
        if from.is_union() {
            return from
                .types()
                .iter()
                .filter(|&&part| program.is_assignable(part, to))
                .find_map(|&part| self.missing_class(part, to, is_written, active));
        }
        if !from.has_flags(type_flags::OBJECT | type_flags::INTERSECTION) {
            return None;
        }
        // Such as `{ kind: "a" } & { kind: "b" }`, which no value can be.
        if from.is_intersection() && program.is_assignable(from, program.never_type()) {
            return None;
        }
        if to.is_union() {
            let mut first = None;
            for &part in to.types() {
                if program.is_assignable(from, part) {
                    // One that fits is enough.
                    let missing = self.missing_class(from, part, is_written, active)?;
                    first = first.or(Some(missing));
                }
            }
            return first;
        }
        if to.is_intersection() {
            return to
                .types()
                .iter()
                .find_map(|&part| self.missing_class(from, part, is_written, active));
        }
        if let Some(class) = itself_or_base(to, &|each| class_of(each).is_some())
            && !is_made_by(from, class)
        {
            return Some(class);
        }
        if is_written {
            return None;
        }
        if from.is_reference() && to.is_reference() && from.target() == to.target() {
            let pairs = from.arguments().iter().zip(to.arguments());
            return pairs
                .into_iter()
                .find_map(|(&from, &to)| self.missing_class(from, to, false, active));
        }
        [Type::number_index_type, Type::string_index_type]
            .into_iter()
            .find_map(|index| self.missing_class(index(from)?, index(to)?, false, active))
    }

    /// A class and an interface with the same name.
    pub fn merged_class(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-unsafe-declaration-merging") }) {
            return;
        }
        let other = match node.kind() {
            K::ClassDeclaration => K::InterfaceDeclaration,
            K::InterfaceDeclaration => K::ClassDeclaration,
            _ => return,
        };
        let (Some(name), Some(outer)) = (node.name(), node.parent()) else {
            return;
        };
        let is_merged = outer.children().any(|sibling| {
            sibling.is(other)
                && sibling
                    .name()
                    .is_some_and(|other| other.text() == name.text())
        });
        if is_merged {
            self.report(
                "no-unsafe-declaration-merging",
                name,
                "A class and an interface have the same name, so the class seems to have what is in the interface, and nothing checks that it does.",
            );
        }
    }

    /// `get size(): string` and `set size(value: number)`
    pub fn getters_and_setters(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("related-getter-setter-pairs") }) {
            return;
        }
        let members = || node.members().iter();
        let is_static = |member: Node<'a>| has_modifier(member, modifier_flags::STATIC);
        for getter in members().filter(|member| member.is(K::GetAccessor)) {
            let (Some(result), Some(name)) = (getter.type_node(), getter.name()) else {
                continue;
            };
            let setter = members().find(|member| {
                member.is(K::SetAccessor)
                    && is_static(*member) == is_static(getter)
                    && member
                        .name()
                        .is_some_and(|other| other.code() == name.code())
            });
            let Some(parameter) = setter.and_then(|setter| setter.parameters().first()) else {
                continue;
            };
            let (from, to) = (self.types.at(result), self.types.at(parameter));
            if !self.types.program.is_assignable(from, to) {
                self.report(
                    "related-getter-setter-pairs",
                    result,
                    format!("Reading this gives a `{}`, and setting it takes a `{}`, so it cannot be set to its own value.", from.text(), to.text()),
                );
            }
        }
    }

    fn report_unbound(&self, node: Node<'a>) {
        self.report(
            "unbound-method",
            node,
            "This takes a method from its object, so `this` is something else when it is called. Use an arrow function that calls it.",
        );
    }

    /// `const run = object.run`
    pub fn unbound_method(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("unbound-method") }) {
            return;
        }
        let can_be_called = self
            .types
            .constrained_at(node)
            .members()
            .iter()
            .any(|part| !part.call_signatures().is_empty());
        if !can_be_called || is_safe_use(node) {
            return;
        }
        let object = inside(node.expression());
        let names = if node.is(K::PropertyAccessExpression) {
            let name = node.name().filter(|name| name.is(K::Identifier));
            name.map(|name| vec![name.text().to_owned()])
        } else {
            literal_names(self.types.at(inside(node.argument_expression())))
        };
        let r#type = self.types.at(object);
        for name in names.unwrap_or_default() {
            if has_method(r#type, &name) && !self.is_free(object, &name) {
                self.report_unbound(node);
                return;
            }
        }
    }

    /// Whether a built-in function works without its object, such as `Math.max`.
    fn is_free(&self, object: Node<'a>, name: &str) -> bool {
        let r#type = self.types.at(object);
        let is_known = object.is(K::Identifier)
            && FREE.contains(&object.text())
            && !self.types.is_declared_here(object);
        // `compare` of a collator is bound to it, but its type does not say so.
        let is_bound = || name == "compare" && self.types.is_built_in_named(r#type, &["Collator"]);
        is_known
            || is_bound()
            || self.types.is_built_in_named(r#type, &FREE_TYPES)
                && r#type
                    .property(name)
                    .is_some_and(|property| self.types.is_built_in(property))
    }

    /// `const { run } = object`
    pub fn unbound_methods_in_pattern(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("unbound-method") }) {
            return;
        }
        let is_literal = node.is(K::ObjectLiteralExpression);
        if is_literal && !is_pattern(node) || is_in_type(node) {
            return;
        }
        let (outer, _) = around(node);
        let source = if is_literal {
            (outer.is(K::BinaryExpression)).then(|| outer.right())
        } else {
            outer.initializer()
        };
        let source = source.map(inside);
        let is_default =
            !outer.is(K::VariableDeclaration) && !(outer.is(K::BinaryExpression) && !is_literal);
        let parts = if is_literal {
            node.properties()
        } else {
            node.elements()
        };
        for part in parts.iter() {
            if part.dot_dot_dot_token().is_some() || part.is(K::SpreadAssignment) {
                continue;
            }
            let key = part.property_name().or_else(|| part.name());
            let Some(key) = key.filter(|key| key.is(K::Identifier)) else {
                continue;
            };
            let name = key.text();
            let is_free = source.is_some_and(|source| self.is_free(source, name));
            let is_in_source = source.is_some_and(|source| has_method(self.types.at(source), name));
            if !is_free && is_in_source
                || (!is_free || is_default) && has_method(self.types.at(node), name)
            {
                self.report_unbound(key);
            }
        }
    }
}

fn has_method(r#type: Type<'_>, name: &str) -> bool {
    all_parts(r#type)
        .filter(|part| {
            !part.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::NULLABLE)
        })
        .filter_map(|part| part.property(name))
        .any(needs_this)
}

/// Whether nothing runs here, because it only describes something.
fn is_in_type(node: Node<'_>) -> bool {
    is_ambient(node)
        || node.ancestors().skip(1).any(|outer| {
            outer.kind().is_type_node()
                || outer.is(K::InterfaceDeclaration)
                || matches!(outer.kind(), K::MethodDeclaration | K::FunctionDeclaration)
                    && outer.body().is_none()
        })
}

/// Without a type parameter that says nothing.
fn resolved(r#type: Type<'_>) -> Option<Type<'_>> {
    if r#type.has_flags(type_flags::INSTANTIABLE) {
        r#type.constraint()
    } else {
        Some(r#type)
    }
}

fn contains_class<'a>(r#type: Type<'a>, seen: &mut FxHashSet<Type<'a>>, depth: usize) -> bool {
    if depth > MOST_INSIDE || r#type.has_flags(type_flags::PRIMITIVE) || !seen.insert(r#type) {
        return false;
    }
    let Some(r#type) = resolved(r#type) else {
        return false;
    };
    if r#type.is_union_or_intersection() {
        return r#type
            .types()
            .iter()
            .any(|&part| contains_class(part, seen, depth));
    }
    r#type.has_flags(type_flags::OBJECT)
        && (itself_or_base(r#type, &|each| class_of(each).is_some()).is_some()
            || r#type
                .arguments()
                .iter()
                .any(|&part| contains_class(part, seen, depth + 1))
            || r#type
                .index_infos()
                .iter()
                .any(|info| contains_class(info.value, seen, depth + 1)))
}

/// Whether a value is made by a class, or by one that extends it.
fn is_made_by<'a>(r#type: Type<'a>, class: Type<'a>) -> bool {
    let class = class_of(class);
    intersected(r#type).into_iter().any(|part| {
        part.has_flags(type_flags::OBJECT)
            && part.has_object_flags(pure_typescript::object_flags::MAPPED)
            || itself_or_base(part, &|each| class_of(each) == class).is_some()
    })
}
