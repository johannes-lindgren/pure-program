//! Whether an import gets objects that other code made, such as those of the platform.
//!
//! [`closed`](super::closed) counts everything that this code puts somewhere. What Node.js or
//! the browser made can have other functions. So code that gets something without a type from
//! there is unknown, and for the rest the types tell what can be called.

use pure_typescript::{File, Node, Once, SyntaxKind as K, Type, modifier_flags, type_flags};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{is_global_getter, is_name_of_property};
use crate::builtins::Returns;
use crate::context::Context;
use crate::platform::origin_of;
use crate::syntax::{
    arguments_of, callee_of, find_ancestor, is_class_like, is_function_literal, is_indirect,
    is_property_or_element, is_string_literal_like, is_test_operator, outermost, unwrap,
};

#[derive(Default)]
pub struct OutsideMemory<'a> {
    reached: Once<Reached<'a>>,
}

/// The types and modules of the platform that something in an import can have, by their names.
#[derive(Default)]
struct Reached<'a> {
    names: FxHashSet<&'a str>,
    /// Whether the types of one of them leave something out.
    is_open: bool,
}

const GLOBAL_OBJECTS: [&str; 7] = [
    "globalThis",
    "window",
    "self",
    "global",
    "top",
    "parent",
    "frames",
];

impl<'a> Context<'a> {
    /// Whether this can give an object that other code made, so that its methods are not in this program.
    pub fn is_from_outside(self, node: Node<'a>) -> bool {
        match node.kind() {
            K::Identifier => self.is_name_from_outside(node),
            // At the top of a script, that is the global object.
            K::ThisKeyword => {
                !(node.file.is_external_module() || node.file.is_common_js())
                    && find_ancestor(node, |outer| {
                        is_class_like(outer)
                            || (outer.kind().is_function_like() && !outer.is(K::ArrowFunction))
                    })
                    .is_none()
            }
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                (matches!(self.accessed_name(node), Some("caller" | "callee"))
                    && !outermost(node).outer().is(K::ExpressionStatement))
                    || self.is_member_from_outside(node)
            }
            K::CallExpression | K::NewExpression | K::TaggedTemplateExpression => {
                let is_kept = || {
                    let parent = outermost(node).outer();
                    parent.is(K::VariableDeclaration) || parent.is(K::ExpressionStatement)
                };
                (self.is_unread_module(node) && !is_kept())
                    || is_global_getter(node)
                    || self.is_result_from_outside(node)
            }
            _ => false,
        }
    }

    fn is_name_from_outside(self, node: Node<'a>) -> bool {
        // `const { name: own } = box`
        let is_taken =
            node.outer().is(K::BindingElement) && node.outer().property_name() == Some(node);
        if is_taken || is_name_of_property(node) || is_only_checked(node) || !is_value(node) {
            return false;
        }
        const OF_LANGUAGE: [&str; 9] = [
            "undefined",
            "arguments",
            "NaN",
            "Infinity",
            "exports",
            "module",
            "require",
            "__dirname",
            "__filename",
        ];
        if OF_LANGUAGE.contains(&node.text()) {
            // Other code can get everything through these.
            return matches!(node.text(), "module" | "require")
                && self.is_of_module(node)
                && !self.uses_only_module(node);
        }
        let Some(symbol) = self.symbol_of(node) else {
            return true;
        };
        if self.is_unread_import(node) {
            return true;
        }
        if self.is_unread_module(node) {
            return true;
        }
        let declarations = symbol.declarations();
        let is_built_in = declarations
            .iter()
            .any(|declaration| declaration.file.is_declaration_file());
        if is_built_in && node.text() == "eval" {
            // As a value, it is a function that can do anything.
            return outermost(node).outer().is(K::CallExpression);
        }
        if is_built_in && node.text() == "Proxy" {
            let parent = outermost(node).outer();
            let place = if parent.is(K::ConditionalExpression) {
                parent
            } else {
                node
            };
            let is_put_in_object = outermost(place).outer().is(K::PropertyAssignment);
            return !is_put_in_object && traps_of(node.outer()).is_none();
        }
        let is_open =
            |name: Node<'a>| self.is_global_object(name) || self.is_open_object(self.type_at(name));
        is_open(node) && !is_only_accessed(node) && !variable_with(node).is_some_and(is_open)
    }

    /// Whether this takes only what belongs to this file from `module` or `require`.
    fn uses_only_module(self, node: Node<'a>) -> bool {
        let parent = outermost(node).outer();
        if parent.is(K::CallExpression) {
            return node.text() == "require" && unwrap(parent.expression()) == node;
        }
        is_property_or_element(parent)
            && unwrap(parent.expression()) == node
            && match self.accessed_name(parent) {
                Some("exports" | "id" | "filename" | "loaded" | "resolve") => true,
                Some("main") => is_only_checked(parent),
                _ => false,
            }
    }

    /// Whether this is an object of a platform of which the types leave something out.
    fn is_open_object(self, r#type: Type<'a>) -> bool {
        if r#type.is_union_or_intersection() {
            return r#type.types().iter().any(|&part| self.is_open_object(part));
        }
        if is_type_of_global(r#type) {
            return true;
        }
        r#type.has_flags(type_flags::OBJECT)
            && r#type.string_index_type().is_some_and(Type::is_any)
            && self.is_type_of_platform(r#type)
    }

    fn is_type_of_platform(self, r#type: Type<'a>) -> bool {
        r#type.symbol().is_some_and(|symbol| {
            let mut declarations = symbol.declarations().iter();
            declarations.any(|&declaration| self.is_of_platform(declaration))
        })
    }

    /// Whether a name is imported from a module of which the code is not known, and neither are the types.
    fn is_unread_import(self, name: Node<'a>) -> bool {
        let symbol = self.symbol_written(name);
        let mut declarations = symbol
            .map_or(&[][..], |symbol| symbol.declarations())
            .iter();
        declarations.any(|&declaration| {
            let is_import = matches!(
                declaration.kind(),
                K::ImportSpecifier | K::ImportClause | K::NamespaceImport
            );
            let statement = find_ancestor(declaration, |outer| outer.is(K::ImportDeclaration));
            let specifier = statement
                .filter(|_| is_import)
                .and_then(Node::module_specifier);
            specifier.is_some_and(|specifier| {
                self.symbol_at(specifier)
                    .is_none_or(|module| module.declarations().is_empty())
            })
        })
    }

    /// Whether this is `require("fs")`, or a variable for it, without types for that module.
    fn is_unread_module(self, node: Node<'a>) -> bool {
        let node = unwrap(node);
        if node.is(K::Identifier) {
            let symbol = self.symbol_written(node);
            let mut declarations = symbol
                .map_or(&[][..], |symbol| symbol.declarations())
                .iter();
            return declarations.any(|&declaration| {
                let variable = find_ancestor(declaration, |outer| outer.is(K::VariableDeclaration));
                let value = variable.and_then(Node::initializer).map(unwrap);
                value.is_some_and(|value| {
                    value.is(K::CallExpression) && self.is_unread_module(value)
                })
            });
        }
        node.is(K::CallExpression)
            && unwrap(node.expression()).is(K::Identifier)
            && unwrap(node.expression()).text() == "require"
            && self.type_at(node).is_any()
            && !self
                .required_module(node)
                .is_some_and(|module| !module.file.is_declaration_file())
    }

    fn is_member_from_outside(self, node: Node<'a>) -> bool {
        if is_only_checked(node) || !self.type_at(node).is_any() {
            return false;
        }
        let object = unwrap(node.expression());
        let r#type = self.type_at(object);
        if self.is_global_object(object) || is_type_of_global(r#type) {
            return true;
        }
        !r#type.is_any()
            && if r#type.is_union() {
                let mut parts = r#type.types().iter();
                parts.any(|&part| self.is_type_of_platform(part))
            } else {
                self.is_type_of_platform(r#type)
            }
    }

    pub(super) fn is_global_object(self, node: Node<'a>) -> bool {
        node.is(K::Identifier)
            && GLOBAL_OBJECTS.contains(&node.text())
            && self.symbol_of(node).is_none_or(|symbol| {
                let mut declarations = symbol.declarations().iter();
                declarations.all(|declaration| declaration.file.is_declaration_file())
            })
    }

    /// Whether a function or property of the platform can belong to something that the import gets.
    pub(super) fn is_in_reach(self, declaration: Node<'a>) -> bool {
        if !self.is_of_platform(declaration) {
            let is_iterator =
                |name: &str| name.starts_with("Iterator") || name.starts_with("Generator");
            let around = declaration.outer().name().map(Node::text);
            return match around {
                Some("IteratorConstructor") => self.is_named_object_in_reach("IteratorConstructor"),
                Some(name) if is_iterator(name) => self.makes_iterators(),
                Some(name) => self.is_named_object_in_reach(name),
                None => true,
            };
        }
        let around = declaration
            .ancestors()
            .skip(1)
            .find(|node| is_named_type(*node));
        around.and_then(Node::name).is_some_and(|name| {
            self.reached().names.contains(name.text())
                || self
                    .symbol_at(name)
                    .is_some_and(|symbol| self.is_of_language(symbol.declarations()))
        })
    }

    /// Whether the import can have an object of a type of JavaScript of which there is only one,
    /// such as `Math`, or shared memory. Code gets those by their name.
    fn is_named_object_in_reach(self, r#type: &str) -> bool {
        match r#type {
            // The memory of WebAssembly can be shared, and another thread can send it.
            "SharedArrayBuffer" => {
                self.reached().names.contains(r#type)
                    || [
                        "SharedArrayBuffer",
                        "WebAssembly",
                        "worker_threads",
                        "node:worker_threads",
                    ]
                    .into_iter()
                    .any(|name| self.takes(name))
            }
            "Atomics" | "JSON" | "Math" | "Reflect" => self.takes(r#type),
            _ => match r#type.strip_suffix("Constructor") {
                Some(class) => self.takes(class) || self.takes("constructor"),
                None => true,
            },
        }
    }

    /// Whether this is a type of JavaScript, to which a platform can add something.
    fn is_of_language(self, declarations: &[Node<'a>]) -> bool {
        declarations.iter().any(|&declaration| {
            self.is_standard_library(declaration) && !self.is_from_browser(declaration)
        })
    }

    /// Whether the import gets something that can have more functions than its type says.
    pub(super) fn gets_open_type(self) -> bool {
        self.reached().is_open
    }

    fn reached(self) -> &'a Reached<'a> {
        let known = &self.data().callees.outside.reached;
        known.get(|| {
            let mut names = FxHashSet::default();
            for node in self.running_code() {
                self.add_types_got_by(node, &mut names);
            }
            self.with_types_inside(names)
        })
    }

    /// Adds the types of the platform that this gives to other code. If only a part of it is
    /// used, or a variable has it, that is what counts.
    fn add_types_got_by(self, node: Node<'a>, names: &mut FxHashSet<&'a str>) {
        let is_seen = match node.kind() {
            K::Identifier => !is_name_of_property(node) && is_value(node),
            K::CallExpression | K::NewExpression | K::TaggedTemplateExpression => {
                for called in self.declarations_called(node).into_iter().flatten() {
                    if self.is_of_platform(called) {
                        for parameter in called.parameters().iter() {
                            add_names_in(parameter, names);
                        }
                    }
                }
                true
            }
            K::PropertyAccessExpression | K::ElementAccessExpression | K::MetaProperty => true,
            _ => false,
        };
        if is_seen && !is_only_checked(node) && !self.shows_use(node) {
            self.add_platform_types(self.type_at(node), names, 0);
        }
    }

    /// Whether the code around this tells what is taken from it.
    fn shows_use(self, node: Node<'a>) -> bool {
        let whole = with_alternatives(node);
        let parent = whole.outer();
        if is_property_or_element(parent) && parent.expression() == whole {
            return self.accessed_name(parent).is_some();
        }
        let is_called = matches!(parent.kind(), K::CallExpression | K::NewExpression)
            && parent.expression() == whole;
        is_called
            || parent.is(K::ExpressionStatement)
            || variable_with(node).is_some_and(|variable| {
                let types_of = |node: Node<'a>| {
                    let mut names = FxHashSet::default();
                    self.add_platform_types(self.type_at(node), &mut names, 0);
                    names
                };
                types_of(node).is_subset(&types_of(variable))
            })
    }

    fn add_platform_types(self, r#type: Type<'a>, names: &mut FxHashSet<&'a str>, depth: u32) {
        if depth > 4 || r#type.is_any() {
            return;
        }
        if r#type.is_union_or_intersection() {
            for &part in r#type.types() {
                self.add_platform_types(part, names, depth + 1);
            }
            return;
        }
        if !r#type.has_flags(type_flags::OBJECT) {
            return;
        }
        let symbol = r#type.symbol();
        let declarations = symbol
            .as_ref()
            .map_or(&[][..], |symbol| symbol.declarations());
        for &declaration in declarations {
            if self.is_of_platform(declaration) && !self.is_of_language(declarations) {
                match declaration.name().filter(|_| is_named_type(declaration)) {
                    Some(name) => {
                        names.insert(name.text());
                    }
                    None => add_names_in(declaration, names),
                }
            }
        }
        if r#type.is_reference() {
            for &argument in r#type.arguments() {
                self.add_platform_types(argument, names, depth + 1);
            }
        }
    }

    /// Together with everything that these have in them, and what extends those.
    fn with_types_inside(self, found: FxHashSet<&'a str>) -> Reached<'a> {
        if found.is_empty() {
            return Reached::default();
        }
        let mut declared: FxHashMap<&'a str, Vec<Node<'a>>> = FxHashMap::default();
        let mut extending: FxHashMap<&'a str, Vec<&'a str>> = FxHashMap::default();
        let files = self.program.all_file_names().iter();
        let files = files.filter_map(|name| self.program.file(name));
        for node in files
            .filter(|file| file.is_declaration_file() && self.is_of_platform(file.root()))
            .flat_map(|file| file.root().walk(|_| true))
        {
            if !is_named_type(node) {
                continue;
            }
            let Some(name) = node.name() else { continue };
            declared.entry(name.text()).or_default().push(node);
            for clause in node.children().filter(|part| part.is(K::HeritageClause)) {
                for base in clause.walk(|_| true).filter(|part| part.is(K::Identifier)) {
                    extending.entry(base.text()).or_default().push(name.text());
                }
            }
        }
        let mut reached = Reached::default();
        let mut left: Vec<_> = found.into_iter().collect();
        while let Some(name) = left.pop() {
            let Some(declarations) = declared.get(name) else {
                continue;
            };
            if !reached.names.insert(name) {
                continue;
            }
            let mut inside = FxHashSet::default();
            for &declaration in declarations {
                reached.is_open |= !self.is_from_browser(declaration)
                    && !matches!(declaration.kind(), K::TypeAliasDeclaration);
                add_names_in(declaration, &mut inside);
            }
            left.extend(inside);
            left.extend(extending.get(name).into_iter().flatten());
        }
        reached
    }

    /// Whether something is in the types of the browser, Node.js or another platform.
    fn is_of_platform(self, declaration: Node<'a>) -> bool {
        self.is_from_browser(declaration)
            || (declaration.file.is_declaration_file()
                && !self.is_standard_library(declaration)
                && origin_of(declaration.file).is_some())
    }

    fn is_result_from_outside(self, call: Node<'a>) -> bool {
        if !self.type_at(call).is_any() {
            return false;
        }
        let declared = self.declarations_called(call);
        declared.into_iter().flatten().any(|declaration| {
            self.is_of_platform(declaration)
                && self
                    .builtin_of(declaration)
                    .is_none_or(|builtin| !matches!(builtin.returns, Some(Returns::Primitive)))
        })
    }

    /// Whether a function would get the global object as `this` in a plain call.
    fn takes_global_this(self, function: Node<'a>) -> bool {
        if !matches!(
            function.kind(),
            K::FunctionDeclaration | K::FunctionExpression
        ) || is_strict_file(function.file)
        {
            return false;
        }
        let is_strict = |block: Node<'a>| {
            let statements = if block.is(K::SourceFile) {
                block.statements()
            } else {
                match block.body().filter(|body| body.is(K::Block)) {
                    Some(body) => body.statements(),
                    None => return false,
                }
            };
            statements
                .iter()
                .take_while(|each| {
                    each.is(K::ExpressionStatement) && is_string_literal_like(each.expression())
                })
                .any(|each| each.expression().text() == "use strict")
        };
        let is_in_strict = function.ancestors().any(|outer| {
            is_class_like(outer)
                || ((outer.is(K::SourceFile) || outer.kind().is_function_like())
                    && is_strict(outer))
        });
        if is_in_strict {
            return false;
        }
        let is_apart = |node: Node<'a>| {
            node != function && node.kind().is_function_like() && !node.is(K::ArrowFunction)
        };
        let mut nodes = function.walk(|node| !is_apart(node) && !is_class_like(node));
        nodes.any(|node| node.is(K::ThisKeyword))
    }

    /// Whether a function can get the global object as `this`, because the call does not show another object for it.
    pub fn may_get_global(self, function: Node<'a>, call: Option<Node<'a>>) -> bool {
        if !self.takes_global_this(function) {
            return false;
        }
        let Some(call) = call else {
            return true;
        };
        if call.is(K::NewExpression) {
            return false;
        }
        let callee = unwrap(callee_of(call));
        if is_indirect(call) {
            let first = arguments_of(call).first().copied();
            return first.is_none_or(|first| {
                const NOTHING: u32 = type_flags::ANY
                    | type_flags::UNKNOWN
                    | type_flags::UNDEFINED
                    | type_flags::NULL;
                !unwrap(first).is(K::ThisKeyword) && self.type_at(first).has_flags(NOTHING)
            });
        }
        !is_property_or_element(callee)
    }
}

