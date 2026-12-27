//! Syntax trees, as TypeScript sends them: a flat list of nodes, in which each one
//! knows its parent and the next one on the same level.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::OnceLock;

use crate::comments::Comments;
use crate::generated::{PROTOCOL_VERSION, Part, SyntaxKind, modifier_flags, node_flags};
use crate::text::Text;
use crate::tsrs::Tree;
use crate::written::Written;

/// Bytes at the start, before anything else.
const HEADER_SIZE: usize = 64;
const NODE_SIZE: usize = 28;
/// The kind that stands for a list of nodes.
const LIST: u32 = u32::MAX;
/// The first one stands for no node.
const ROOT: u32 = 1;

/// More than there are parts.
const PARTS: usize = 128;
/// Where a part is among those that a node of some kind can have, or [`NO_PART`].
static PLACES: [[u8; PARTS]; SyntaxKind::ALL.len()] = {
    let mut places = [[NO_PART; PARTS]; SyntaxKind::ALL.len()];
    let mut kind = 0;
    while kind < places.len() {
        let parts = SyntaxKind::ALL[kind].parts();
        let mut place = 0;
        while place < parts.len() {
            places[kind][parts[place] as usize] = place as u8;
            place += 1;
        }
        kind += 1;
    }
    places
};
const NO_PART: u8 = u8::MAX;

struct RawNode {
    /// `None` for a list.
    kind: Option<SyntaxKind>,
    /// In UTF-16 code units, as in JavaScript.
    pos: u32,
    end: u32,
    next: u32,
    /// The node around it, never a list.
    parent: u32,
    data: u32,
    flags: u32,
    /// The first node or list inside of this one, or 0.
    first: u32,
}

/// Numbers of functions that are not in the code of a file start here.
const MADE: u32 = 1 << 31;
static MADE_FUNCTION: RawNode = RawNode {
    kind: Some(SyntaxKind::FunctionDeclaration),
    pos: 0,
    end: 0,
    next: 0,
    parent: ROOT,
    data: 0,
    flags: 0,
    first: 0,
};

/// A file of the program.
pub struct File {
    /// What TypeScript calls it in requests.
    pub(crate) id: u64,
    pub file_name: String,
    pub text: Text,
    nodes: Vec<RawNode>,
    data: Vec<u8>,
    strings: Sections,
    /// All strings after each other. Checking once that they are valid is faster than for each
    /// that is read. Empty if there is half of a character outside of the basic plane.
    characters: String,
    is_module: bool,
    is_common_js: bool,
    imports: Vec<u32>,
    /// If a content mapper made this, the file that it is made from.
    pub written: Option<Written>,
    /// The names that the mapper put something around, in the order of the code. See [`File::unwrap_names`].
    wrapped: Vec<u32>,
    /// Where that is, for each of them.
    wrappers: Vec<Range<u32>>,
    line_starts: OnceLock<Vec<u32>>,
    order: OnceLock<Order>,
    pub(crate) comments: Comments,
    /// The same nodes in the memory of tsrs, if that is asked directly.
    pub(crate) tree: Option<Tree>,
}

/// Where the parts of the data start.
struct Sections {
    string_offsets: usize,
    strings: usize,
    extended: usize,
}

impl Sections {
    /// The characters of all strings.
    fn all<'a>(&self, data: &'a [u8]) -> &'a str {
        let bytes = data.get(self.strings..self.extended).unwrap_or_default();
        std::str::from_utf8(bytes).unwrap_or_default()
    }

    /// Where a string is in [`Self::all`].
    fn range(&self, data: &[u8], index: u32) -> Range<usize> {
        let at = |index: u32| read(data, self.string_offsets + index as usize * 4) as usize;
        at(index)..at(index + 1)
    }

    fn string<'a>(&self, data: &'a [u8], index: u32) -> &'a [u8] {
        let Range { start, end } = self.range(data, index);
        &data[self.strings + start..self.strings + end]
    }
}

fn read(data: &[u8], offset: usize) -> u32 {
    let bytes = data[offset..offset + 4].try_into();
    u32::from_le_bytes(bytes.expect("four bytes"))
}

