//! Helpers to read a syntax tree.

use std::hash::Hash;
use std::rc::Rc;

use indexmap::IndexMap;
use pure_typescript::{
    File, Memory, Node, Program, Symbol, SyntaxKind as K, modifier_flags, node_flags, symbol_flags,
};
use rustc_hash::FxHashMap;

use crate::context::Context;

/// What is remembered about the syntax of files, by the root of the file.
#[derive(Default)]
pub struct SyntaxMemory<'a> {
    assigned: Memory<Node<'a>, Rc<FxHashMap<Node<'a>, Assigned>>>,
    declared: Memory<Node<'a>, Rc<Vec<Declared<'a>>>>,
    mistaken: Memory<Node<'a>, Rc<Vec<&'a str>>>,
    returned: Memory<Node<'a>, Rc<[Node<'a>]>>,
}

/// What a variable can hold after code has assigned to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assigned {
    NothingToCall,
    Anything,
}

/// A function that is called, with `new` or without, or as the tag of a template.
pub fn is_call(node: Node) -> bool {
    matches!(
        node.kind(),
        K::CallExpression | K::NewExpression | K::TaggedTemplateExpression
    )
}

/// What a call calls.
pub fn callee_of(call: Node) -> Node {
    if call.is(K::TaggedTemplateExpression) {
        call.tag()
    } else {
        call.expression()
    }
}

/// `object.name` or `object[name]`.
pub fn is_property_or_element(node: Node) -> bool {
    matches!(
        node.kind(),
        K::PropertyAccessExpression | K::ElementAccessExpression
    )
}

pub fn is_class_like(node: Node) -> bool {
    matches!(node.kind(), K::ClassDeclaration | K::ClassExpression)
}

pub fn is_string_literal_like(node: Node) -> bool {
    matches!(
        node.kind(),
        K::StringLiteral | K::NoSubstitutionTemplateLiteral
    )
}

pub fn is_iteration_statement(node: Node) -> bool {
    matches!(
        node.kind(),
        K::DoStatement
            | K::WhileStatement
            | K::ForStatement
            | K::ForInStatement
            | K::ForOfStatement
    )
}

/// The name of something, if that is a plain word and not a pattern or `[expression]`.
pub fn identifier_name(node: Node<'_>) -> Option<&str> {
    node.name()
        .filter(|name| name.is(K::Identifier))
        .map(Node::text)
}