fn is_named_type(node: Node) -> bool {
    matches!(
        node.kind(),
        K::InterfaceDeclaration
            | K::ClassDeclaration
            | K::TypeAliasDeclaration
            | K::VariableDeclaration
            | K::ModuleDeclaration
    )
}

/// Whether this names a parameter or property. `path` in `(path: string)` is not the module `path`.
fn is_name_of_member(name: Node) -> bool {
    let parent = name.outer();
    matches!(
        parent.kind(),
        K::GetAccessor
            | K::MethodDeclaration
            | K::MethodSignature
            | K::NamedTupleMember
            | K::Parameter
            | K::PropertyDeclaration
            | K::PropertySignature
            | K::SetAccessor
    ) && parent.name() == Some(name)
}

/// Adds the names of everything that a declaration refers to or has in it.
fn add_names_in<'a>(node: Node<'a>, names: &mut FxHashSet<&'a str>) {
    let inside = node
        .walk(|_| true)
        .filter(|part| part.is(K::Identifier) && !is_name_of_member(*part));
    names.extend(inside.map(Node::text));
}

/// The functions in `new Proxy(object, { get() { ... } })`. `None` if they are not all written there.
pub(super) fn traps_of(creation: Node) -> Option<Vec<Node>> {
    if !creation.is(K::NewExpression) {
        return None;
    }
    let [_, handler] = arguments_of(creation)[..] else {
        return None;
    };
    let handler = Some(unwrap(handler)).filter(|handler| handler.is(K::ObjectLiteralExpression))?;
    handler
        .properties()
        .iter()
        .map(|member| {
            if member.name()?.is(K::ComputedPropertyName) {
                return None;
            }
            match member.kind() {
                K::MethodDeclaration => Some(member),
                K::PropertyAssignment => member
                    .initializer()
                    .map(unwrap)
                    .filter(|value| is_function_literal(*value)),
                _ => None,
            }
        })
        .collect()
}