impl File {
    pub(crate) fn new(data: Vec<u8>) -> Result<Self, String> {
        if data.len() < HEADER_SIZE || data[3] != PROTOCOL_VERSION {
            return Err("This version of TypeScript sends syntax trees in another format".into());
        }
        let id = u64::from(read(&data, 44)) | u64::from(read(&data, 48)) << 32;
        let first = read(&data, 40) as usize;
        let count = (data.len() - first) / NODE_SIZE;
        let field = |index: usize, offset: usize| read(&data, first + index * NODE_SIZE + offset);
        let mut nodes: Vec<RawNode> = Vec::with_capacity(count);
        for index in 0..count {
            let kind = field(index, 0);
            let mut parent = field(index, 16);
            // In a list, the parent is the node around the list.
            let list = nodes
                .get(parent as usize)
                .filter(|outer| index > 1 && parent != 0 && outer.kind.is_none());
            if let Some(list) = list {
                parent = list.parent;
            }
            nodes.push(RawNode {
                kind: if kind == LIST {
                    None
                } else {
                    let known = SyntaxKind::ALL.get(kind as usize);
                    Some(*known.ok_or_else(|| format!("Unknown kind of syntax: {kind}"))?)
                },
                pos: field(index, 4),
                end: field(index, 8),
                next: field(index, 12),
                parent,
                data: field(index, 20),
                flags: field(index, 24),
                first: if index + 1 < count && field(index + 1, 16) as usize == index {
                    index as u32 + 1
                } else {
                    0
                },
            });
        }

        let strings = Sections {
            string_offsets: read(&data, 24) as usize,
            strings: read(&data, 28) as usize,
            extended: read(&data, 32) as usize,
        };
        let extended = strings.extended + (nodes[ROOT as usize].data & 0x00ff_ffff) as usize;
        let text = Text::new(strings.string(&data, read(&data, extended)));
        let name = strings.string(&data, read(&data, extended + 4));
        let file_name = String::from_utf8_lossy(name).into_owned();
        let imports = match read(&data, extended + 32) {
            u32::MAX => Vec::new(),
            offset => numbers(&data[read(&data, 36) as usize + offset as usize..]),
        };
        let text_at = |offset: usize| match read(&data, extended + offset) {
            u32::MAX => String::new(),
            index => String::from_utf8_lossy(strings.string(&data, index)).into_owned(),
        };
        let written = match read(&data, extended + 56) {
            u32::MAX => None,
            offset => {
                let segments = lists(&data[read(&data, 36) as usize + offset as usize..]);
                let text = Text::new(strings.string(&data, read(&data, extended + 52)));
                Some(Written::new(text, &text_at(68), text_at(72), &segments)?)
            }
        };
        let mut file = Self {
            id,
            written,
            wrapped: vec![],
            wrappers: vec![],
            file_name,
            text,
            is_module: read(&data, extended + 44) != 0,
            is_common_js: read(&data, extended + 48) != 0,
            imports,
            nodes,
            characters: strings.all(&data).to_owned(),
            strings,
            data,
            line_starts: OnceLock::new(),
            order: OnceLock::new(),
            comments: Comments::default(),
            tree: None,
        };
        file.unwrap_names();
        Ok(file)
    }

    /// Where somebody wrote `count`, a content mapper can write `count.value` or `read(count)[0]`,
    /// because the framework reads the value of a variable by itself. That is not there when the
    /// program runs, and rules look for what somebody wrote. So this makes it `(count)`, in which
    /// `count` has the type of what the mapper wrote.
    fn unwrap_names(&mut self) {
        if self.written.is_none() {
            return;
        }
        let found: Vec<_> = (ROOT..self.nodes.len() as u32)
            .filter(|&index| self.nodes[index as usize].kind.is_some())
            .filter_map(|index| {
                let access = self.node(index);
                let name = wrapped_name(access)?;
                let text = name.text().to_owned();
                Some((index, name.index, access.range(), text, name.range()))
            })
            .collect();
        for (outer, name, made, text, place) in found {
            if let Some(written) = &mut self.written {
                written.keep_name(made.clone(), &text, place);
            }
            let RawNode { pos, end, .. } = self.nodes[name as usize];
            let inner = &mut self.nodes[name as usize];
            inner.parent = outer;
            inner.next = 0;
            let outer = &mut self.nodes[outer as usize];
            outer.kind = Some(SyntaxKind::ParenthesizedExpression);
            // It has the first part of its kind, which is the expression.
            outer.data = 1;
            (outer.pos, outer.end, outer.first) = (pos, end, name);
            self.wrapped.push(name);
            self.wrappers.push(made);
        }
    }

    /// The line and column of a node in the file that somebody wrote. What a content mapper added counts as its start.
    pub fn written_line_and_column(&self, node: Node<'_>) -> (usize, usize) {
        self.written_lines_and_columns(node)[0]
    }

    /// The same for the start and the end of a node.
    pub fn written_lines_and_columns(&self, node: Node<'_>) -> [(usize, usize); 2] {
        match &self.written {
            None => [node.start(), node.end()].map(|position| self.line_and_column(position)),
            Some(written) => written
                .place(node.start()..node.end())
                .map_or([(1, 1); 2], |place| {
                    [place.start, place.end].map(|position| written.line_and_column(position))
                }),
        }
    }