/// The first node around this one, or itself, that is like that.
pub fn find_ancestor<'a>(node: Node<'a>, test: impl Fn(Node<'a>) -> bool) -> Option<Node<'a>> {
    node.ancestors().find(|&each| test(each))
}

/// The function or file around a node.
pub fn container_of(node: Node) -> Node {
    find_ancestor(node.outer(), |outer| {
        outer.kind().is_function_like() || outer.is(K::SourceFile)
    })
    .expect("everything is in a file")
}

const MUTATORS: [&str; 13] = [
    "add",
    "assign",
    "clear",
    "copyWithin",
    "delete",
    "fill",
    "pop",
    "push",
    "reverse",
    "set",
    "shift",
    "sort",
    "splice",
];

pub fn is_mutator_name(call: Node) -> bool {
    let callee = unwrap(call.expression());
    callee.is(K::PropertyAccessExpression) && {
        let name = member_name(callee);
        MUTATORS.contains(&name) || name == "unshift"
    }
}

/// The `name` in `object.name`.
pub fn member_name(access: Node<'_>) -> &str {
    access.name().map_or("", Node::text)
}

/// The variable in `variable.a[0].b`.
pub fn root_of(expression: Node) -> Node {
    let node = unwrap(expression);
    if is_property_or_element(node) {
        root_of(node.expression())
    } else {
        node
    }
}

/// Whether this is only there for TypeScript, so that nothing in it runs.
pub fn is_only_type(kind: K) -> bool {
    (K::FirstTypeNode..=K::LastTypeNode).contains(&kind)
        || matches!(kind, K::InterfaceDeclaration | K::TypeAliasDeclaration)
}

/// What a node assigns to, if it is an assignment.
pub fn assignment_targets(node: Node) -> Vec<Node> {
    match node.kind() {
        K::BinaryExpression if is_assignment_operator(node.operator_token().kind()) => {
            targets_in(node.left())
        }
        K::DeleteExpression => vec![node.expression()],
        K::PrefixUnaryExpression | K::PostfixUnaryExpression
            if matches!(node.operator(), K::PlusPlusToken | K::MinusMinusToken) =>
        {
            vec![node.operand()]
        }
        K::ForOfStatement | K::ForInStatement => node
            .initializer()
            .filter(|initializer| !initializer.is(K::VariableDeclarationList))
            .map(targets_in)
            .unwrap_or_default(),
        _ => vec![],
    }
}

pub fn is_assignment_operator(kind: K) -> bool {
    (K::EqualsToken..=K::CaretEqualsToken).contains(&kind)
}

/// Takes apart destructuring, such as `[a, b.c] = pair`.
fn targets_in(target: Node) -> Vec<Node> {
    let node = unwrap(target);
    match node.kind() {
        K::ArrayLiteralExpression => node.elements().iter().flat_map(targets_in).collect(),
        K::ObjectLiteralExpression => node
            .properties()
            .iter()
            .flat_map(|property| match property.kind() {
                K::PropertyAssignment => property.initializer().map(targets_in).unwrap_or_default(),
                K::ShorthandPropertyAssignment => property.name().into_iter().collect(),
                K::SpreadAssignment => targets_in(property.expression()),
                _ => vec![],
            })
            .collect(),
        K::SpreadElement => targets_in(node.expression()),
        // A default value: `[a = 1] = list`.
        K::BinaryExpression => targets_in(node.left()),
        K::OmittedExpression => vec![],
        _ => vec![node],
    }
}

/// The function that a declaration replaces, which JavaScript allows outside of
/// modules: `function f() { ... } var f = ...`, or another `f` inside of a block.
fn replaced_function(node: Node) -> Option<Node> {
    let is_variable = node.is(K::VariableDeclaration)
        && node.initializer().is_some()
        && node.combined_flags() & node_flags::BLOCK_SCOPED == 0;
    let is_in_block = || {
        node.is(K::FunctionDeclaration)
            && node.outer().is(K::Block)
            && !node.outer().outer().kind().is_function_like()
    };
    if !(is_variable || is_in_block()) || !is_javascript(node.file) {
        return None;
    }
    let text = identifier_name(node)?;
    let container = container_of(node);
    let statements = if container.is(K::SourceFile) {
        container.statements()
    } else {
        container
            .body()
            .filter(|body| body.is(K::Block))?
            .statements()
    };
    statements
        .iter()
        .filter(|each| {
            each.is(K::FunctionDeclaration)
                && each.name().is_some_and(|name| name.text() == text)
                && each.body().is_some()
        })
        .last()
}

pub fn is_function_literal(node: Node) -> bool {
    matches!(node.kind(), K::ArrowFunction | K::FunctionExpression)
}

/// Removes syntax that does not change the value: `(f)`, `f!`, `f as T`.
pub fn unwrap(expression: Node) -> Node {
    let mut node = expression;
    while matches!(
        node.kind(),
        K::ParenthesizedExpression | K::NonNullExpression | K::SatisfiesExpression
    ) || node.kind().is_assertion_expression()
    {
        node = node.expression();
    }
    node
}

/// Something that is called `exports` or `module`, and where that counts.
#[derive(Clone, Copy)]
struct Declared<'a> {
    name: Node<'a>,
    scope: Node<'a>,
}

fn is_exports_or_module(text: &str) -> bool {
    matches!(text, "exports" | "module")
}