/// Whether an identifier stands for a value, and is not the name of something that is declared.
fn is_value(node: Node) -> bool {
    let parent = node.outer();
    let is_name = parent.name() == Some(node) && !parent.is(K::ShorthandPropertyAssignment);
    !is_name
        && !matches!(
            parent.kind(),
            K::ImportSpecifier
                | K::ExportSpecifier
                | K::ImportClause
                | K::NamespaceImport
                | K::LabeledStatement
                | K::BreakStatement
                | K::ContinueStatement
        )
}

/// Whether only `typeof` or a comparison sees this.
fn is_only_checked(node: Node) -> bool {
    let whole = outermost(node);
    let parent = whole.outer();
    match parent.kind() {
        K::TypeOfExpression | K::IfStatement => true,
        K::BinaryExpression => {
            is_test_operator(parent.operator())
                || (parent.operator() == K::AmpersandAmpersandToken && parent.left() == whole)
        }
        K::PrefixUnaryExpression => parent.operator() == K::ExclamationToken,
        K::ConditionalExpression => parent.condition() == whole,
        _ => false,
    }
}

/// Whether code only takes a member of this that is written there.
fn is_only_accessed(node: Node) -> bool {
    let whole = with_alternatives(node);
    let parent = whole.outer();
    is_property_or_element(parent) && parent.expression() == whole
}

