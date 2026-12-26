//! Everything in a program that can give an object another method than the one
//! that is written in its class.

use std::rc::Rc;
use std::sync::Arc;

use indexmap::{IndexMap, IndexSet};
use pure_typescript::{File, Node, SyntaxKind as K, Visit};
use rustc_hash::{FxBuildHasher, FxHashSet};

use super::homes::Homes;
use super::is_name_of_property;
use crate::context::Context;
use crate::portable::{Named, PART, Place, Portable, Reader, Stored, ToIndex, Writer, index_of};
use crate::syntax::{
    add_to, assignment_targets, function_around, is_call_of, is_class_like, is_object_element,
    is_property_or_element, is_test_operator, outermost, unwrap,
};
use crate::together::Together;
use crate::trust::name_of_declaration;

pub type ByName<'a, Item> = IndexMap<&'a str, Vec<Item>, FxBuildHasher>;

#[derive(Clone, Copy, Debug, Default)]
pub struct ReplacingWrite<'a> {
    /// `None` if a description of the property was given instead.
    pub target: Option<Node<'a>>,
    pub value: Option<Node<'a>>,
}

#[derive(Default)]
pub struct Copy<'a> {
    pub target: Option<Node<'a>>,
    pub sources: Option<Vec<Node<'a>>>,
    /// For descriptions of properties, what those are called.
    pub names: Option<Vec<&'a str>>,
    /// Where that is written.
    pub place: Option<Node<'a>>,
}

#[derive(Clone, Copy, Default)]
pub struct Taken<'a> {
    /// What the function gets as `this`, if that is written there.
    pub receiver: Option<Node<'a>>,
}

type ByNameInAll<'a, Item> = Named<'a, WritesInFiles, Item>;

pub struct UnclearWrites<'a> {
    /// The functions that a property with this name can get, of an object that TypeScript does not know or that has the property already.
    pub by_name: ByNameInAll<'a, ReplacingWrite<'a>>,
    /// What objects that are written in place have under this name.
    pub members: ByNameInAll<'a, Node<'a>>,
    /// What is put in an object under a name that is not known.
    pub unnamed: Vec<ReplacingWrite<'a>>,
    /// The objects that get all properties of others, and those others if they are known.
    pub copies: Vec<Copy<'a>>,
    /// Every name in the code, by its text.
    pub names: ByNameInAll<'a, Node<'a>>,
    /// Where a function with this name is used in another way than calling it on its object, such as `box.run.call(other)`.
    pub taken: ByNameInAll<'a, Taken<'a>>,
    /// The methods and properties that classes and objects have under this name.
    pub methods: ByNameInAll<'a, Node<'a>>,
    /// The objects that are written in place with all properties of another one in them.
    pub spreads: Vec<Node<'a>>,
    /// The classes, functions and objects of which another object can get all methods, as in `Object.create(Box.prototype)`. `None` stands for one that is not known.
    pub bases: Homes<'a>,
    /// Whether there is such a prototype of a class or function that is not known, as in `(Box) => Object.create(Box.prototype)`.
    pub has_unknown_prototype: bool,
    /// What those were written as.
    pub base_expressions: Vec<Node<'a>>,
    /// The same for objects of which the code takes all functions, as in `Object.values(box)`.
    pub lists: Homes<'a>,
    /// The same for classes that are extended.
    pub parents: Homes<'a>,
    /// What is written in the prototype of a class or function: `Box.prototype.run = ...`.
    pub on_prototypes: IndexMap<Node<'a>, Vec<Node<'a>>, FxBuildHasher>,
}

impl<'a> Portable<'a> for ReplacingWrite<'a> {
    type Stored = <(Option<Node<'a>>, Option<Node<'a>>) as Portable<'a>>::Stored;

    fn store(self, writer: &mut Writer<'a>) -> Self::Stored {
        (self.target, self.value).store(writer)
    }

    fn load(stored: &Self::Stored, reader: &Reader<'a>) -> Self {
        let (target, value) = Portable::load(stored, reader);
        Self { target, value }
    }
}

impl<'a> Portable<'a> for Taken<'a> {
    type Stored = <Option<Node<'a>> as Portable<'a>>::Stored;

    fn store(self, writer: &mut Writer<'a>) -> Self::Stored {
        self.receiver.store(writer)
    }

    fn load(stored: &Self::Stored, reader: &Reader<'a>) -> Self {
        let receiver = Portable::load(stored, reader);
        Self { receiver }
    }
}

