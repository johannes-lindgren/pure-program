//! Goes through the code of one function, or of anything else that runs as a whole.

use indexmap::map::Entry;
use pure_core::{Effect, FunctionId};
use pure_typescript::{Node, SyntaxKind as K, modifier_flags};
use rustc_hash::FxHashSet;

use super::imports::{is_imported, required_by};
use super::outside::Named;
use super::{Circumstances, Facts, Functions, Variant, is_promise_unit};
use crate::callees::{extended_by, is_global_getter, is_name_of_property};
use crate::context::Context;
use crate::errors::ErrorUnit;
use crate::mapped::is_added_by_mapper;
use crate::ownership::is_deferred;
use crate::reads::access_of;
use crate::syntax::{
    assignment_targets, decorators_of, is_call, is_class_like, is_javascript, is_only_type,
    is_property_or_element, unwrap,
};

pub fn is_jsx(node: Node) -> bool {
    matches!(node.kind(), K::JsxOpeningElement | K::JsxSelfClosingElement)
}

pub fn is_static(member: Node) -> bool {
    member
        .modifiers()
        .iter()
        .any(|modifier| modifier.is(K::StaticKeyword))
}

/// Whether this runs when an object is created.
pub fn is_initialized_field(member: Node) -> bool {
    member.is(K::PropertyDeclaration) && member.initializer().is_some() && !is_static(member)
}

pub struct Search<'a, 'f> {
    pub functions: &'f Functions<'a>,
    pub context: Context<'a>,
    pub unit: Node<'a>,
    pub circumstances: &'f Circumstances<'a>,
    /// Where the variables are that belong to what runs.
    pub declaration: Node<'a>,
    /// What this is a part of. Everything that was created since that began may be changed.
    pub run: Node<'a>,
    pub errors: ErrorUnit<'a>,
    pub facts: Facts<'a>,
    pub visited: FxHashSet<Node<'a>>,
    /// Names of variables that TypeScript takes for global ones.
    mistaken: Vec<&'a str>,
}

impl<'a, 'f> Search<'a, 'f> {
    pub fn new(
        functions: &'f Functions<'a>,
        context: Context<'a>,
        variant: &'f Variant<'a>,
    ) -> Self {
        let unit = variant.unit;
        let circumstances = &variant.circumstances;
        let is_whole =
            unit.kind().is_function_like() || (circumstances.is_creation && is_class_like(unit));
        let declaration = if is_whole { unit } else { unit.file.root() };
        let mistaken = context.mistaken_for_global(unit.file).to_vec();
        Self {
            functions,
            context,
            unit,
            circumstances,
            declaration,
            run: circumstances.run.unwrap_or(declaration),
            errors: ErrorUnit {
                node: unit,
                handled: circumstances.handled(),
            },
            facts: Facts::default(),
            visited: FxHashSet::default(),
            mistaken,
        }
    }

