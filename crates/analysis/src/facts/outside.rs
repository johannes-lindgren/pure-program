//! Finds the name of something that a run changes but did not create: `fetch` for
//! `window.fetch = ...`, or a variable outside of it.

use std::cell::Cell;
use std::sync::Arc;

use pure_core::{Effect, Outside};
use pure_typescript::{File, Node, SyntaxKind as K, Type};

use super::search::Search;
use super::{Circumstances, Functions, Variant};
use crate::builtins::Builtin;
use crate::callees::is_loop_variable;
use crate::context::Context;
use crate::effects::Place;
use crate::ownership::object_of_call;
use crate::paths::{find_package_file, folder_of, installed_at, relative};
use crate::syntax::{
    arguments_of, assignment_targets, call_in_place, function_around, is_call, is_class_like,
    is_property_or_element, is_within, unwrap,
};

/// The names of the global object.
const WINDOW: [&str; 7] = [
    "window",
    "globalThis",
    "self",
    "global",
    "frames",
    "top",
    "parent",
];

/// Those of a module in CommonJS look like global ones.
const OF_MODULE: [&str; 6] = [
    "arguments",
    "exports",
    "module",
    "require",
    "__dirname",
    "__filename",
];

/// How many expressions are looked at to name what is changed. Each can lead to several others.
const MOST_STEPS: usize = 100;

/// Counts down over all branches of a search.
struct Steps(Cell<usize>);

impl Steps {
    fn new() -> Self {
        Self(Cell::new(MOST_STEPS))
    }

    /// Whether there are any left.
    fn take(&self) -> bool {
        let left = self.0.get();
        self.0.set(left.saturating_sub(1));
        left > 0
    }
}

/// Where an object is that a run did not create.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Root {
    /// The parts of its name. The global object itself has none.
    Global(Vec<String>),
    Variable(Outside),
}

impl Root {
    /// Something in it, or `None` if it is not known what that is called.
    fn property(self, name: Option<&str>) -> Self {
        let Self::Global(mut parts) = self else {
            return self;
        };
        let name = name.filter(|name| !name.contains('.')).unwrap_or("*");
        let is_window = (parts.is_empty() && WINDOW.contains(&name))
            || (parts == ["document"] && name == "defaultView");
        if is_window {
            return Self::Global(vec![]);
        }
        parts.push(name.to_owned());
        Self::Global(parts)
    }

    /// What is changed if this is the target of an assignment.
    fn into_target(self) -> Outside {
        match self {
            // This does the same as `location.href = "/"`.
            Self::Global(parts) if parts == ["location"] => global("location.href"),
            Self::Global(parts) => global(&parts.join(".")),
            Self::Variable(variable) => variable,
        }
    }

    /// What is changed if this is an object that something is done with.
    fn into_changed(mut self) -> Outside {
        if let Self::Global(parts) = &mut self {
            parts.push("**".to_owned());
        }
        self.into_target()
    }
}

fn global(name: &str) -> Outside {
    Outside::Global { name: name.into() }
}

/// Everything that an object can be.
#[derive(Default)]
struct Roots {
    found: Vec<Root>,
    /// Whether it can also be an object that the run created.
    may_be_own: bool,
    /// Whether it can also be something else.
    is_unclear: bool,
}

impl Roots {
    fn unclear() -> Self {
        Self {
            is_unclear: true,
            ..Self::default()
        }
    }

    fn one(root: Root) -> Self {
        Self {
            found: vec![root],
            ..Self::default()
        }
    }

    fn and(mut self, other: Self) -> Self {
        for root in other.found {
            if !self.found.contains(&root) {
                self.found.push(root);
            }
        }
        self.may_be_own |= other.may_be_own;
        self.is_unclear |= other.is_unclear;
        self
    }

    /// Something inside of the object. What an own object holds does not have to be own.
    fn property(self, name: Option<&str>) -> Self {
        Self {
            found: self
                .found
                .into_iter()
                .map(|root| root.property(name))
                .collect(),
            may_be_own: false,
            is_unclear: self.is_unclear || self.may_be_own,
        }
    }

    fn into_named(self, name: impl Fn(Root) -> Outside) -> Named {
        Named {
            // Without any, the answer that it is own was not the last word.
            is_complete: !self.is_unclear && !self.found.is_empty(),
            targets: self.found.into_iter().map(name).collect(),
        }
    }
}

/// The names of what is changed.
#[derive(Debug, Default)]
pub struct Named {
    pub targets: Vec<Outside>,
    /// Whether nothing else can be changed.
    pub is_complete: bool,
}

