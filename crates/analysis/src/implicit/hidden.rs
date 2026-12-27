//! The functions of a new object that JavaScript can run without a call in the code.

use pure_typescript::{Node, SyntaxKind as K, Type, Visit, modifier_flags, type_flags};

use super::names::key_of;
use super::triggers::{ANY, HiddenName, getter_of, setter_of};
use crate::builtins::objects_at;
use crate::callees::{AccessorKind, Target, Targets};
use crate::context::Context;
use crate::syntax::{
    assignment_targets, is_class_like, is_indirect, is_javascript, is_property_or_element,
    member_name, unwrap,
};

pub struct HiddenFunction<'a> {
    pub site: Node<'a>,
    /// The function, or an expression that stands for it. `None` if that is not known.
    pub value: Option<Node<'a>>,
    /// The functions that it can be, instead of a value.
    pub targets: Option<Targets<'a>>,
    /// Whether it is used as a getter or setter, so that it has to be a function.
    pub is_accessor: bool,
    /// What it can be called. Empty if that is not known, or if any use of the object can run it.
    pub names: Vec<HiddenName>,
}

impl<'a> HiddenFunction<'a> {
    fn new(site: Node<'a>, value: Option<Node<'a>>) -> Self {
        Self {
            site,
            value,
            targets: None,
            is_accessor: false,
            names: vec![],
        }
    }

    fn of(value: Node<'a>) -> Self {
        Self::new(value, Some(value))
    }

    fn named(self, name: impl Into<HiddenName>) -> Self {
        Self {
            names: vec![name.into()],
            ..self
        }
    }

    /// Whether it can only be a `then`, which gets functions that JavaScript makes.
    pub fn is_then(&self) -> bool {
        !self.names.is_empty() && self.names.iter().all(|name| name == "then")
    }

    /// Those that an expression gives, if there are any.
    fn among(site: Node<'a>, targets: Vec<Target<'a>>) -> Option<Self> {
        (!targets.is_empty()).then(|| Self {
            targets: Some(targets.into()),
            is_accessor: true,
            ..Self::new(site, None)
        })
    }
}

pub fn is_accessor(member: Node) -> bool {
    matches!(member.kind(), K::GetAccessor | K::SetAccessor)
}

/// The value in `{ name: value }`, `{ name }` and, as a method, `{ name() {} }`.
fn value_of_property(property: Node) -> Option<Node> {
    match property.kind() {
        K::PropertyAssignment => property.initializer(),
        K::ShorthandPropertyAssignment => property.name(),
        K::MethodDeclaration => Some(property),
        _ => None,
    }
}

/// Whether a trap of a proxy cannot give the proxy other functions than its type says.
fn gives_no_property(trap: &str) -> bool {
    matches!(
        trap,
        "apply"
            | "construct"
            | "defineProperty"
            | "deleteProperty"
            | "has"
            | "isExtensible"
            | "ownKeys"
            | "preventExtensions"
            | "set"
            | "setPrototypeOf"
    )
}

