//! The types of a program, for an analysis that must not rely on what nothing checks.

use std::rc::Rc;
use std::sync::LazyLock;

use indexmap::IndexMap;
use pure_typescript::{File, Memory, Node, Symbol, SyntaxKind as K, Type, node_flags, type_flags};
use regex::Regex;
use rustc_hash::FxBuildHasher;

use crate::context::Context;
use crate::syntax::{add_to, assignment_targets, container_of, is_property_or_element, unwrap};

/// What a file assigns to a variable or a property.
#[derive(Clone, Copy, Debug)]
struct Replacement<'a> {
    /// `None` if that is not clear, as in `[list] = lists`.
    value: Option<Node<'a>>,
    /// The function or file that does it.
    by: Node<'a>,
}

type Replacements<'a> = IndexMap<Symbol<'a>, Vec<Replacement<'a>>, FxBuildHasher>;

#[derive(Default)]
pub struct CheckerMemory<'a> {
    replacements: Memory<Node<'a>, Rc<Replacements<'a>>>,
    /// Types that nothing proves, and whether that is because they start as `null` or `undefined`.
    unproven: Memory<Node<'a>, Option<bool>>,
    /// By the root of any file of the program.
    has_accessors: Memory<usize, bool>,
}

/// Flags of types that can be an object.
const OBJECT: u32 = type_flags::ANY
    | type_flags::UNKNOWN
    | type_flags::OBJECT
    | type_flags::INSTANTIABLE
    | type_flags::NON_PRIMITIVE;
const NOTHING: u32 =
    type_flags::NULL | type_flags::UNDEFINED | type_flags::VOID | type_flags::NEVER;

