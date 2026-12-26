//! The methods that an object has through its class or type, and those that code adds to it.

use std::cell::RefCell;
use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Memory, Node, Symbol, SyntaxKind as K, Type, symbol_flags, type_flags};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use super::values::key_of;
use super::writes::ReplacingWrite;
use super::{DESCRIBED, Environment, Target, contents_of_type};
use crate::context::Context;
use crate::inherited::is_of_every_function;
use crate::syntax::{
    is_class_like, is_function_literal, is_javascript, is_property_or_element, unwrap,
};
use crate::trust::name_of_declaration;

#[derive(Default)]
pub struct MethodMemory<'a> {
    /// Whether a function has properties that can be functions.
    has_functions: Memory<Node<'a>, bool>,
    /// The methods in what has a type.
    inside: Memory<Wanted<'a>, Rc<[PassedMethod<'a>]>>,
}

/// Which methods of a type are meant.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Wanted<'a> {
    r#type: Type<'a>,
    /// `None` for all.
    names: Option<Vec<CalledName<'a>>>,
    is_part: bool,
}

/// A method of an object that is passed, and that object, unless it is only inside of what is passed.
#[derive(Clone, Debug)]
pub struct PassedMethod<'a> {
    pub target: Target<'a>,
    pub object: Option<Node<'a>>,
}

impl<'a> From<Target<'a>> for PassedMethod<'a> {
    fn from(target: Target<'a>) -> Self {
        Self {
            target,
            object: None,
        }
    }
}

impl PassedMethod<'_> {
    pub fn unresolved() -> Self {
        Target::Unresolved.into()
    }
}

/// The name of a method that is called.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct CalledName<'a> {
    pub name: &'a str,
    /// Whether it is called on something inside of the argument, and not only on the argument itself.
    pub is_of_part: bool,
}

impl<'a> CalledName<'a> {
    pub fn of(name: &'a str) -> Self {
        Self {
            name,
            is_of_part: false,
        }
    }

    pub fn in_part(self) -> Self {
        Self {
            is_of_part: self.name != DESCRIBED,
            ..self
        }
    }
}

/// The names of the methods that are called of something.
#[derive(Clone, Debug)]
pub enum NamesCalled<'a> {
    /// It is not clear which.
    Any,
    Some(IndexSet<CalledName<'a>, FxBuildHasher>),
}

impl<'a> NamesCalled<'a> {
    pub fn of(names: &[&'a str]) -> Self {
        Self::Some(names.iter().copied().map(CalledName::of).collect())
    }

    fn has(&self, name: CalledName) -> bool {
        match self {
            Self::Any => false,
            Self::Some(names) => names.iter().any(|&each| each == name),
        }
    }

    fn is_description(&self) -> bool {
        self.has(CalledName::of(DESCRIBED))
    }

    /// Whether it is about an object, or about what is inside of that.
    fn is_meant_in(&self, name: &str, is_part: bool) -> bool {
        matches!(self, Self::Any)
            || !is_part
            || self.is_description()
            || self.has(CalledName::of(name).in_part())
    }
}

/// Whether all methods of this type are known: they do nothing else than change the object itself.
fn is_data_structure(name: &str) -> bool {
    matches!(
        name,
        "Array"
            | "ArrayBuffer"
            | "BigInt64Array"
            | "BigUint64Array"
            | "Boolean"
            | "DataView"
            | "Date"
            | "Float16Array"
            | "Float32Array"
            | "Float64Array"
            | "Int16Array"
            | "Int32Array"
            | "Int8Array"
            | "Map"
            | "Number"
            | "Promise"
            | "ReadonlyArray"
            | "ReadonlyMap"
            | "ReadonlySet"
            | "RegExp"
            | "Set"
            | "String"
            | "Uint16Array"
            | "Uint32Array"
            | "Uint8Array"
            | "Uint8ClampedArray"
            | "WeakMap"
            | "WeakSet"
    )
}

fn is_method(property: Symbol) -> bool {
    property.has_flags(symbol_flags::METHOD)
}

/// Looks for the methods with some names.
struct Search<'a, 'n> {
    context: Context<'a>,
    meant: &'n NamesCalled<'a>,
    /// Those names, without the ones that are only for a part.
    names: Option<Vec<&'a str>>,
    found: RefCell<Vec<PassedMethod<'a>>>,
    /// The types that were looked at, with how deep inside they were. `true` for a part.
    seen: RefCell<FxHashMap<(Type<'a>, bool), usize>>,
}

impl<'a> Search<'a, '_> {
    fn add(&self, method: PassedMethod<'a>) {
        self.found.borrow_mut().push(method);
    }

