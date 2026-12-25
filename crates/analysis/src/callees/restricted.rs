//! What a call or JSX passes to code that only allows some effects, according to the settings.

use std::borrow::Cow;
use std::rc::Rc;

use pure_core::Effect;
use pure_typescript::{Node, SignatureKind, SyntaxKind as K, Type, type_flags};
use rustc_hash::FxHashSet;

use super::{DescribedCall, Environment, Target, Targets, Value};
use crate::context::Context;
use crate::effects::{FunctionEffects, ParameterEffects, PromiseEffects, Same};
use crate::syntax::{
    arguments_of, is_class_like, is_function_literal, is_string_literal_like, unwrap,
};

pub struct Restricted<'a> {
    /// The argument, or a part of it.
    pub argument: Node<'a>,
    /// The functions that it can be.
    pub targets: Vec<Target<'a>>,
    /// The class that it is instead. Then this is about creating an object with it.
    pub created: Option<Node<'a>>,
    /// For a promise instead of a function, or with functions in `targets`, for the promise that those return.
    pub promise: Option<PromiseEffects>,
    /// Whether something else is said about the promise that the functions return, so that `allow` is not about that.
    pub is_promise_apart: bool,
    pub allow: Vec<Effect>,
}

/// What can be given to code that only allows some effects.
#[derive(Clone, Debug, Default)]
pub struct Passable<'a> {
    pub targets: Vec<Target<'a>>,
    pub classes: Vec<Node<'a>>,
}

impl<'a> Passable<'a> {
    fn unclear() -> Self {
        Self::of(vec![Target::Unresolved])
    }

    /// Neither a function nor a class.
    fn nobody() -> Self {
        Self::default()
    }

    fn of(targets: Vec<Target<'a>>) -> Self {
        Self {
            targets,
            classes: vec![],
        }
    }

    fn class(declaration: Node<'a>) -> Self {
        Self {
            targets: vec![],
            classes: vec![declaration],
        }
    }

    fn together(all: impl IntoIterator<Item = Self>) -> Self {
        let mut found = Self::default();
        for each in all {
            found.targets.extend(each.targets);
            for declaration in each.classes {
                if !found.classes.contains(&declaration) {
                    found.classes.push(declaration);
                }
            }
        }
        found
    }
}

/// Something that is written in an object or list. The value can also be a method, a getter or a setter.
pub struct ObjectPart<'a> {
    pub name: Option<Cow<'a, str>>,
    pub value: Node<'a>,
}

impl ObjectPart<'_> {
    pub fn is_expression(&self) -> bool {
        !self.is_method() && !self.is_accessor()
    }

    pub fn is_method(&self) -> bool {
        self.value.is(K::MethodDeclaration)
    }

    pub fn is_accessor(&self) -> bool {
        is_accessor(self.value)
    }
}

pub fn is_accessor(node: Node) -> bool {
    matches!(node.kind(), K::GetAccessor | K::SetAccessor)
}

/// Finds what a call passes that has a limit.
struct Limits<'a, 'r> {
    context: Context<'a>,
    /// Without a call, there is nothing that says what the functions get. That is so for JSX.
    run: Option<&'r DescribedCall<'a>>,
    found: Vec<Restricted<'a>>,
}

