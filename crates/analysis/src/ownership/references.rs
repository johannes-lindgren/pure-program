//! Where a file uses its variables, and what it assigns to them.

use std::rc::Rc;

use indexmap::IndexMap;
use pure_typescript::{File, Memory, Node, Symbol, SyntaxKind as K, Visit, symbol_flags};
use rustc_hash::{FxBuildHasher, FxHashMap};

use crate::context::Context;
use crate::syntax::{
    add_to, assignment_targets, find_ancestor, function_around, is_javascript, unwrap,
};
use crate::trust::name_of_declaration;

pub type ByName<'a> = IndexMap<&'a str, Vec<Node<'a>>, FxBuildHasher>;

#[derive(Default)]
pub struct Assignments<'a> {
    /// By declaration. It is `None` if a value is not simply written there.
    pub variables: FxHashMap<Node<'a>, Vec<Option<Node<'a>>>>,
    /// The values for `exports` and `module.exports`.
    pub exports: Vec<Node<'a>>,
}

#[derive(Default)]
pub struct ReferenceMemory<'a> {
    assignments: Memory<Node<'a>, Rc<Assignments<'a>>>,
    references: Memory<Node<'a>, Rc<[Node<'a>]>>,
    identifiers: Memory<Node<'a>, Rc<ByName<'a>>>,
}

fn is_name_of_import(name: Node) -> bool {
    matches!(
        name.outer().kind(),
        K::ImportClause | K::ImportSpecifier | K::NamespaceImport | K::ImportEqualsDeclaration
    )
}

/// Whether a name stands for a value here. The names of properties and in types do not.
fn is_plain_use(node: Node) -> bool {
    let parent = node.outer();
    match parent.kind() {
        K::PropertyAccessExpression => parent.expression() == node,
        K::PropertyAssignment | K::VariableDeclaration => parent.initializer() == Some(node),
        kind => matches!(
            kind,
            K::ElementAccessExpression
                | K::CallExpression
                | K::NewExpression
                | K::BinaryExpression
                | K::ConditionalExpression
                | K::ArrayLiteralExpression
                | K::ReturnStatement
                | K::ParenthesizedExpression
                | K::SpreadElement
                | K::JsxExpression
                | K::JsxOpeningElement
                | K::JsxClosingElement
                | K::JsxSelfClosingElement
        ),
    }
}

impl<'a> Context<'a> {
    fn reference_memory(self) -> &'a ReferenceMemory<'a> {
        &self.shared.owners.references
    }