/// A [`Copy`] that any thread can read.
pub struct StoredCopy {
    target: Option<Place>,
    sources: Option<Vec<Place>>,
    names: Option<Vec<String>>,
    place: Option<Place>,
}

impl<'a> Portable<'a> for Copy<'a> {
    type Stored = StoredCopy;

    fn store(self, writer: &mut Writer<'a>) -> StoredCopy {
        let names = self.names;
        StoredCopy {
            target: self.target.store(writer),
            sources: self.sources.map(|sources| writer.write(sources)),
            names: names.map(|names| names.into_iter().map(str::to_owned).collect()),
            place: self.place.store(writer),
        }
    }

    fn load(stored: &StoredCopy, reader: &Reader<'a>) -> Self {
        let text = |name: &String| reader.context().shared.text(name);
        let names = stored.names.as_ref();
        Self {
            target: Portable::load(&stored.target, reader),
            sources: stored.sources.as_ref().map(|sources| reader.read(sources)),
            names: names.map(|names| names.iter().map(text).collect()),
            place: Portable::load(&stored.place, reader),
        }
    }
}

/// A variable that can hold a function of `Object`: its declaration, its name and the function.
type Waiting<'a> = (Node<'a>, Node<'a>, &'a str);

/// What a search through some of the files found.
#[derive(Default)]
struct Found<'a> {
    by_name: ByName<'a, ReplacingWrite<'a>>,
    members: ByName<'a, Node<'a>>,
    unnamed: Vec<ReplacingWrite<'a>>,
    copies: Vec<Copy<'a>>,
    names: ByName<'a, Node<'a>>,
    taken: ByName<'a, Taken<'a>>,
    methods: ByName<'a, Node<'a>>,
    spreads: Vec<Node<'a>>,
    bases: Vec<Node<'a>>,
    parents: Vec<Node<'a>>,
    lists: Vec<Node<'a>>,
    imports: Vec<Node<'a>>,
}

type StoredWrite = <ReplacingWrite<'static> as Portable<'static>>::Stored;

/// The same for all threads. Questions that need TypeScript are answered already, if they are about each of many places.
pub struct WritesInFiles {
    files: Vec<String>,
    by_name: Stored<StoredWrite>,
    members: Stored<Place>,
    names: Stored<Place>,
    taken: Stored<Option<Place>>,
    methods: Stored<Place>,
    unnamed: Vec<StoredWrite>,
    copies: Vec<StoredCopy>,
    spreads: Vec<Place>,
    bases: Vec<Place>,
    imports: Vec<Place>,
    waiting: Vec<(Place, Place, String)>,
    /// The classes and objects that `parents` and `lists` are.
    parents: Vec<Option<Place>>,
    lists: Vec<Option<Place>>,
    /// What is written in the prototype of something, and what that is.
    on_prototypes: Vec<(Place, Place)>,
}

/// In the order of the fields with names in [`UnclearWrites`].
const INDEXES: [ToIndex<WritesInFiles>; 5] = [
    |parts| index_of(parts.iter().map(|part| &part.by_name)),
    |parts| index_of(parts.iter().map(|part| &part.members)),
    |parts| index_of(parts.iter().map(|part| &part.names)),
    |parts| index_of(parts.iter().map(|part| &part.taken)),
    |parts| index_of(parts.iter().map(|part| &part.methods)),
];

/// The functions of `Object` and `Reflect` that put something in an object.
pub fn writes_properties(name: &str) -> bool {
    matches!(
        name,
        "assign" | "create" | "defineProperty" | "defineProperties" | "set" | "setPrototypeOf"
    )
}

