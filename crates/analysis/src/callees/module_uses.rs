//! Which code gets hold of what a CommonJS module exports.

use std::cell::OnceCell;

use pure_typescript::{Memory, Node, Symbol, SyntaxKind as K, Visit, symbol_flags};
use rustc_hash::{FxHashMap, FxHashSet};

use super::is_assigned_to;
use crate::context::Context;
use crate::syntax::{
    assignment_targets, is_call_of, is_class_like, is_empty, is_javascript,
    is_property_or_element, is_string_literal_like, unwrap, without_alias,
};

/// The modules are their files.
#[derive(Default)]
struct Exports<'a> {
    /// The modules of which some code uses `exports` as an object, other than in `React.createContext`.
    passed_on: FxHashSet<Node<'a>>,
    /// The modules that export the same object: `module.exports = require("./react.production.js")`.
    same_as: FxHashMap<Node<'a>, Vec<Node<'a>>>,
    /// The modules that another one in the program imports.
    imported: FxHashSet<Node<'a>>,
    /// Whether some code asks for a module of which the name is not clear.
    is_unclear: bool,
}

#[derive(Default)]
pub struct ModuleMemory<'a> {
    exports: OnceCell<Exports<'a>>,
    replaced_exports: Memory<Node<'a>, bool>,
    /// The declarations in modules that some code uses as an object, other than in `utils.set`: `each(utils)`, or `utils[name]`.
    escaped: OnceCell<FxHashSet<Node<'a>>>,
}

type Names<'a> = FxHashMap<&'a str, Vec<Node<'a>>>;

/// Goes through one file.
struct Search<'a, 'r> {
    context: Context<'a>,
    file: Node<'a>,
    names: Names<'a>,
    found: &'r mut Exports<'a>,
}