/// `library/index.js` for a file of an installed package.
fn name_in_package(path: &str) -> Option<&str> {
    let package = installed_at(path)?;
    let folder = package.rfind("/node_modules/")? + "/node_modules/".len();
    Some(&path[folder..])
}

impl<'a> Context<'a> {
    /// From the folder of the config, or of the package if there is no config.
    fn name_of_file(self, file: &File) -> Arc<str> {
        let path = file.file_name.as_str();
        if let Some(name) = name_in_package(path) {
            return name.into();
        }
        let folder = &self.settings().folder;
        if !folder.is_empty() {
            return relative(folder, path).into();
        }
        let package = find_package_file(folder_of(path));
        let folder = package.as_deref().map_or(folder_of(path), folder_of);
        relative(folder, path).into()
    }

    fn variable(self, declaration: Node<'a>) -> Option<Root> {
        let name = declaration.name().filter(|name| name.is(K::Identifier))?;
        Some(Root::Variable(Outside::Variable {
            name: name.text().into(),
            file: self.name_of_file(declaration.file),
        }))
    }

    fn is_window(self, r#type: Type<'a>) -> bool {
        let is_one = |part: &Type<'a>| {
            part.symbol().is_some_and(|symbol| {
                symbol.name() == "Window"
                    && symbol
                        .declarations()
                        .iter()
                        .any(|&declaration| self.is_from_browser(declaration))
            })
        };
        // `Window & typeof globalThis`
        let is_any = |part: &Type<'a>| {
            is_one(part) || (part.is_intersection() && part.types().iter().any(is_one))
        };
        r#type.members().iter().any(is_any)
    }

    /// A quick answer for the many objects that are not global. The others need a closer look.
    fn may_be_global(self, object: Node<'a>, steps: &Steps) -> bool {
        if !steps.take() {
            return true;
        }
        let mut node = unwrap(object);
        let next = |node| self.may_be_global(node, steps);
        match node.kind() {
            K::ConditionalExpression => return next(node.when_true()) || next(node.when_false()),
            K::BinaryExpression => return next(node.left()) || next(node.right()),
            _ => {}
        }
        loop {
            if self.is_window(self.type_at(node)) {
                return true;
            }
            if !is_property_or_element(node) {
                break;
            }
            node = unwrap(node.expression());
        }
        if !node.is(K::Identifier) {
            return false;
        }
        if self.is_global_variable(node) {
            return true;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        declaration.is_some_and(|declaration| match declaration.kind() {
            K::VariableDeclaration if is_loop_variable(declaration) => {
                next(declaration.outer().outer().expression())
            }
            K::VariableDeclaration => {
                self.has_assignments(declaration) || declaration.initializer().is_some_and(next)
            }
            K::BindingElement => declaration
                .ancestors()
                .find(|around| around.is(K::VariableDeclaration))
                .and_then(Node::initializer)
                .is_some_and(next),
            K::Parameter => call_in_place(declaration.outer()).is_some(),
            _ => false,
        })
    }

    /// Whether a name stands for something that all files share.
    fn is_global_variable(self, node: Node<'a>) -> bool {
        // Code that cannot be read, such as Flow types, can have a name without text.
        if node.text().is_empty() || OF_MODULE.contains(&node.text()) {
            return false;
        }
        let Some(declaration) = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
        else {
            return self.symbol_at(node).is_none() || node.text() == "globalThis";
        };
        let is_in_global = || {
            declaration.ancestors().any(|around| {
                around.is(K::ModuleDeclaration)
                    && around.name().is_some_and(|name| name.code() == "global")
            })
        };
        (declaration.file.is_declaration_file() && !declaration.file.is_external_module())
            || is_in_global()
    }
}

/// A place in the code that changes something outside, and what that is.
pub type Change<'a> = (Node<'a>, Outside);

