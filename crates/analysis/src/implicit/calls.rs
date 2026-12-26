//! The getters, setters and conversions that a piece of code runs.

use pure_typescript::{Node, Symbol, SyntaxKind as K, Type, node_flags, type_flags};
use rustc_hash::FxHashSet;

use super::hidden::is_accessor;
use super::iterators::iterated_in;
use crate::builtins::objects_at;
use crate::callees::Target;
use crate::context::Context;
use crate::effects::Place;
use crate::ownership::is_pattern_target;
use crate::syntax::{
    arguments_of, assignment_targets, find_ancestor, is_async, is_class_like, is_empty,
    is_indirect, is_javascript, is_property_or_element, is_string_literal_like, number_set,
    optional_expression, outermost, unwrap,
};

/// What JavaScript does with an object that runs one of its methods.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Conversion {
    ToPrimitive,
    Iterate,
    Then,
    ToJson,
    HasInstance,
    Dispose,
    /// `set.union(other)` calls these of `other`, which can be any object that has them.
    ReadAsSet,
}

impl Conversion {
    fn names(self) -> &'static [&'static str] {
        match self {
            Self::ToPrimitive => &["toString", "valueOf", "__@toPrimitive"],
            Self::Iterate => &["__@iterator", "__@asyncIterator"],
            Self::Then => &["then"],
            Self::ToJson => &["toJSON"],
            Self::HasInstance => &["__@hasInstance"],
            Self::Dispose => &["__@dispose", "__@asyncDispose"],
            Self::ReadAsSet => &["has", "keys"],
        }
    }

    fn is_by(self, property: Symbol) -> bool {
        // Names from `Symbol` have a number at the end.
        self.names().iter().any(|name| {
            if name.starts_with("__@") {
                property
                    .escaped_name()
                    .strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('@'))
            } else {
                property.name() == *name
            }
        })
    }
}

pub struct ImplicitCall<'a> {
    /// `None` if it is not known which function runs.
    pub declaration: Option<Node<'a>>,
    /// What it is called on.
    pub object: Option<Node<'a>>,
}

/// What an `async` function returns here. It waits for that.
fn result_in(node: Node) -> Option<Node> {
    let parent = node.parent()?;
    if parent.is(K::ArrowFunction) && parent.body() == Some(node) {
        return (!node.is(K::Block) && is_async(parent)).then_some(node);
    }
    let result = node
        .is(K::ReturnStatement)
        .then(|| optional_expression(node))??;
    find_ancestor(node, |node| node.kind().is_function_like())
        .filter(|&around| is_async(around))
        .map(|_| result)
}

/// `===` compares without a conversion.
fn is_converting(operator: K) -> bool {
    use K::*;
    matches!(
        operator,
        MinusToken
            | PlusToken
            | AsteriskToken
            | SlashToken
            | PercentToken
            | AmpersandToken
            | BarToken
            | CaretToken
            | AsteriskAsteriskToken
            | LessThanLessThanToken
            | GreaterThanGreaterThanToken
            | GreaterThanGreaterThanGreaterThanToken
            | MinusEqualsToken
            | PlusEqualsToken
            | AsteriskEqualsToken
            | SlashEqualsToken
            | PercentEqualsToken
            | AmpersandEqualsToken
            | BarEqualsToken
            | CaretEqualsToken
            | AsteriskAsteriskEqualsToken
            | LessThanLessThanEqualsToken
            | GreaterThanGreaterThanEqualsToken
            | GreaterThanGreaterThanGreaterThanEqualsToken
            | LessThanToken
            | GreaterThanToken
            | LessThanEqualsToken
            | GreaterThanEqualsToken
            | EqualsEqualsToken
            | ExclamationEqualsToken
    )
}

/// The operands that become text or a number.
fn converted_in(node: Node) -> Option<Vec<Node>> {
    if node.is(K::TemplateExpression) && !node.outer().is(K::TaggedTemplateExpression) {
        let spans = node.template_spans().iter();
        return Some(spans.map(|span| span.expression()).collect());
    }
    if let Some(set) = number_set(node) {
        return Some(vec![set]);
    }
    match node.kind() {
        K::BinaryExpression => {
            let operator = node.operator();
            let is_loose = matches!(operator, K::EqualsEqualsToken | K::ExclamationEqualsToken);
            // The same goes for `box == null`.
            let is_with_empty = is_loose && (is_empty(node.left()) || is_empty(node.right()));
            (is_converting(operator) && !is_with_empty).then(|| vec![node.left(), node.right()])
        }
        K::PrefixUnaryExpression => {
            (node.operator() != K::ExclamationToken).then(|| vec![node.operand()])
        }
        K::ComputedPropertyName => Some(vec![node.expression()]),
        _ => None,
    }
}

fn is_using(declaration: Node) -> bool {
    let list = declaration.outer();
    list.is(K::VariableDeclarationList)
        && matches!(
            list.flags() & node_flags::BLOCK_SCOPED,
            node_flags::USING | node_flags::AWAIT_USING
        )
}