impl<'a> Context<'a> {
    pub fn symbol_at(self, node: Node<'a>) -> Option<Symbol<'a>> {
        self.program.symbol_at(node)
    }

    /// The type of an expression, a name or a declaration.
    ///
    /// In JavaScript, TypeScript takes `items` in `(items = null) => ...` for `null`,
    /// and the same for `{ items: null }`. That is only where it starts, and nothing
    /// checks what is put there. So it can be anything.
    pub fn type_at(self, node: Node<'a>) -> Type<'a> {
        let r#type = self.program.type_at(node);
        if !node.has_flags(node_flags::JAVA_SCRIPT_FILE)
            || !(node.is(K::Identifier) || is_property_or_element(node))
        {
            return r#type;
        }
        match self.unproven(node, r#type) {
            None => r#type,
            Some(_) => self.program.any_type(),
        }
    }

    fn unproven(self, node: Node<'a>, r#type: Type<'a>) -> Option<bool> {
        self.shared.checker.unproven.get(node, || {
            let parts = r#type.members();
            // After `if (items)`, nothing is left of `null`.
            if parts.iter().all(|part| part.has_flags(NOTHING)) {
                let is_undefined = node.is(K::Identifier) && node.text() == "undefined";
                return (!is_undefined).then_some(true);
            }
            if r#type.has_flags(type_flags::ANY | type_flags::UNKNOWN)
                || !node.is(K::Identifier)
                || parts.iter().any(|part| part.has_flags(OBJECT))
                || r#type.is_intersection()
            {
                return None;
            }
            let declaration = self.symbol_at(node)?.value_declaration()?;
            let is_default = matches!(declaration.kind(), K::Parameter | K::BindingElement)
                && declaration.initializer().is_some();
            // A type in a comment is a type too.
            let has_type = || {
                declaration
                    .type_node()
                    .is_some_and(|node| node.has_flags(node_flags::REPARSED))
            };
            (is_default && !has_type()).then_some(false)
        })
    }

    /// Whether all that TypeScript knows about something in JavaScript is that it starts as `null` or `undefined`.
    pub fn starts_empty(self, node: Node<'a>) -> bool {
        self.type_at(node);
        self.shared.checker.unproven.known(&node).flatten() == Some(true)
    }

    /// Everything that a file assigns to variables and properties.
    fn replacements_in(self, file: &'a File) -> Rc<Replacements<'a>> {
        self.shared.checker.replacements.get(file.root(), || {
            let mut found = Replacements::default();
            for node in file.root().walk(|_| true) {
                // `size += 1` and `size++` always give a text or a number.
                let is_counted = match node.kind() {
                    K::PrefixUnaryExpression | K::PostfixUnaryExpression => true,
                    K::BinaryExpression => !matches!(
                        node.operator_token().kind(),
                        K::EqualsToken
                            | K::BarBarEqualsToken
                            | K::AmpersandAmpersandEqualsToken
                            | K::QuestionQuestionEqualsToken
                    ),
                    _ => false,
                };
                if is_counted {
                    continue;
                }
                for target in assignment_targets(node).into_iter().map(unwrap) {
                    if !matches!(target.kind(), K::Identifier | K::PropertyAccessExpression) {
                        continue;
                    }
                    let value = (node.is(K::BinaryExpression) && unwrap(node.left()) == target)
                        .then(|| node.right());
                    if let Some(symbol) = self.symbol_at(target) {
                        let by = container_of(node);
                        add_to(&mut found, symbol, Replacement { value, by });
                    }
                }
            }
            Rc::new(found)
        })
    }

    /// Whether nothing else can run between where a variable gets its value and here, as in `let name = "en"; const texts = {}; texts[name] = box`.
    fn is_set_right_before(
        self,
        node: Node<'a>,
        symbol: Symbol<'a>,
        all: &[Replacement<'a>],
    ) -> bool {
        let Some(statement) = node.ancestors().find(|each| each.kind().is_statement()) else {
            return false;
        };
        let outer = statement.outer();
        if !matches!(outer.kind(), K::Block | K::SourceFile)
            || container_of(statement) != container_of(node)
        {
            return false;
        }
        let mut before = SetBefore {
            context: self,
            node,
            symbol,
            all,
            is_set: false,
            is_clear: true,
        };
        for each in outer.statements().iter() {
            before.visit(each);
            if each == statement {
                break;
            }
        }
        before.is_set && before.is_clear
    }

    /// Whether reading or writing a property can run code. This goes by the text, so it also counts what only looks like that.
    fn has_accessors(self) -> bool {
        let program = std::ptr::from_ref(self.program) as usize;
        self.shared.checker.has_accessors.get(program, || {
            let texts = || {
                self.program
                    .code_files()
                    .iter()
                    .map(|file| file.text.as_str())
            };
            texts().any(|text| ACCESSOR.is_match(text))
                // `Object.create(box, { name: { get: read } })` makes one too.
                || (texts().any(|text| CREATE.is_match(text))
                    && texts().any(|text| GET_OR_SET.is_match(text)))
        })
    }

    /// Whether a function can have put an object there that TypeScript does not know
    /// of. After `list = [1]`, it takes `list` for a list, also when `reset()` has
    /// given it another value since.
    pub fn is_outdated(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if !node.has_flags(node_flags::JAVA_SCRIPT_FILE)
            || !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression)
        {
            return false;
        }
        let Some(symbol) = self.symbol_at(node) else {
            return false;
        };
        let replacements = self.replacements_in(node.file);
        let Some(all) = replacements.get(&symbol) else {
            return false;
        };
        let known = self.type_at(node).members();
        let own = container_of(node);
        if node.is(K::Identifier) && self.is_set_right_before(node, symbol, all) {
            return false;
        }
        all.iter().any(|replacement| {
            replacement.by != own
                && replacement
                    .value
                    .is_none_or(|value| is_other(self.type_at(value), &known))
        })
    }
}

/// Whether a type is an object that is not among the known ones.
fn is_other<'a>(part: Type<'a>, known: &[Type<'a>]) -> bool {
    if part.is_union() {
        return part.types().iter().any(|&part| is_other(part, known));
    }
    part.has_flags(OBJECT)
        && part
            .symbol()
            .is_none_or(|symbol| known.iter().all(|mine| mine.symbol() != Some(symbol)))
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is valid")
}

static ACCESSOR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"(?-u:\b)[gs]et([\s\x{feff}]+[\w$\\/]|[\s\x{feff}]*[\[#\\/]|[\s\x{feff}]*("(\\.|[^"\\])*"|'(\\.|[^'\\])*')[\s\x{feff}]*\()|(?-u:\b)definePropert(y|ies)(?-u:\b)|(?-u:\b)Proxy(?-u:\b)|__define[GS]etter__"#,
    )
});
static CREATE: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?-u:\b)create(?-u:\b)"));
static GET_OR_SET: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?-u:\b)[gs]et(?-u:\b)"));