impl<'a> Functions<'a> {
    /// What a node changes that is global, by itself or by a call of a function with a global
    /// object. What is changed in functions that it calls is left to the code of those.
    pub fn global_changes_at(&self, node: Node<'a>) -> Vec<Change<'a>> {
        let targets = assignment_targets(node);
        let variant = Variant {
            unit: function_around(node).unwrap_or(node.file.root()),
            circumstances: Circumstances::default(),
        };
        let mut search = Search::new(self, self.context, &variant);
        if is_call(node) {
            let arguments = arguments_of(node);
            let is_passed = arguments.iter().any(|&object| search.is_global(object))
                || object_of_call(node)
                    .is_some_and(|object| search.is_global(object) && self.may_change_this(node));
            if !is_passed {
                return vec![];
            }
            search.visit_call(node);
        } else {
            for target in targets {
                let named = search.assigned_outside(target);
                search.add_changes(named, target);
            }
        }
        let effects = search.facts.effects.into_iter();
        let changes = effects.filter_map(|(effect, site)| match effect {
            Effect::Mutates(target @ Outside::Global { .. }) => Some((site?, target)),
            _ => None,
        });
        changes.collect()
    }
}

impl<'a> Functions<'a> {
    /// Whether a call can change the object that it is a method of, unlike `console.log`.
    fn may_change_this(&self, call: Node<'a>) -> bool {
        let targets = self.context.callee_of(call, None).targets;
        targets.iter().any(|target| match target.function() {
            Some(target) if target.declaration.body().is_none() => {
                let builtin = self.context.builtin_in(call, target.declaration);
                builtin.is_some_and(|builtin| builtin.mutates.contains(&Place::This))
            }
            _ => true,
        })
    }
}

impl<'a> Search<'a, '_> {
    /// Whether an object can be a global one, or a part of it.
    fn is_global(&self, object: Node<'a>) -> bool {
        let is_name = unwrap(object).is(K::Identifier) || is_property_or_element(unwrap(object));
        let is_global = |root: &Root| matches!(root, Root::Global(_));
        is_name
            && self.context.may_be_global(object, &Steps::new())
            && self
                .roots_of(object, &Steps::new())
                .found
                .iter()
                .any(is_global)
    }

    fn roots_of(&self, expression: Node<'a>, steps: &Steps) -> Roots {
        let node = unwrap(expression);
        if !steps.take() {
            return Roots::unclear();
        }
        let next = |node| self.roots_of(node, steps);
        match node.kind() {
            K::Identifier => return self.roots_of_name(node, steps),
            K::ConditionalExpression => return next(node.when_true()).and(next(node.when_false())),
            K::BinaryExpression => match node.operator() {
                K::EqualsToken | K::CommaToken | K::AmpersandAmpersandToken => {
                    return next(node.right());
                }
                K::BarBarToken
                | K::QuestionQuestionToken
                | K::BarBarEqualsToken
                | K::QuestionQuestionEqualsToken => {
                    return next(node.left()).and(next(node.right()));
                }
                _ => {}
            },
            _ if is_property_or_element(node) => {
                if self.context.is_window(self.context.type_at(node)) {
                    return Roots::one(Root::Global(vec![]));
                }
                let found = next(node.expression()).property(self.name_in(node));
                if !found.found.is_empty() {
                    return found;
                }
            }
            _ => {}
        }
        self.other(node)
    }

    /// For what has no name.
    fn other(&self, node: Node<'a>) -> Roots {
        if self.is_changeable(node) {
            Roots {
                may_be_own: true,
                ..Roots::default()
            }
        } else if self.context.is_window(self.context.type_at(node)) {
            Roots::one(Root::Global(vec![]))
        } else {
            Roots::unclear()
        }
    }