/// How a function is used there. `None` if that is a plain call, or no use of it as a value.
fn use_of(expression: Node) -> Option<Taken> {
    let node = outermost(expression);
    let parent = node.parent()?;
    if parent.is(K::PropertyAccessExpression) && parent.expression() == node {
        if !matches!(parent.name()?.text(), "apply" | "bind" | "call") {
            return None;
        }
        let call = parent.outer();
        let is_called = call.is(K::CallExpression) && call.expression() == parent;
        let receiver = is_called
            .then(|| call.arguments().first())
            .flatten()
            .filter(|receiver| !receiver.is(K::SpreadElement));
        return Some(Taken { receiver });
    }
    // The name of a variable says little about a method, and a method that is held by one is found where it is taken from its object.
    if expression.is(K::Identifier) {
        return None;
    }
    let is_value = parent.kind().is_expression()
        || matches!(
            parent.kind(),
            K::VariableDeclaration
                | K::PropertyAssignment
                | K::ReturnStatement
                | K::PropertyDeclaration
                | K::ExportAssignment
                | K::Parameter
        );
    if !is_value {
        return None;
    }
    let is_no_use = match parent.kind() {
        K::CallExpression | K::NewExpression | K::ElementAccessExpression => {
            parent.expression() == node
        }
        K::TypeOfExpression | K::PrefixUnaryExpression | K::DeleteExpression => true,
        K::ConditionalExpression => parent.condition() == node,
        K::BinaryExpression => {
            let operator = parent.operator();
            is_test_operator(operator)
                || matches!(
                    operator,
                    K::LessThanToken
                        | K::LessThanEqualsToken
                        | K::GreaterThanToken
                        | K::GreaterThanEqualsToken
                )
                || (parent.left() == node
                    && (operator == K::AmpersandAmpersandToken
                        || !assignment_targets(parent).is_empty()))
        }
        _ => false,
    };
    (!is_no_use).then(Taken::default)
}

/// Goes through a program to find the writes.
struct Search<'a> {
    context: Context<'a>,
    found: Found<'a>,
    /// Variables that can hold a function of `Object`, and which one.
    other_names: FxHashSet<(Node<'a>, &'a str)>,
    /// Those of which the uses have to be found.
    waiting: Vec<Waiting<'a>>,
}

impl<'a> Search<'a> {
    fn new(context: Context<'a>) -> Self {
        Self {
            context,
            found: Found::default(),
            other_names: FxHashSet::default(),
            waiting: vec![],
        }
    }

    fn add_taken(&mut self, node: Node<'a>) {
        let context = self.context;
        self.found.bases.extend(context.bases_in(node));
        let takes_all = [
            "Object.entries",
            "Object.getOwnPropertyDescriptor",
            "Object.getOwnPropertyDescriptors",
            "Object.values",
            "Reflect.get",
            "Reflect.getOwnPropertyDescriptor",
        ];
        if is_call_of(node, &takes_all) {
            self.found.lists.extend(node.arguments().first());
        }
        if node.is(K::HeritageClause) && !node.is_implements() && is_class_like(node.outer()) {
            let types = node.types().iter();
            self.found
                .parents
                .extend(types.map(|each| each.expression()));
        }
        if node.is(K::ObjectLiteralExpression)
            && node
                .properties()
                .iter()
                .any(|each| each.is(K::SpreadAssignment))
        {
            self.found.spreads.push(node);
        }
        if (node.kind().is_class_element() || is_object_element(node))
            && let Some(name) = node.name().and_then(|name| context.name_written(name))
        {
            add_to(&mut self.found.methods, name, node);
        }
        if node.is(K::BindingElement)
            && node.outer().is(K::ObjectBindingPattern)
            && let Some(name) = node.property_name().or(node.name())
        {
            add_to(&mut self.found.taken, name.code(), Taken::default());
        }
        if !is_property_or_element(node) && !node.is(K::Identifier) {
            return;
        }
        let Some(taken) = use_of(node) else {
            return;
        };
        let name = if node.is(K::Identifier) {
            Some(node.text())
        } else {
            context.accessed_name(node)
        };
        if let Some(name) = name {
            add_to(&mut self.found.taken, name, taken);
        } else if node.is(K::ElementAccessExpression)
            && !taken
                .receiver
                .is_some_and(|receiver| context.is_this(receiver))
            && !context.is_place_in_list(node.argument_expression())
        {
            // `for (const key in box) box[key].call(other)`
            self.found.lists.push(node.expression());
        }
    }