    fn add_all(&self, targets: impl IntoIterator<Item = Target<'a>>) {
        let methods = targets.into_iter().map(PassedMethod::from);
        self.found.borrow_mut().extend(methods);
    }

    fn add_method(&self, method: Symbol<'a>, object: Option<Node<'a>>) {
        let context = self.context;
        let with_object = |declaration: Node<'a>| PassedMethod {
            target: Target::of(declaration),
            object,
        };
        for &declaration in method.declarations() {
            if declaration.is(K::MethodDeclaration) {
                if declaration.outer().is(K::ObjectLiteralExpression) {
                    continue;
                }
                if declaration.body().is_some() {
                    self.add(with_object(declaration));
                    for each in context.overrides_of(declaration) {
                        self.add(with_object(each));
                    }
                    self.add_all(context.replacements_of(declaration, method));
                    continue;
                }
            }
            let is_signature = matches!(
                declaration.kind(),
                K::MethodSignature | K::MethodDeclaration | K::FunctionDeclaration
            );
            if !is_signature {
                // What is written in a property is in `functions_inside`, unless it was added to a function: `parse.strict = () => ...`.
                if !declaration.kind().is_expression() {
                    continue;
                }
                let functions = context.functions_of_symbol(method);
                if functions.is_empty() {
                    self.add(PassedMethod::unresolved());
                }
                for each in functions {
                    self.add(with_object(each));
                }
                continue;
            }
            match context.builtin_of(declaration) {
                Some(builtin) => {
                    let is_harmless = builtin.effects.is_empty() && builtin.mutates.is_empty();
                    // `body.apply(this, args)` calls `body`, which is counted as that.
                    let is_of_function = builtin.name.ends_with("Function.apply")
                        || builtin.name.ends_with("Function.call");
                    if !is_harmless && !is_of_function {
                        self.add(with_object(declaration));
                    }
                }
                None => self.add(PassedMethod::unresolved()),
            }
        }
    }