    /// The name with an extension of TypeScript or JavaScript.
    pub fn code_name(&self) -> &str {
        self.written
            .as_ref()
            .map_or(&self.file_name, |written| &written.made_name)
    }

    pub fn root(&self) -> Node<'_> {
        self.node(ROOT)
    }

    /// A function without any code, which stands for one that is only described. The same number gives the same function.
    pub fn made_function(&self, number: u32) -> Node<'_> {
        self.node(MADE | number)
    }

    /// The node with an [`index`](Node::index). It is the same whenever the file is read.
    pub fn node_at(&self, index: u32) -> Node<'_> {
        self.node(index)
    }

    /// Everything directly inside of a node, also comments.
    pub(crate) fn indexes_inside(&self, index: u32) -> impl Iterator<Item = u32> {
        self.node(index).slots().flat_map(|slot| {
            let (one, all) = match slot {
                Slot::Node(node) => (Some(node), None),
                Slot::List(list) => (None, Some(list)),
            };
            let all = all.into_iter().flat_map(List::iter);
            one.into_iter().chain(all).map(Node::index)
        })
    }

    fn slot_at(&self, index: u32) -> Slot<'_> {
        match self.nodes[index as usize].kind {
            Some(_) => Slot::Node(self.node(index)),
            None => Slot::List(List { file: self, index }),
        }
    }

    pub(crate) fn count_of_nodes(&self) -> usize {
        self.nodes.len()
    }

    pub(crate) fn node(&self, index: u32) -> Node<'_> {
        Node { file: self, index }
    }

    pub(crate) fn node_of_kind(&self, index: u32, kind: u32) -> Option<Node<'_>> {
        let found = self.nodes.get(index as usize)?.kind?;
        (found as u32 == kind).then(|| self.node(index))
    }

    pub fn is_declaration_file(&self) -> bool {
        self.root().flags() & node_flags::AMBIENT != 0
    }

    /// Whether it has an import or export.
    pub fn is_external_module(&self) -> bool {
        self.is_module
    }

    /// Whether it uses `module` or `exports`, as in Node.js.
    pub fn is_common_js(&self) -> bool {
        self.is_common_js
    }

    /// What it imports, in any way.
    pub fn imports(&self) -> impl Iterator<Item = Node<'_>> {
        self.imports.iter().map(|&index| self.node(index))
    }

    /// The line and column of a position, both from 1.
    pub fn line_and_column(&self, position: u32) -> (usize, usize) {
        let starts = self.line_starts.get_or_init(|| self.text.line_starts());
        let line = starts.partition_point(|&start| start <= position);
        (line, (position - starts[line - 1]) as usize + 1)
    }
}

/// The name in `name.value` or `read(name, ...)[0]`, if that is all that somebody wrote of it.
fn wrapped_name(access: Node<'_>) -> Option<Node<'_>> {
    let (file, written) = (access.file, access.file.written.as_ref()?);
    let expression = match access.kind() {
        SyntaxKind::PropertyAccessExpression | SyntaxKind::ElementAccessExpression => {
            access.expression()
        }
        _ => return None,
    };
    let name = if expression.is(SyntaxKind::CallExpression) {
        expression.arguments().first()?
    } else {
        expression
    };
    if !name.is(SyntaxKind::Identifier) {
        return None;
    }
    let has_written = |from: u32, to: u32| from < to && written.has_written(&file.text, from..to);
    let is_all_written = has_written(name.start(), name.end())
        && !has_written(access.start(), name.start())
        && !has_written(name.end(), access.end());
    (is_all_written || written.is_in_place_of(access.range(), name.text())).then_some(name)
}

/// Reads numbers and lists in MessagePack.
struct Numbers<'d>(std::iter::Copied<std::slice::Iter<'d, u8>>);

impl<'d> Numbers<'d> {
    fn new(data: &'d [u8]) -> Self {
        Self(data.iter().copied())
    }

    fn bytes(&mut self, count: usize) -> u32 {
        (0..count).fold(0, |sum, _| sum << 8 | u32::from(self.0.next().unwrap_or(0)))
    }

    /// The length of the list that starts here.
    fn length(&mut self) -> u32 {
        match self.bytes(1) {
            marker @ 0x90..=0x9f => marker & 0xf,
            0xdc => self.bytes(2),
            0xdd => self.bytes(4),
            _ => 0,
        }
    }

    fn list(&mut self) -> Vec<u32> {
        (0..self.length())
            .map(|_| match self.bytes(1) {
                0xcc => self.bytes(1),
                0xcd => self.bytes(2),
                0xce => self.bytes(4),
                small => small,
            })
            .collect()
    }
}

fn numbers(data: &[u8]) -> Vec<u32> {
    Numbers::new(data).list()
}

