//! Everything in a program that can give an object another method than the one
//! that is written in its class.

use indexmap::{IndexMap, IndexSet};
use pure_typescript::{Node, SyntaxKind as K, Visit};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use super::homes::Homes;
use super::is_name_of_property;
use crate::context::Context;
use crate::syntax::{
    add_to, assignment_targets, function_around, is_call_of, is_class_like, is_object_element,
    is_property_or_element, is_test_operator, outermost, unwrap,
};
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
}

#[derive(Clone, Copy, Default)]
pub struct Taken<'a> {
    /// What the function gets as `this`, if that is written there.
    pub receiver: Option<Node<'a>>,
}

#[derive(Default)]
pub struct UnclearWrites<'a> {
    /// The functions that a property with this name can get, of an object that TypeScript does not know or that has the property already.
    pub by_name: ByName<'a, ReplacingWrite<'a>>,
    /// What objects that are written in place have under this name.
    pub members: ByName<'a, Node<'a>>,
    /// What is put in an object under a name that is not known.
    pub unnamed: Vec<ReplacingWrite<'a>>,
    /// The objects that get all properties of others, and those others if they are known.
    pub copies: Vec<Copy<'a>>,
    /// Every name in the code, by its text.
    pub names: FxHashMap<&'a str, Vec<Node<'a>>>,
    /// Where a function with this name is used in another way than calling it on its object, such as `box.run.call(other)`.
    pub taken: ByName<'a, Taken<'a>>,
    /// The methods and properties that classes and objects have under this name.
    pub methods: ByName<'a, Node<'a>>,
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
    found: UnclearWrites<'a>,
    bases: Vec<Node<'a>>,
    parents: Vec<Node<'a>>,
    lists: Vec<Node<'a>>,
    imports: Vec<Node<'a>>,
    /// Variables that can hold a function of `Object`, and which one.
    other_names: FxHashSet<(Node<'a>, &'a str)>,
    /// Those of which the uses have to be found: the declaration, its name and the function.
    waiting: Vec<(Node<'a>, Node<'a>, &'a str)>,
}

impl<'a> Search<'a> {
    fn add_taken(&mut self, node: Node<'a>) {
        let context = self.context;
        self.bases.extend(context.bases_in(node));
        let takes_all = [
            "Object.entries",
            "Object.getOwnPropertyDescriptor",
            "Object.getOwnPropertyDescriptors",
            "Object.values",
            "Reflect.get",
            "Reflect.getOwnPropertyDescriptor",
        ];
        if is_call_of(node, &takes_all) {
            self.lists.extend(node.arguments().first());
        }
        if node.is(K::HeritageClause) && !node.is_implements() && is_class_like(node.outer()) {
            let types = node.types().iter();
            self.parents.extend(types.map(|each| each.expression()));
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
            self.lists.push(node.expression());
        }
    }