fn names_like_exports<'a>(file: &'a File) -> Rc<Vec<Declared<'a>>> {
    let declares = |node: Node| {
        matches!(
            node.kind(),
            K::Parameter
                | K::VariableDeclaration
                | K::BindingElement
                | K::FunctionDeclaration
                | K::ClassDeclaration
                | K::FunctionExpression
        )
    };
    let found = file
        .root()
        .walk(|_| true)
        .filter(|&node| declares(node))
        .filter_map(|node| {
            let name = node
                .name()
                .filter(|name| name.is(K::Identifier) && is_exports_or_module(name.text()))?;
            let scope = match node.kind() {
                K::FunctionExpression => node,
                K::Parameter => find_ancestor(node, |outer| outer.kind().is_function_like())
                    .unwrap_or(file.root()),
                _ => find_ancestor(node.outer(), |outer| outer.kind().is_function_like())
                    .unwrap_or(file.root()),
            };
            Some(Declared { name, scope })
        });
    Rc::new(found.collect())
}

impl<'a> Context<'a> {
    /// The object that a call changes, if the function that is called changes one.
    pub fn changed_object(self, call: Node<'a>) -> Option<Node<'a>> {
        if !call.is(K::CallExpression) {
            return None;
        }
        let callee = unwrap(call.expression());
        if !callee.is(K::PropertyAccessExpression) {
            return None;
        }
        // `Object.assign(target, source)` changes its argument.
        let is_object_constructor = self
            .type_at(callee.expression())
            .symbol()
            .is_some_and(|symbol| symbol.name() == "ObjectConstructor");
        if is_object_constructor {
            call.arguments().first()
        } else {
            Some(callee.expression())
        }
    }

    /// Everywhere that a variable is declared.
    pub fn all_declarations_of(self, declaration: Node<'a>) -> &'a [Node<'a>] {
        declaration
            .name()
            .and_then(|name| self.symbol_at(name))
            .map_or(&[], Symbol::declarations)
    }

    /// Whether a variable always holds the value from its declaration.
    pub fn keeps_initial_value(self, declaration: Node<'a>) -> bool {
        if is_const(declaration) {
            return true;
        }
        // `var` can declare the same variable again, with another value.
        let is_repeated = self
            .all_declarations_of(declaration)
            .iter()
            .filter(|each| each.is(K::VariableDeclaration))
            .count()
            > 1;
        if is_repeated {
            return false;
        }
        let file = declaration.file;
        // Other scripts can assign to a global variable.
        let is_global = !file.is_external_module()
            && !is_javascript(file)
            && find_ancestor(declaration, |outer| outer.kind().is_function_like()).is_none();
        !is_global && !self.assigned_variables(file).contains_key(&declaration)
    }

    /// Whether a variable holds the value from its declaration whenever it can be
    /// called: `defineProperty = null`, after a test in which it failed, leaves
    /// nothing to call.
    pub fn keeps_function(self, declaration: Node<'a>) -> bool {
        if self.keeps_initial_value(declaration) {
            return true;
        }
        let file = declaration.file;
        // Outside of a function, other scripts could assign to it.
        if self.all_declarations_of(declaration).len() > 1
            || (!file.is_external_module() && !is_javascript(file))
        {
            return false;
        }
        self.assigned_variables(file).get(&declaration) == Some(&Assigned::NothingToCall)
    }

    /// The variables that a file assigns to after they are declared.
    pub fn assigned_variables(self, file: &'a File) -> Rc<FxHashMap<Node<'a>, Assigned>> {
        self.shared.syntax.assigned.get(file.root(), || {
            let mut assigned = FxHashMap::default();
            for node in file.root().walk(|_| true) {
                for target in assignment_targets(node) {
                    self.add_assigned(&mut assigned, node, unwrap(target));
                }
                if let Some(earlier) = replaced_function(node) {
                    assigned.insert(earlier, Assigned::Anything);
                }
            }
            Rc::new(assigned)
        })
    }

    fn add_assigned(
        self,
        assigned: &mut FxHashMap<Node<'a>, Assigned>,
        node: Node<'a>,
        name: Node<'a>,
    ) {
        if !name.is(K::Identifier) {
            return;
        }
        let declaration = self.symbol_of(name).and_then(Symbol::value_declaration);
        // `var run = require("./run")` stands for what is in the other module, but it is that variable that changes.
        let variable = self.symbol_at(name).and_then(|symbol| {
            symbol
                .declarations()
                .iter()
                .copied()
                .find(|each| matches!(each.kind(), K::VariableDeclaration | K::BindingElement))
        });
        if let Some(variable) = variable.filter(|_| variable != declaration) {
            assigned.insert(variable, Assigned::Anything);
        }
        let Some(declaration) = declaration else {
            return;
        };
        let is_nothing = node.is(K::BinaryExpression)
            && node.operator_token().is(K::EqualsToken)
            && unwrap(node.left()) == name
            && (is_empty(node.right()) || unwrap(node.right()).is(K::FalseKeyword))
            && assigned.get(&declaration) != Some(&Assigned::Anything);
        assigned.insert(
            declaration,
            if is_nothing {
                Assigned::NothingToCall
            } else {
                Assigned::Anything
            },
        );
    }

    /// Whether code assigns to the name of a variable, a function or a class in its file.
    pub fn is_assigned_variable(self, declaration: Node<'a>) -> bool {
        !declaration.file.is_declaration_file()
            && self
                .assigned_variables(declaration.file)
                .contains_key(&declaration)
    }

    /// What declares the name `exports` or `module` around this place, if anything does.
    fn exports_declared_for(self, name: Node<'a>) -> Option<Node<'a>> {
        let file = name.file;
        let declared = self
            .shared
            .syntax
            .declared
            .get(file.root(), || names_like_exports(file));
        // The one in the innermost function comes last.
        declared
            .iter()
            .rfind(|other| other.name.text() == name.text() && is_within(name, other.scope))
            .map(|found| found.name)
    }

    /// Whether `exports` or `module` is what the file gets, and not a parameter or variable that is called the same.
    pub fn is_of_module(self, name: Node<'a>) -> bool {
        self.exports_declared_for(name).is_none()
    }

    /// TypeScript takes `exports` in `exports.x = 1`, and `module`, for those of the file, also if a parameter is called that.
    fn exports_of_other(self, node: Node<'a>) -> Option<Node<'a>> {
        let may_be = node.is(K::Identifier)
            && is_exports_or_module(node.text())
            && is_javascript(node.file)
            && node.outer().is(K::PropertyAccessExpression)
            && node.outer().expression() == node;
        if may_be {
            self.exports_declared_for(node)
        } else {
            None
        }
    }

    /// The variable, function or property that is referred to, also if it is imported.
    pub fn symbol_of(self, node: Node<'a>) -> Option<Symbol<'a>> {
        self.symbol_written(node).map(without_alias)
    }

    /// The same, but for something that is imported, the name in this file.
    pub fn symbol_written(self, node: Node<'a>) -> Option<Symbol<'a>> {
        // In `{ f }`, the name stands for both the new property and the variable.
        if let Some(other) = self.exports_of_other(node) {
            self.symbol_at(other)
        } else if node.outer().is(K::ShorthandPropertyAssignment) {
            self.program.shorthand_value_symbol(node.outer())
        } else {
            self.symbol_at(node)
        }
    }

    /// The name of a property that is written as a literal, or kept in a variable that
    /// never changes, as in `Object[PROTOTYPE]`. `None` if it is not clear.
    pub fn constant_name(self, expression: Node<'a>) -> Option<&'a str> {
        let mut seen = vec![];
        let mut node = unwrap(expression);
        loop {
            if is_string_literal_like(node) || node.is(K::NumericLiteral) {
                return Some(node.text());
            }
            if !node.is(K::Identifier) {
                return None;
            }
            let declaration = self.symbol_of(node)?.value_declaration()?;
            if !declaration.is(K::VariableDeclaration) || seen.contains(&declaration) {
                return None;
            }
            let initializer = declaration.initializer()?;
            if !self.keeps_initial_value(declaration) {
                return None;
            }
            seen.push(declaration);
            node = unwrap(initializer);
        }
    }

    /// The same for `object.name` and `object[name]`.
    pub fn accessed_name(self, node: Node<'a>) -> Option<&'a str> {
        if node.is(K::PropertyAccessExpression) {
            identifier_name(node)
        } else {
            self.constant_name(node.argument_expression())
        }
    }

    /// Whether a file belongs to the types that TypeScript brings.
    pub fn is_default_library(self, file: &'a File) -> bool {
        self.program.metadata(file).is_default_library
    }

    /// Whether something is declared in the types of the browser.
    pub fn is_from_browser(self, declaration: Node<'a>) -> bool {
        self.is_standard_library(declaration)
            && file_name_in(&declaration.file.file_name).contains("lib.dom.")
    }

    pub fn is_standard_library(self, declaration: Node<'a>) -> bool {
        self.is_default_library(declaration.file)
    }

    /// The names of a file that TypeScript takes for global ones, because a file
    /// without any import or export shares its variables with all others:
    /// `const Math = { ... }`.
    pub fn mistaken_for_global(self, file: &'a File) -> Rc<Vec<&'a str>> {
        self.shared.syntax.mistaken.get(file.root(), || {
            if file.is_external_module() || file.is_declaration_file() || file.is_common_js() {
                return Rc::default();
            }
            let is_block = |node: Node| {
                matches!(
                    node.kind(),
                    K::ClassDeclaration
                        | K::FunctionDeclaration
                        | K::ModuleDeclaration
                        | K::EnumDeclaration
                )
            };
            let names = file
                .root()
                .walk(|node| !is_block(node) && !node.kind().is_function_like())
                .filter(|&node| {
                    is_block(node)
                        || matches!(node.kind(), K::VariableDeclaration | K::BindingElement)
                })
                .filter_map(identifier_name)
                .filter(|name| is_global_name(self.program, name))
                .collect();
            Rc::new(names)
        })
    }

    /// What a function returns.
    pub fn returned_by(self, declaration: Node<'a>) -> Rc<[Node<'a>]> {
        self.shared.syntax.returned.get(declaration, || {
            let Some(body) = declaration.body() else {
                return Rc::from([]);
            };
            if !body.is(K::Block) {
                return Rc::from([body]);
            }
            body.walk(|node| !node.kind().is_function_like())
                .filter(|node| node.is(K::ReturnStatement))
                .filter_map(optional_expression)
                .collect()
        })
    }
}

/// The value of `return value`, `yield value` or `throw value`, if there is one.
pub fn optional_expression(node: Node) -> Option<Node> {
    node.try_expression()
}

/// What an import stands for, or the symbol itself.
pub fn without_alias(symbol: Symbol) -> Symbol {
    if symbol.is_alias() {
        symbol.aliased()
    } else {
        symbol
    }
}

/// The part of a path after the last `/`.
pub fn file_name_in(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_global_name<'a>(program: &'a Program<'a>, name: &str) -> bool {
    program
        .resolve_name(name, None, symbol_flags::VALUE, false)
        .is_some_and(|global| {
            global
                .declarations()
                .iter()
                .any(|declaration| program.metadata(declaration.file).is_default_library)
        })
}

pub fn is_javascript(file: &File) -> bool {
    let Some((_, extension)) = file.code_name().rsplit_once('.') else {
        return false;
    };
    matches!(extension, "js" | "jsx" | "cjs" | "cjsx" | "mjs" | "mjsx")
}

pub fn is_const(declaration: Node) -> bool {
    declaration.combined_flags() & node_flags::CONST != 0
}

/// Whether this is `null` or `undefined`, as it is written.
pub fn is_empty(expression: Node) -> bool {
    let node = unwrap(expression);
    node.is(K::NullKeyword) || (node.is(K::Identifier) && node.text() == "undefined")
}

/// Whether a node is a part of another one, or the same.
pub fn is_within<'a>(node: Node<'a>, container: Node<'a>) -> bool {
    node.ancestors().any(|ancestor| ancestor == container)
}

pub fn arguments_of(call: Node) -> Vec<Node> {
    if !call.is(K::TaggedTemplateExpression) {
        return call.arguments().iter().collect();
    }
    call.template()
        .template_spans()
        .iter()
        .map(Node::expression)
        .collect()
}

/// The decorators of a class or a part of it, with those of its parameters. They run when the class is defined.
pub fn decorators_of(node: Node) -> Vec<Node> {
    let decorators = |node: Node<'_>| -> bool { node.is(K::Decorator) };
    let own = node
        .kind()
        .can_have_decorators()
        .then(|| node.modifiers().iter());
    // Only the older kind of decorators can have these, which TypeScript does not count as such otherwise.
    let of_parameters = node
        .kind()
        .is_function_like()
        .then(|| node.parameters().iter());
    own.into_iter()
        .flatten()
        .chain(
            of_parameters
                .into_iter()
                .flatten()
                .flat_map(|parameter| parameter.modifiers().iter()),
        )
        .filter(|&node| decorators(node))
        .collect()
}

/// Whether this is `f.call(...)` or `f.apply(...)`, so that the arguments are in other places.
pub fn is_indirect(call: Node) -> bool {
    if !call.is(K::CallExpression) {
        return false;
    }
    let method = unwrap(call.expression());
    method.is(K::PropertyAccessExpression) && matches!(member_name(method), "call" | "apply")
}

/// Whether nothing that can change something runs before this, in the file or in this node around it.
pub fn is_first<'a>(node: Node<'a>, within: Option<Node<'a>>) -> bool {
    let Some(parent) = node.parent() else {
        return true;
    };
    if Some(node) == within {
        return true;
    }
    if node.kind().is_function_like() && !is_called_in_place(node) {
        return false;
    }
    if is_iteration_statement(parent)
        || is_class_like(parent)
        || matches!(
            parent.kind(),
            K::TryStatement | K::SwitchStatement | K::LabeledStatement
        )
    {
        return false;
    }
    let condition = match parent.kind() {
        K::IfStatement => Some(parent.expression()),
        K::ConditionalExpression => Some(parent.condition()),
        _ => None,
    };
    let is_harmless_before = match condition.filter(|&condition| condition != node) {
        Some(condition) => is_harmless(condition),
        // What a function is called with comes before what it does.
        None => parent
            .children()
            .filter(|&child| {
                child != node && (child.pos() < node.pos() || parent.is(K::CallExpression))
            })
            .all(is_harmless),
    };
    is_harmless_before && is_first(parent, within)
}

/// Whether this only asks for something, and calls and changes nothing.
fn is_harmless(node: Node) -> bool {
    let kind = node.kind();
    if kind.is_function_like() {
        return matches!(
            kind,
            K::FunctionDeclaration | K::FunctionExpression | K::ArrowFunction
        );
    }
    let changes = match kind {
        K::BinaryExpression => is_assignment_operator(node.operator_token().kind()),
        K::PostfixUnaryExpression => true,
        K::PrefixUnaryExpression => node.operator() != K::ExclamationToken,
        _ => false,
    };
    if changes {
        return false;
    }
    let is_asking = if kind.is_statement() {
        matches!(
            kind,
            K::ExpressionStatement | K::VariableStatement | K::EmptyStatement
        )
    } else {
        !matches!(
            kind,
            K::CallExpression
                | K::NewExpression
                | K::TaggedTemplateExpression
                | K::DeleteExpression
                | K::ClassDeclaration
                | K::ClassExpression
                | K::AwaitExpression
                | K::YieldExpression
                | K::SpreadElement
                | K::ObjectBindingPattern
                | K::ArrayBindingPattern
                | K::TemplateExpression
        )
    };
    is_asking && node.children().all(is_harmless)
}

/// `(function () { ... })()`, which runs once, if what is around it does.
pub fn is_called_in_place(node: Node) -> bool {
    let is_once = node.is(K::ArrowFunction)
        || (node.is(K::FunctionExpression)
            && node.name().is_none()
            && node.asterisk_token().is_none());
    if !is_once || is_async(node) {
        return false;
    }
    let mut outer = node;
    while outer.outer().is(K::ParenthesizedExpression) {
        outer = outer.outer();
    }
    if outer.outer().is(K::PropertyAccessExpression) && member_name(outer.outer()) == "call" {
        outer = outer.outer();
    }
    outer.outer().is(K::CallExpression) && outer.outer().expression() == outer
}

pub fn is_async(declaration: Node) -> bool {
    declaration.combined_modifier_flags() & modifier_flags::ASYNC != 0
}

/// For `pattern.lastIndex = value` and `{ length: value }`, the value, which regular expressions and lists turn into a number when they use it.
pub fn number_set(node: Node) -> Option<Node> {
    let value = set_as_number(node)?;
    let plain = unwrap(value);
    // `List.prototype.length = function () { ... }` is a method, not a number.
    let is_other = plain.kind().is_function_like()
        || (plain.is(K::PropertyAccessExpression) && member_name(plain) == "length");
    (!is_other).then_some(value)
}

fn set_as_number(node: Node) -> Option<Node> {
    match node.kind() {
        K::PropertyAssignment if node.name()?.code() == "length" => node.initializer(),
        K::ShorthandPropertyAssignment if node.name()?.text() == "length" => node.name(),
        K::BinaryExpression if node.operator_token().is(K::EqualsToken) => {
            let target = unwrap(node.left());
            let name = match target.kind() {
                K::PropertyAccessExpression => member_name(target),
                K::ElementAccessExpression
                    if is_string_literal_like(target.argument_expression()) =>
                {
                    target.argument_expression().text()
                }
                _ => return None,
            };
            matches!(name, "lastIndex" | "length").then(|| node.right())
        }
        _ => None,
    }
}

/// Whether this is a method that is called right here: `box.reset()`, `(box.reset)()` or ``box.reset`now` ``.
pub fn is_called(method: Node) -> bool {
    let mut node = method;
    while node.outer().kind().is_expression() && unwrap(node.outer()) == method {
        node = node.outer();
    }
    let parent = node.outer();
    matches!(
        parent.kind(),
        K::CallExpression | K::TaggedTemplateExpression
    ) && callee_of(parent) == node
}

/// Adds to the list under a key.
pub fn add_to<Key: Eq + Hash, T>(
    map: &mut IndexMap<Key, Vec<T>, rustc_hash::FxBuildHasher>,
    key: Key,
    item: T,
) {
    map.entry(key).or_default().push(item);
}

/// The node with everything around it that does not change its value, such as parentheses.
pub fn outermost(expression: Node) -> Node {
    let mut node = expression;
    while let Some(parent) = node.parent()
        && parent.kind().is_expression()
        && unwrap(parent) == expression
    {
        node = parent;
    }
    node
}

/// Whether an operator only tells whether something is the same, or whether it is in or of something.
pub fn is_test_operator(kind: K) -> bool {
    matches!(
        kind,
        K::EqualsEqualsToken
            | K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::ExclamationEqualsEqualsToken
            | K::InKeyword
            | K::InstanceOfKeyword
    )
}

/// Whether this is a part of an object that is written in place.
pub fn is_object_element(node: Node) -> bool {
    matches!(
        node.kind(),
        K::PropertyAssignment
            | K::ShorthandPropertyAssignment
            | K::SpreadAssignment
            | K::MethodDeclaration
            | K::GetAccessor
            | K::SetAccessor
    )
}

/// The function around a node, without the node itself.
pub fn function_around(node: Node) -> Option<Node> {
    node.ancestors()
        .find(|&outer| outer != node && outer.kind().is_function_like())
}

/// The call in `(function () { ... })()`.
pub fn call_in_place(node: Node) -> Option<Node> {
    if !is_function_literal(node) {
        return None;
    }
    let expression = outermost(node);
    let parent = expression.outer();
    (parent.is(K::CallExpression) && parent.expression() == expression).then_some(parent)
}

/// Whether this is a call of the function with this name, such as `Object.assign`.
pub fn is_call_of(node: Node, names: &[&str]) -> bool {
    node.is(K::CallExpression) && names.contains(&node.expression().code())
}