fn lists(data: &[u8]) -> Vec<Vec<u32>> {
    let mut numbers = Numbers::new(data);
    (0..numbers.length()).map(|_| numbers.list()).collect()
}

/// A place in the code. It is cheap to copy, and equal to another one if it is the same place.
#[derive(Clone, Copy)]
pub struct Node<'a> {
    pub file: &'a File,
    index: u32,
}

impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && std::ptr::eq(self.file, other.file)
    }
}

impl Eq for Node<'_> {}

impl Hash for Node<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.file.id << 32 ^ u64::from(self.index));
    }
}

impl fmt::Debug for Node<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (line, column) = self.file.line_and_column(self.start());
        write!(
            formatter,
            "{:?} at {}:{line}:{column}",
            self.kind(),
            self.file.file_name
        )
    }
}

/// What to do with what is inside of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visit {
    Continue,
    Skip,
}

/// Parts that a node can be without.
macro_rules! optional_parts {
    ($($name:ident: $part:ident,)*) => {
        impl<'a> Node<'a> {
            $(pub fn $name(self) -> Option<Node<'a>> {
                self.part(Part::$part)
            })*
        }
    };
}

/// Parts that every node of the kinds that have them has. Asking another kind is a mistake in the program.
macro_rules! parts {
    ($($name:ident: $part:ident,)*) => {
        impl<'a> Node<'a> {
            $(#[track_caller]
            pub fn $name(self) -> Node<'a> {
                self.part(Part::$part).unwrap_or_else(|| panic!("{self:?} has no {:?}", Part::$part))
            })*
        }
    };
}

/// Lists, which are empty if the node has none.
macro_rules! lists {
    ($($name:ident: $part:ident,)*) => {
        impl<'a> Node<'a> {
            $(pub fn $name(self) -> List<'a> {
                self.list(Part::$part)
            })*
        }
    };
}

optional_parts! {
    asserts_modifier: AssertsModifier,
    asterisk_token: AsteriskToken,
    await_modifier: AwaitModifier,
    catch_clause: CatchClause,
    constraint: Constraint,
    default_type: DefaultType,
    dot_dot_dot_token: DotDotDotToken,
    else_statement: ElseStatement,
    exclamation_token: ExclamationToken,
    export_clause: ExportClause,
    finally_block: FinallyBlock,
    import_clause: ImportClause,
    incrementor: Incrementor,
    initializer: Initializer,
    module_specifier: ModuleSpecifier,
    name: Name,
    named_bindings: NamedBindings,
    object_assignment_initializer: ObjectAssignmentInitializer,
    postfix_token: PostfixToken,
    property_name: PropertyName,
    question_dot_token: QuestionDotToken,
    try_condition: Condition,
    try_expression: Expression,
    type_expression: TypeExpression,
    type_node: Type,
    variable_declaration: VariableDeclaration,
}

parts! {
    argument_expression: ArgumentExpression,
    attributes: Attributes,
    block: Block,
    case_block: CaseBlock,
    condition: Condition,
    declaration_list: DeclarationList,
    expression: Expression,
    head: Head,
    left: Left,
    literal: Literal,
    module_reference: ModuleReference,
    opening_element: OpeningElement,
    operand: Operand,
    operator_token: OperatorToken,
    parameter_name: ParameterName,
    right: Right,
    statement: Statement,
    tag: Tag,
    tag_name: TagName,
    template: Template,
    then_statement: ThenStatement,
    try_block: TryBlock,
    type_name: TypeName,
    type_parameter: TypeParameter,
    when_false: WhenFalse,
    when_true: WhenTrue,
}

lists! {
    arguments: Arguments,
    clauses: Clauses,
    declarations: Declarations,
    elements: Elements,
    heritage_clauses: HeritageClauses,
    jsx_children: Children,
    members: Members,
    modifiers: Modifiers,
    parameters: Parameters,
    properties: Properties,
    statements: Statements,
    template_spans: TemplateSpans,
    type_arguments: TypeArguments,
    type_parameters: TypeParameters,
    types: Types,
}

