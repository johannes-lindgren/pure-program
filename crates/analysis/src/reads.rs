//! Finds out what code reads that can change over time.

use std::cell::OnceCell;

use indexmap::IndexMap;
use pure_typescript::{
    Memory, Node, SyntaxKind as K, Type, modifier_flags, node_flags, type_flags,
};
use rustc_hash::{FxBuildHasher, FxHashSet};

use crate::context::Context;
use crate::effects::Place;
use crate::portable::PART;
use crate::syntax::{
    arguments_of, assignment_targets, function_around, is_class_like, is_property_or_element,
    is_within, unwrap,
};
use crate::together::Address;
use crate::trust::FunctionList;

#[derive(Default)]
pub struct ReadMemory<'a> {
    changed: Memory<Node<'a>, bool>,
}

/// What files do with the variables of other files.
#[derive(Default)]
pub struct OtherFiles<'a>(OnceCell<UsesInOtherFiles<'a>>);

#[derive(Default)]
struct UsesInOtherFiles<'a> {
    /// The variables that they assign to, or to something in them.
    changed: FxHashSet<Node<'a>>,
    /// Where they use a variable.
    references: IndexMap<Node<'a>, Vec<Node<'a>>, FxBuildHasher>,
}

/// What one file does with those, for all threads.
pub struct UsesInFile {
    changed: Vec<Address>,
    references: Vec<(Address, Vec<Address>)>,
}

fn is_called(node: Node) -> bool {
    let parent = node.outer();
    parent.is(K::CallExpression) && parent.expression() == node
}

/// `globalThis` is not declared anywhere, but does have what others add to it.
fn is_global_object(node: Node) -> bool {
    node.text() == "globalThis" && access_of(node) != node
}

/// The whole of `a.b.c`, for `a`.
pub fn access_of(node: Node) -> Node {
    let mut node = node;
    loop {
        let parent = node.outer();
        let is_part = (is_property_or_element(parent) && parent.expression() == node)
            || (parent.kind().is_expression() && unwrap(parent) == unwrap(node));
        if !is_part {
            return node;
        }
        node = parent;
    }
}

/// Whether this is changed here. That says enough, so `count++` does not count as reading.
fn is_assigned(node: Node) -> bool {
    let access = access_of(node);
    assignment_targets(access.outer()).contains(&access)
}

/// For a variable that a package exports, only its declaration tells that it can change.
fn is_let_of_library(declaration: Node) -> bool {
    declaration.file.is_declaration_file()
        && declaration.is(K::VariableDeclaration)
        && declaration.combined_flags() & node_flags::LET != 0
}

fn is_variable(node: Node) -> bool {
    matches!(
        node.kind(),
        K::VariableDeclaration | K::Parameter | K::BindingElement | K::ExportAssignment
    )
}