/// `const p = process || {}`: the uses of the variable tell what happens to it.
fn variable_with(node: Node) -> Option<Node> {
    let whole = with_alternatives(node);
    let parent = whole.outer();
    let is_kept = parent.is(K::VariableDeclaration) && parent.initializer() == Some(whole);
    parent
        .name()
        .filter(|name| is_kept && name.is(K::Identifier))
}

fn is_type_of_global(r#type: Type) -> bool {
    r#type
        .symbol()
        .is_some_and(|symbol| symbol.name() == "globalThis")
}

/// Whether a file is a module of JavaScript itself, which is always strict.
fn is_strict_file(file: &File) -> bool {
    file.file_name.ends_with(".mjs")
        || file.root().statements().iter().any(|statement| {
            // `export {}` is also added to files that are none.
            let is_marker = statement.is(K::ExportDeclaration)
                && statement.module_specifier().is_none()
                && statement.code().trim_end_matches(';') == "export {}";
            (!is_marker
                && matches!(
                    statement.kind(),
                    K::ImportDeclaration | K::ExportDeclaration | K::ExportAssignment
                ))
                || statement.combined_modifier_flags() & modifier_flags::EXPORT != 0
        })
}

/// All of `p.stdout || {}`, for `p.stdout`.
fn with_alternatives(node: Node) -> Node {
    let mut whole = outermost(node);
    loop {
        let parent = whole.outer();
        let is_part = match parent.kind() {
            K::BinaryExpression => matches!(
                parent.operator(),
                K::BarBarToken | K::QuestionQuestionToken | K::AmpersandAmpersandToken
            ),
            K::ConditionalExpression => parent.condition() != whole,
            _ => false,
        };
        if !is_part {
            return whole;
        }
        whole = outermost(parent);
    }
}