/// In JavaScript, `this.size = 1` looks like a new property, but it runs a setter `size` of the class that this one extends.
fn inherited_as<'a>(context: Context<'a>, symbol: Symbol<'a>) -> Vec<Symbol<'a>> {
    fn look<'a>(
        r#type: Type<'a>,
        name: &str,
        seen: &mut FxHashSet<Type<'a>>,
        found: &mut Vec<Symbol<'a>>,
    ) {
        if !seen.insert(r#type) {
            return;
        }
        found.extend(r#type.property(name));
        if r#type.is_class_or_interface() {
            for &base in r#type.base_types() {
                look(base, name, seen, found);
            }
        }
    }
    let mut seen = FxHashSet::default();
    let mut found = vec![];
    for &declaration in symbol.declarations() {
        if declaration.kind().is_class_element() || !is_javascript(declaration.file) {
            continue;
        }
        let around = find_ancestor(declaration, is_class_like)
            .filter(|around| !around.heritage_clauses().is_empty());
        if let Some(around) = around {
            look(
                context.type_at(around),
                symbol.name(),
                &mut seen,
                &mut found,
            );
        }
    }
    found
}

impl<'a> Context<'a> {
    pub fn implicit_calls_in(self, node: Node<'a>) -> Vec<ImplicitCall<'a>> {
        let mut found = self.conversions_in(node);
        if let Some(result) = result_in(node) {
            found.extend(self.conversions_of(result, Conversion::Then));
        }
        found
    }

    fn conversions_in(self, node: Node<'a>) -> Vec<ImplicitCall<'a>> {
        if is_property_or_element(node) {
            return self.accessors_used_by(node);
        }
        if node.is(K::BindingElement) {
            return self.getters_in(node);
        }
        if node.is(K::BinaryExpression) && node.operator() == K::InstanceOfKeyword {
            return self.conversions_of(node.right(), Conversion::HasInstance);
        }
        if let Some(converted) = converted_in(node) {
            let converted = converted.into_iter();
            return converted
                .flat_map(|object| self.conversions_of(object, Conversion::ToPrimitive))
                .collect();
        }
        match node.kind() {
            K::CallExpression | K::NewExpression => return self.conversions_by_builtin(node),
            K::AwaitExpression => return self.conversions_of(node.expression(), Conversion::Then),
            K::VariableDeclaration if is_using(node) => {
                if let Some(value) = node.initializer() {
                    return self.conversions_of(value, Conversion::Dispose);
                }
            }
            _ => {}
        }
        iterated_in(node).map_or_else(Vec::new, |iterated| {
            self.conversions_of(iterated, Conversion::Iterate)
        })
    }

    fn accessors_used_by(self, node: Node<'a>) -> Vec<ImplicitCall<'a>> {
        let symbols = if node.is(K::PropertyAccessExpression) {
            let name = node.name().and_then(|name| self.symbol_at(name));
            name.into_iter().collect()
        } else {
            self.properties_at(node.expression(), node.argument_expression())
        };
        let accessors: Vec<_> = symbols
            .into_iter()
            .flat_map(|symbol| [vec![symbol], inherited_as(self, symbol)].concat())
            .flat_map(|symbol| symbol.declarations())
            .copied()
            .filter(|&declaration| is_accessor(declaration))
            .collect();
        if accessors.is_empty() {
            return vec![];
        }
        let access = outermost(node);
        let parent = access.outer();
        // `[box.size] = sizes`
        let is_in_pattern = is_pattern_target(access);
        let is_target = is_in_pattern
            || assignment_targets(parent)
                .into_iter()
                .any(|target| unwrap(target) == node);
        let is_replaced = is_in_pattern
            || (is_target && parent.is(K::BinaryExpression) && parent.operator() == K::EqualsToken);
        accessors
            .into_iter()
            .filter(|accessor| {
                accessor.body().is_some()
                    && if accessor.is(K::SetAccessor) {
                        is_target
                    } else {
                        !is_replaced
                    }
            })
            .map(|declaration| ImplicitCall {
                declaration: Some(declaration),
                object: Some(node.expression()),
            })
            .collect()
    }

    /// The properties that `object[key]` can be. Without a clear key, that is any of them.
    fn properties_at(self, object: Node<'a>, key: Node<'a>) -> Vec<Symbol<'a>> {
        let r#type = self.type_at(object).non_nullable();
        match self.constant_name(key) {
            None => r#type.properties().to_vec(),
            Some(name) => r#type.property(name).into_iter().collect(),
        }
    }

    /// The getters that `const { size } = box` reads.
    fn getters_in(self, node: Node<'a>) -> Vec<ImplicitCall<'a>> {
        let pattern = node.outer();
        let Some(name) = node.property_name().or(node.name()) else {
            return vec![];
        };
        if !pattern.is(K::ObjectBindingPattern) {
            return vec![];
        }
        let r#type = self.type_at(pattern);
        let properties = if node.dot_dot_dot_token().is_some() {
            r#type.properties().to_vec()
        } else if name.is(K::Identifier) || is_string_literal_like(name) {
            r#type.property(name.text()).into_iter().collect()
        } else if name.is(K::ComputedPropertyName) {
            self.properties_at(pattern, name.expression())
        } else {
            vec![]
        };
        accessors_among(&properties, K::GetAccessor, None)
    }

    /// What `String(box)` or `new Set(box)` calls.
    fn conversions_by_builtin(self, call: Node<'a>) -> Vec<ImplicitCall<'a>> {
        let callee = self.callee_of(call, None);
        let builtin = callee
            .targets
            .first()
            .and_then(Target::declaration)
            .filter(|declaration| declaration.body().is_none())
            .and_then(|declaration| self.builtin_in(call, declaration));
        let Some(builtin) = builtin else {
            return vec![];
        };
        // `RegExp.prototype.test.call(object, text)` calls `object.exec`.
        if is_indirect(call) && builtin.name.starts_with("RegExp.") {
            let borrower = arguments_of(call).first().copied().filter(|&borrower| {
                self.type_at(borrower)
                    .symbol()
                    .is_none_or(|symbol| symbol.name() != "RegExp")
            });
            if borrower.is_some() {
                return vec![ImplicitCall {
                    declaration: None,
                    object: borrower,
                }];
            }
        }
        let mut found = self.setters_run_by(call, &builtin.name);
        let Some(implicit) = &builtin.implicit else {
            return found;
        };
        let is_set = builtin.name.starts_with("Set.") || builtin.name.starts_with("ReadonlySet.");
        let as_set = if is_set { &implicit.getters[..] } else { &[] };
        let kinds: [(&[Place], Conversion); 5] = [
            (&implicit.convert, Conversion::ToPrimitive),
            (&implicit.iterate, Conversion::Iterate),
            (&implicit.then, Conversion::Then),
            (&implicit.to_json, Conversion::ToJson),
            (as_set, Conversion::ReadAsSet),
        ];
        for (places, conversion) in kinds {
            if places.is_empty() {
                continue;
            }
            let mut objects: Vec<_> = objects_at(call, places, None)
                .into_iter()
                .flatten()
                .collect();
            let rest = builtin
                .rest
                .filter(|&rest| places.contains(&Place::At(rest)));
            if let Some(rest) = rest {
                objects.extend(arguments_of(call).into_iter().skip(rest + 1));
            }
            for object in objects {
                if !object.is(K::SpreadElement) {
                    found.extend(self.conversions_of(object, conversion));
                }
            }
        }
        found
    }

    /// The setters of `box` that `Object.assign(box, { size: 1 })` can run.
    fn setters_run_by(self, call: Node<'a>, name: &str) -> Vec<ImplicitCall<'a>> {
        if !matches!(name, "ObjectConstructor.assign" | "Reflect.set") {
            return vec![];
        }
        let object = objects_at(call, &[Place::At(0)], None).first().copied();
        let Some(object) = object.flatten() else {
            return vec![];
        };
        let properties = self.type_at(object).properties();
        accessors_among(properties, K::SetAccessor, Some(object))
    }

    /// The methods of an object that a conversion of it can run.
    fn conversions_of(self, expression: Node<'a>, conversion: Conversion) -> Vec<ImplicitCall<'a>> {
        // `box as unknown` is still a box.
        let object = unwrap(expression);
        let mut found = vec![];
        self.add_conversions(self.type_at(object), conversion, &mut |declaration| {
            found.push(ImplicitCall {
                declaration,
                object: Some(object),
            });
        });
        found
    }

    fn add_conversions(
        self,
        r#type: Type<'a>,
        conversion: Conversion,
        add: &mut impl FnMut(Option<Node<'a>>),
    ) {
        if r#type.is_union_or_intersection() {
            for &part in r#type.types() {
                self.add_conversions(part, conversion, add);
            }
            return;
        }
        if !r#type.has_flags(type_flags::OBJECT) {
            return;
        }
        let known = &self.shared.implicit.conversions;
        let properties = known.get((r#type, conversion), || {
            let all = r#type.properties().iter().copied();
            all.filter(|&property| conversion.is_by(property)).collect()
        });
        for &property in &*properties {
            let declared = property
                .value_declaration()
                .filter(|&declared| !self.is_standard_library(declared));
            let Some(declared) = declared else {
                continue;
            };
            let written = declared
                .is(K::PropertyAssignment)
                .then(|| declared.initializer().map(unwrap))
                .flatten()
                .filter(|value| value.kind().is_function_like());
            add(written.or_else(|| self.function_of_symbol(property)));
        }
    }
}

fn accessors_among<'a>(
    properties: &[Symbol<'a>],
    kind: K,
    object: Option<Node<'a>>,
) -> Vec<ImplicitCall<'a>> {
    properties
        .iter()
        .flat_map(|property| property.declarations())
        .filter(|declaration| declaration.is(kind) && declaration.body().is_some())
        .map(|&declaration| ImplicitCall {
            declaration: Some(declaration),
            object,
        })
        .collect()
}