    fn visit(&mut self, node: Node<'a>) {
        let context = self.context;
        self.add_taken(node);
        if node.is(K::Identifier) {
            add_to(&mut self.found.names, node.text(), node);
        }
        if !node.is(K::DeleteExpression) {
            for target in assignment_targets(node) {
                self.add_target(node, unwrap(target));
            }
        }
        if is_object_element(node)
            && !super::is_accessor(node)
            && let Some(name) = node.name().and_then(|name| context.name_written(name))
        {
            add_to(&mut self.found.members, name, node);
        }
        if is_property_or_element(node)
            && let Some(method) = context
                .accessed_name(node)
                .filter(|&name| writes_properties(name))
        {
            self.add_use(node, method, None);
        }
        // `const { assign } = Object`
        if node.is(K::BindingElement) {
            let variable = node.outer().outer();
            let is_of_object = variable.is(K::VariableDeclaration)
                && variable.initializer().is_some_and(|value| {
                    let code = value.code();
                    let name = code.strip_prefix("globalThis.").unwrap_or(code);
                    matches!(name, "Object" | "Reflect")
                });
            if is_of_object && let Some(name) = node.property_name().or(node.name()) {
                if node.dot_dot_dot_token().is_some() {
                    self.found.copies.push(Copy {
                        place: Some(node),
                        ..Copy::default()
                    });
                } else if writes_properties(name.code()) {
                    self.add_name(node, name.code());
                }
            }
        }
        self.add_inherits(node);
        if matches!(node.kind(), K::ImportSpecifier | K::ImportClause) {
            self.found.imports.push(node);
        }
    }