    /// Every value that a variable can have, or `None` if that is not clear.
    pub fn values_of(self, node: Node<'a>, declaration: Node<'a>) -> Option<Vec<Node<'a>>> {
        let file = declaration.file;
        // Other scripts can assign to a global variable.
        let is_global = !file.is_external_module()
            && !is_javascript(file)
            && function_around(declaration).is_none();
        if is_global && !self.keeps_initial_value(declaration) {
            return None;
        }
        if let Some(value) = self.assigned_before(node, declaration) {
            return Some(vec![value]);
        }
        let mut values = vec![];
        let symbol = self.symbol_of(node);
        for &other in symbol.map_or(&[][..], |symbol| symbol.declarations()) {
            match other.kind() {
                K::VariableDeclaration if other.name()?.is(K::Identifier) => {
                    values.extend(other.initializer());
                }
                K::VariableDeclaration | K::BindingElement | K::Parameter => return None,
                kind if kind.is_function_like() => return None,
                // TypeScript also counts `Button.displayName = "Button"` as a declaration of `Button`.
                _ => {}
            }
        }
        let assignments = self.assignments_in(file);
        for assigned in assignments
            .variables
            .get(&declaration)
            .into_iter()
            .flatten()
        {
            values.push((*assigned)?);
        }
        Some(values)
    }

    /// The values that are assigned to each variable in a file.
    pub fn assignments_in(self, file: &'a File) -> Rc<Assignments<'a>> {
        self.reference_memory().assignments.get(file.root(), || {
            let mut found = Assignments::default();
            file.root().visit(&mut |node| {
                for target in assignment_targets(node) {
                    let name = unwrap(target);
                    let is_plain = node.is(K::BinaryExpression) && unwrap(node.left()) == name;
                    let value = is_plain.then(|| node.right());
                    if is_plain && self.is_exports(name) {
                        found.exports.extend(value);
                    }
                    let declaration = Some(name)
                        .filter(|name| name.is(K::Identifier))
                        .and_then(|name| self.symbol_of(name)?.value_declaration());
                    if let Some(declaration) = declaration {
                        found.variables.entry(declaration).or_default().push(value);
                    }
                }
                Visit::Continue
            });
            Rc::new(found)
        })
    }

    /// Whether something is assigned to a name in its file, after its declaration.
    pub fn has_assignments(self, declaration: Node<'a>) -> bool {
        self.assignments_in(declaration.file)
            .variables
            .contains_key(&declaration)
    }

    /// Whether nothing is assigned to the name of a function or class.
    pub fn is_never_replaced(self, declaration: Node<'a>) -> bool {
        !self.has_assignments(declaration)
    }

    pub fn identifiers_in(self, file: &'a File) -> Rc<ByName<'a>> {
        self.reference_memory().identifiers.get(file.root(), || {
            let mut by_name = ByName::default();
            file.root().visit(&mut |node| {
                if node.is(K::Identifier) {
                    add_to(&mut by_name, node.text(), node);
                }
                Visit::Continue
            });
            Rc::new(by_name)
        })
    }

    /// Those in the same file.
    pub fn references_to(self, declaration: Node<'a>) -> Rc<[Node<'a>]> {
        self.reference_memory().references.get(declaration, || {
            let name = name_of_declaration(declaration).filter(|name| name.is(K::Identifier));
            let Some(name) = name else {
                return [].into();
            };
            let is_it = |node: &Node<'a>| {
                self.symbol_of(*node)
                    .and_then(|symbol| symbol.value_declaration())
                    == Some(declaration)
            };
            let identifiers = self.identifiers_in(declaration.file);
            let same = identifiers.get(name.text()).into_iter().flatten();
            same.copied().filter(is_it).collect()
        })
    }

    /// Where files use the variables, functions and classes that they import from other files, by declaration.
    pub fn imported_in(
        self,
        files: impl IntoIterator<Item = &'a File>,
    ) -> IndexMap<Node<'a>, Vec<Node<'a>>, FxBuildHasher> {
        let mut found = IndexMap::default();
        let mut add = |node: Node<'a>, symbol: Option<Symbol<'a>>| {
            let declaration = symbol
                .and_then(|symbol| symbol.value_declaration())
                .filter(|declaration| !std::ptr::eq(declaration.file, node.file));
            if let Some(declaration) = declaration {
                add_to(&mut found, declaration, node);
            }
        };
        for file in files {
            for nodes in self.identifiers_in(file).values() {
                // `import { count as total }` has two names, of which the first is about the other file.
                let mut imports = nodes
                    .iter()
                    .copied()
                    .filter(|&node| is_name_of_import(node));
                if imports.clone().next().is_none() {
                    continue;
                }
                let is_own_name = |node: &Node<'a>| {
                    let parent = node.outer();
                    !(parent.is(K::ImportSpecifier) && parent.property_name() == Some(*node))
                };
                let first = imports.find(is_own_name);
                let only = first.filter(|_| !imports.any(|node| is_own_name(&node)));
                let imported = only.and_then(|name| self.symbol_of(name));
                let is_module =
                    imported.is_none_or(|symbol| symbol.has_flags(symbol_flags::MODULE));
                for &node in nodes {
                    let parent = node.outer();
                    if parent.kind().is_type_node()
                        || find_ancestor(node, |node| node.is(K::ImportDeclaration)).is_some()
                    {
                        continue;
                    }
                    // All of these stand for the same, which saves asking about each.
                    if only.is_some() && is_plain_use(node) && !self.is_of_file(node) {
                        add(node, imported);
                    } else {
                        add(node, self.symbol_of(node));
                    }
                    // `counter.count`, for `import * as counter`.
                    let member = Some(parent)
                        .filter(|parent| {
                            is_module
                                && parent.is(K::PropertyAccessExpression)
                                && parent.expression() == node
                        })
                        .and_then(|parent| parent.name())
                        .filter(|name| name.is(K::Identifier));
                    if let Some(member) = member {
                        add(member, self.symbol_of(member));
                    }
                }
            }
        }
        found
    }
}