    fn visit_type(&self, r#type: Type<'a>, object: Option<Node<'a>>, depth: usize, is_part: bool) {
        let context = self.context;
        if r#type.is_union_or_intersection() {
            for &part in r#type.types() {
                self.visit_type(part, object, depth, is_part);
            }
            return;
        }
        if !r#type.has_flags(type_flags::OBJECT) || depth > 5 {
            return;
        }
        // From there, everything was found that can be found from here.
        let mut seen = self.seen.borrow_mut();
        let before = seen.entry((r#type, is_part)).or_insert(usize::MAX);
        if *before <= depth {
            return;
        }
        *before = depth;
        drop(seen);
        let symbol = r#type.symbol();
        // `Record<string, Guard>` is written in the standard library too, but has only what is passed to it.
        let is_standard = symbol.is_some_and(|symbol| {
            symbol.name() != "__type"
                && symbol.declarations().iter().any(|&declaration| {
                    declaration.file.is_declaration_file()
                        && context.is_standard_library(declaration)
                })
        });
        match &self.names {
            Some(names) => {
                for name in names {
                    self.visit_name(r#type, name, object, is_part);
                }
            }
            None if !is_standard => {
                for &property in r#type.properties() {
                    if is_method(property) {
                        self.add_method(property, object);
                    }
                }
            }
            None => {
                if !symbol.is_some_and(|symbol| is_data_structure(symbol.name())) {
                    self.add(PassedMethod::unresolved());
                }
            }
        }
        for &part in contents_of_type(r#type) {
            self.visit_type(part, None, depth + 1, true);
        }
        let is_function = context.is_function_type(r#type);
        if is_function {
            let is_declared = symbol.is_none_or(|symbol| {
                symbol
                    .value_declaration()
                    .is_some_and(|declaration| declaration.file.is_declaration_file())
            });
            if !is_declared {
                self.visit_added(r#type);
            }
        }
        if is_standard || is_function {
            return;
        }
        for &property in r#type.properties() {
            if !is_method(property) {
                self.visit_type(property.r#type(), None, depth + 1, true);
            }
        }
        for info in r#type.index_infos() {
            self.visit_type(info.value, None, depth + 1, true);
        }
    }

    fn visit_name(&self, r#type: Type<'a>, name: &'a str, object: Option<Node<'a>>, is_part: bool) {
        let context = self.context;
        let own = r#type.property(name);
        if let Some(method) = own {
            self.add_method(method, object);
        }
        if name.starts_with('[') {
            let is_it = |declaration: &Node<'a>| {
                name_of_declaration(*declaration).is_some_and(|own| own.code() == name)
            };
            for &method in r#type.properties() {
                if method.declarations().iter().any(is_it) {
                    self.add_method(method, object);
                }
            }
        }
        let owner = r#type
            .symbol()
            .and_then(|symbol| symbol.value_declaration());
        let Some(owner) = owner.filter(|owner| !owner.file.is_declaration_file()) else {
            return;
        };
        // A function is no description of a property, unless it visibly has a `get`.
        let is_absent = own.is_none();
        let is_literal = owner.is(K::ObjectLiteralExpression);
        let has_added = context.is_function_type(r#type)
            || (is_class_like(owner) && !r#type.construct_signatures().is_empty())
            || (is_absent && is_literal);
        let is_meant =
            self.meant.has(CalledName::of(name)) || (self.meant.is_description() && is_literal);
        if has_added && is_meant && self.meant.is_meant_in(name, is_part) {
            self.add_all(context.functions_added_to(owner, name, is_absent));
        }
    }

    /// `parse.modes = { strict: () => ... }`
    fn visit_added(&self, function: Type<'a>) {
        let context = self.context;
        for &property in function.properties() {
            for &declaration in property.declarations() {
                let Some(parent) = declaration.parent() else {
                    continue;
                };
                let value = if parent.is(K::BinaryExpression)
                    && is_property_or_element(unwrap(parent.left()))
                {
                    unwrap(parent.right())
                } else if parent.is(K::PropertyAccessExpression)
                    && parent.outer().is(K::BinaryExpression)
                    && parent.outer().left() == parent
                {
                    unwrap(parent.outer().right())
                } else {
                    continue;
                };
                if !is_function_literal(value)
                    && !context.is_callable(value)
                    && !context.is_primitive(value)
                    && property.name() != "prototype"
                {
                    self.add_all(context.functions_inside(value, None).iter().cloned());
                }
            }
        }
    }

    /// The methods in the type of an object. Many objects have the same type.
    fn found_in_type(
        &self,
        r#type: Type<'a>,
        object: Node<'a>,
        is_part: bool,
    ) -> Rc<[PassedMethod<'a>]> {
        let names = match self.meant {
            NamesCalled::Any => None,
            NamesCalled::Some(names) => Some(names.iter().copied().collect()),
        };
        let wanted = Wanted {
            r#type,
            names,
            is_part,
        };
        self.context.data().callees.methods.inside.get(wanted, || {
            let search = Self {
                names: self.names.clone(),
                found: RefCell::default(),
                seen: RefCell::default(),
                ..*self
            };
            search.visit_type(r#type, Some(object), 0, is_part);
            let mut found = search.found.into_inner();
            // An environment is only equal to itself, so what is inside of it does not matter.
            #[expect(clippy::mutable_key_type)]
            let mut known = FxHashSet::default();
            found.retain(|method| {
                let function = method.target.function();
                known.insert((
                    key_of(&method.target),
                    method.object.is_some(),
                    function.map(|own| (own.is_created, own.is_bound, own.env.clone())),
                ))
            });
            found.into()
        })
    }

    fn visit(&self, expression: Node<'a>, is_part: bool) {
        let node = unwrap(expression);
        match node.kind() {
            K::ArrayLiteralExpression => {
                for element in node.elements().iter() {
                    if element.is(K::SpreadElement) {
                        self.visit(element.expression(), true);
                    } else {
                        self.visit(element, true);
                    }
                }
            }
            K::ObjectLiteralExpression => {
                for property in node.properties().iter() {
                    match property.kind() {
                        K::PropertyAssignment => {
                            property
                                .initializer()
                                .into_iter()
                                .for_each(|value| self.visit(value, true));
                        }
                        K::ShorthandPropertyAssignment => {
                            property
                                .name()
                                .into_iter()
                                .for_each(|value| self.visit(value, true));
                        }
                        K::SpreadAssignment => self.visit(property.expression(), is_part),
                        _ => {}
                    }
                }
            }
            _ => {
                let found = self.found_in_type(self.context.type_at(node), node, is_part);
                self.found.borrow_mut().extend(found.iter().map(|method| {
                    let object = method.object.and(Some(node));
                    PassedMethod {
                        object,
                        ..method.clone()
                    }
                }));
            }
        }
    }
}

impl<'a> Context<'a> {
    /// The methods with these names that an object has through its class or type, also
    /// deeper inside. Functions in object literals and properties are in `functions_inside`.
    /// A function without types that gets the object can call any of them.
    pub fn methods_inside(
        self,
        expression: Node<'a>,
        meant: &NamesCalled<'a>,
    ) -> Vec<PassedMethod<'a>> {
        let names = match meant {
            NamesCalled::Any => None,
            NamesCalled::Some(all) => {
                let own = all
                    .iter()
                    .filter(|each| !each.is_of_part && each.name != DESCRIBED)
                    .map(|each| each.name);
                let mut names: Vec<_> = own.collect();
                if meant.is_description() {
                    for name in ["get", "set"] {
                        if !names.contains(&name) {
                            names.push(name);
                        }
                    }
                }
                Some(names)
            }
        };
        let search = Search {
            context: self,
            meant,
            names,
            found: RefCell::default(),
            seen: RefCell::default(),
        };
        if expression.is(K::SpreadElement) {
            search.visit(expression.expression(), true);
        } else {
            search.visit(expression, false);
        }
        search.found.into_inner()
    }

    /// Whether something may be the function, class or object that is written here.
    fn may_be_owner(self, expression: Option<Node<'a>>, owner: Node<'a>, depth: usize) -> bool {
        let Some(node) = expression.map(unwrap).filter(|_| depth <= 3) else {
            return true;
        };
        match node.kind() {
            K::ArrayLiteralExpression | K::NewExpression => return false,
            K::ClassExpression | K::ObjectLiteralExpression => return node == owner,
            _ if self.is_exports(node) => return false,
            _ if is_function_literal(node) => return node == owner,
            K::PropertyAccessExpression
                if node.name().is_some_and(|name| name.text() == "prototype") =>
            {
                return false;
            }
            // `keep({})`, with a function that returns what it gets
            K::CallExpression => {
                if let Some(given) = self.results_given_by(node) {
                    return given
                        .into_iter()
                        .any(|result| self.may_be_owner(Some(result), owner, depth + 1));
                }
            }
            _ => {}
        }
        if !node.is(K::Identifier) {
            return true;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some(declaration) = declaration.filter(|&declaration| declaration != owner) else {
            return true;
        };
        match declaration.kind() {
            K::FunctionDeclaration | K::ClassDeclaration => self.is_assigned_variable(declaration),
            K::VariableDeclaration => {
                declaration.initializer().is_none()
                    || !self.keeps_initial_value(declaration)
                    || self.may_be_owner(declaration.initializer(), owner, depth + 1)
            }
            K::Parameter => {
                let is_plain = declaration
                    .name()
                    .is_some_and(|name| name.is(K::Identifier))
                    && declaration.dot_dot_dot_token().is_none()
                    && !self.is_assigned_variable(declaration)
                    && !self.uses_arguments(declaration.outer());
                !is_plain
                    || self.arguments_anywhere(declaration).is_none_or(|passed| {
                        passed
                            .into_iter()
                            .any(|argument| self.may_be_owner(Some(argument), owner, depth + 1))
                    })
            }
            _ => true,
        }
    }

    /// What a function or class can have under this name, without TypeScript seeing it
    /// at that function: `Object.assign(parse, { strict })`, or `f.strict = strict`
    /// where `f` is a parameter. What is inside `parse.modes = { strict }` counts too.
    fn functions_added_to(self, owner: Node<'a>, name: &str, is_absent: bool) -> Vec<Target<'a>> {
        let writes = self.unclear_writes();
        let is_seen = |write: &ReplacingWrite<'a>| {
            let declaration = write
                .target
                .map(|target| unwrap(target.expression()))
                .filter(|object| object.is(K::Identifier))
                .and_then(|object| self.symbol_of(object)?.value_declaration());
            declaration.is_some_and(|declaration| {
                declaration == owner
                    || (declaration.is(K::VariableDeclaration)
                        && declaration.initializer().map(unwrap) == Some(owner))
            })
        };
        let object_of = |write: &ReplacingWrite<'a>| write.target.map(|target| target.expression());
        let mut added = vec![];
        for write in writes.by_name.get(name).into_iter().flatten() {
            let is_meant = (is_absent || !is_seen(write))
                && write.value.is_none_or(|value| self.may_be_function(value))
                && self.may_be_owner(object_of(write), owner, 0);
            if is_meant {
                match write.value {
                    Some(value) => added.extend(self.evaluate(value, None).all().iter().cloned()),
                    None => added.push(Target::Unresolved),
                }
            }
        }
        // `(parse as Modes).modes = { strict: () => ... }`
        let members = writes.members.get(name);
        for member in members.into_iter().flatten().filter(|_| is_absent) {
            let object = member.outer();
            let Some(assignment) = object.parent() else {
                continue;
            };
            let is_assigned = object.is(K::ObjectLiteralExpression)
                && assignment.is(K::BinaryExpression)
                && assignment.right() == object;
            if !is_assigned {
                continue;
            }
            let place = unwrap(assignment.left());
            if is_property_or_element(place)
                && self.may_be_owner(Some(place.expression()), owner, 0)
            {
                added.extend(self.functions_inside(object, None).iter().cloned());
            }
        }
        if is_of_every_function(name) {
            return added;
        }
        let may_have = |&source: &Node<'a>| self.type_at(source).property(name).is_some();
        let is_copied = members.is_some()
            && writes.copies.iter().any(|copy| {
                let has_name = match (&copy.sources, &copy.names) {
                    (Some(sources), _) => sources.iter().any(may_have),
                    (None, names) => names.as_ref().is_none_or(|names| names.contains(&name)),
                };
                has_name && self.may_be_owner(copy.target, owner, 0)
            });
        let is_unnamed = || {
            writes.unnamed.iter().any(|write| {
                write.value.is_none_or(|value| self.is_callable(value))
                    && self.may_be_owner(object_of(write), owner, 0)
            })
        };
        if is_copied || is_unnamed() {
            added.push(Target::Unresolved);
        }
        added
    }

    /// What else a method of a class can be, because something is assigned to it: `box.run = run`.
    fn replacements_of(self, definition: Node<'a>, method: Symbol<'a>) -> Vec<Target<'a>> {
        let name = method.name();
        let is_typed = !is_javascript(definition.file);
        let may_be_it = |object: Node<'a>| {
            if is_typed {
                self.may_be_object_with(Some(object), method)
            } else {
                self.may_be_object_in_javascript(object, method, 0)
            }
        };
        let mut found = vec![];
        for write in self
            .unclear_writes()
            .by_name
            .get(name)
            .into_iter()
            .flatten()
        {
            let is_other = write.value.is_none_or(|value| {
                unwrap(value) != definition
                    && self.may_be_function(value)
                    && !self.is_bound_to_itself(value, name)
            });
            let is_of_it = || {
                write
                    .target
                    .is_none_or(|target| may_be_it(target.expression()))
            };
            if !is_other || !is_of_it() {
                continue;
            }
            match write.value {
                Some(value) => found.extend(self.evaluate(value, None).all().iter().cloned()),
                None => found.push(Target::Unresolved),
            }
        }
        found
    }

    /// Whether an argument is a text or list of those, or was passed in itself, so that whoever did that has to make sure of it.
    pub fn may_hold_only_data(
        self,
        argument: Node<'a>,
        methods: &[PassedMethod<'a>],
        env: Option<&Environment<'a>>,
    ) -> bool {
        let is_passed_or_data =
            |target: &Target<'a>| matches!(target, Target::Parameter(_) | Target::Data);
        // `bind` of a function gives that function again.
        (!self.may_be_function(argument)
            || self.is_data_in(argument, env)
            || self
                .evaluate(argument, env)
                .targets
                .iter()
                .all(is_passed_or_data))
            && self
                .functions_inside(argument, env)
                .iter()
                .all(is_passed_or_data)
            && methods
                .iter()
                .all(|method| method.target.declaration().is_some() && !method.target.has_body())
    }

    /// Whether this is a `Map` or something like that, of which it is not known what is in it.
    pub fn is_unread_collection(self, argument: Node<'a>) -> bool {
        const COLLECTIONS: [&str; 4] = ["Map", "Set", "WeakMap", "WeakSet"];
        let r#type = self.type_at(argument);
        r#type
            .symbol()
            .is_some_and(|symbol| COLLECTIONS.contains(&symbol.name()))
            && !r#type
                .arguments()
                .iter()
                .all(|&part| self.is_data_type(part))
    }

    /// Whether an expression without a type is a function, and not an object that has functions.
    pub fn is_plain_function(self, node: Node<'a>, env: Option<&Environment<'a>>) -> bool {
        if !is_property_or_element(node)
            && !matches!(node.kind(), K::Identifier | K::CallExpression)
        {
            return false;
        }
        let targets = self.evaluate(node, env).targets;
        !targets.is_empty()
            && targets.iter().all(|target| {
                target.has_body()
                    && target.declaration().is_some_and(|declaration| {
                        !self.context_of(declaration.file).has_functions(declaration)
                    })
            })
    }

    /// Whether it is clear that a value is not a function, also for a variable without a type.
    fn is_no_function(self, node: Node<'a>) -> bool {
        if !self.may_be_function(node) {
            return true;
        }
        let variable = Some(node)
            .filter(|node| node.is(K::Identifier))
            .and_then(|node| self.symbol_of(node)?.value_declaration())
            .filter(|variable| variable.is(K::VariableDeclaration));
        variable
            .and_then(|variable| self.values_of(node, variable))
            .is_some_and(|values| values.into_iter().all(|value| !self.may_be_function(value)))
    }

    /// Whether a function has properties that can be functions, as in `parse.strict = () => ...`.
    fn has_functions(self, declaration: Node<'a>) -> bool {
        let known = &self.data().callees.methods.has_functions;
        let writes = self.property_writes(declaration.file);
        let find = || {
            writes.all.iter().any(|write| {
                let node = unwrap(write.object);
                if write
                    .value
                    .is_some_and(|value| !self.may_be_function(value))
                    || self.is_no_function(node)
                {
                    return false;
                }
                if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
                    return true;
                }
                !self.is_exports(node)
                    && !self.is_only_new_object(node)
                    && self.functions_of(node, None).iter().any(|target| {
                        target
                            .declaration()
                            .is_none_or(|other| other == declaration)
                    })
            })
        };
        known.get_or(declaration, || true, find)
    }
}