impl<'a> Node<'a> {
    fn raw(self) -> &'a RawNode {
        if self.is_made() {
            &MADE_FUNCTION
        } else {
            &self.file.nodes[self.index as usize]
        }
    }

    /// Whether it is no part of the code. See [`File::made_function`].
    pub fn is_made(self) -> bool {
        self.index & MADE != 0
    }

    pub fn index(self) -> u32 {
        self.index
    }

    #[inline]
    pub fn kind(self) -> SyntaxKind {
        self.raw().kind.expect("lists are never given as nodes")
    }

    #[inline]
    pub fn is(self, kind: SyntaxKind) -> bool {
        self.kind() == kind
    }

    #[inline]
    pub fn flags(self) -> u32 {
        self.raw().flags
    }

    #[inline]
    pub fn has_flags(self, flags: u32) -> bool {
        self.flags() & flags != 0
    }

    /// Where it starts, with the space and comments before it.
    #[inline]
    pub fn pos(self) -> u32 {
        self.raw().pos
    }

    #[inline]
    pub fn end(self) -> u32 {
        self.raw().end
    }

    /// Where its code starts.
    pub fn start(self) -> u32 {
        let RawNode { pos, end, .. } = *self.raw();
        let is_missing = pos == end && self.kind() != SyntaxKind::EndOfFile;
        if is_missing {
            pos
        } else {
            self.file
                .text
                .skip_trivia(pos, self.is(SyntaxKind::JsxText))
        }
    }

    /// The code of the node.
    pub fn code(self) -> &'a str {
        self.file.text.slice(self.start(), self.end())
    }

    /// The code as somebody wrote it, for messages. That is not the same as [`Node::code`] if a content mapper made
    /// something else of it, such as `count.value` of `count`.
    pub fn written_code(self) -> &'a str {
        let written = self.file.written.as_ref();
        written
            .and_then(|written| written.code(self.range()))
            .unwrap_or(self.code())
    }

    /// Whether a content mapper put something around this name, which a rule does not see. See [`File::unwrap_names`].
    pub fn is_wrapped_name(self) -> bool {
        self.around_name().is_some()
    }

    /// What the mapper put around this name.
    pub(crate) fn around_name(self) -> Option<Node<'a>> {
        let names = &self.file.wrapped;
        let is_wrapped = !names.is_empty() && names.binary_search(&self.index).is_ok();
        is_wrapped.then(|| self.outer())
    }

    /// The range of what is in the made code for this. For a name, that has what the mapper put around it.
    pub fn made_range(self) -> Range<u32> {
        let names = &self.file.wrapped;
        if names.is_empty() {
            return self.range();
        }
        let is_around = self.is(SyntaxKind::ParenthesizedExpression);
        let name = if is_around { self.expression() } else { self };
        names
            .binary_search(&name.index)
            .map_or_else(|_| self.range(), |index| self.file.wrappers[index].clone())
    }

    pub fn range(self) -> Range<u32> {
        self.start()..self.end()
    }

    /// The comments before it that belong to it, with where they start. One on the same
    /// line as what goes before only does if the node follows on that line.
    pub fn comments_before(self) -> Vec<(u32, &'a str)> {
        let (from, start) = (self.pos(), self.start());
        let space = self.file.text.slice(from, start);
        let mut found = vec![];
        let mut position = from;
        let mut is_same_line = from != 0;
        let mut rest = space;
        while !rest.is_empty() {
            let length = if let Some(inside) = rest.strip_prefix("/*") {
                inside.find("*/").map_or(rest.len(), |end| end + 4)
            } else if rest.starts_with("//") {
                rest.find(['\n', '\r', '\u{2028}', '\u{2029}'])
                    .unwrap_or(rest.len())
            } else {
                0
            };
            if length > 0 {
                let (comment, after) = rest.split_at(length);
                if !is_same_line || !after.contains('\n') {
                    found.push((position, comment));
                }
                position += comment.encode_utf16().count() as u32;
                rest = after;
                continue;
            }
            let mut characters = rest.chars();
            let character = characters.next().expect("it is not empty");
            is_same_line &= !matches!(character, '\n' | '\r');
            position += character.len_utf16() as u32;
            rest = characters.as_str();
        }
        found
    }

    /// The node around it. Only a file has none.
    pub fn parent(self) -> Option<Node<'a>> {
        (self.index != ROOT).then(|| self.file.node(self.raw().parent))
    }

    /// The node around one that is not a file.
    #[track_caller]
    pub fn outer(self) -> Node<'a> {
        self.parent().expect("a file is not inside of anything")
    }

    /// The node itself, and everything around it, starting with the innermost.
    pub fn ancestors(self) -> impl Iterator<Item = Node<'a>> {
        std::iter::successors(Some(self), |node| node.parent())
    }

    /// The text of a name or a literal, without quotes.
    pub fn text(self) -> &'a str {
        let File {
            strings,
            data,
            characters,
            ..
        } = self.file;
        let RawNode { data: value, .. } = *self.raw();
        let index = match self.kind() {
            SyntaxKind::Identifier
            | SyntaxKind::PrivateIdentifier
            | SyntaxKind::JsxText
            | SyntaxKind::JSDocText => value & 0x00ff_ffff,
            SyntaxKind::StringLiteral
            | SyntaxKind::NumericLiteral
            | SyntaxKind::BigIntLiteral
            | SyntaxKind::RegularExpressionLiteral
            | SyntaxKind::NoSubstitutionTemplateLiteral
            | SyntaxKind::TemplateHead
            | SyntaxKind::TemplateMiddle
            | SyntaxKind::TemplateTail => {
                read(data, strings.extended + (value & 0x00ff_ffff) as usize)
            }
            kind => panic!("{kind:?} has no text"),
        };
        if let Some(text) = characters.get(strings.range(data, index)) {
            return text;
        }
        // Half of a character outside of the basic plane is not valid. No name that matters has that.
        std::str::from_utf8(strings.string(data, index)).unwrap_or("\u{fffd}")
    }

    /// The operator of `-a`, `a++` and `a + b`.
    pub fn operator(self) -> SyntaxKind {
        let value = self.raw().data >> 24;
        match self.kind() {
            SyntaxKind::PrefixUnaryExpression => match value & 7 {
                1 => SyntaxKind::MinusToken,
                2 => SyntaxKind::TildeToken,
                3 => SyntaxKind::ExclamationToken,
                4 => SyntaxKind::PlusPlusToken,
                5 => SyntaxKind::MinusMinusToken,
                _ => SyntaxKind::PlusToken,
            },
            SyntaxKind::PostfixUnaryExpression if value & 1 == 1 => SyntaxKind::MinusMinusToken,
            SyntaxKind::PostfixUnaryExpression => SyntaxKind::PlusPlusToken,
            SyntaxKind::BinaryExpression => self.operator_token().kind(),
            kind => panic!("{kind:?} has no operator"),
        }
    }

    /// Whether an import or export is only about types.
    pub fn is_type_only(self) -> bool {
        let value = self.raw().data >> 24;
        match self.kind() {
            // The others are `defer` and `source`.
            SyntaxKind::ImportClause => value & 3 == 1,
            _ => value & 1 == 1,
        }
    }

    /// Whether this is `export = value` instead of `export default value`.
    pub fn is_export_equals(self) -> bool {
        self.raw().data & 1 << 24 != 0
    }

    /// `extends` or `implements`.
    pub fn is_implements(self) -> bool {
        self.is(SyntaxKind::HeritageClause) && self.raw().data & 1 << 24 != 0
    }

    /// What is directly inside of it, with lists taken apart.
    fn slots(self) -> impl Iterator<Item = Slot<'a>> {
        let first = Some(self.raw().first).filter(|&first| first != 0);
        let next = move |&index: &u32| {
            Some(self.file.nodes[index as usize].next).filter(|&next| next != 0)
        };
        std::iter::successors(first, next).map(|index| self.file.slot_at(index))
    }

    /// The nodes directly inside of it, without comments, and without types that TypeScript took from comments.
    pub fn children(self) -> Children<'a> {
        match self.place_in_order() {
            Some(mut place) => {
                place.go_on(true);
                Children::InOrder(place)
            }
            None => Children::Nodes(self.find_children().collect::<Vec<_>>().into_iter()),
        }
    }

    fn find_children(self) -> impl Iterator<Item = Node<'a>> {
        let inside = self.file.indexes_inside(self.index);
        inside
            .map(|index| self.file.node(index))
            .filter(|node| !node.is(SyntaxKind::JSDoc) && !node.has_flags(node_flags::REPARSED))
    }

    fn place_in_order(self) -> Option<PlaceInOrder<'a>> {
        let order = self.file.order.get_or_init(|| Order::of(self.file));
        // A made function is not in there either.
        let at = *order.places.get(self.index() as usize)?;
        (at != NOWHERE).then(|| PlaceInOrder {
            file: self.file,
            order,
            at,
            end: order.ends[at as usize],
        })
    }

    /// The node itself and everything inside of it, in the order of the code. `enter` tells whether to look inside of a node.
    pub fn walk(
        self,
        enter: impl FnMut(Node<'a>) -> bool,
    ) -> Walk<'a, impl FnMut(Node<'a>) -> bool> {
        let left = match self.place_in_order() {
            Some(place) => Left::InOrder(place),
            None => Left::Nodes(vec![self]),
        };
        Walk { left, enter }
    }

    /// The same, for one that keeps something between the nodes. `see` gets each node and tells whether to look inside of it.
    pub fn visit(self, see: &mut impl FnMut(Node<'a>) -> Visit) {
        let Some(mut place) = self.place_in_order() else {
            if see(self) == Visit::Continue {
                for child in self.children() {
                    child.visit(see);
                }
            }
            return;
        };
        while let Some(node) = place.node() {
            place.go_on(see(node) == Visit::Continue);
        }
    }

    /// The comments for documentation in front of it.
    pub fn js_docs(self) -> impl Iterator<Item = Node<'a>> {
        self.slots().filter_map(|slot| match slot {
            Slot::Node(node) if node.is(SyntaxKind::JSDoc) => Some(node),
            _ => None,
        })
    }

    fn slot(self, part: Part) -> Option<Slot<'a>> {
        let RawNode {
            data, first, kind, ..
        } = *self.raw();
        if first == 0 {
            return None;
        }
        let kind = kind?;
        let order = PLACES[kind as usize][part as usize];
        if order == NO_PART {
            return None;
        }
        let before = if kind == SyntaxKind::SourceFile {
            // Its data is about something else, and it always has both parts.
            u32::from(order)
        } else if data >> 30 != 0 || data & 1 << order == 0 {
            // The bits say which parts are there.
            return None;
        } else {
            (data & ((1 << order) - 1)).count_ones()
        };
        let mut index = first;
        for _ in 0..before {
            index = self.file.nodes[index as usize].next;
            if index == 0 {
                return None;
            }
        }
        Some(self.file.slot_at(index))
    }

    fn part(self, part: Part) -> Option<Node<'a>> {
        match self.slot(part)? {
            Slot::Node(node) => Some(node),
            Slot::List(_) => None,
        }
    }

    fn list(self, part: Part) -> List<'a> {
        match self.slot(part) {
            Some(Slot::List(list)) => list,
            _ => List {
                file: self.file,
                index: 0,
            },
        }
    }

    /// The code that a function runs.
    pub fn body(self) -> Option<Node<'a>> {
        let found = self.part(Part::Body)?;
        // If the type of a function is in a comment, TypeScript 7.1 gives that type or the arrow instead.
        let is_wrong = |node: Node<'a>| {
            node.is(SyntaxKind::FunctionType) && node.has_flags(node_flags::REPARSED)
        };
        let may_be_wrong = matches!(
            self.kind(),
            SyntaxKind::FunctionDeclaration
                | SyntaxKind::FunctionExpression
                | SyntaxKind::ArrowFunction
        );
        if !may_be_wrong || !(is_wrong(found) || found.is(SyntaxKind::EqualsGreaterThanToken)) {
            return Some(found);
        }
        // The body is always the last. An overload has none.
        let last = self
            .slots()
            .filter_map(|slot| {
                if let Slot::Node(node) = slot {
                    // Comments come after it.
                    (!node.is(SyntaxKind::JSDoc)).then_some(node)
                } else {
                    None
                }
            })
            .last()?;
        (!is_wrong(last)).then_some(last)
    }

    /// The `?` of an optional parameter or property.
    pub fn question_token(self) -> Option<Node<'a>> {
        self.part(Part::QuestionToken).or_else(|| {
            self.part(Part::PostfixToken)
                .filter(|token| token.is(SyntaxKind::QuestionToken))
        })
    }

    /// Without those that TypeScript took from comments.
    pub fn modifier_flags(self) -> u32 {
        self.modifiers().iter().fold(0, |flags, modifier| {
            flags
                | match modifier.kind() {
                    SyntaxKind::PublicKeyword => modifier_flags::PUBLIC,
                    SyntaxKind::PrivateKeyword => modifier_flags::PRIVATE,
                    SyntaxKind::ProtectedKeyword => modifier_flags::PROTECTED,
                    SyntaxKind::ReadonlyKeyword => modifier_flags::READONLY,
                    SyntaxKind::OverrideKeyword => modifier_flags::OVERRIDE,
                    SyntaxKind::ExportKeyword => modifier_flags::EXPORT,
                    SyntaxKind::AbstractKeyword => modifier_flags::ABSTRACT,
                    SyntaxKind::DeclareKeyword => modifier_flags::AMBIENT,
                    SyntaxKind::StaticKeyword => modifier_flags::STATIC,
                    SyntaxKind::AccessorKeyword => modifier_flags::ACCESSOR,
                    SyntaxKind::AsyncKeyword => modifier_flags::ASYNC,
                    SyntaxKind::DefaultKeyword => modifier_flags::DEFAULT,
                    SyntaxKind::ConstKeyword => modifier_flags::CONST,
                    SyntaxKind::InKeyword => modifier_flags::IN,
                    SyntaxKind::OutKeyword => modifier_flags::OUT,
                    SyntaxKind::Decorator => modifier_flags::DECORATOR,
                    _ => 0,
                }
        })
    }

    /// With those of the statement around a variable.
    pub fn combined_modifier_flags(self) -> u32 {
        self.combined(Self::modifier_flags)
    }

    /// With those of the list and the statement around a variable, so that it tells `const` from `let`.
    pub fn combined_flags(self) -> u32 {
        self.combined(Self::flags)
    }

    fn combined(self, flags: impl Fn(Self) -> u32) -> u32 {
        let mut node = self;
        while node.is(SyntaxKind::BindingElement) {
            node = node.outer().outer();
        }
        let mut all = flags(node);
        for kind in [
            SyntaxKind::VariableDeclaration,
            SyntaxKind::VariableDeclarationList,
        ] {
            if node.is(kind) {
                let Some(parent) = node.parent() else { break };
                node = parent;
                if matches!(
                    node.kind(),
                    SyntaxKind::VariableDeclarationList | SyntaxKind::VariableStatement
                ) {
                    all |= flags(node);
                }
            }
        }
        all
    }
}