    /// `util.inherits(Child, Parent)`, by which instances of the child get all methods of the parent.
    fn add_inherits(&mut self, node: Node<'a>) {
        const NAME: &str = "inherits";
        let context = self.context;
        let is_mentioned = match node.kind() {
            K::Identifier => node.text() == NAME && !is_name_of_property(node),
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                context.accessed_name(node) == Some(NAME)
            }
            _ => false,
        };
        if !is_mentioned || !context.may_be_inherits(node) {
            return;
        }
        let callee = outermost(node);
        let call = callee
            .parent()
            .filter(|call| call.is(K::CallExpression) && call.expression() == callee);
        let parent = call
            .filter(|call| {
                !call
                    .arguments()
                    .iter()
                    .any(|each| each.is(K::SpreadElement))
            })
            .and_then(|call| call.arguments().get(1));
        // Under another name, it is not known what it gets.
        self.found.bases.push(parent.unwrap_or(node));
        self.found.copies.push(Copy {
            place: Some(node),
            ..Copy::default()
        });
    }

    fn add_target(&mut self, node: Node<'a>, target: Node<'a>) {
        if !is_property_or_element(target) {
            return;
        }
        let is_plain = node.is(K::BinaryExpression)
            && node.operator() == K::EqualsToken
            && unwrap(node.left()) == target;
        let value = is_plain.then(|| node.right());
        let write = ReplacingWrite {
            target: Some(target),
            value,
        };
        let name = self.context.accessed_name(target);
        if name == Some("__proto__") {
            self.found.copies.push(Copy {
                target: Some(target.expression()),
                sources: value.map(|value| vec![value]),
                names: None,
                place: Some(node),
            });
        }
        if let Some(name) = name {
            add_to(&mut self.found.by_name, name, write);
        } else if target.is(K::ElementAccessExpression) {
            self.found.unnamed.push(write);
        }
    }

    /// What a call of `Object.assign` or one of the others does.
    fn add_call(&mut self, method: &'a str, arguments: &[Node<'a>], call: Node<'a>) {
        let context = self.context;
        let base = match method {
            "create" => arguments.first(),
            "setPrototypeOf" => arguments.get(1),
            _ => None,
        };
        if let Some(&base) = base
            && !base.is(K::NullKeyword)
            && context.may_have_methods(base)
        {
            self.found.bases.push(if base.is(K::SpreadElement) {
                base.expression()
            } else {
                base
            });
        }
        let is_spread = arguments.iter().any(|each| each.is(K::SpreadElement));
        if method == "create" && arguments.len() < 2 && !is_spread {
            return;
        }
        let first = arguments.first().copied().map(unwrap);
        let second = arguments.get(1).copied().map(unwrap);
        let is_copy = matches!(method, "assign" | "setPrototypeOf");
        let is_many = matches!(method, "defineProperties" | "create");
        let described: Vec<Option<&'a str>> = match second {
            Some(second) if is_many && second.is(K::ObjectLiteralExpression) => second
                .properties()
                .iter()
                .map(|property| context.name_written(property.name()?))
                .collect(),
            Some(second)
                if method == "defineProperty" || (method == "set" && arguments.len() > 2) =>
            {
                vec![context.constant_name(second)]
            }
            _ => vec![None],
        };
        let names: Vec<_> = described.iter().copied().flatten().collect();
        let is_named = !names.is_empty() && names.len() == described.len();
        for name in &names {
            add_to(&mut self.found.by_name, name, ReplacingWrite::default());
        }
        // `map.set(key, value)` is something else than `Reflect.set(object, key, value)`.
        if method != "set" || arguments.len() > 2 {
            self.found.copies.push(Copy {
                target: first.filter(|_| method != "create" && !is_spread),
                sources: (is_copy && !is_spread)
                    .then(|| arguments.iter().skip(1).copied().collect()),
                names: (is_named && !is_spread).then_some(names),
                place: Some(call),
            });
        }
    }

    fn add_name(&mut self, declaration: Node<'a>, method: &'a str) {
        if !self.other_names.insert((declaration, method)) {
            return;
        }
        match name_of_declaration(declaration).filter(|name| name.is(K::Identifier)) {
            Some(name) => self.waiting.push((declaration, name, method)),
            None => self.found.copies.push(Copy {
                place: Some(declaration),
                ..Copy::default()
            }),
        }
    }

    /// Finds the uses of a variable that can hold such a function.
    fn add_uses_of(&mut self, waiting: Waiting<'a>, names: &ByNameInAll<'a, Node<'a>>) {
        let (declaration, name, method) = waiting;
        let context = self.context;
        let is_it = |node: Node<'a>| {
            context
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                == Some(declaration)
        };
        let mut places = IndexSet::from([(name.file.root(), name.text())]);
        for other in &self.found.imports {
            if let Some(other) = other.name().filter(|&other| is_it(other)) {
                places.insert((other.file.root(), other.text()));
            }
        }
        let references: Vec<_> = places
            .into_iter()
            .flat_map(|(root, text)| {
                let names = names.get(text).into_iter().flatten().copied();
                names.filter(move |reference| reference.file.root() == root)
            })
            .filter(|&reference| {
                reference != name && !is_name_of_property(reference) && is_it(reference)
            })
            .collect();
        for reference in references {
            self.add_use(reference, method, Some(declaration));
        }
    }

    /// One place where such a function is called, or gets another name.
    fn add_use(&mut self, expression: Node<'a>, method: &'a str, variable: Option<Node<'a>>) {
        let context = self.context;
        let mut node = expression;
        while let Some(parent) = node.parent() {
            let is_callee = |call: Node<'a>, callee: Node<'a>| {
                call.is(K::CallExpression) && call.expression() == callee
            };
            if is_callee(parent, node) {
                let arguments: Vec<_> = parent.arguments().iter().collect();
                return self.add_call(method, &arguments, parent);
            }
            // `map.set` that is only passed on has nothing to do with this.
            let is_of_object =
                (variable.is_some() || node != expression || context.is_of_object(expression))
                    && !matches!(parent.kind(), K::ImportSpecifier | K::ImportClause);
            if !is_of_object {
                return;
            }
            if parent.is(K::PropertyAccessExpression)
                && parent.expression() == node
                && is_callee(parent.outer(), parent)
            {
                let call = parent.outer();
                let arguments: Vec<_> = call.arguments().iter().collect();
                let is_first_spread = arguments
                    .first()
                    .is_some_and(|first| first.is(K::SpreadElement));
                let list = arguments.get(1).copied();
                match parent.name().map(|name| name.text()) {
                    Some("bind") if arguments.len() < 2 && !is_first_spread => {
                        node = call;
                        continue;
                    }
                    Some("call") if !is_first_spread => {
                        let passed = arguments.get(1..).unwrap_or_default();
                        return self.add_call(method, passed, call);
                    }
                    Some("apply") => {
                        if let Some(list) = list.map(unwrap)
                            && list.is(K::ArrayLiteralExpression)
                        {
                            let elements: Vec<_> = list.elements().iter().collect();
                            return self.add_call(method, &elements, call);
                        }
                        // `extend.apply(this, arguments)` inside of `extend` passes what that got.
                        let is_same = list.is_some_and(|list| {
                            list.is(K::Identifier) && list.text() == "arguments"
                        }) && variable.is_some()
                            && function_around(call) == variable;
                        if is_same {
                            return;
                        }
                    }
                    _ => {}
                }
                break;
            }
            match parent.kind() {
                K::TypeOfExpression
                | K::PrefixUnaryExpression
                | K::ExpressionStatement
                | K::IfStatement
                | K::TypeQuery
                | K::ExportSpecifier
                | K::ExportAssignment => return,
                K::ConditionalExpression if parent.condition() == node => return,
                K::BinaryExpression => {
                    let operator = parent.operator();
                    let is_left = parent.left() == node;
                    if is_test_operator(operator)
                        || (is_left && matches!(operator, K::EqualsToken | K::CommaToken))
                    {
                        return;
                    }
                    if operator == K::EqualsToken {
                        let target = unwrap(parent.left());
                        // `Object.assign = Object.assign || function () { ... }`
                        if context.is_of_object(target) {
                            return;
                        }
                        let declaration = Some(target)
                            .filter(|target| target.is(K::Identifier))
                            .and_then(|target| context.symbol_of(target))
                            .and_then(|symbol| symbol.value_declaration())
                            .filter(|declaration| std::ptr::eq(declaration.file, parent.file));
                        let Some(declaration) = declaration else {
                            break;
                        };
                        self.add_name(declaration, method);
                    }
                }
                K::ParenthesizedExpression
                | K::ConditionalExpression
                | K::AsExpression
                | K::NonNullExpression
                | K::SatisfiesExpression => {}
                K::VariableDeclaration
                    if parent.initializer() == Some(node)
                        && parent.name().is_some_and(|name| name.is(K::Identifier)) =>
                {
                    return self.add_name(parent, method);
                }
                _ => break,
            }
            node = parent;
        }
        self.found.copies.push(Copy {
            place: Some(expression),
            ..Copy::default()
        });
    }

    /// Reads files, and leaves out what needs all others.
    fn in_files(context: Context<'a>, files: &[&'a File]) -> WritesInFiles {
        let mut search = Self::new(context);
        for file in files {
            file.root().visit(&mut |node| {
                search.visit(node);
                Visit::Continue
            });
        }
        let Self { found, waiting, .. } = search;
        let of_prototypes = found
            .by_name
            .values()
            .flatten()
            .chain(&found.unnamed)
            .filter_map(|write| Some((write.target?.expression(), write.value?)))
            .filter(|&(object, _)| context.is_prototype(object));
        let prototypes = found.by_name.get("prototype").into_iter().flatten();
        let prototypes = prototypes.filter_map(|write| Some((write.target?, write.value?)));
        let on_prototypes = of_prototypes
            .chain(prototypes)
            .filter_map(|(object, value)| Some((context.home_of(object)?, value)))
            .collect();
        let homes = |nodes: Vec<Node<'a>>| -> Vec<_> {
            nodes
                .into_iter()
                .map(|node| context.home_of(node))
                .collect()
        };
        let mut writer = Writer::new(context);
        WritesInFiles {
            by_name: writer.write_all(found.by_name),
            members: writer.write_all(found.members),
            names: writer.write_all(found.names),
            taken: writer.write_all(found.taken),
            methods: writer.write_all(found.methods),
            unnamed: writer.write(found.unnamed),
            copies: writer.write(found.copies),
            spreads: writer.write(found.spreads),
            bases: writer.write(found.bases),
            imports: writer.write(found.imports),
            waiting: waiting
                .into_iter()
                .map(|(declaration, name, method)| {
                    let name = writer.place(name);
                    (writer.place(declaration), name, method.to_owned())
                })
                .collect(),
            parents: writer.write(homes(found.parents)),
            lists: writer.write(homes(found.lists)),
            on_prototypes: writer.write(on_prototypes),
            files: writer.finish(),
        }
    }
}