impl<'a> Context<'a> {
    /// The functions of a new object that code can run without calling them. Code that
    /// creates such an object counts as code that runs them, because after that,
    /// there are too many ways to do so to find them all: `{ ...object }` reads each
    /// getter, and `[object].join()` calls `toString`.
    pub fn hidden_functions_in(self, node: Node<'a>) -> Vec<HiddenFunction<'a>> {
        let mut found = self.hidden_at(node);
        found.retain(|hidden| {
            hidden.is_accessor
                || hidden.value.is_none_or(|value| {
                    value.kind().is_function_like() || self.may_be_called(value)
                })
        });
        found
    }

    fn members_of(self, r#type: Type<'a>) -> Vec<HiddenFunction<'a>> {
        r#type
            .properties()
            .iter()
            .flat_map(|property| property.declarations())
            .filter(|&&member| {
                member.kind().is_class_element() && !self.is_standard_library(member)
            })
            .filter_map(|&member| self.hidden_function_of(member))
            .collect()
    }

    /// Most values that are put in an object under a computed name are not functions. JavaScript does not tell for all of them.
    fn may_be_called(self, value: Node<'a>) -> bool {
        if is_javascript(value.file) {
            self.is_callable(value)
        } else {
            self.may_be_function(value)
        }
    }

    fn hidden_at(self, node: Node<'a>) -> Vec<HiddenFunction<'a>> {
        // `Object.create(Box.prototype)` gives such an object too.
        if let Some(given) = self.class_given_by(node) {
            return self.members_of(self.type_at(given));
        }
        if node.is(K::ObjectLiteralExpression) {
            let own = node.properties().iter();
            let own = own.filter_map(|property| self.hidden_function_of(property));
            return own.chain(self.named_in_list(node)).collect();
        }
        if node.is(K::ArrayLiteralExpression) {
            return self.named_in_list(node);
        }
        if is_class_like(node) {
            return node
                .members()
                .iter()
                .filter(|member| {
                    // Code can also put them in the prototype of another class.
                    member.modifier_flags() & modifier_flags::STATIC != 0
                        || self.shares_prototypes()
                })
                .filter_map(|member| self.hidden_function_of(member))
                .collect();
        }
        if node.is(K::NewExpression) {
            return self
                .traps_in(node)
                .unwrap_or_else(|| self.members_of(self.type_at(node)));
        }
        // `box.toString = f`
        if node.is(K::BinaryExpression) && node.operator() == K::EqualsToken {
            return self.hidden_by_assignment(node).into_iter().collect();
        }
        if !node.is(K::CallExpression) || node.arguments().len() < 2 {
            return vec![];
        }
        let mut found = self.descriptors_in(node);
        found.extend(self.named_in_call(node));
        found.extend(self.inherited_in(node));
        found
    }

    /// Those of the parent in `util.inherits(Child, Parent)`.
    fn inherited_in(self, call: Node<'a>) -> Vec<HiddenFunction<'a>> {
        let targets = self.callee_of(call, None).targets;
        let is_inherits = targets
            .iter()
            .filter_map(Target::declaration)
            .any(|declaration| self.is_inherits(declaration));
        if !is_inherits {
            return vec![];
        }
        let classes = call.arguments().iter().filter_map(|argument| {
            let value = if argument.is(K::SpreadElement) {
                argument.expression()
            } else {
                argument
            };
            self.home_of(value)
        });
        classes
            .filter(|&class| is_class_like(class) && !class.file.is_declaration_file())
            .flat_map(|class| self.members_of(self.type_at(class)))
            .collect()
    }

    fn hidden_by_assignment(self, node: Node<'a>) -> Option<HiddenFunction<'a>> {
        let target = unwrap(node.left());
        if !is_property_or_element(target) {
            return None;
        }
        let name = if target.is(K::PropertyAccessExpression) {
            target.name()?
        } else {
            target.argument_expression()
        };
        if self.replaces_exec(target.expression(), name) {
            return Some(HiddenFunction {
                is_accessor: true,
                ..HiddenFunction::of(node.right()).named("exec")
            });
        }
        self.is_hidden_name(name)
            .then(|| HiddenFunction::of(node.right()).named(self.name_or_any(name)))
    }

    fn name_or_any(self, name: Node<'a>) -> HiddenName {
        self.hidden_name_of(name)
            .map_or(ANY, |name| name.to_owned().into())
    }

    /// Methods such as `test` and `replace` call the `exec` of a regular expression, also if that was replaced.
    fn replaces_exec(self, object: Node<'a>, name: Node<'a>) -> bool {
        fn is_reg_exp(r#type: Type) -> bool {
            if r#type.has_flags(type_flags::ANY) {
                return true;
            }
            if r#type.is_union_or_intersection() {
                return r#type.types().iter().any(|&part| is_reg_exp(part));
            }
            r#type
                .symbol()
                .is_some_and(|symbol| symbol.name() == "RegExp")
                || (r#type.is_class_or_interface()
                    && r#type.base_types().iter().any(|&base| is_reg_exp(base)))
        }
        self.hidden_name_of(name) == Some("exec") && is_reg_exp(self.type_at(object))
    }

    /// The function in `{ key: "toString", value: f }` or `["toString", f]`, which other code can make a method of.
    fn named_in_list(self, list: Node<'a>) -> Vec<HiddenFunction<'a>> {
        let is_array = list.is(K::ArrayLiteralExpression);
        let (methods, values): (Vec<_>, Vec<_>) = if is_array {
            (vec![], list.elements().iter().collect())
        } else {
            let values = list.properties().iter().filter_map(value_of_property);
            values.partition(|value| value.is(K::MethodDeclaration))
        };
        let is_meant = if is_array {
            values.len() == 2
        } else {
            list.properties().iter().any(|property| {
                property
                    .name()
                    .is_some_and(|name| name.is(K::Identifier) && name.text() == "key")
            })
        };
        let names = values.iter().filter_map(|&each| self.hidden_name_in(each));
        let names: Vec<_> = names.collect();
        if !is_meant || names.is_empty() {
            return vec![];
        }
        let names: Vec<HiddenName> = names
            .into_iter()
            .map(|name| name.to_owned().into())
            .collect();
        let called = values
            .into_iter()
            .filter(|&value| self.may_be_called(value));
        let hidden = |value| HiddenFunction {
            names: names.clone(),
            ..HiddenFunction::of(value)
        };
        called.chain(methods).map(hidden).collect()
    }

    /// Whether an argument is a function, or describes a property that is one: `{ value: f }`.
    fn has_function(self, argument: Node<'a>) -> bool {
        let node = unwrap(argument);
        self.is_callable(node)
            || (node.is(K::ObjectLiteralExpression)
                && node.properties().iter().any(|property| {
                    property.is(K::PropertyAssignment)
                        && property
                            .initializer()
                            .is_some_and(|value| self.is_callable(value))
                }))
    }

    /// The function in `put(object, "toString", f)` or `Object.defineProperty(object, "toString", { value: f })`.
    fn named_in_call(self, node: Node<'a>) -> Vec<HiddenFunction<'a>> {
        let arguments = node.arguments();
        let names = arguments.iter();
        let mut names: Vec<HiddenName> = names
            .filter_map(|argument| self.hidden_name_in(argument))
            .map(|name| name.to_owned().into())
            .collect();
        // `Object.assign(/a/, { exec })`
        let may_have_exec = || {
            let code = node.expression().code();
            let is_assign = code.strip_suffix("assign").is_some_and(|before| {
                !before.ends_with(|last: char| last.is_ascii_alphanumeric() || last == '_')
            });
            is_assign
                && arguments
                    .first()
                    .and_then(|first| self.type_at(first).symbol())
                    .is_some_and(|symbol| symbol.name() == "RegExp")
        };
        if may_have_exec() {
            names.push("exec".into());
        }
        if names.is_empty() || !self.calls_naming(node) {
            return vec![];
        }
        let functions = |argument: Node<'a>| {
            let mut targets = if self.may_be_function(argument) {
                self.functions_of(argument, None).to_vec()
            } else {
                vec![]
            };
            targets.extend(self.functions_inside(argument, None).iter().cloned());
            if targets.iter().any(Target::is_unresolved) && !self.has_function(argument) {
                targets.retain(|target| !target.is_unresolved());
            }
            HiddenFunction::among(argument, targets).map(|hidden| HiddenFunction {
                names: names.clone(),
                ..hidden
            })
        };
        // The object itself does not become the property.
        let skipped = if self.defines_one(node) { 2 } else { 0 };
        arguments
            .iter()
            .skip(skipped)
            .filter_map(functions)
            .collect()
    }

    /// Whether this is `Object.defineProperty(object, name, description)`.
    fn defines_one(self, call: Node<'a>) -> bool {
        let targets = self.callee_of(call, None).targets;
        let is_define = |target: &Target<'a>| {
            target.declaration().is_some_and(|declaration| {
                declaration.body().is_none()
                    && matches!(
                        &*self.name_of(declaration),
                        "ObjectConstructor.defineProperty" | "Reflect.defineProperty"
                    )
            })
        };
        let mut arguments = call.arguments().iter();
        !targets.is_empty()
            && targets.iter().all(is_define)
            && !is_indirect(call)
            && !arguments.any(|each| each.is(K::SpreadElement))
    }

    /// Whether a call can give an object a property with a name that it gets.
    fn calls_naming(self, call: Node<'a>) -> bool {
        self.callee_of(call, None).targets.iter().any(|target| {
            target.declaration().is_some_and(|declaration| {
                self.context_of(declaration.file).gives_names(declaration)
            })
        })
    }

    /// Whether a function can give an object a property with a name that it gets.
    fn gives_names(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.implicit.gives_names;
        let Some(body) = declaration.body() else {
            return matches!(
                &*self.name_of(declaration),
                "ObjectConstructor.assign"
                    | "ObjectConstructor.defineProperty"
                    | "Reflect.defineProperty"
                    | "Reflect.set"
            );
        };
        // A function that calls itself is judged by what else it does.
        let find = || {
            let mut answer = false;
            body.visit(&mut |node| {
                answer = answer
                    || assignment_targets(node)
                        .into_iter()
                        .map(unwrap)
                        .any(|target| {
                            target.is(K::ElementAccessExpression)
                                && self.constant_name(target.argument_expression()).is_none()
                        })
                    || (node.is(K::ComputedPropertyName)
                        && self.constant_name(node.expression()).is_none())
                    || (node.is(K::CallExpression)
                        && node.arguments().len() > 1
                        && self.calls_naming(node));
                if answer { Visit::Skip } else { Visit::Continue }
            });
            answer
        };
        known.get_unless(declaration, || false, find)
    }

    /// The functions in the handler of a proxy, which any use of the proxy can run.
    fn traps_in(self, node: Node<'a>) -> Option<Vec<HiddenFunction<'a>>> {
        let places = self
            .declarations_called(node)
            .into_iter()
            .flatten()
            .filter_map(|declaration| self.builtin_in(node, declaration))
            .filter_map(|builtin| builtin.implicit.as_ref().map(|each| each.traps.clone()))
            .find(|traps| !traps.is_empty())?;
        let handler = objects_at(node, &places, None).first().copied().flatten();
        let found = handler
            .and_then(|handler| self.object_literal_of(handler))
            .and_then(|object| {
                let trap_of = |property: Node<'a>| {
                    let (value, name) = (value_of_property(property)?, property.name()?);
                    // What it gives for a property can be another function than the type says.
                    let is_safe = gives_no_property(name.code())
                        || self.gives_no_functions(value)
                        // Then `closed.rs` counts what it gives for every name.
                        || self.is_closed();
                    // A value without a type can be any function.
                    let is_known = value.kind().is_function_like() || self.is_callable(value);
                    (is_safe && is_known).then(|| HiddenFunction::new(name, Some(value)))
                };
                object.properties().iter().map(trap_of).collect()
            });
        Some(found.unwrap_or_else(|| vec![HiddenFunction::new(node.expression(), None)]))
    }

    fn gives_no_functions(self, trap: Node<'a>) -> bool {
        fn is_safe(r#type: Type) -> bool {
            if r#type.is_union_or_intersection() {
                return r#type.types().iter().all(|&part| is_safe(part));
            }
            !r#type.has_flags(
                type_flags::ANY
                    | type_flags::UNKNOWN
                    | type_flags::OBJECT
                    | type_flags::NON_PRIMITIVE
                    | type_flags::INSTANTIABLE,
            )
        }
        let signatures = self.type_at(trap).call_signatures().iter();
        signatures.copied().all(|each| is_safe(each.return_type()))
    }

    fn hidden_function_of(self, member: Node<'a>) -> Option<HiddenFunction<'a>> {
        let site = member.name()?;
        let found = |value| {
            let names = match (member.kind(), self.hidden_name_of(site)) {
                (K::GetAccessor, name) => name.map(getter_of),
                (K::SetAccessor, name) => name.map(setter_of),
                _ => Some(self.name_or_any(site)),
            };
            Some(HiddenFunction {
                names: names.into_iter().collect(),
                ..HiddenFunction::new(site, Some(value))
            })
        };
        if is_accessor(member) {
            return member.body().and_then(|_| found(member));
        }
        let is_exec = is_class_like(member.outer())
            && self.hidden_name_of(site) == Some("exec")
            && self.replaces_exec(member.outer(), site);
        if !is_exec && !self.is_hidden_name(key_of(site)) {
            return None;
        }
        match member.kind() {
            K::MethodDeclaration => member.body().and_then(|_| found(member)),
            K::PropertyAssignment | K::PropertyDeclaration => found(member.initializer()?),
            K::ShorthandPropertyAssignment => found(site),
            _ => None,
        }
    }

    /// The getters and setters in `Object.defineProperty(box, "size", { get })`.
    fn descriptors_in(self, node: Node<'a>) -> Vec<HiddenFunction<'a>> {
        // The type tells which function it is, also under another name. Only without a type, there is more to find out.
        let mut called: Vec<Node<'a>> = vec![];
        if !self.type_at(node.expression()).is_any() {
            called.extend(self.declarations_called(node).into_iter().flatten());
        }
        if called.is_empty() {
            let targets = self.callee_of(node, None).targets;
            called.extend(targets.iter().filter_map(Target::declaration));
        }
        // `Object.defineProperty.call(Object, box, "size", { get })`
        let is_through_call = node.is(K::CallExpression)
            && is_indirect(node)
            && member_name(unwrap(node.expression())) == "call";
        if is_through_call {
            let function = unwrap(node.expression()).expression();
            let targets = self.evaluate(function, None).targets;
            called.extend(targets.iter().filter_map(Target::declaration));
        }
        let arguments: Vec<_> = node
            .arguments()
            .iter()
            .skip(usize::from(is_through_call))
            .collect();
        let mut found = vec![];
        for declaration in called {
            if declaration.body().is_some() {
                continue;
            }
            match &*self.name_of(declaration) {
                "ObjectConstructor.defineProperty" | "Reflect.defineProperty" => {
                    if let (Some(object), Some(key), Some(description)) =
                        (arguments.first(), arguments.get(1), arguments.get(2))
                    {
                        found.extend(self.descriptors_of_one(*object, *key, *description));
                    }
                }
                "ObjectConstructor.defineProperties" | "ObjectConstructor.create" => {
                    let descriptions = arguments.get(1).into_iter();
                    found.extend(descriptions.flat_map(|each| self.descriptors_of_all(*each)));
                }
                _ => {}
            }
        }
        found
    }

    fn descriptors_of_one(
        self,
        object: Node<'a>,
        key: Node<'a>,
        description: Node<'a>,
    ) -> Vec<HiddenFunction<'a>> {
        let name = self.hidden_name_of(key);
        let mut found = if self.has_only_data(description) {
            vec![]
        } else {
            self.described_by(description, name)
        };
        if self.replaces_exec(object, key) {
            found.extend(self.value_in(description, &"exec".into()));
        } else if name.is_none() && self.is_hidden_name(key) {
            found.extend(self.value_in(description, &ANY));
        }
        found
    }

    /// `Object.defineProperties(box, { size: { get } })`
    fn descriptors_of_all(self, descriptions: Node<'a>) -> Vec<HiddenFunction<'a>> {
        let object = unwrap(descriptions);
        let is_plain = object.is(K::ObjectLiteralExpression)
            && object
                .properties()
                .iter()
                .all(|property| property.is(K::PropertyAssignment));
        if !is_plain {
            return self.described_by(descriptions, None);
        }
        let mut found = vec![];
        for property in object.properties().iter() {
            let (Some(name), Some(description)) = (property.name(), property.initializer()) else {
                continue;
            };
            found.extend(self.described_by(description, self.hidden_name_of(name)));
            if self.is_hidden_name(key_of(name)) {
                found.extend(self.value_in(description, &self.name_or_any(name)));
            }
        }
        found
    }

    /// Whether this describes one property that has a value, as in `{ value: { ... }, enumerable: false }`.
    fn has_only_data(self, description: Node<'a>) -> bool {
        let object = unwrap(description);
        object.is(K::ObjectLiteralExpression)
            && object.properties().iter().all(|property| {
                !is_accessor(property)
                    && property
                        .name()
                        .and_then(|name| self.hidden_name_of(name))
                        .is_some_and(|name| {
                            matches!(name, "value" | "writable" | "enumerable" | "configurable")
                        })
            })
    }

    /// The method in `{ value: f }`.
    fn value_in(self, description: Node<'a>, name: &HiddenName) -> Vec<HiddenFunction<'a>> {
        let Some(object) = self.object_literal_of(description) else {
            return vec![];
        };
        let is_value = |property: &Node<'a>| {
            property
                .name()
                .is_some_and(|name| self.hidden_name_of(name) == Some("value"))
        };
        let properties = object.properties().iter().filter(is_value);
        properties
            .filter_map(value_of_property)
            .map(|value| HiddenFunction::of(value).named(name.clone()))
            .collect()
    }

    /// What runs for a property. With a name, its getter and setter are apart.
    fn described_by(self, description: Node<'a>, name: Option<&str>) -> Vec<HiddenFunction<'a>> {
        let among = |kind| HiddenFunction::among(description, self.accessors_of(description, kind));
        let Some(name) = name else {
            return among(AccessorKind::Either).into_iter().collect();
        };
        let getter = among(AccessorKind::Get).map(|found| found.named(getter_of(name)));
        let setter = among(AccessorKind::Set).map(|found| found.named(setter_of(name)));
        getter.into_iter().chain(setter).collect()
    }
}