impl<'a> Limits<'a, '_> {
    fn visit(
        &mut self,
        argument: Node<'a>,
        passed: &Passable<'a>,
        parameter: &Rc<ParameterEffects>,
    ) {
        if !parameter.has_limit() {
            return;
        }
        let context = self.context;
        let functions: Vec<_> = passed
            .targets
            .iter()
            .map(|target| match self.run {
                Some(run) => run.with_given(target, parameter),
                None => target.clone(),
            })
            .collect();
        let returned_promise = parameter
            .returns
            .as_ref()
            .and_then(|returns| returns.promise.clone());
        if let Some(promise) = &parameter.promise {
            self.found.push(Restricted {
                argument,
                targets: vec![],
                created: None,
                allow: promise.effects.clone(),
                promise: Some(promise.clone()),
                is_promise_apart: false,
            });
        }
        if let Some(allow) = &parameter.effects {
            self.found.push(Restricted {
                argument,
                targets: functions.clone(),
                created: None,
                promise: None,
                is_promise_apart: returned_promise.is_some(),
                allow: allow.clone(),
            });
            for &created in &passed.classes {
                self.found.push(Restricted {
                    argument,
                    targets: vec![],
                    created: Some(created),
                    promise: None,
                    is_promise_apart: false,
                    allow: allow.clone(),
                });
            }
        }
        if let Some(promise) = returned_promise.filter(|_| !functions.is_empty()) {
            self.found.push(Restricted {
                argument,
                targets: functions.clone(),
                created: None,
                allow: promise.effects.clone(),
                promise: Some(promise),
                is_promise_apart: false,
            });
        }
        if let Some(returns) = parameter.returns.as_ref().filter(|each| each.has_limit()) {
            let itself = Rc::new(ParameterEffects {
                inside: None,
                promise: None,
                ..(**returns).clone()
            });
            let returned = functions
                .iter()
                .flat_map(|target| context.returned_from(target, argument))
                .collect();
            self.visit(argument, &Passable::of(returned), &itself);
            // Calling a class with `new` gives an object with its methods.
            for (name, part) in returns.inside.iter().flatten() {
                if !part.has_limit() {
                    continue;
                }
                for target in &functions {
                    let inside = context.inside_returned(target, argument, name);
                    self.visit(argument, &inside, part);
                }
                for &declaration in &passed.classes {
                    self.visit(argument, &context.member_of(declaration, name, &[]), part);
                }
            }
        }
        let Some(inside) = &parameter.inside else {
            return;
        };
        if passed.classes.is_empty() {
            self.visit_inside(argument, parameter);
        } else if let Some(limited) = inside.values().find(|part| part.has_limit()) {
            self.visit(argument, &Passable::unclear(), &without_inside(limited));
        }
    }

    fn visit_inside(&mut self, argument: Node<'a>, parameter: &Rc<ParameterEffects>) {
        let context = self.context;
        let env = self.run.and_then(|run| run.env.as_ref());
        let Some(parts) = context.parts_of(argument) else {
            let targets = context.functions_inside(argument, env);
            // It is not clear which of these it is about, so it is about all of them.
            if !targets.is_empty() {
                let passed = Passable::of(targets.to_vec());
                for part in parameter.inside.iter().flat_map(|inside| inside.values()) {
                    self.visit(argument, &passed, &without_inside(part));
                }
            }
            return;
        };
        for each in parts {
            let part = parameter.part(each.name.as_deref());
            let Some(part) = part.filter(|part| part.has_limit()) else {
                continue;
            };
            if each.is_expression() {
                let passed = context.given_as_argument(each.value, env);
                self.visit(each.value, &passed, &part);
            } else {
                let target = if each.is_accessor() {
                    Target::Unresolved
                } else {
                    Target::of(each.value)
                };
                self.visit(argument, &Passable::of(vec![target]), &part);
            }
        }
    }
}

fn without_inside(parameter: &ParameterEffects) -> Rc<ParameterEffects> {
    Rc::new(ParameterEffects {
        inside: None,
        ..parameter.clone()
    })
}

/// Whether this is a name such as `div`, that stands for itself.
fn is_intrinsic(element: Node) -> bool {
    let name = element.tag_name();
    name.is(K::JsxNamespacedName)
        || (name.is(K::Identifier)
            && (name
                .text()
                .starts_with(|first: char| first.is_ascii_lowercase())
                || name.text().contains('-')))
}

impl<'a> Context<'a> {
    /// What is known about calling a function that has no source here.
    pub fn entry_of(self, target: &Target<'a>) -> Option<Rc<FunctionEffects>> {
        self.effects_in(target.declaration()?)
    }