enum Slot<'a> {
    Node(Node<'a>),
    List(List<'a>),
}

/// The nodes in a list, such as the arguments of a call.
#[derive(Clone, Copy)]
pub struct List<'a> {
    file: &'a File,
    /// 0 if there is no list.
    index: u32,
}

impl<'a> List<'a> {
    /// Whether it was written, though it can be empty.
    pub fn exists(self) -> bool {
        self.index != 0
    }

    pub fn len(self) -> usize {
        if self.exists() {
            self.file.nodes[self.index as usize].data as usize
        } else {
            0
        }
    }

    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Node<'a>> {
        let first = (!self.is_empty()).then_some(self.index + 1);
        let next = move |&index: &u32| {
            Some(self.file.nodes[index as usize].next).filter(|&next| next != 0)
        };
        std::iter::successors(first, next).map(move |index| self.file.node(index))
    }

    pub fn get(self, position: usize) -> Option<Node<'a>> {
        self.iter().nth(position)
    }

    pub fn first(self) -> Option<Node<'a>> {
        self.iter().next()
    }

    pub fn position(self, node: Node<'a>) -> Option<usize> {
        self.iter().position(|each| each == node)
    }
}

/// See [`Node::walk`].
/// All nodes of a file that [`Node::children`] leads to, in the order of the code. To go through
/// this takes far less time than to find the children of each node, and that happens often.
struct Order {
    nodes: Vec<u32>,
    /// For each of those, where the next one is that is not inside of it.
    ends: Vec<u32>,
    /// For each node of the file, where it is in `nodes`. [`NOWHERE`] for comments and what is in them.
    places: Vec<u32>,
}

