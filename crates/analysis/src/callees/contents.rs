//! The functions inside of objects and lists.

use crate::ownership::{Written, is_deferred};
use pure_typescript::{Memory, Node, SyntaxKind as K, Visit, modifier_flags, type_flags};

use super::{Environment, NamesCalled, Target, Targets, Value, is_accessor, unique};
use crate::builtins::Returns;
use crate::context::Context;
use crate::effects::Place;
use crate::paths::installed_at;
use crate::syntax::{
    function_around, is_class_like, is_indirect, is_property_or_element, is_string_literal_like,
    outermost, unwrap,
};

/// Stands for the name of a getter or setter in an object that describes a property.
pub const DESCRIBED: &str = "@descriptor";

#[derive(Default)]
pub struct ContentMemory<'a> {
    inside: Memory<Node<'a>, Targets<'a>>,
    inside_for: Memory<(Environment<'a>, Node<'a>), Targets<'a>>,
    copies: Memory<Node<'a>, bool>,
    /// What is inside of the results of calls.
    pub returned: Memory<(Option<Environment<'a>>, Node<'a>), Option<Targets<'a>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccessorKind {
    Get,
    Set,
    Either,
}

impl AccessorKind {
    fn includes(self, name: &str) -> bool {
        match self {
            Self::Get => name == "get",
            Self::Set => name == "set",
            Self::Either => true,
        }
    }
}

fn is_accessor_name(name: &str) -> bool {
    matches!(name, "get" | "set")
}

fn is_data_in_descriptor(name: &str) -> bool {
    matches!(
        name,
        "value" | "writable" | "enumerable" | "configurable" | "key"
    )
}

/// Whether the callbacks of this standard function only choose from what was there.
fn chooses(name: &str) -> bool {
    let method = name.rsplit_once('.').map_or("", |(_, method)| method);
    matches!(
        method,
        "every" | "filter" | "groupBy" | "some" | "sort" | "toSorted"
    ) || method.starts_with("find")
}

/// Whether code sets properties of which the names are not in the code, as in `Object.assign(box, options)`.
pub fn has_copy<'a>(file: Node<'a>, is_known: impl Fn(Node<'a>) -> bool) -> bool {
    let is_literal = |node: Node<'a>| unwrap(node).is(K::ObjectLiteralExpression);
    let is_copy = |node: Node<'a>| {
        if !node.is(K::CallExpression) || !node.expression().is(K::PropertyAccessExpression) {
            return false;
        }
        let Some(method) = node.expression().name().map(|name| name.text()) else {
            return false;
        };
        if !matches!(method, "assign" | "defineProperties" | "defineProperty") {
            return false;
        }
        let arguments = node.arguments();
        let is_new = arguments.first().is_some_and(|target| {
            is_literal(target) || unwrap(target).is(K::NewExpression) || is_known(target)
        });
        !is_new
            && match method {
                "assign" => arguments.iter().skip(1).any(|source| !is_literal(source)),
                "defineProperty" => !arguments.get(1).is_some_and(is_string_literal_like),
                _ => true,
            }
    };
    let mut is_found = false;
    file.visit(&mut |node| {
        is_found = is_found || is_copy(node);
        if is_found {
            Visit::Skip
        } else {
            Visit::Continue
        }
    });
    is_found
}

/// Something that a variable for a description of properties gets.
struct Described<'a> {
    name: Option<&'a str>,
    value: Node<'a>,
}

enum Descriptors<'a> {
    /// Other code could give it a getter or setter.
    Unknown,
    These(Vec<Described<'a>>),
}

/// Whether no other code gets the value of an expression: `item = items[0];`, or `if (item = items[0])`.
fn is_value_unused(expression: Node) -> bool {
    let whole = outermost(expression);
    let parent = whole.outer();
    match parent.kind() {
        K::ExpressionStatement | K::IfStatement => true,
        K::ConditionalExpression => parent.condition() == whole,
        K::BinaryExpression => {
            parent.operator() == K::AmpersandAmpersandToken && parent.left() == whole
        }
        _ => false,
    }
}