    /// What a call passes that may only have some effects, according to the settings.
    pub fn restricted_in(
        self,
        call: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Restricted<'a>> {
        let callee = self.callee_of(call, env);
        let written = [
            self.find_written(call.expression()),
            self.find_written_by_type(call.expression()),
        ];
        let mut seen = FxHashSet::default();
        let entries = written
            .into_iter()
            .chain(callee.targets.iter().map(|target| self.entry_of(target)))
            .flatten()
            .filter(|entry| seen.insert(Same(entry.clone())));
        let mut found = vec![];
        for entry in entries {
            let run = DescribedCall {
                context: self,
                call,
                entry: entry.clone(),
                env: env.cloned(),
            };
            for argument in arguments_of(call) {
                let index = super::position_of(call, argument);
                let parameter = index.and_then(|index| entry.parameter_at(index));
                if let Some(parameter) = parameter.filter(|parameter| parameter.has_limit()) {
                    let passed = self.given_as_argument(argument, env);
                    found.extend(self.restricted_by(argument, &passed, parameter, Some(&run)));
                }
            }
        }
        found
    }

    fn restricted_by(
        self,
        argument: Node<'a>,
        passed: &Passable<'a>,
        parameter: &Rc<ParameterEffects>,
        run: Option<&DescribedCall<'a>>,
    ) -> Vec<Restricted<'a>> {
        let mut limits = Limits {
            context: self,
            run,
            found: vec![],
        };
        limits.visit(argument, passed, parameter);
        limits.found.retain(|each| {
            !each.targets.is_empty() || each.created.is_some() || each.promise.is_some()
        });
        limits.found
    }

    /// Anything else than a function or a class is ignored here, since most functions take other values too.
    fn given_as_argument(self, argument: Node<'a>, env: Option<&Environment<'a>>) -> Passable<'a> {
        if self.is_callable(argument) || self.is_class(argument) {
            self.passable_from(argument, env, &[])
        } else {
            Passable::nobody()
        }
    }

    /// Whether an expression is a class, which can only be called with `new`.
    pub fn is_class(self, expression: Node<'a>) -> bool {
        is_class_type(self.type_at(expression))
    }

    /// The functions and classes that an expression can be. A text is neither. All else is unknown.
    fn passable_from(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
        seen: &[Node<'a>],
    ) -> Passable<'a> {
        let node = unwrap(expression);
        if is_text(self.type_at(node)) {
            return Passable::nobody();
        }
        if seen.contains(&node) {
            return Passable::unclear();
        }
        let next = |part: Node<'a>| {
            let seen = [seen, &[node]].concat();
            self.context_of(part.file).passable_from(part, env, &seen)
        };
        // What a person said about a class is about all of it.
        if self.find_written(node).is_none() {
            if let Some(branches) = self.branches_of(node) {
                return Passable::together(branches.into_iter().map(next));
            }
            let declaration = if node.is(K::ClassExpression) {
                Some(node)
            } else if matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
                self.symbol_of(node)
                    .and_then(|symbol| symbol.value_declaration())
            } else {
                None
            };
            // `const Tag = isLink ? Link : "span"`
            let value = declaration.and_then(|declaration| match declaration.kind() {
                K::VariableDeclaration => self.initial_value(declaration),
                K::ExportAssignment => Some(declaration.expression()),
                _ => None,
            });
            if let Some(value) = value {
                let itself = unwrap(value);
                if !is_function_literal(itself) && !itself.is(K::CallExpression) {
                    return next(value);
                }
            }
            if let Some(declaration) = declaration.filter(|&each| is_class_like(each)) {
                let is_unclear = declaration.file.is_declaration_file()
                    || self.is_assigned_variable(declaration);
                return if is_unclear {
                    Passable::unclear()
                } else {
                    Passable::class(declaration)
                };
            }
        }
        // A class can also come along another way.
        let mut found = Passable::nobody();
        for target in self.functions_of(node, env).iter() {
            match target.declaration() {
                Some(declaration) if declaration.is(K::Constructor) => {
                    found.classes.push(declaration.outer());
                }
                _ => found.targets.push(target.clone()),
            }
        }
        found
    }

    /// The method with this name in the objects of a class. None if it does not have one.
    fn member_of(self, declaration: Node<'a>, name: &str, rendered: &[Node<'a>]) -> Passable<'a> {
        let own = self.context_of(declaration.file);
        if rendered.contains(&declaration) {
            return Passable::unclear();
        }
        let chain = [rendered, &[declaration]].concat();
        let is_computed = |member: Node<'a>| {
            member
                .name()
                .is_some_and(|name| name.is(K::ComputedPropertyName))
        };
        if name == "*" || declaration.members().iter().any(is_computed) {
            return Passable::unclear();
        }
        // Something else can be put in its place.
        let writes = own.unclear_writes();
        let is_replaced = writes.by_name.get(name).is_some_and(|writes| {
            writes.iter().any(|write| {
                write
                    .target
                    .is_none_or(|target| own.may_be_of(target.expression(), chain[0]))
            })
        });
        if is_replaced {
            return Passable::unclear();
        }
        let is_static = |member: Node<'a>| {
            member
                .modifiers()
                .iter()
                .any(|each| each.is(K::StaticKeyword))
        };
        let member = declaration
            .members()
            .iter()
            .filter(|&member| {
                member.name().is_some_and(|own| own.text() == name)
                    && !is_static(member)
                    && (!member.is(K::MethodDeclaration) || member.body().is_some())
            })
            .last();
        if let Some(member) = member {
            return match (member.kind(), member.initializer()) {
                (K::MethodDeclaration, _) => Passable::of(vec![Target::of(member)]),
                (K::PropertyDeclaration, Some(value)) => own.passable_from(value, None, &[]),
                _ => Passable::unclear(),
            };
        }
        let Some(base) = extended_by(declaration) else {
            return Passable::nobody();
        };
        // What a library has there is a part of what its entry says about creating an object.
        let classes = own.passable_from(base, None, &[]).classes;
        Passable::together(
            classes
                .into_iter()
                .map(|found| own.member_of(found, name, &chain)),
        )
    }

    /// Whether an object can be one of this class, or the prototype of those.
    fn may_be_of(self, object: Node<'a>, declaration: Node<'a>) -> bool {
        let r#type = self.type_at(object);
        let other = r#type
            .symbol()
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&other| is_class_like(other) && !other.file.is_declaration_file());
        let Some(other) = other else {
            return self
                .program
                .is_assignable(self.type_at(declaration), r#type);
        };
        let mut seen = vec![];
        let mut next = Some(declaration);
        while let Some(each) = next {
            if each == other {
                return true;
            }
            if seen.contains(&each) {
                return false;
            }
            seen.push(each);
            next = extended_by(each).and_then(|base| self.class_of(base));
        }
        false
    }

    /// What runs to create an object with a class that is not defined in place, such as one that another class extends.
    pub fn constructor_of(self, expression: Node<'a>) -> Value<'a> {
        self.written_value(expression).unwrap_or_else(|| {
            let declared = self.declarations_of(self.type_at(expression), SignatureKind::Construct);
            self.declared_values(expression, &declared)
        })
    }

    /// What has this name in the object that a function returns, or in what its promise resolves to.
    fn inside_returned(self, target: &Target<'a>, argument: Node<'a>, name: &str) -> Passable<'a> {
        let function = target
            .function()
            .filter(|function| function.declaration.body().is_some() && !function.is_bound);
        let Some(function) = function else {
            let mut is_any = false;
            let may_have = self.type_at(argument).members().into_iter().any(|part| {
                part.call_signatures().iter().any(|signature| {
                    is_any = true;
                    self.may_have(signature.return_type(), name)
                })
            });
            return if is_any && !may_have {
                Passable::nobody()
            } else {
                Passable::unclear()
            };
        };
        let own = self.context_of(function.declaration.file);
        if function.declaration.asterisk_token().is_some() {
            return Passable::unclear();
        }
        Passable::together(
            self.returned_by(function.declaration)
                .iter()
                .map(|&value| own.inside_value(value, name, function.env.as_ref())),
        )
    }

    /// Whether a value of this type can have a function with this name inside.
    fn may_have(self, returned: Type<'a>, name: &str) -> bool {
        const UNCLEAR: u32 = type_flags::ANY | type_flags::UNKNOWN | type_flags::INSTANTIABLE;
        let r#type = returned.awaited().unwrap_or(returned);
        if r#type.is_union() {
            return r#type.types().iter().any(|&part| self.may_have(part, name));
        }
        if r#type.has_flags(UNCLEAR) || name == "*" {
            return true;
        }
        let Some(property) = r#type.property(name) else {
            return r#type.has_flags(type_flags::OBJECT) && r#type.string_index_type().is_some();
        };
        let value = property.r#type();
        value.has_flags(UNCLEAR) || self.is_function_type(value) || is_class_type(value)
    }

    fn inside_value(
        self,
        value: Node<'a>,
        name: &str,
        env: Option<&Environment<'a>>,
    ) -> Passable<'a> {
        let node = unwrap(value);
        if !self.may_have(self.type_at(node), name) {
            return Passable::nobody();
        }
        if node.is(K::AwaitExpression) {
            return self.inside_value(node.expression(), name, env);
        }
        if let Some(branches) = self.branches_of(node) {
            return Passable::together(
                branches
                    .into_iter()
                    .map(|branch| self.inside_value(branch, name, env)),
            );
        }
        if let Some(parts) = self.parts_of(node) {
            let mut same = parts
                .iter()
                .filter(|part| part.name.as_deref().is_none_or(|each| each == name));
            return match (same.next(), same.next()) {
                (Some(part), None) if part.name.is_some() && part.is_expression() => {
                    self.passable_from(part.value, env, &[])
                }
                (Some(part), None) if part.is_method() => {
                    Passable::of(vec![Target::of(part.value)])
                }
                _ => Passable::unclear(),
            };
        }
        if !node.is(K::CallExpression) {
            return Passable::unclear();
        }
        if node.expression().is(K::ImportKeyword) {
            return self.export_of(node.arguments().first(), name);
        }
        // `import("./pages").then((pages) => ({ default: pages.Home }))`
        let method = unwrap(node.expression());
        let callback = node.arguments().first();
        let is_then = method.is(K::PropertyAccessExpression)
            && method.name().is_some_and(|name| name.text() == "then")
            && node.arguments().len() == 1
            && is_import_call(unwrap(method.expression()));
        let literal = callback.filter(|_| is_then).map(unwrap);
        match literal.filter(|&each| is_function_literal(each)) {
            Some(literal) if literal.asterisk_token().is_none() => Passable::together(
                self.returned_by(literal)
                    .iter()
                    .map(|&returned| self.inside_value(returned, name, env)),
            ),
            _ => Passable::unclear(),
        }
    }

    /// What a module exports under a name.
    fn export_of(self, specifier: Option<Node<'a>>, name: &str) -> Passable<'a> {
        let exported = specifier
            .filter(|&specifier| is_string_literal_like(specifier))
            .and_then(|specifier| self.symbol_at(specifier))
            .and_then(|module| {
                let mut exports = module.module_exports().iter().copied();
                exports.find(|symbol| symbol.name() == name)
            })
            .map(crate::syntax::without_alias);
        let mut declarations = exported
            .iter()
            .flat_map(|symbol| symbol.declarations())
            .copied()
            .filter(|each| {
                !matches!(
                    each.kind(),
                    K::InterfaceDeclaration | K::TypeAliasDeclaration
                )
            });
        let (Some(declaration), None) = (declarations.next(), declarations.next()) else {
            return Passable::unclear();
        };
        if declaration.file.is_declaration_file() || self.is_assigned_variable(declaration) {
            return Passable::unclear();
        }
        if is_class_like(declaration) {
            return Passable::class(declaration);
        }
        if declaration.is(K::FunctionDeclaration) {
            return Passable::of(vec![Target::of(declaration)]);
        }
        match self.initial_value(declaration) {
            Some(value) => self.context_of(value.file).passable_from(value, None, &[]),
            None => Passable::unclear(),
        }
    }

    /// What JSX renders, as far as that is a function or a class. All that cannot be followed counts.
    pub fn rendered_by(self, element: Node<'a>, env: Option<&Environment<'a>>) -> Passable<'a> {
        if is_intrinsic(element) {
            Passable::nobody()
        } else {
            self.passable_from(element.tag_name(), env, &[])
        }
    }

    /// The same as `restricted_in`, for the call that JSX stands for. An error is a mistake in the config.
    pub fn restricted_in_jsx(
        self,
        element: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Result<Vec<Restricted<'a>>, String> {
        use crate::effects::Place;

        let Some(entry) = self.find_jsx(element) else {
            return Ok(vec![]);
        };
        let has_other = entry.params.as_ref().is_some_and(|params| {
            let mut others = params.0.iter().filter(|(key, _)| **key != Place::At(0));
            others.any(|(_, other)| other.has_limit())
        });
        if has_other {
            return Err(format!(
                "The entry for `jsx` of `{}` in `effects` of the config has `effects` for another parameter than `0`. In JSX, that is only checked for what is rendered",
                self.settings().jsx.as_deref().unwrap_or("undefined")
            ));
        }
        let parameter = entry.parameter_at(0).filter(|each| each.has_limit());
        Ok(parameter.map_or_else(Vec::new, |parameter| {
            let rendered = self.rendered_by(element, env);
            self.restricted_by(element.tag_name(), &rendered, parameter, None)
        }))
    }

    /// Functions in what an element passes on, such as its event handlers and its children.
    pub fn functions_in_props(
        self,
        element: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Vec<Target<'a>> {
        let functions_in = |expression: Node<'a>| -> Targets<'a> {
            if self.is_callable(expression) {
                self.functions_of(expression, env)
            } else {
                self.functions_inside(expression, env)
            }
        };
        let in_braces = |node: Option<Node<'a>>| {
            node.filter(|node| node.is(K::JsxExpression))
                .and_then(crate::syntax::optional_expression)
        };
        let attributes = element.attributes().properties();
        let in_attributes = attributes.iter().filter_map(|attribute| {
            if attribute.is(K::JsxSpreadAttribute) {
                Some(attribute.expression())
            } else {
                in_braces(attribute.initializer())
            }
        });
        let children = element
            .parent()
            .filter(|parent| parent.is(K::JsxElement))
            .into_iter()
            .flat_map(|parent| parent.jsx_children().iter())
            .filter_map(|child| in_braces(Some(child)));
        in_attributes
            .chain(children)
            .flat_map(|expression| functions_in(expression).to_vec())
            .collect()
    }

    /// What is written in an object or list, with its names. `None` if there can be more.
    pub fn parts_of(self, expression: Node<'a>) -> Option<Vec<ObjectPart<'a>>> {
        let node = unwrap(expression);
        if node.is(K::ArrayLiteralExpression) {
            let elements = node.elements();
            if elements.iter().any(|each| each.is(K::SpreadElement)) {
                return None;
            }
            let parts = elements
                .iter()
                .enumerate()
                .map(|(index, value)| ObjectPart {
                    name: Some(index.to_string().into()),
                    value,
                });
            return Some(parts.collect());
        }
        if !node.is(K::ObjectLiteralExpression) {
            return None;
        }
        let parts = node.properties().iter().map(|property| {
            let name = property.name()?;
            let value = match property.kind() {
                K::PropertyAssignment => property.initializer()?,
                K::ShorthandPropertyAssignment => name,
                _ => property,
            };
            Some(ObjectPart {
                name: self.name_written(name).map(Cow::Borrowed),
                value,
            })
        });
        parts.collect()
    }

    /// The name of a property, also for `["name"]`. `None` if that is not clear.
    pub fn name_written(self, name: Node<'a>) -> Option<&'a str> {
        if name.is(K::ComputedPropertyName) {
            self.constant_name(name.expression())
        } else {
            Some(name.text())
        }
    }
}

fn is_class_type(r#type: Type) -> bool {
    if r#type.is_union() {
        r#type.types().iter().any(|&part| is_class_type(part))
    } else {
        !r#type.construct_signatures().is_empty() && r#type.call_signatures().is_empty()
    }
}

fn is_text(r#type: Type) -> bool {
    if r#type.is_union() {
        r#type.types().iter().all(|&part| is_text(part))
    } else {
        r#type.has_flags(type_flags::STRING_LIKE | type_flags::UNDEFINED | type_flags::NULL)
    }
}

pub fn extended_by(declaration: Node) -> Option<Node> {
    declaration
        .heritage_clauses()
        .iter()
        .find(|clause| !clause.is_implements())?
        .types()
        .first()
        .map(|r#type| r#type.expression())
}

fn is_import_call(node: Node) -> bool {
    node.is(K::CallExpression) && node.expression().is(K::ImportKeyword)
}
