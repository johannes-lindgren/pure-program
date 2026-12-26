//! Asks about all nodes of a file at once. A question takes about 0.1 ms by
//! itself, and a tenth of that together with others.

use std::cell::RefCell;

use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::value::RawValue;

use crate::ast::{File, Node};
use crate::by_node::ByNode;
use crate::generated::{SyntaxKind, node_flags, type_flags};
use crate::program::{Program, at, location, parse, raw_node};
use crate::symbols::Symbol;
use crate::types::{Signature, Type};
use crate::wire::{SignatureResponse, SymbolResponse, TypeResponse};

/// Some files are only searched for a few names. Those are asked for one by one.
const FEW: u32 = 12;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Question {
    Symbol,
    Type,
    Signature,
}

/// How many questions of each kind there were about each file.
#[derive(Default)]
pub(crate) struct Counts(RefCell<FxHashMap<(u64, Question), u32>>);

impl Counts {
    /// Whether this is the question after which it is worth to ask all others too.
    fn are_enough(&self, node: Node<'_>, question: Question) -> bool {
        let mut counts = self.0.borrow_mut();
        let count = counts.entry((node.file.id, question)).or_default();
        *count += 1;
        // Of declarations, only a few are ever needed.
        *count == FEW && !node.file.is_declaration_file()
    }
}

fn has_symbol(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::Identifier | SyntaxKind::PropertyAccessExpression
    )
}

/// Names of types are not asked about, and those of properties rarely.
fn has_type(node: Node<'_>) -> bool {
    use SyntaxKind::*;
    match node.kind() {
        Identifier => {
            let parent = node.outer();
            let is_property = parent.is(PropertyAccessExpression) && parent.name() == Some(node);
            !is_property
                && !parent.kind().is_type_node()
                && !matches!(
                    parent.kind(),
                    PropertyAssignment | ImportSpecifier | PropertySignature
                )
        }
        ArrayLiteralExpression
        | ArrowFunction
        | AwaitExpression
        | BinaryExpression
        | CallExpression
        | ConditionalExpression
        | ElementAccessExpression
        | FunctionExpression
        | NewExpression
        | NumericLiteral
        | ObjectBindingPattern
        | ObjectLiteralExpression
        | StringLiteral
        | PropertyAccessExpression => true,
        _ => false,
    }
}

fn is_call(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::CallExpression
            | SyntaxKind::NewExpression
            | SyntaxKind::TaggedTemplateExpression
    )
}