    fn name_in(&self, access: Node<'a>) -> Option<&'a str> {
        if access.is(K::PropertyAccessExpression) {
            access.name().map(Node::text)
        } else {
            self.context.constant_name(access.argument_expression())
        }
    }

    fn roots_of_name(&self, node: Node<'a>, steps: &Steps) -> Roots {
        let context = self.context;
        if context.is_global_variable(node) {
            return Roots::one(Root::Global(vec![]).property(Some(node.text())));
        }
        let declaration = context
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some(declaration) = declaration else {
            return self.other(node);
        };
        let is_outside = !is_within(declaration, self.run);
        let itself = || {
            context
                .variable(declaration)
                .filter(|_| is_outside)
                .map_or_else(|| self.other(node), Roots::one)
        };
        let next = |node| self.roots_of(node, steps);
        let found = match declaration.kind() {
            K::VariableDeclaration if is_loop_variable(declaration) => {
                next(declaration.outer().outer().expression()).property(None)
            }
            K::VariableDeclaration => {
                let values = context.values_of(node, declaration).unwrap_or_default();
                values
                    .into_iter()
                    .map(next)
                    .reduce(Roots::and)
                    .unwrap_or_else(Roots::unclear)
            }
            // `const { location } = window`
            K::BindingElement
                if declaration.dot_dot_dot_token().is_none()
                    && declaration.initializer().is_none()
                    && !context.has_assignments(declaration) =>
            {
                let pattern = declaration.outer();
                let name = declaration
                    .property_name()
                    .or(declaration.name())
                    .filter(|name| !name.is(K::ComputedPropertyName));
                let whole = pattern.outer();
                match whole.initializer().zip(name) {
                    Some((value, name))
                        if whole.is(K::VariableDeclaration)
                            && pattern.is(K::ObjectBindingPattern) =>
                    {
                        next(value).property(Some(name.text()))
                    }
                    _ => Roots::unclear(),
                }
            }
            // `(function (root) { root.jQuery = ... })(window)`
            K::Parameter => {
                let function = declaration.outer();
                let passed = call_in_place(function).and_then(|call| {
                    let index = function.parameters().position(declaration)?;
                    let arguments = call.arguments();
                    let is_spread = |each: Node<'a>| each.is(K::SpreadElement);
                    let is_plain = declaration.dot_dot_dot_token().is_none()
                        && declaration.initializer().is_none()
                        && !context.has_assignments(declaration)
                        && !arguments.iter().any(is_spread);
                    arguments.get(index).filter(|_| is_plain)
                });
                passed.map_or_else(Roots::unclear, next)
            }
            _ => Roots::unclear(),
        };
        let is_global = |root: &Root| matches!(root, Root::Global(_));
        // The value of a variable outside of the run is that variable, unless it is another name for something global.
        let is_alias = found.found.iter().any(is_global);
        let is_known = !found.found.is_empty() || (found.may_be_own && !found.is_unclear);
        if !is_outside && is_known {
            return found;
        }
        if context.is_window(context.type_at(node)) {
            return Roots::one(Root::Global(vec![]));
        }
        if !is_alias {
            return itself();
        }
        let is_all = !found.is_unclear && !found.may_be_own && found.found.iter().all(is_global);
        let globals = Roots {
            found: found.found.into_iter().filter(is_global).collect(),
            ..Roots::default()
        };
        if is_all {
            globals
        } else {
            globals.and(itself())
        }
    }

    /// What an assignment changes, for something that is not own.
    pub fn assigned_outside(&self, target: Node<'a>) -> Named {
        let place = unwrap(target);
        if is_property_or_element(place) {
            let object = self.roots_of(place.expression(), &Steps::new());
            return object
                .property(self.name_in(place))
                .into_named(Root::into_target);
        }
        if !place.is(K::Identifier) {
            return Named::default();
        }
        if self.context.is_global_variable(place) {
            let name = Root::Global(vec![]).property(Some(place.text()));
            // Nothing can be assigned to `window` itself.
            return Roots::one(name).into_named(Root::into_target);
        }
        self.context
            .symbol_at(place)
            .and_then(|symbol| {
                let declarations = symbol.declarations().iter().copied();
                declarations
                    .filter(|declaration| {
                        matches!(
                            declaration.kind(),
                            K::VariableDeclaration
                                | K::BindingElement
                                | K::Parameter
                                | K::FunctionDeclaration
                        ) || is_class_like(*declaration)
                    })
                    .find_map(|declaration| self.context.variable(declaration))
            })
            .map(|variable| Roots::one(variable).into_named(Root::into_target))
            .unwrap_or_default()
    }

    /// What is changed if something is done with an object that is not own.
    pub fn changed_outside(&self, object: Node<'a>) -> Named {
        self.roots_of(object, &Steps::new())
            .into_named(Root::into_changed)
    }

    /// The same for a function of the language, which can tell the names of the properties.
    pub fn changed_by_builtin(&self, object: Node<'a>, builtin: &Builtin, call: Node<'a>) -> Named {
        let arguments = arguments_of(call);
        let is_first = arguments.first() == Some(&object);
        let names: Option<Vec<Option<&str>>> = match builtin.name.as_str() {
            _ if !is_first => None,
            "ObjectConstructor.defineProperty"
            | "Reflect.defineProperty"
            | "Reflect.set"
            | "Reflect.deleteProperty" => arguments
                .get(1)
                .map(|&name| vec![self.context.constant_name(name)]),
            "ObjectConstructor.assign" | "ObjectConstructor.defineProperties" => {
                let mut names = vec![];
                for &argument in &arguments[1..] {
                    let source = unwrap(argument);
                    if !source.is(K::ObjectLiteralExpression) {
                        names.push(None);
                        continue;
                    }
                    names.extend(source.properties().iter().map(|property| {
                        let name = property.name();
                        name.filter(|name| !name.is(K::ComputedPropertyName))
                            .map(Node::text)
                    }));
                }
                Some(names)
            }
            _ => None,
        };
        let Some(names) = names.filter(|names| !names.is_empty()) else {
            return self.changed_outside(object);
        };
        let named = names.into_iter().map(|name| {
            let object = self.roots_of(object, &Steps::new());
            object.property(name)
        });
        named
            .reduce(Roots::and)
            .unwrap_or_default()
            .into_named(Root::into_target)
    }
}