/// Those, and everything that they extend.
fn with_parents<'a>(
    context: Context<'a>,
    homes: impl IntoIterator<Item = Option<Node<'a>>>,
) -> Homes<'a> {
    let mut found = Homes::default();
    let mut open: Vec<_> = homes.into_iter().collect();
    while let Some(home) = open.pop() {
        // Something from the standard library has none of the methods of this code.
        let is_standard = home.is_some_and(|home| {
            home.file.is_declaration_file() && context.is_standard_library(home)
        });
        if is_standard || !found.insert(home) {
            continue;
        }
        let Some(home) = home.filter(|&home| is_class_like(home)) else {
            continue;
        };
        for clause in home.heritage_clauses().iter() {
            if !clause.is_implements() {
                let types = clause.types().iter();
                open.extend(types.map(|each| context.home_of(each.expression())));
            }
        }
    }
    found
}

impl<'a> Context<'a> {
    /// Everything in the program that can give an object another method.
    pub fn unclear_writes(self) -> &'a UnclearWrites<'a> {
        let known = &self.data().callees.whole.writes;
        known.get(|| self.find_unclear_writes())
    }

    fn find_unclear_writes(self) -> UnclearWrites<'a> {
        let files: Vec<_> = self.program.code_files().chunks(PART).collect();
        let search_part = |part: usize| Search::in_files(self, files[part]);
        let own = Together::default();
        let worker = &self.shared.worker;
        let together = if self.is_main() {
            &worker.together
        } else {
            &own
        };
        let searched = together
            .writes
            .run(worker, files.len(), search_part, &INDEXES);
        let (parts, indexes) = searched;
        let readers: Rc<[_]> = parts
            .iter()
            .map(|part| Reader::new(self, &part.files))
            .collect();
        fn all<'a, Item: Portable<'a>>(
            parts: &[Arc<WritesInFiles>],
            readers: &[Reader<'a>],
            of: impl Fn(&WritesInFiles) -> &Vec<Item::Stored>,
        ) -> Vec<Item> {
            let parts = parts.iter().zip(readers);
            parts
                .flat_map(|(part, reader)| reader.read(of(part)))
                .collect()
        }
        macro_rules! named {
            ($index:literal, $field:ident) => {
                Named::new(
                    Rc::clone(&parts),
                    Rc::clone(&readers),
                    Arc::clone(&indexes[$index]),
                    |part| &part.$field,
                )
            };
        }
        macro_rules! all {
            ($field:ident) => {
                all(&parts, &readers, |part| &part.$field)
            };
        }
        let names = named!(2, names);

        let mut search = Search::new(self);
        search.found.copies = all!(copies);
        search.found.bases = all!(bases);
        for (part, reader) in parts.iter().zip(&*readers) {
            for (declaration, name, method) in &part.waiting {
                let waiting = (reader.node(*declaration), self.shared.text(method));
                if search.other_names.insert(waiting) {
                    search
                        .waiting
                        .push((waiting.0, reader.node(*name), waiting.1));
                }
            }
        }
        if !search.waiting.is_empty() {
            search.found.imports = all!(imports);
        }
        let mut position = 0;
        while let Some(&waiting) = search.waiting.get(position) {
            search.add_uses_of(waiting, &names);
            position += 1;
        }

        let Found {
            by_name,
            copies,
            bases,
            ..
        } = search.found;
        let mut on_prototypes = IndexMap::default();
        for (home, value) in all!(on_prototypes) {
            add_to(&mut on_prototypes, home, value);
        }
        let (unknown, known): (Vec<_>, Vec<_>) = bases
            .iter()
            .map(|&base| (base, self.home_of(base)))
            .partition(|&(base, home)| home.is_none() && self.is_prototype(base));
        UnclearWrites {
            by_name: named!(0, by_name).with(by_name),
            members: named!(1, members),
            unnamed: all!(unnamed),
            copies,
            names,
            taken: named!(3, taken),
            methods: named!(4, methods),
            spreads: all!(spreads),
            bases: with_parents(self, known.into_iter().map(|(_, home)| home)),
            has_unknown_prototype: !unknown.is_empty(),
            base_expressions: bases,
            lists: with_parents(self, all!(lists)),
            parents: with_parents(self, all!(parents)),
            on_prototypes,
        }
    }

    /// Whether a value can be `util.inherits` of Node.js, also because it is not known what it is.
    fn may_be_inherits(self, value: Node<'a>) -> bool {
        let r#type = self.type_at(value);
        let signatures = r#type.call_signatures();
        signatures.is_empty()
            || signatures.iter().any(|signature| {
                signature
                    .declaration()
                    .is_none_or(|declaration| self.is_inherits(declaration))
            })
    }

    /// Whether this is a property of `Object` or `Reflect`, or can be.
    pub fn is_of_object(self, node: Node<'a>) -> bool {
        if !is_property_or_element(node) {
            return false;
        }
        let object = unwrap(node.expression());
        if object.is(K::Identifier) && matches!(object.text(), "Object" | "Reflect") {
            return true;
        }
        self.type_at(object)
            .symbol()
            .is_some_and(|symbol| matches!(symbol.name(), "ObjectConstructor" | "Reflect"))
    }
}