fn locations(nodes: &[Node<'_>]) -> String {
    let all: Vec<String> = nodes.iter().map(|&node| location(node)).collect();
    format!(r#","locations":[{}]"#, all.join(","))
}

fn read<'j, Answer: serde::Deserialize<'j>>(method: &str, answer: &'j RawValue) -> Answer {
    parse(method, answer.get().as_bytes())
}

/// The things that are not known yet, each once.
fn unknown<Thing: Copy + Eq + std::hash::Hash>(
    all: impl Iterator<Item = Thing>,
    is_meant: impl Fn(Thing) -> bool,
) -> Vec<Thing> {
    let mut seen = FxHashSet::default();
    all.filter(|&thing| is_meant(thing) && seen.insert(thing))
        .collect()
}

fn unknown_in<'a, Answer: Clone>(
    file: &'a File,
    known: &ByNode<'a, Answer>,
    is_common: fn(Node<'a>) -> bool,
) -> Vec<Node<'a>> {
    file.root()
        .walk(|_| true)
        .filter(|node| is_common(*node) && !known.is_known(node))
        .collect()
}

impl<'a> Program<'a> {
    fn get_at<Answer: Clone>(
        &'a self,
        node: Node<'a>,
        question: Question,
        known: &ByNode<'a, Answer>,
        is_common: fn(Node<'a>) -> bool,
        prepare: impl FnOnce(&[Node<'a>]),
        ask: impl FnOnce() -> Answer,
    ) -> Answer {
        if let Some(answer) = known.known(&node) {
            return answer;
        }
        assert!(
            !node.is_made(),
            "TypeScript does not know functions that are not in the code"
        );
        // tsrs in this process needs no text for a question, so it takes no longer to ask one by one.
        if !self.is_direct() && self.counts.are_enough(node, question) {
            prepare(&unknown_in(node.file, known, is_common));
        }
        known.get(node, ask)
    }

    /// Finds the types of all values in a file at once. That is only faster if most of them are needed.
    pub fn prepare_types(&'a self, file: &'a File) {
        if !self.is_direct() {
            self.ask_types_at(&unknown_in(file, &self.types_at, has_type));
        }
    }

    /// What TypeScript itself says about a name.
    pub(crate) fn name_at(&'a self, node: Node<'a>) -> Option<Symbol<'a>> {
        self.get_at(
            node,
            Question::Symbol,
            &self.names_at,
            has_symbol,
            |nodes| self.ask_names(nodes),
            || {
                if self.is_direct() {
                    let raw = raw_node(node);
                    return self.direct_symbol_or_none(|checker| {
                        checker.get_symbol_at_location_exported(raw)
                    });
                }
                self.ask_symbol("getSymbolAtLocation", &at(node))
            },
        )
    }

    /// The type of `a === b` and `a * b`, if that needs no question. TypeScript does not remember it, and
    /// would look at everything in the two values again.
    fn type_of_operation(&'a self, node: Node<'a>) -> Option<Type<'a>> {
        use SyntaxKind as K;
        if !node.is(K::BinaryExpression) || node.flags() & node_flags::IN_WITH_STATEMENT != 0 {
            return None;
        }
        match node.operator() {
            K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsEqualsToken
            | K::EqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::LessThanToken
            | K::LessThanEqualsToken
            | K::GreaterThanToken
            | K::GreaterThanEqualsToken => Some(self.boolean_type()),
            K::PlusToken | K::MinusToken | K::AsteriskToken | K::SlashToken | K::PercentToken => {
                let is_number = |value| self.type_at(value).has_flags(type_flags::NUMBER_LIKE);
                (is_number(node.left()) && is_number(node.right())).then(|| self.number_type())
            }
            _ => None,
        }
    }

    /// The type of an expression, a name or a declaration.
    pub fn type_at(&'a self, node: Node<'a>) -> Type<'a> {
        if node.is_made() {
            return self.any_type();
        }
        let node = node.around_name().unwrap_or(node);
        self.get_at(
            node,
            Question::Type,
            &self.types_at,
            has_type,
            |nodes| self.ask_types_at(nodes),
            || {
                if self.is_direct() {
                    return self.type_of_operation(node).unwrap_or_else(|| {
                        let raw = raw_node(node);
                        self.direct_type(|checker| checker.get_type_at_location(raw))
                    });
                }
                self.ask_some_type("getTypeAtLocation", &at(node))
            },
        )
    }

    /// The signature that a call uses.
    pub fn resolved_signature(&'a self, node: Node<'a>) -> Signature<'a> {
        let method = "getResolvedSignature";
        let prepare = |nodes: &[Node<'a>]| {
            self.ask_together(
                method,
                nodes.iter().map(|&node| at(node)),
                |index, answer| {
                    if let Some(found) = read::<Option<SignatureResponse<'_>>>(method, answer) {
                        self.signatures_at.know(nodes[index], self.signature(found));
                    }
                },
            );
        };
        self.get_at(
            node,
            Question::Signature,
            &self.signatures_at,
            is_call,
            prepare,
            || {
                if self.is_direct() {
                    let raw = raw_node(node);
                    let direct = self.direct();
                    return self.direct_signature(
                        direct.with(|checker| checker.get_resolved_signature_exported(raw)),
                    );
                }
                self.signature(parse(method, &self.ask(method, &at(node))))
            },
        )
    }

    /// Finds the symbols of many names at once, which is faster than asking for them one by one later.
    pub fn prepare_symbols(&'a self, names: &[Node<'a>]) {
        if self.is_direct() {
            return;
        }
        let nodes: Vec<Node<'a>> = names
            .iter()
            .copied()
            .filter(|node| !self.names_at.is_known(node))
            .collect();
        self.ask_names(&nodes);
    }

    /// Finds the types that are expected at many places at once, which is faster than asking for them one by one later.
    pub fn prepare_contextual_types(&'a self, places: impl Iterator<Item = Node<'a>>) {
        if self.is_direct() {
            return;
        }
        let method = "getContextualType";
        let places = places.map(|node| node.around_name().unwrap_or(node));
        let nodes = unknown(places, |node| !self.contextual_types.is_known(&node));
        self.ask_together(
            method,
            nodes.iter().map(|&node| at(node)),
            |index, answer| {
                let expected = read::<Option<TypeResponse<'_>>>(method, answer);
                self.contextual_types
                    .know(nodes[index], expected.map(|found| self.r#type(found)));
            },
        );
    }

    fn ask_names(&'a self, nodes: &[Node<'a>]) {
        if nodes.is_empty() {
            return;
        }
        let method = "getSymbolsAtLocations";
        let answer = self.ask(method, &locations(nodes));
        let found: Vec<Option<Symbol<'a>>> =
            parse::<Vec<Option<SymbolResponse<'_>>>>(method, &answer)
                .into_iter()
                .map(|found| found.map(|found| self.symbol(found)))
                .collect();
        for (&node, &symbol) in nodes.iter().zip(&found) {
            self.names_at.know(node, symbol);
        }
        let aliases = unknown(found.into_iter().flatten(), |symbol| {
            symbol.is_alias() && !symbol.is_aliased_known()
        });
        let method = "getAliasedSymbol";
        self.ask_together(
            method,
            aliases.iter().map(|symbol| symbol.field()),
            |index, answer| {
                if let Some(target) = read::<Option<SymbolResponse<'_>>>(method, answer) {
                    aliases[index].know_aliased(self.symbol(target));
                }
            },
        );
        let method = "getImmediateAliasedSymbol";
        self.ask_together(
            method,
            aliases.iter().map(|symbol| symbol.field()),
            |index, answer| {
                let target = read::<Option<SymbolResponse<'_>>>(method, answer);
                aliases[index].know_nearest_aliased(target.map(|target| self.symbol(target)));
            },
        );
    }

    fn ask_types_at(&'a self, nodes: &[Node<'a>]) {
        if nodes.is_empty() {
            return;
        }
        let method = "getTypeAtLocations";
        let answer = self.ask(method, &locations(nodes));
        let mut found = Vec::new();
        for (&node, response) in nodes
            .iter()
            .zip(parse::<Vec<Option<TypeResponse<'_>>>>(method, &answer))
        {
            let Some(response) = response else { continue };
            let r#type = self.r#type(response);
            self.types_at.know(node, r#type);
            found.push(r#type);
        }
        let types = unknown(found.into_iter(), |each| {
            each.has_flags(type_flags::OBJECT) && !each.are_properties_known()
        });
        let fields = |rest: &'static str| {
            types
                .iter()
                .map(move |each| format!(r#","type":{}{rest}"#, each.id()))
        };
        let method = "getPropertiesOfType";
        self.ask_together(method, fields(""), |index, answer| {
            let properties =
                read::<Option<Vec<SymbolResponse<'_>>>>(method, answer).unwrap_or_default();
            types[index].know_properties(
                properties
                    .into_iter()
                    .map(|property| self.symbol(property))
                    .collect(),
            );
        });
        self.ask_together(
            "getSignaturesOfType",
            fields(r#","kind":0"#),
            |index, answer| {
                types[index].know_call_signatures(self.read_signatures(answer.get().as_bytes()));
            },
        );
        let method = "isArrayType";
        self.ask_together(method, fields(""), |index, answer| {
            types[index].know_is_array(read(method, answer))
        });
    }
}