const NOWHERE: u32 = u32::MAX;

impl Order {
    fn of(file: &File) -> Self {
        let count = file.nodes.len();
        let mut order = Self {
            nodes: Vec::with_capacity(count),
            ends: Vec::with_capacity(count),
            places: vec![NOWHERE; count],
        };
        order.add(file.root());
        order
    }

    fn add(&mut self, node: Node) {
        let place = self.nodes.len();
        self.places[node.index() as usize] = place as u32;
        self.nodes.push(node.index());
        self.ends.push(0);
        for child in node.find_children() {
            self.add(child);
        }
        self.ends[place] = self.nodes.len() as u32;
    }
}

/// Goes through a node and everything inside of it.
pub struct PlaceInOrder<'a> {
    file: &'a File,
    order: &'a Order,
    at: u32,
    end: u32,
}

impl<'a> PlaceInOrder<'a> {
    fn node(&self) -> Option<Node<'a>> {
        (self.at < self.end).then(|| self.file.node_at(self.order.nodes[self.at as usize]))
    }

    fn go_on(&mut self, enters: bool) {
        self.at = if enters {
            self.at + 1
        } else {
            self.order.ends[self.at as usize]
        };
    }
}

/// See [`Node::children`].
pub enum Children<'a> {
    InOrder(PlaceInOrder<'a>),
    /// For what is in a comment.
    Nodes(std::vec::IntoIter<Node<'a>>),
}

impl<'a> Iterator for Children<'a> {
    type Item = Node<'a>;

    fn next(&mut self) -> Option<Node<'a>> {
        match self {
            Self::InOrder(place) => {
                let node = place.node()?;
                place.go_on(false);
                Some(node)
            }
            Self::Nodes(nodes) => nodes.next(),
        }
    }
}

enum Left<'a> {
    InOrder(PlaceInOrder<'a>),
    /// For what is in a comment.
    Nodes(Vec<Node<'a>>),
}

pub struct Walk<'a, Enter> {
    left: Left<'a>,
    enter: Enter,
}

impl<'a, Enter: FnMut(Node<'a>) -> bool> Iterator for Walk<'a, Enter> {
    type Item = Node<'a>;

    fn next(&mut self) -> Option<Node<'a>> {
        match &mut self.left {
            Left::InOrder(place) => {
                let node = place.node()?;
                place.go_on((self.enter)(node));
                Some(node)
            }
            Left::Nodes(left) => {
                let node = left.pop()?;
                if (self.enter)(node) {
                    let first = left.len();
                    left.extend(node.children());
                    left[first..].reverse();
                }
                Some(node)
            }
        }
    }
}