impl<'a> Context<'a> {
    /// For `box.run`, where `box` is always the same `new Box()`, what the class sets `run` to.
    pub fn field_of(self, expression: Node<'a>, name: &str) -> Option<Node<'a>> {
        let node = unwrap(expression);
        if !node.is(K::Identifier) {
            return None;
        }
        let variable = self
            .symbol_of(node)?
            .value_declaration()
            .filter(|&variable| {
                variable.is(K::VariableDeclaration) && self.keeps_initial_value(variable)
            })?;
        let created = unwrap(variable.initializer()?);
        if !created.is(K::NewExpression) {
            return None;
        }
        let declaration = self.class_of(created.expression())?;
        // Inside a function, it could use what was passed to that.
        if declaration.file.is_declaration_file() || function_around(declaration).is_some() {
            return None;
        }
        let field = declaration.members().iter().find(|member| {
            member
                .name()
                .is_some_and(|own| own.is(K::Identifier) && own.text() == name)
        })?;
        let is_static = field.combined_modifier_flags() & modifier_flags::STATIC != 0;
        if !field.is(K::PropertyDeclaration) || is_static {
            return None;
        }
        let value = field.initializer()?;
        // `new Box()` can give another object than one of this class.
        let gives_other = declaration
            .members()
            .iter()
            .any(|member| member.is(K::Constructor) && !self.returned_by(member).is_empty());
        if gives_other {
            return None;
        }
        let mut files = vec![node.file];
        for file in [variable.file, declaration.file] {
            if !files.iter().any(|&other| std::ptr::eq(other, file)) {
                files.push(file);
            }
        }
        // Only its own file is searched for the code of a package.
        if files.len() > 1
            && files
                .iter()
                .any(|file| installed_at(&file.file_name).is_some())
        {
            return None;
        }
        let is_set = files
            .into_iter()
            .any(|file| self.is_rewritten(file, name) || self.may_copy_into(file.root()));
        (!is_set).then_some(value)
    }

    /// The class that a name stands for, also in `const Box = class { ... }`.
    pub fn class_of(self, expression: Node<'a>) -> Option<Node<'a>> {
        let node = unwrap(expression);
        if node.is(K::ClassExpression) {
            return Some(node);
        }
        if !node.is(K::Identifier) {
            return None;
        }
        let declaration = self.symbol_of(node)?.value_declaration()?;
        if is_class_like(declaration) {
            let is_replaced =
                declaration.is(K::ClassDeclaration) && self.is_assigned_variable(declaration);
            return (!is_replaced).then_some(declaration);
        }
        if !declaration.is(K::VariableDeclaration) || !self.keeps_initial_value(declaration) {
            return None;
        }
        declaration
            .initializer()
            .map(unwrap)
            .filter(|value| value.is(K::ClassExpression))
    }

    /// The same as `has_copy` for all files of the project, or for one of a package.
    fn may_copy_into(self, file: Node<'a>) -> bool {
        let one = [file];
        let files = if installed_at(&file.file.file_name).is_some() {
            &one
        } else {
            self.own_files()
        };
        let known = &self.data().callees.contents.copies;
        files
            .iter()
            .any(|&other| known.get(other, || has_copy(other, |_| false)))
    }

    /// The value of a property in an object that is written in place.
    pub fn property_of(self, object: Node<'a>, name: &str) -> Option<Node<'a>> {
        let name_of = |property: Node<'a>| self.name_written(property.name()?);
        // A later property or spread replaces this one.
        let last = object
            .properties()
            .iter()
            .filter(|&property| name_of(property).is_none_or(|own| own == name))
            .last()?;
        name_of(last)?;
        match last.kind() {
            K::ShorthandPropertyAssignment => last.name(),
            K::PropertyAssignment => last.initializer(),
            _ => None,
        }
    }

    /// What something inside of an object or list can be.
    pub fn inside(self, expression: Node<'a>, env: Option<&Environment<'a>>) -> Value<'a> {
        let node = unwrap(expression);
        let is_literal = matches!(
            node.kind(),
            K::ObjectLiteralExpression | K::ArrayLiteralExpression
        );
        let targets = if is_literal {
            self.functions_inside(node, env)
        } else {
            self.functions_behind(node, env).into()
        };
        if targets.is_empty() {
            Value::unresolved()
        } else {
            Value::from(targets)
        }
    }

    /// For a standard function that returns what is in the object it is called on, or in its arguments: those.
    pub fn passed_on_by(self, call: Node<'a>, declaration: Node<'a>) -> Option<Vec<Node<'a>>> {
        let builtin = self.builtin_in(call, declaration)?;
        if builtin.described.is_some() || is_indirect(call) {
            return None;
        }
        let is_passed = !builtin.shares.is_empty()
            || matches!(
                builtin.returns,
                Some(Returns::Inside | Returns::Place(Place::This | Place::At(_)))
            );
        let (callbacks, others): (Vec<_>, Vec<_>) = call
            .arguments()
            .iter()
            .partition(|&argument| builtin.is_callback_at(call, argument));
        if !is_passed || (!callbacks.is_empty() && !chooses(&builtin.name)) {
            return None;
        }
        let method = unwrap(call.expression());
        let object = is_property_or_element(method).then(|| method.expression());
        Some(object.into_iter().chain(others).collect())
    }

    /// Every function in an object or list, also deeper inside.
    pub fn functions_inside(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Targets<'a> {
        let memory = &self.data().callees.contents;
        let unresolved = || [Target::Unresolved].into();
        let find = || {
            if self.is_out_of_time() {
                return unresolved();
            }
            self.find_functions_inside(expression, env).into()
        };
        match env {
            Some(env) => {
                let key = (env.clone(), expression);
                memory.inside_for.get_or(key, unresolved, find)
            }
            None => memory.inside.get_or(expression, unresolved, find),
        }
    }

    fn find_functions_inside(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        let node = unwrap(expression);
        let inside = |value: Node<'a>| self.functions_inside(value, env).to_vec();
        let element = |value: Node<'a>| self.functions_of_part(value, env);
        match node.kind() {
            K::ObjectLiteralExpression => {
                let of_property = |property: Node<'a>| match property.kind() {
                    K::SpreadAssignment => inside(property.expression()),
                    K::PropertyAssignment => property.initializer().map_or_else(Vec::new, element),
                    K::ShorthandPropertyAssignment => {
                        property.name().map_or_else(Vec::new, element)
                    }
                    K::MethodDeclaration => vec![Target::of(property)],
                    _ => vec![Target::Unresolved],
                };
                return node.properties().iter().flat_map(of_property).collect();
            }
            K::ArrayLiteralExpression => {
                let of_element = |value: Node<'a>| match value.kind() {
                    K::SpreadElement => inside(value.expression()),
                    _ => element(value),
                };
                return node.elements().iter().flat_map(of_element).collect();
            }
            K::SpreadElement => return inside(node.expression()),
            _ => {}
        }
        if let Some(methods) = self.methods_given_by(node) {
            let of_method = |method: Node<'a>| {
                if method.kind().is_function_like() {
                    vec![Target::of(method)]
                } else {
                    element(method)
                }
            };
            return methods.into_iter().flat_map(of_method).collect();
        }
        let r#type = self.type_at(node);
        // The type of `options` in `(options = {}) => ...` only tells about the default.
        let may_hold = self.holds_functions(r#type, true)
            || (self.is_guessed(node) && !self.is_primitive(node));
        if !may_hold || (r#type.is_any() && self.is_plain_function(node, env)) {
            return vec![];
        }
        self.functions_behind(node, env)
    }

    /// What a part of an object or list can be, if that is a function, and what is inside of it.
    pub fn functions_of_part(
        self,
        value: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        if self.is_callable(value) {
            return self.evaluate(value, env).all().to_vec();
        }
        if self.is_primitive(value) && self.is_hidden_callback(value) {
            return vec![Target::Unresolved];
        }
        let inside = self.functions_inside(value, env);
        if self.is_primitive(value) || self.is_data_in(value, env) {
            return inside.to_vec();
        }
        // It can be a function itself, of which nothing is inside: the type may not tell, as `any`
        // and `{ length: number }`.
        const UNKNOWN: u32 = type_flags::ANY | type_flags::UNKNOWN | type_flags::TYPE_PARAMETER;
        let is_unknown = self.type_at(value).has_flags(UNKNOWN);
        let itself = self.evaluate(value, env).all();
        let functions = itself
            .iter()
            .filter(|target| is_unknown || target.function().is_some());
        unique(inside.iter().chain(functions).cloned())
    }

    /// The getters and setters in an object that describes properties: `f` in
    /// `{ get: f }` and in `{ size: { get: f } }`. Its other functions do not run.
    pub fn accessors_inside(self, expression: Node<'a>) -> Vec<Target<'a>> {
        self.accessors_of(expression, AccessorKind::Either)
    }

    pub fn accessors_of(self, expression: Node<'a>, meant: AccessorKind) -> Vec<Target<'a>> {
        self.accessors_after(expression, meant, &[])
    }

    fn accessors_after(
        self,
        expression: Node<'a>,
        meant: AccessorKind,
        seen: &[Node<'a>],
    ) -> Vec<Target<'a>> {
        let node = unwrap(expression);
        if self.is_primitive(node) {
            return vec![];
        }
        let inside = |value: Node<'a>| self.accessors_after(value, meant, seen);
        let all = |value: Node<'a>| self.evaluate(value, None).all().to_vec();
        let is_data = |name: &str, value: Node<'a>| {
            is_data_in_descriptor(name) && !unwrap(value).is(K::ObjectLiteralExpression)
        };
        if node.is(K::ObjectLiteralExpression) {
            let of_property = |property: Node<'a>| {
                if property.is(K::SpreadAssignment) {
                    return inside(property.expression());
                }
                let name = property.name().and_then(|name| self.hidden_name_of(name));
                let is_getter_or_setter = name.is_none_or(is_accessor_name);
                if is_getter_or_setter && name.is_some_and(|name| !meant.includes(name)) {
                    return vec![];
                }
                if is_accessor(property) || property.is(K::MethodDeclaration) {
                    return match (is_getter_or_setter, is_accessor(property)) {
                        (false, _) => vec![],
                        (true, true) => vec![Target::Unresolved],
                        (true, false) => vec![Target::of(property)],
                    };
                }
                let value = if property.is(K::PropertyAssignment) {
                    property.initializer()
                } else {
                    property.name()
                };
                match (value, name) {
                    (Some(value), _) if is_getter_or_setter => all(value),
                    (Some(value), Some(name)) if is_data(name, value) => vec![],
                    (Some(value), _) => inside(value),
                    (None, _) => vec![Target::Unresolved],
                }
            };
            return node.properties().iter().flat_map(of_property).collect();
        }
        if node.is(K::ArrayLiteralExpression) {
            let elements = node.elements().iter().map(|element| {
                if element.is(K::SpreadElement) {
                    element.expression()
                } else {
                    element
                }
            });
            return elements.flat_map(inside).collect();
        }
        if let Some(branches) = self.branches_of(node) {
            return branches.into_iter().flat_map(inside).collect();
        }
        match self.accessors_put_in(node) {
            Some(Descriptors::Unknown) => return vec![Target::Unresolved],
            Some(Descriptors::These(values)) if seen.len() < 5 => {
                let seen = [seen, &[node]].concat();
                let next = |value: Node<'a>| self.accessors_after(value, meant, &seen);
                let of_value = |Described { name, value }: Described<'a>| match name {
                    None => next(value),
                    Some(name) if is_accessor_name(name) => {
                        if meant.includes(name) {
                            all(value)
                        } else {
                            vec![]
                        }
                    }
                    Some(name) if is_data(name, value) => vec![],
                    Some(_) => next(value),
                };
                return values.into_iter().flat_map(of_value).collect();
            }
            _ => {}
        }
        if let Some(literal) = self.object_literal_of(node) {
            return inside(literal);
        }
        if node.is(K::CallExpression)
            && seen.len() < 5
            && let Some(made) = self.accessors_made_by(node, meant, seen)
        {
            return made;
        }
        if self.copies_descriptor(node) {
            return vec![];
        }
        // `Object.assign(description, { value: name })`
        if node.is(K::CallExpression) && self.is_object_assign(node) {
            let parts = node.arguments().iter().map(|part| {
                if part.is(K::SpreadElement) {
                    part.expression()
                } else {
                    part
                }
            });
            return parts.flat_map(inside).collect();
        }
        let names = NamesCalled::of(&["get", "set"]);
        let methods = self.methods_inside(node, &names);
        let mut found: Vec<_> = methods.into_iter().map(|method| method.target).collect();
        found.extend(self.functions_inside(node, None).iter().map(|target| {
            let mut target = target.clone();
            if let Target::Parameter(target) = &mut target
                && target.is_inside
            {
                target.name = Some(DESCRIBED);
            }
            target
        }));
        found
    }

    /// What a variable stands for, and what it gets later, by name:
    /// `var item = items[i]; item.writable = true;`. `None` if it is not such a variable.
    fn accessors_put_in(self, variable: Node<'a>) -> Option<Descriptors<'a>> {
        if !variable.is(K::Identifier) {
            return None;
        }
        let declaration = self
            .symbol_of(variable)?
            .value_declaration()
            .filter(|&each| {
                each.is(K::VariableDeclaration)
                    && (each.initializer().is_some() || self.has_assignments(each))
            })?;
        let Some(values) = self.values_of(variable, declaration) else {
            return Some(Descriptors::Unknown);
        };
        let mut found: Vec<_> = values
            .into_iter()
            .map(|value| Described { name: None, value })
            .collect();
        for &reference in self.references_to(declaration).iter() {
            if reference.outer() == declaration || reference == variable {
                continue;
            }
            // `values_of` has what is assigned to the variable itself.
            let place = outermost(reference);
            let is_assigned = place.outer().is(K::BinaryExpression)
                && place.outer().operator() == K::EqualsToken
                && place.outer().left() == place
                && is_value_unused(place.outer());
            if is_assigned {
                continue;
            }
            let writes = match self.written_by(reference) {
                Written::Nothing => continue,
                Written::Unknown => return Some(Descriptors::Unknown),
                Written::These(writes) => writes,
            };
            for write in writes {
                let is_object = write
                    .value
                    .is_some_and(|value| unwrap(value).is(K::ObjectLiteralExpression));
                if write.name.is_some_and(is_data_in_descriptor) && !is_object {
                    continue;
                }
                match (write.name, write.value) {
                    (Some(name), Some(value)) if !write.is_new_function => {
                        found.push(Described {
                            name: Some(name),
                            value,
                        });
                    }
                    _ => return Some(Descriptors::Unknown),
                }
            }
        }
        Some(Descriptors::These(found))
    }

    /// The same for `describe(f)`, if `describe` is `(get) => ({ get })`.
    fn accessors_made_by(
        self,
        call: Node<'a>,
        meant: AccessorKind,
        seen: &[Node<'a>],
    ) -> Option<Vec<Target<'a>>> {
        let declaration = self.direct_callee(call).filter(|&declaration| {
            declaration.body().is_some()
                && !is_deferred(declaration)
                && !seen.contains(&declaration)
        })?;
        let own = self.context_of(declaration.file);
        let seen = [seen, &[declaration]].concat();
        let made: Vec<_> = self
            .returned_by(declaration)
            .iter()
            .flat_map(|&value| own.accessors_after(value, meant, &seen))
            .collect();
        let count = made.len();
        let mut found: Vec<_> = made
            .into_iter()
            .filter(|target| target.parameter().is_none())
            .collect();
        if found.len() < count {
            for argument in call.arguments().iter() {
                if self.may_be_passed_function(argument, None) {
                    found.extend(self.functions_of(argument, None).iter().cloned());
                }
                found.extend(self.functions_inside(argument, None).iter().cloned());
            }
        }
        Some(found)
    }

    fn is_object_assign(self, call: Node<'a>) -> bool {
        let targets = self.callee_of(call, None).targets;
        matches!(&*targets, [Target::Function(function)]
            if function.declaration.body().is_none()
                && &*self.name_of(function.declaration) == "ObjectConstructor.assign")
    }

    /// `Object.getOwnPropertyDescriptor(object, key)`: the getters in it are those of an object that was looked at where it was created.
    fn copies_descriptor(self, node: Node<'a>) -> bool {
        if !node.is(K::CallExpression) {
            return false;
        }
        let targets = self.callee_of(node, None).targets;
        let [Target::Function(function)] = &*targets else {
            return false;
        };
        function.declaration.body().is_none()
            && matches!(
                &*self.name_of(function.declaration),
                "ObjectConstructor.getOwnPropertyDescriptor"
                    | "ObjectConstructor.getOwnPropertyDescriptors"
                    | "Reflect.getOwnPropertyDescriptor"
                    | "Reflect.getOwnPropertyDescriptors"
            )
    }
}