    fn visit(&mut self, node: Node<'a>) {
        let context = self.context;
        self.add_taken(node);
        if node.is(K::Identifier) {
            self.found.names.entry(node.text()).or_default().push(node);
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
                    self.found.copies.push(Copy::default());
                } else if writes_properties(name.code()) {
                    self.add_name(node, name.code());
                }
            }
        }
        if matches!(node.kind(), K::ImportSpecifier | K::ImportClause) {
            self.imports.push(node);
        }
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
            });
        }
        if let Some(name) = name {
            add_to(&mut self.found.by_name, name, write);
        } else if target.is(K::ElementAccessExpression) {
            self.found.unnamed.push(write);
        }
    }

    /// What a call of `Object.assign` or one of the others does.
    fn add_call(&mut self, method: &'a str, arguments: &[Node<'a>]) {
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
            self.bases.push(if base.is(K::SpreadElement) {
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
            });
        }
    }

    fn add_name(&mut self, declaration: Node<'a>, method: &'a str) {
        if !self.other_names.insert((declaration, method)) {
            return;
        }
        match name_of_declaration(declaration).filter(|name| name.is(K::Identifier)) {
            Some(name) => self.waiting.push((declaration, name, method)),
            None => self.found.copies.push(Copy::default()),
        }
    }

    /// Finds the uses of a variable that can hold such a function.
    fn add_uses_of(&mut self, declaration: Node<'a>, name: Node<'a>, method: &'a str) {
        let context = self.context;
        let is_it = |node: Node<'a>| {
            context
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                == Some(declaration)
        };
        let mut places = IndexSet::from([(name.file.root(), name.text())]);
        for other in &self.imports {
            if let Some(other) = other.name().filter(|&other| is_it(other)) {
                places.insert((other.file.root(), other.text()));
            }
        }
        let references: Vec<_> = places
            .into_iter()
            .flat_map(|(root, text)| {
                let names = self.found.names.get(text).into_iter().flatten().copied();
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
                return self.add_call(method, &arguments);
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
                        return self.add_call(method, passed);
                    }
                    Some("apply") => {
                        if let Some(list) = list.map(unwrap)
                            && list.is(K::ArrayLiteralExpression)
                        {
                            let elements: Vec<_> = list.elements().iter().collect();
                            return self.add_call(method, &elements);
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
        self.found.copies.push(Copy::default());
    }

    fn homes_of(&self, expressions: impl IntoIterator<Item = Node<'a>>) -> Homes<'a> {
        let context = self.context;
        let mut homes = Homes::default();
        let mut open: Vec<_> = expressions
            .into_iter()
            .map(|expression| context.home_of(expression))
            .collect();
        while let Some(home) = open.pop() {
            // Something from the standard library has none of the methods of this code.
            let is_standard = home.is_some_and(|home| {
                home.file.is_declaration_file() && context.is_standard_library(home)
            });
            if is_standard || !homes.insert(home) {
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
        homes
    }

    fn finish(mut self) -> UnclearWrites<'a> {
        let context = self.context;
        let mut position = 0;
        while let Some(&(declaration, name, method)) = self.waiting.get(position) {
            self.add_uses_of(declaration, name, method);
            position += 1;
        }
        let of_prototypes = self
            .found
            .by_name
            .values()
            .flatten()
            .chain(&self.found.unnamed)
            .filter_map(|write| Some((write.target?.expression(), write.value?)))
            .filter(|&(object, _)| context.is_prototype(object));
        let prototypes = self.found.by_name.get("prototype").into_iter().flatten();
        let prototypes = prototypes.filter_map(|write| Some((write.target?, write.value?)));
        let written: Vec<_> = of_prototypes
            .chain(prototypes)
            .filter_map(|(object, value)| Some((context.home_of(object)?, value)))
            .collect();
        for (home, value) in written {
            add_to(&mut self.found.on_prototypes, home, value);
        }
        let (unknown, known): (Vec<_>, Vec<_>) = self
            .bases
            .iter()
            .partition(|&&base| context.is_prototype(base) && context.home_of(base).is_none());
        self.found.bases = self.homes_of(known);
        self.found.has_unknown_prototype = !unknown.is_empty();
        self.found.lists = self.homes_of(self.lists.iter().copied());
        self.found.parents = self.homes_of(self.parents.iter().copied());
        self.found.base_expressions = self.bases;
        self.found
    }
}

impl<'a> Context<'a> {
    /// Everything in the program that can give an object another method.
    pub fn unclear_writes(self) -> &'a UnclearWrites<'a> {
        self.data().callees.whole.writes.get_or_init(|| {
            let mut search = Search {
                context: self,
                found: UnclearWrites::default(),
                bases: vec![],
                parents: vec![],
                lists: vec![],
                imports: vec![],
                other_names: FxHashSet::default(),
                waiting: vec![],
            };
            for file in self.program.code_files() {
                file.root().visit(&mut |node| {
                    search.visit(node);
                    Visit::Continue
                });
            }
            search.finish()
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