/// Goes through what runs before a variable is used.
struct SetBefore<'a, 'r> {
    context: Context<'a>,
    node: Node<'a>,
    symbol: Symbol<'a>,
    all: &'r [Replacement<'a>],
    is_set: bool,
    is_clear: bool,
}

impl<'a> SetBefore<'a, '_> {
    fn is_write(&self, target: Node<'a>) -> bool {
        target.is(K::Identifier) && self.context.symbol_at(target) == Some(self.symbol)
    }

    fn visit(&mut self, part: Node<'a>) {
        // From here on, it does not matter.
        if part == self.node || part.pos() >= self.node.pos() {
            return;
        }
        if part.is(K::VariableDeclaration) && part.name().is_some_and(|name| self.is_write(name)) {
            if let Some(initializer) = part.initializer() {
                self.visit(initializer);
            }
            (self.is_set, self.is_clear) = (part.initializer().is_some(), true);
        } else if part.is(K::BinaryExpression)
            && part.operator_token().is(K::EqualsToken)
            && self.is_write(unwrap(part.left()))
        {
            self.visit(part.right());
            (self.is_set, self.is_clear) = (true, true);
        } else if let Some(body) = body_run_here(part) {
            if self.all.iter().any(|each| each.by == body.outer()) {
                self.is_clear = false;
            } else {
                self.visit(body);
            }
            part.arguments().iter().for_each(|each| self.visit(each));
        } else if runs_nothing(part)
            || (is_property_or_element(part) && !self.context.has_accessors())
        {
            part.children().for_each(|child| self.visit(child));
        } else if !part.kind().is_function_like() {
            self.is_clear = false;
        }
    }
}

/// The body of a function that is called right where it is written: `(function () { ... })()` and `[1, 2].forEach((item) => { ... })`.
fn body_run_here(node: Node) -> Option<Node> {
    if !node.is(K::CallExpression) {
        return None;
    }
    let callee = unwrap(node.expression());
    let is_loop = callee.is(K::PropertyAccessExpression)
        && callee.name().is_some_and(|name| name.text() == "forEach")
        && unwrap(callee.expression()).is(K::ArrayLiteralExpression)
        && node.arguments().len() == 1;
    let run = if is_loop {
        unwrap(node.arguments().first()?)
    } else {
        callee
    };
    matches!(run.kind(), K::FunctionExpression | K::ArrowFunction)
        .then(|| run.body())
        .flatten()
}

/// Whether this does nothing but what its parts do.
fn runs_nothing(node: Node) -> bool {
    let kind = node.kind();
    match kind {
        K::VariableDeclaration => node.name().is_some_and(|name| name.is(K::Identifier)),
        K::BinaryExpression => {
            matches!(node.operator_token().kind(), K::EqualsToken | K::CommaToken)
        }
        K::Identifier
        | K::ParenthesizedExpression
        | K::VariableStatement
        | K::VariableDeclarationList
        | K::ExpressionStatement
        | K::ReturnStatement
        | K::Block
        | K::ArrayLiteralExpression
        | K::ObjectLiteralExpression
        | K::PropertyAssignment
        | K::ShorthandPropertyAssignment => true,
        _ => kind.is_token() || kind.is_literal_expression(),
    }
}