impl<'a> Context<'a> {
    /// Whether changes of this value are tracked. This goes by its type. Vue has no
    /// type for the result of `reactive`, but the plain object type that it gives is
    /// declared in Vue. If a variable was given another type, its value decides.
    pub fn is_reactive(self, expression: Node<'a>) -> bool {
        let Some(types) = self
            .settings()
            .reactive
            .as_ref()
            .and_then(|reactive| reactive.types.as_ref())
        else {
            return false;
        };
        if self.is_reactive_type(self.type_at(expression), types) {
            return true;
        }
        let node = unwrap(expression);
        if !node.is(K::Identifier) {
            return false;
        }
        self.symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|declaration| declaration.is(K::VariableDeclaration))
            .and_then(|declaration| declaration.initializer())
            .map(unwrap)
            .is_some_and(|value| {
                value.is(K::CallExpression) && self.refers_to(value.expression(), Some(types))
            })
    }

    /// Whether this is a name for which a framework reads the value by itself, as Vue does for `count` in a template, where `count` is a ref.
    pub fn is_unwrapped_reactive(self, name: Node<'a>) -> bool {
        if !name.is_wrapped_name() || is_assigned(name) {
            return false;
        }
        let reactive = self.settings().reactive.as_ref();
        let (Some(types), Some(symbol)) = (
            reactive.and_then(|reactive| reactive.types.as_ref()),
            self.symbol_of(name),
        ) else {
            return false;
        };
        let own = symbol.r#type();
        own != self.type_at(name) && self.is_reactive_type(own, types)
    }

    fn is_reactive_type(self, r#type: Type<'a>, types: &FunctionList) -> bool {
        [r#type.alias_symbol(), r#type.symbol()]
            .into_iter()
            .flatten()
            .any(|symbol| self.is_listed(symbol, types))
            || (r#type.is_union_or_intersection()
                && r#type
                    .types()
                    .iter()
                    .any(|&part| self.is_reactive_type(part, types)))
    }

    /// Whether this reads something from outside the run that can change over time, so
    /// that reading it again can give something else.
    pub fn reads_mutable(self, node: Node<'a>, run: Node<'a>) -> bool {
        if is_global_object(node) {
            return self.is_browser_state(node);
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&declaration| !is_assigned(node) && !is_within(declaration, run));
        let Some(declaration) = declaration else {
            return false;
        };
        // `Counter.count` reads something that can change, but `new Counter()` does not have to.
        if is_class_like(declaration) || declaration.is(K::FunctionDeclaration) {
            let access = node.outer();
            return is_property_or_element(access)
                && access.expression() == node
                && !is_called(access)
                && !self.is_readonly(access)
                && self.is_changed_outside(declaration);
        }
        if !is_variable(declaration) {
            return false;
        }
        if self.is_browser_variable(node) {
            return self.is_browser_state(node);
        }
        !self.is_reactive(node)
            && (is_let_of_library(declaration) || self.is_changed_outside(declaration))
    }

    /// Whether a property always has the same value: `static readonly limit = 9`.
    fn is_readonly(self, node: Node<'a>) -> bool {
        node.is(K::PropertyAccessExpression)
            && node
                .name()
                .and_then(|name| self.symbol_at(name)?.value_declaration())
                .is_some_and(|property| {
                    property.combined_modifier_flags() & modifier_flags::READONLY != 0
                })
            && self.is_primitive(node)
    }

    fn uses_in_other_files(self) -> &'a UsesInOtherFiles<'a> {
        self.data().other_files.0.get_or_init(|| {
            let parts: Vec<_> = self.own_files().chunks(PART).collect();
            let uses_in =
                |part: usize| -> Vec<_> { parts[part].iter().map(|&f| self.uses_in(f)).collect() };
            // Each of these questions is about one file, so threads can divide them.
            let worker = &self.shared.worker;
            let all = if self.is_main() {
                let first = worker.first_of(parts.len());
                worker.together.other_files.all(parts.len(), first, uses_in)
            } else {
                (0..parts.len()).map(|part| uses_in(part).into()).collect()
            };
            let mut found = UsesInOtherFiles::default();
            let find = |address: &Address| address.find(self.program);
            for file in all.iter().flat_map(|part| part.iter()) {
                found.changed.extend(file.changed.iter().map(find));
                for (declaration, places) in &file.references {
                    let known = found.references.entry(find(declaration)).or_default();
                    known.extend(places.iter().map(find));
                }
            }
            found
        })
    }

    fn uses_in(self, file: Node<'a>) -> UsesInFile {
        let addresses = |nodes: Vec<Node<'a>>| nodes.into_iter().map(Address::of).collect();
        let references = self.imported_in([file.file]).into_iter();
        UsesInFile {
            changed: addresses(self.changed_elsewhere(file.file)),
            references: references
                .map(|(declaration, places)| (Address::of(declaration), addresses(places)))
                .collect(),
        }
    }

    /// Whether code that runs later than the declaration changes a variable, or the object in it.
    fn is_changed_outside(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.reads.changed;
        if let Some(known) = known.known(&declaration) {
            return known;
        }
        // The answer can lead to itself, through a function that uses this variable. Then the rest of its uses decide.
        known.know(declaration, false);
        let result = self.finds_change(declaration);
        known.know(declaration, result);
        result
    }

    fn finds_change(self, declaration: Node<'a>) -> bool {
        if self
            .changed_in(declaration.file)
            .later
            .contains(&declaration)
        {
            return true;
        }
        let others = self.uses_in_other_files();
        if others.changed.contains(&declaration) {
            return true;
        }
        let container = function_around(declaration);
        // Code next to the declaration is a part of setting it up.
        let references = self.references_to(declaration);
        let mut later = references
            .iter()
            .filter(|&&reference| function_around(reference) != container)
            .chain(others.references.get(&declaration).into_iter().flatten());
        later.any(|&reference| self.is_changed_by_call(reference))
    }

    /// Whether the object in a variable is changed by the function that it is passed to, or by the method that is called on it.
    fn is_changed_by_call(self, reference: Node<'a>) -> bool {
        // `counter.count`, for `import * as counter`.
        let outer = reference.outer();
        let start = if outer.is(K::PropertyAccessExpression) && outer.name() == Some(reference) {
            outer
        } else {
            reference
        };
        let node = access_of(start);
        let call = node.outer();
        if !matches!(call.kind(), K::CallExpression | K::NewExpression) {
            return false;
        }
        let is_receiver = call.expression() == node;
        if is_receiver && (node == start || call.is(K::NewExpression)) {
            return false;
        }
        let index = arguments_of(call).iter().position(|&each| each == node);
        let targets = self.callee_of(call, None).targets;
        targets
            .iter()
            .filter_map(|target| target.declaration())
            .any(|declaration| {
                if declaration.body().is_none() {
                    return self.builtin_in(call, declaration).is_some_and(|builtin| {
                        if is_receiver {
                            builtin.mutates.contains(&Place::This)
                        } else {
                            index.is_some_and(|index| builtin.is_at(index, &builtin.mutates))
                        }
                    });
                }
                let other = self.context_of(declaration.file);
                if is_receiver {
                    return other.changes(declaration, declaration);
                }
                index
                    .and_then(|index| declaration.parameters().get(index))
                    .is_some_and(|parameter| other.changes(declaration, parameter))
            })
    }

    /// Whether this reads a property of an object that can change at any time, such as a ref of React.
    pub fn reads_mutable_object(self, node: Node<'a>) -> bool {
        let Some(mutable) = &self.settings().mutable else {
            return false;
        };
        !is_assigned(node)
            && self
                .type_at(node.expression())
                .members()
                .into_iter()
                .filter_map(|part| part.symbol())
                .any(|symbol| self.is_listed(symbol, mutable))
    }

    /// Whether this reads something like `window.innerWidth`. Classes such as `Node` do not change.
    fn is_browser_state(self, node: Node<'a>) -> bool {
        let is_class = node
            .text()
            .starts_with(|first: char| first.is_ascii_uppercase());
        if is_class || node.outer().is(K::TypeOfExpression) || is_assigned(node) {
            return false;
        }
        let access = access_of(node);
        let parent = access.outer();
        // A call has its own effects.
        if is_called(access) || parent.is(K::TypeOfExpression) {
            return false;
        }
        // `document.body` stays the same object.
        let is_destructured = parent.is(K::VariableDeclaration)
            && parent
                .name()
                .is_some_and(|name| name.is(K::ObjectBindingPattern));
        is_destructured || !self.type_at(access).has_flags(type_flags::OBJECT)
    }

    pub fn is_browser_variable(self, node: Node<'a>) -> bool {
        self.symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .is_some_and(|declaration| {
                declaration.is(K::VariableDeclaration) && self.is_from_browser(declaration)
            })
    }
}