    pub fn run(mut self) -> Facts<'a> {
        let unit = self.unit;
        if unit.kind().is_function_like() {
            self.add_decorated(unit);
            if let Some(class) = unit.parent().filter(|&parent| is_class_like(parent)) {
                self.add_decorated(class);
            }
            self.visit_function(unit);
            if unit.is(K::Constructor) {
                // These run too, but are not part of the constructor's body.
                for member in unit.outer().members().iter() {
                    if is_initialized_field(member) {
                        self.add_decorated(member);
                        member
                            .initializer()
                            .into_iter()
                            .for_each(|value| self.visit(value));
                    }
                }
            }
        } else if self.circumstances.is_creation {
            self.add_creation(unit);
        } else {
            self.visit_outside(unit);
        }
        self.facts
    }

    /// See [`Functions::keeping_hidden_apart`].
    pub fn is_hidden_apart(&self) -> bool {
        self.functions.is_hidden_apart
    }

    pub fn add_effect(&mut self, effect: Effect, site: Node<'a>) {
        let Facts {
            effects,
            imported,
            besides_imports,
            ..
        } = &mut self.facts;
        if is_imported(site) {
            imported.push((effect.clone(), site));
        } else if imported.iter().any(|(other, _)| *other == effect) {
            besides_imports.entry(effect.clone()).or_insert(site);
        }
        effects.entry(effect).or_insert(Some(site));
    }

    /// Adds changes of what the run did not create. What has no name is only a side effect.
    pub fn add_changes(&mut self, named: Named, site: Node<'a>) {
        for target in named.targets {
            self.add_effect(Effect::Mutates(target), site);
        }
        if !named.is_complete {
            self.add_effect(Effect::SideEffect, site);
        }
    }

    /// Adds a function that runs, with all of its errors.
    pub fn add_call(&mut self, id: FunctionId, site: Node<'a>) {
        self.facts.calls.insert(id, site);
    }

    /// Adds a function of which the errors may be caught. It only counts as caught if that is so in each place.
    pub fn add_call_with(&mut self, id: FunctionId, is_caught: bool, site: Node<'a>) {
        let Facts { calls, caught, .. } = &mut self.facts;
        match calls.entry(id) {
            Entry::Vacant(entry) => {
                entry.insert(site);
                if is_caught {
                    caught.insert(id);
                }
            }
            Entry::Occupied(mut entry) => {
                if !is_caught && caught.shift_remove(&id) {
                    entry.insert(site);
                }
            }
        }
    }

    pub fn visit_function(&mut self, function: Node<'a>) {
        if !self.visited.insert(function) {
            return;
        }
        self.context.note_visit(function);
        let outer = self.run;
        // The import of a module does not wait for these.
        if self.run.is(K::SourceFile) && is_deferred(function) {
            self.run = function;
        }
        for part in function.parameters().iter().chain(function.body()) {
            self.visit(part);
        }
        if self.is_hidden_apart() {
            self.facts.triggers.add_function(function);
        }
        self.run = outer;
    }

    pub fn visit(&mut self, node: Node<'a>) {
        // Defining a function does not run it. It gets its own facts when called.
        // The same goes for a class, except for its static parts.
        let kind = node.kind();
        if is_only_type(kind) {
            return;
        }
        if self.is_on_import() && !self.context.runs_on_import(node) {
            return;
        }
        // What a content mapper puts into a function of its own ran as a part of the module.
        if kind.is_function_like() && self.is_on_import() && is_added_by_mapper(node) {
            self.visit_function(node);
            return;
        }
        if kind.is_function_like() || is_initialized_field(node) {
            for decorator in decorators_of(node) {
                self.visit(decorator);
            }
            let name = node
                .name()
                .filter(|name| !kind.is_function_like() || name.is(K::ComputedPropertyName));
            if let Some(name) = name {
                self.visit(name);
            }
            return;
        }
        if node.is(K::Identifier)
            && self.mistaken.contains(&node.text())
            && !is_name_of_property(node)
        {
            self.add_effect(Effect::Unknown, node);
        }
        if is_jsx(node) || node.is(K::JsxOpeningFragment) {
            self.add_jsx(node);
        }
        self.visit_part_of_class(node);
        if self.context.is_closed() && self.context.is_from_outside(node) {
            self.add_effect(Effect::Unknown, node);
        }
        if let Some(required) = required_by(node) {
            self.add_import(required, true);
            if !self.context.has_own_require(node) {
                return;
            }
        }
        if !is_added_by_mapper(node) {
            self.visit_own_effects(node);
        }
        for child in node.children() {
            self.visit(child);
        }
    }

    /// Whether this is about a statement of a module.
    fn is_on_import(&self) -> bool {
        let is_statement =
            |node: Node<'a>| node.parent().is_some_and(|parent| parent.is(K::SourceFile));
        self.declaration.is(K::SourceFile) && is_statement(self.unit)
    }

    /// What a node does by itself, without its children.
    fn visit_own_effects(&mut self, node: Node<'a>) {
        if is_call(node) && !is_global_getter(node) {
            self.visit_call(node);
        }
        self.visit_errors(node);
        // Every name in it can be a property of the object, with a getter.
        if node.is(K::WithStatement) {
            self.add_effect(Effect::Unknown, node.expression());
        }
        self.add_implicit_calls(node);
        if self.is_hidden_apart() {
            let context = self.context;
            context.add_triggers_in(node, &mut self.facts.triggers);
        }
        self.visit_changes(node);
        self.visit_reads(node);
    }

    fn visit_part_of_class(&mut self, node: Node<'a>) {
        if node.is(K::PropertyDeclaration) {
            self.add_decorated(node);
        }
        // `class Box extends Base {}`, with a decorator that gives another `Base`.
        if is_class_like(node) {
            let base = extended_by(node).and_then(|base| self.context.class_of(base));
            if let Some(base) = base {
                self.add_decorated(base);
            }
        }
        if node.is(K::Decorator) {
            let decorator = node.expression();
            let targets = self.context.functions_of(decorator, None);
            self.add_callees(&targets, decorator, &Circumstances::default(), None);
        }
    }

    /// What throws, or can be rejected, without a call of a function that does.
    fn visit_errors(&mut self, node: Node<'a>) {
        let (context, errors) = (self.context, self.errors);
        if node.is(K::ThrowStatement)
            && !context.cannot_run(node)
            && !context.is_error_caught(node, errors)
        {
            self.add_effect(Effect::Throws, node.expression());
        }
        if node.is(K::BinaryExpression)
            && context.can_division_throw(node)
            && !context.is_error_caught(node, errors)
        {
            self.add_effect(Effect::Throws, node);
        }
        if node.is(K::NewExpression)
            && !context.is_rejection_caught(node, errors, false)
            && context.may_reject(node)
        {
            self.add_effect(Effect::Throws, node);
        }
        if (node.is(K::Identifier) || is_property_or_element(node))
            && context.is_foreign_promise(node, errors)
        {
            self.functions.foreign_promises.borrow_mut().insert(node);
            self.add_effect(Effect::Throws, node);
        }
        if is_promise_unit(self.unit)
            && node.is(K::Identifier)
            && let Some(promise) = context.outer_promise_of(node, errors)
        {
            let id = self.functions.id_of(
                promise,
                Circumstances {
                    is_throw_caught: true,
                    ..Circumstances::default()
                },
            );
            self.add_call(id, node);
        }
    }

    fn visit_changes(&mut self, node: Node<'a>) {
        let context = self.context;
        // `class Box extends Base { size = 1 }`, with a base that gives an object that was there already.
        if is_class_like(node) {
            let is_own_field = |member: Node<'a>| {
                member.is(K::PropertyDeclaration)
                    && member.combined_modifier_flags() & modifier_flags::STATIC == 0
            };
            if node.members().iter().any(is_own_field) && context.may_replace_this(node) {
                self.add_effect(Effect::SideEffect, node);
            }
        }
        for target in assignment_targets(node) {
            let place = unwrap(target);
            let is_export = self.declaration.is(K::SourceFile)
                && is_javascript(self.declaration.file)
                && context.is_module_exports(place);
            let is_inside = is_export
                || if is_property_or_element(place) {
                    self.is_own(place.expression())
                } else {
                    context.is_local_variable(place, self.run) || context.is_own_replacement(place)
                };
            if !is_inside {
                let named = self.assigned_outside(target);
                self.add_changes(named, target);
            }
        }
        for iterator in context.iterators_used_in(node) {
            if !self.is_changeable(iterator) {
                let named = self.changed_outside(iterator);
                self.add_changes(named, iterator);
            }
        }
        // There is no telling whose iterator that is.
        if context.uses_up_iterator(node) || context.is_hidden_left_in(node) {
            self.add_effect(Effect::Unknown, node);
        }
    }

    fn visit_reads(&mut self, node: Node<'a>) {
        let context = self.context;
        let is_read = is_property_or_element(node) && context.is_reactive(node.expression());
        if is_read || context.is_unwrapped_reactive(node) {
            self.add_effect(Effect::ReadsReactive, node);
        }
        if node.is(K::Identifier) && context.reads_mutable(node, self.run) {
            let site = if context.is_browser_variable(node) {
                access_of(node)
            } else {
                node
            };
            self.add_effect(Effect::ReadsMutable, site);
        }
        if node.is(K::PropertyAccessExpression) && context.reads_mutable_object(node) {
            self.add_effect(Effect::ReadsMutable, node);
        }
    }
}