impl<'a> Search<'a, '_> {
    fn names_like(&self, name: Node<'a>) -> impl Iterator<Item = Node<'a>> {
        self.names.get(name.text()).into_iter().flatten().copied()
    }

    fn is_name_only_read(&self, name: Node<'a>) -> bool {
        self.names_like(name)
            .all(|other| other == name || is_only_read(other) || is_name_of_property(other))
    }

    /// With `import * as React`, there is also `React.default`, which is the object itself.
    fn is_namespace_only_read(&self, name: Node<'a>) -> bool {
        self.is_name_only_read(name)
            && !self.names_like(name).any(|other| {
                let parent = other.outer();
                parent.is(K::PropertyAccessExpression)
                    && parent
                        .name()
                        .is_some_and(|name| matches!(name.text(), "default" | "module"))
            })
    }

    fn file_of(&mut self, specifier: Node<'a>) -> Option<Node<'a>> {
        let file = self.context.module_at(specifier)?;
        self.found.imported.insert(file);
        Some(file)
    }

    fn visit_import(&mut self, specifier: Node<'a>, is_safe: bool) {
        if let Some(target) = self.file_of(specifier)
            && !is_safe
        {
            self.found.passed_on.insert(target);
        }
    }

    fn visit(&mut self, node: Node<'a>) -> Visit {
        match node.kind() {
            K::ImportDeclaration => {
                let clause = node.import_clause();
                let name = clause.and_then(|clause| clause.name());
                let bindings = clause.and_then(|clause| clause.named_bindings());
                let namespace = bindings
                    .filter(|bindings| bindings.is(K::NamespaceImport))
                    .and_then(|bindings| bindings.name());
                // `import "./styles"`, or a name that is never used, gives nothing to this file.
                let is_unused = name.is_none()
                    && match (bindings, namespace) {
                        (None, _) => true,
                        (_, Some(namespace)) => self.names_like(namespace).count() == 1,
                        _ => false,
                    };
                if is_unused {
                    return Visit::Skip;
                }
                let is_safe = name.is_none_or(|name| self.is_name_only_read(name))
                    && !bindings.is_some_and(|bindings| {
                        bindings.is(K::NamedImports) && has_whole_module(bindings)
                    })
                    && namespace.is_none_or(|namespace| self.is_namespace_only_read(namespace));
                if let Some(specifier) = node.module_specifier() {
                    self.visit_import(specifier, is_safe);
                }
            }
            K::ExportDeclaration => {
                if let Some(specifier) = node.module_specifier() {
                    let is_safe = node.export_clause().is_some_and(|clause| {
                        clause.is(K::NamedExports) && !has_whole_module(clause)
                    });
                    self.visit_import(specifier, is_safe);
                }
            }
            K::CallExpression if node.expression().is(K::ImportKeyword) => {
                match node.arguments().first() {
                    Some(specifier) if is_string_literal_like(specifier) => {
                        self.visit_import(specifier, false);
                    }
                    _ => self.found.is_unclear = true,
                }
            }
            K::Identifier => self.visit_name(node),
            // Outside of functions, `this` is `exports`.
            K::ThisKeyword if is_top_level(node) && !is_this_only_read(node) => {
                self.found.passed_on.insert(self.file);
            }
            _ => {}
        }
        Visit::Continue
    }

    fn visit_name(&mut self, node: Node<'a>) {
        match node.text() {
            "require" if !is_name_of_property(node) => self.visit_require(node),
            "exports" | "module" if !is_name_of_property(node) => {
                if !is_plain_use(node) {
                    self.found.passed_on.insert(self.file);
                    // `module.children` has the other modules.
                    self.found.is_unclear |= node.text() == "module";
                }
            }
            "createRequire" | "mainModule" => self.found.is_unclear = true,
            _ => {}
        }
    }

    fn visit_require(&mut self, node: Node<'a>) {
        let call = node.outer();
        if call.is(K::TypeOfExpression) {
            return;
        }
        let is_called = call.is(K::CallExpression) && call.expression() == node;
        let specifier = is_called
            .then(|| call.arguments().first())
            .flatten()
            .filter(|&specifier| is_string_literal_like(specifier));
        let Some(specifier) = specifier else {
            self.found.is_unclear = true;
            return;
        };
        let Some(target) = self.file_of(specifier) else {
            return;
        };
        let parent = call.outer();
        if is_only_read(call) || parent.is(K::ExpressionStatement) {
            return;
        }
        if parent.is(K::VariableDeclaration)
            && let Some(name) = parent.name()
        {
            let is_safe = match name.kind() {
                K::Identifier => self.is_name_only_read(name),
                K::ObjectBindingPattern => name
                    .elements()
                    .iter()
                    .all(|element| element.dot_dot_dot_token().is_none()),
                _ => false,
            };
            if is_safe {
                return;
            }
        }
        if parent.is(K::BinaryExpression)
            && parent.right() == call
            && self.context.is_module_exports(unwrap(parent.left()))
            && parent.outer().is(K::ExpressionStatement)
        {
            let same = self.found.same_as.entry(target).or_default();
            same.push(self.file);
        } else {
            self.found.passed_on.insert(target);
        }
    }
}

/// Whether some name in a list of imports or exports stands for all of a module.
fn has_whole_module(names: Node) -> bool {
    names.elements().iter().any(|element| {
        element
            .property_name()
            .or(element.name())
            .is_some_and(|name| matches!(name.text(), "default" | "module.exports"))
    })
}

fn without_parentheses(node: Node) -> Node {
    let mut outer = node;
    while outer.outer().is(K::ParenthesizedExpression) {
        outer = outer.outer();
    }
    outer
}

/// `React.createContext`, which only reads a property.
fn is_only_read(node: Node) -> bool {
    let outer = without_parentheses(node);
    let parent = outer.outer();
    (parent.is(K::PropertyAccessExpression)
        && parent.expression() == outer
        && !is_assigned_to(parent)
        && !parent.outer().is(K::DeleteExpression))
        || parent.kind().is_type_node()
        || matches!(parent.kind(), K::QualifiedName | K::TypeOfExpression)
}

/// `exports.run = ...`, `module.exports = ...` and `Object.defineProperty(exports, "run", ...)`.
fn is_plain_use(node: Node) -> bool {
    let is_module = node.text() == "module";
    let access = if is_module { node.outer() } else { node };
    if is_module {
        let is_exports = access.is(K::PropertyAccessExpression)
            && access.expression() == node
            && access.name().is_some_and(|name| name.text() == "exports");
        if !is_exports {
            return access.is(K::TypeOfExpression);
        }
    }
    let parent = access.outer();
    match parent.kind() {
        K::PropertyAccessExpression => parent.expression() == access,
        K::TypeOfExpression => true,
        K::BinaryExpression => {
            is_module && parent.left() == access && parent.outer().is(K::ExpressionStatement)
        }
        _ => {
            is_call_of(parent, &["Object.defineProperty"])
                && parent.arguments().first() == Some(access)
                && parent
                    .arguments()
                    .get(1)
                    .is_some_and(is_string_literal_like)
        }
    }
}

fn is_top_level(node: Node) -> bool {
    !node.ancestors().any(|outer| {
        (outer.kind().is_function_like() && !outer.is(K::ArrowFunction)) || is_class_like(outer)
    })
}

/// `this.run`, and `this && this.run`.
fn is_this_only_read(node: Node) -> bool {
    let outer = without_parentheses(node);
    let parent = outer.outer();
    match parent.kind() {
        K::BinaryExpression => {
            parent.operator() == K::AmpersandAmpersandToken && parent.left() == outer
        }
        K::PropertyAccessExpression => parent.expression() == outer,
        _ => false,
    }
}

/// Whether a function uses its `this` for anything else than its properties.
fn gives_this(declaration: Node) -> bool {
    if matches!(declaration.kind(), K::ArrowFunction | K::Constructor) {
        return false;
    }
    let mut is_given = false;
    declaration.visit(&mut |node| {
        let is_other = node != declaration
            && ((node.kind().is_function_like() && !node.is(K::ArrowFunction))
                || is_class_like(node));
        if is_given || is_other {
            return Visit::Skip;
        }
        is_given = node.is(K::ThisKeyword) && !is_this_only_read(node);
        Visit::Continue
    });
    is_given
}

/// `run` in `box.run` and in `{ run: 1 }`.
pub fn is_name_of_property(node: Node) -> bool {
    let parent = node.outer();
    (matches!(
        parent.kind(),
        K::PropertyAccessExpression | K::PropertyAssignment | K::MethodDeclaration
    ) || parent.kind().is_class_element())
        && parent.name() == Some(node)
}

fn identifiers_of(file: Node) -> Names {
    let mut found = Names::default();
    file.visit(&mut |node| {
        if node.is(K::Identifier) {
            found.entry(node.text()).or_default().push(node);
        }
        Visit::Continue
    });
    found
}

impl<'a> Context<'a> {
    /// The file of a module, by the text that names it.
    pub fn module_at(self, specifier: Node<'a>) -> Option<Node<'a>> {
        let symbol = self.symbol_at(specifier)?;
        let mut declarations = symbol.declarations().iter().copied();
        declarations.find(|declaration| declaration.is(K::SourceFile))
    }

    /// Whether any code gets hold of what a CommonJS module exports. If not, nothing outside of that module can change it.
    pub fn is_module_passed_on(self, module: Node<'a>) -> bool {
        self.uses_of_modules().is_unclear || self.is_passed_on_after(module, &[])
    }

    fn is_passed_on_after(self, module: Node<'a>, seen: &[Node<'a>]) -> bool {
        let uses = self.uses_of_modules();
        if uses.passed_on.contains(&module) || seen.contains(&module) {
            return true;
        }
        let seen = [seen, &[module]].concat();
        let mut same = uses.same_as.get(&module).into_iter().flatten();
        same.any(|&other| self.is_passed_on_after(other, &seen))
    }

    pub fn is_imported_anywhere(self, file: Node<'a>) -> bool {
        let uses = self.uses_of_modules();
        uses.is_unclear || uses.imported.contains(&file)
    }

    fn uses_of_modules(self) -> &'a Exports<'a> {
        self.data().callees.modules.exports.get_or_init(|| {
            let mut found = Exports::default();
            for file in self.program.code_files() {
                let file = file.root();
                let mut search = Search {
                    context: self,
                    file,
                    names: identifiers_of(file),
                    found: &mut found,
                };
                file.visit(&mut |node| search.visit(node));
                // `exports.self = function () { return this; }`
                let module = Some(file)
                    .filter(|file| is_javascript(file.file))
                    .and_then(|file| self.symbol_at(file));
                let gives_itself = |&exported: &Symbol<'a>| {
                    let functions = self.functions_of_symbol(exported);
                    functions.iter().any(|&each| gives_this(each))
                        || (functions.is_empty() && !self.has_no_function(exported))
                };
                if module.is_some_and(|module| module.module_exports().iter().any(gives_itself)) {
                    found.passed_on.insert(file);
                }
            }
            found
        })
    }

    /// Whether an export is something that cannot be called, or a class.
    fn has_no_function(self, symbol: Symbol<'a>) -> bool {
        let r#type = symbol.r#type();
        if !r#type.is_any() {
            return r#type.call_signatures().is_empty();
        }
        symbol.declarations().iter().all(|&declaration| {
            self.initial_value(declaration).is_some_and(|value| {
                is_empty(value)
                    || matches!(
                        value.kind(),
                        K::NumericLiteral
                            | K::BigIntLiteral
                            | K::StringLiteral
                            | K::RegularExpressionLiteral
                            | K::NoSubstitutionTemplateLiteral
                    )
            })
        })
    }

    /// Whether a name stands for what a module exports, and not for a copy of that.
    pub fn is_imported(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        node.is(K::Identifier)
            && (self.required_module(node).is_some()
                || self.symbol_at(node).is_some_and(|symbol| {
                    symbol.declarations().iter().any(|declaration| {
                        matches!(declaration.kind(), K::ImportClause | K::NamespaceImport)
                    })
                }))
    }

    /// Whether this is all that an ES module exports, of which nothing can be replaced: `utils` in `import * as utils`.
    pub fn is_whole_module(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if !node.is(K::Identifier) {
            return false;
        }
        let file = self.required_module(node).or_else(|| {
            let declarations = self.symbol_at(node)?.declarations();
            if !declarations.iter().all(|each| each.is(K::NamespaceImport)) {
                return None;
            }
            let mut declarations = self.symbol_of(node)?.declarations().iter().copied();
            declarations.find(|declaration| declaration.is(K::SourceFile))
        });
        file.is_some_and(|file| {
            file.statements().iter().any(|statement| {
                matches!(
                    statement.kind(),
                    K::ExportDeclaration | K::ExportAssignment
                ) || statement
                    .modifiers()
                    .iter()
                    .any(|modifier| modifier.is(K::ExportKeyword))
            })
        })
    }

    /// The CommonJS module that has this in its own `exports`, and never exports another object instead.
    pub fn module_exporting(self, symbol: Symbol<'a>) -> Option<Node<'a>> {
        let mut files = symbol.declarations().iter().map(|&declaration| {
            let target = if declaration.is(K::BinaryExpression) {
                unwrap(declaration.left())
            } else {
                declaration
            };
            (is_property_or_element(target) && self.is_exports(target.expression()))
                .then(|| target.file.root())
        });
        let file = files.next()??;
        if files.any(|other| other != Some(file)) {
            return None;
        }
        let is_replaced = self.data().callees.modules.replaced_exports.get(file, || {
            let mut is_replaced = false;
            file.visit(&mut |node| {
                is_replaced = is_replaced
                    || assignment_targets(node)
                        .into_iter()
                        .any(|target| self.is_exports(unwrap(target)));
                if is_replaced {
                    Visit::Skip
                } else {
                    Visit::Continue
                }
            });
            is_replaced
        });
        (!is_replaced).then_some(file)
    }

    /// Whether a function is in a module that some code uses as an object.
    pub fn is_in_escaped_module(self, declaration: Node<'a>) -> bool {
        let escaped = self.data().callees.modules.escaped.get_or_init(|| {
            let mut exported = FxHashSet::default();
            for file in self.program.code_files() {
                file.root().visit(&mut |node| {
                    if let Some(name) = self.whole_module_in(node) {
                        exported.extend(self.exports_named(name));
                    }
                    Visit::Continue
                });
            }
            exported
        });
        escaped.contains(&declaration)
    }

    /// The name of the module, if this code gets all of it as an object.
    fn whole_module_in(self, node: Node<'a>) -> Option<Node<'a>> {
        match node.kind() {
            K::NamespaceImport => node.name().filter(|own| {
                let names = self.unclear_writes().names.get(own.text());
                names.into_iter().flatten().any(|name| {
                    std::ptr::eq(name.file, node.file)
                        && !matches!(
                            name.outer().kind(),
                            K::PropertyAccessExpression | K::NamespaceImport
                        )
                })
            }),
            K::NamespaceExport => node.name(),
            // `import("./utils")` and `require("./utils")`
            K::CallExpression => {
                let callee = node.expression();
                let is_import = callee.is(K::ImportKeyword)
                    || (callee.is(K::Identifier) && callee.text() == "require");
                node.arguments().first().filter(|_| is_import)
            }
            _ => None,
        }
    }

    /// The declarations of what a module exports, by its name in the code.
    fn exports_named(self, name: Node<'a>) -> impl Iterator<Item = Node<'a>> {
        self.symbol_at(name)
            .map(without_alias)
            .filter(|module| module.has_flags(symbol_flags::MODULE))
            .into_iter()
            .flat_map(|module| module.module_exports())
            .filter_map(|&member| without_alias(member).value_declaration())
    }
}
