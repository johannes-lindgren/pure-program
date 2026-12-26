//! Compares two types from two programs: what the code gives, and what is declared.

use std::collections::BTreeSet;

use pure_typescript::{
    Node, Program, Signature, Symbol, SyntaxKind as K, Type, Visit, modifier_flags, node_flags,
    symbol_flags, type_flags,
};

use super::complete::{Completeness, has_plain_exports, whole_of};
use super::kinds::{Kinds, is_callable, of_code, of_declared, text_of, values_of};
use super::{Comparable, Location, Mismatch, is_value};
use crate::exported::is_name;
use crate::paths::installed_at;
use crate::syntax::{file_name_in, is_async, is_empty, unwrap, without_alias};

/// How deep to look into what functions return, and into the members of objects.
const MAX_DEPTH: usize = 4;

pub struct Comparison<'c, 'd> {
    completeness: Completeness<'c>,
    declared: usize,
    known: usize,
    mismatches: Vec<Mismatch>,
    /// Types that were compared, by their texts and where they are. The same class can be reached in many ways.
    seen: BTreeSet<(usize, usize)>,
    types: (Vec<Type<'c>>, Vec<Type<'d>>),
    /// The package that the declarations are for, such as `@scope/name`.
    package: String,
}

/// Two types that belong together, and what they are about.
#[derive(Clone)]
struct Pair<'c, 'd> {
    code: Type<'c>,
    declared: Type<'d>,
    name: String,
    /// Where both are, for messages.
    code_at: Option<Node<'c>>,
    declared_at: Option<Node<'d>>,
    depth: usize,
}

impl<'c> Pair<'c, '_> {
    /// Whether `undefined` or `null` is not only what it starts with. TypeScript does not see that a function inside sets
    /// a variable, and fields are often set from outside.
    fn is_empty_for_sure(&self, completeness: &mut Completeness<'c>) -> bool {
        self.code_at.is_some_and(|node| {
            if node.kind().is_function_like() {
                return gives_nothing(node);
            }
            matches!(node.kind(), K::VariableDeclaration | K::PropertyAssignment)
                && node.initializer().is_some_and(is_nothing)
                && completeness.is_constant(node)
        })
    }
}

fn position_of<T: PartialEq>(list: &mut Vec<T>, item: T) -> usize {
    list.iter()
        .position(|each| *each == item)
        .unwrap_or_else(|| {
            list.push(item);
            list.len() - 1
        })
}

fn declaration_of(symbol: Symbol<'_>) -> Option<Node<'_>> {
    symbol
        .value_declaration()
        .or_else(|| symbol.declarations().first().copied())
}

fn is_hidden(member: Symbol) -> bool {
    let hidden = modifier_flags::PRIVATE | modifier_flags::PROTECTED | modifier_flags::ABSTRACT;
    member
        .declarations()
        .iter()
        .any(|declaration| declaration.modifier_flags() & hidden != 0)
}

/// Whether something belongs to JavaScript itself, the browser, or Node.js.
fn is_standard(symbol: Symbol) -> bool {
    symbol.declarations().iter().any(|declaration| {
        let file = &declaration.file.file_name;
        file_name_in(file).starts_with("lib.") || file.contains("/node_modules/@types/node/")
    })
}

fn is_promise(r#type: Type) -> bool {
    let symbol = r#type.symbol();
    symbol.is_some_and(|symbol| symbol.name() == "Promise" && is_standard(symbol))
        && r#type.property("then").is_some()
}

/// Names for what only TypeScript sees, such as brands, and for what is not for others.
fn is_internal(name: &str) -> bool {
    name.starts_with(['_', '$', '~', 'ɵ']) || matches!(name, "prototype" | "constructor")
}

/// Whether an export only gives a type, as in `export type { Store }`, though `Store` is a class.
fn is_only_type(export: Symbol) -> bool {
    let mut symbol = export;
    let mut left = 20;
    while symbol.is_alias() && left > 0 {
        let is_type = symbol.declarations().iter().any(|declaration| {
            let mut around = declaration.ancestors().take(4);
            around.any(|node| {
                matches!(
                    node.kind(),
                    K::ExportSpecifier
                        | K::ImportSpecifier
                        | K::ExportDeclaration
                        | K::ImportClause
                        | K::ImportDeclaration
                        | K::ImportEqualsDeclaration
                ) && node.is_type_only()
            })
        });
        if is_type {
            return true;
        }
        let Some(next) = symbol.nearest_aliased().filter(|next| *next != symbol) else {
            return false;
        };
        symbol = next;
        left -= 1;
    }
    false
}

/// Whether a function certainly gives nothing: it says so, or it ends without `return`. One that only throws an error does not
/// give anything either, but that is what `never` means.
fn gives_nothing(function: Node) -> bool {
    let Some(body) = function.body() else {
        return false;
    };
    if !body.is(K::Block) {
        return is_nothing(body);
    }
    // An empty method is there for other classes to replace it.
    if body.statements().is_empty() {
        return false;
    }
    let mut is_certain = true;
    let mut has_return = false;
    body.visit(&mut |node| {
        if node.kind().is_function_like() {
            return Visit::Skip;
        }
        if node.is(K::ReturnStatement) {
            has_return = true;
            is_certain &= node.try_expression().is_none_or(is_nothing);
        }
        Visit::Continue
    });
    let ends = function.has_flags(node_flags::HAS_IMPLICIT_RETURN);
    is_certain && (has_return || ends)
}

fn is_nothing(expression: Node) -> bool {
    is_empty(expression) || unwrap(expression).is(K::VoidExpression)
}

/// Whether a function can only be called without `new`.
fn is_never_constructor(signature: Signature) -> bool {
    signature.declaration().is_some_and(|declaration| {
        matches!(declaration.kind(), K::ArrowFunction | K::MethodDeclaration)
            || is_async(declaration)
            || declaration.asterisk_token().is_some()
    })
}

impl<'c, 'd> Comparison<'c, 'd> {
    pub fn new(program: &'c Program<'c>, package: String) -> Self {
        Self {
            package,
            completeness: Completeness::new(program),
            declared: 0,
            known: 0,
            mismatches: vec![],
            seen: BTreeSet::new(),
            types: (vec![], vec![]),
        }
    }

    fn is_own(&self, node: Node) -> bool {
        let Some(folder) = installed_at(&node.file.file_name) else {
            return false;
        };
        let types = self.package.trim_start_matches('@').replace('/', "__");
        folder.ends_with(&format!("/node_modules/{}", self.package))
            || folder.ends_with(&format!("/node_modules/@types/{types}"))
    }

    pub fn finish(self) -> Comparable {
        Comparable::Compared {
            declared: self.declared,
            known: self.known,
            mismatches: self.mismatches,
        }
    }

    fn report(&mut self, name: &str, problem: String, declared: Option<Node>, code: Option<Node>) {
        // What another package declares is a mistake of that one.
        if !declared.is_some_and(|node| self.is_own(node)) {
            return;
        }
        let declared = declared.map(Location::of);
        let is_known = self
            .mismatches
            .iter()
            .any(|known| known.declared == declared && known.problem == problem);
        if !is_known {
            self.mismatches.push(Mismatch {
                name: name.to_owned(),
                problem,
                declared,
                code: code.map(Location::of),
            });
        }
    }

    pub fn compare_modules(&mut self, code: Symbol<'c>, declared: Symbol<'d>) {
        let whole = whole_of(code);
        if whole.is_none() && code.exports().contains_key("export=") {
            return;
        }
        let given = |name: &str| {
            let exports = code.module_exports().iter();
            let found = exports.copied().find(|symbol| symbol.name() == name);
            // For `module.exports = { add }`, `add` is an export.
            found.or_else(|| without_alias(whole?).r#type().property(name))
        };
        let is_old_script = code.declarations().first().is_some_and(|node| {
            node.file.is_common_js() && !node.file.text.as_str().contains("__esModule")
        });
        if let Some(&all) = declared.exports().get("export=") {
            let default = || given("default").filter(|_| !is_old_script);
            let Some(found) = whole.or_else(default) else {
                return;
            };
            self.compare_symbols(found, all, "default".to_owned());
            return;
        }
        let is_known = self.completeness.is_module_known(code)
            || whole.is_some_and(|whole| {
                let r#type = without_alias(whole).r#type();
                let file = code.declarations().first().map(|file| file.file);
                of_code(r#type) != Kinds::ALL
                    && file.is_some_and(has_plain_exports)
                    && self.completeness.is_known(r#type)
            });
        for &export in declared.module_exports() {
            let (name, value) = (export.name(), without_alias(export));
            if !(is_name(name) && is_value(value)) || is_internal(name) || is_only_type(export) {
                continue;
            }
            // How a default import of CommonJS works depends on what reads it. Without `__esModule`, it is the whole module.
            if name == "default" && (whole.is_some() || is_old_script) {
                continue;
            }
            match given(name) {
                Some(found) => self.compare_symbols(found, value, name.to_owned()),
                // As in `module.exports = open; module.exports.close = ...`.
                None if whole.is_some() && self.completeness.is_set_somewhere(name) => {
                    self.declared += 1;
                }
                None if is_known => {
                    self.declared += 1;
                    self.known += 1;
                    let place = code.declarations().first().copied();
                    let problem = "is declared, but the code does not export it".to_owned();
                    // Where it is exported belongs to this package, even if another one declares it.
                    let at = Some(value).and_then(declaration_of);
                    let at = at
                        .filter(|&at| self.is_own(at))
                        .or_else(|| declaration_of(export));
                    self.report(name, problem, at, place);
                }
                None => self.declared += 1,
            }
        }
    }

    fn compare_symbols(&mut self, code: Symbol<'c>, declared: Symbol<'d>, name: String) {
        let (code, declared) = (without_alias(code), without_alias(declared));
        let pair = Pair {
            code: code.r#type(),
            declared: declared.r#type(),
            name,
            code_at: declaration_of(code),
            declared_at: declaration_of(declared),
            depth: 0,
        };
        self.declared += 1;
        self.known += usize::from(of_code(pair.code) != Kinds::ALL);
        self.compare(&pair);
    }

    fn compare(&mut self, pair: &Pair<'c, 'd>) {
        let (code, declared) = (pair.code, pair.declared);
        let key = (
            position_of(&mut self.types.0, code),
            position_of(&mut self.types.1, declared),
        );
        if pair.depth > MAX_DEPTH || !self.seen.insert(key) {
            return;
        }
        let (given, wanted) = (of_code(code), of_declared(declared));
        if given == Kinds::ALL || given == Kinds::NONE || wanted == Kinds::ALL {
            return;
        }
        if !given.has(wanted) {
            if given.is_within(Kinds::EMPTY) && !pair.is_empty_for_sure(&mut self.completeness) {
                return;
            }
            // As in `const api = { open: null }; api.open = () => { ... };`.
            let set_later = pair.code_at.filter(|at| at.is(K::PropertyAssignment));
            let set_later = set_later.and_then(Node::name);
            if set_later.is_some_and(|name| self.completeness.is_set_somewhere(name.text())) {
                return;
            }
            let problem = format!(
                "is declared as `{}`, but the code gives {}",
                shorten(declared.text()),
                given.text()
            );
            self.report(&pair.name, problem, pair.declared_at, pair.code_at);
            return;
        }
        if let (Some(values), Some(allowed)) = (values_of(code), values_of(declared)) {
            if !values.iter().any(|value| allowed.contains(value)) {
                let values: Vec<_> = values.into_iter().map(text_of).collect();
                let problem = format!(
                    "is declared as `{}`, but the code gives `{}`",
                    shorten(declared.text()),
                    shorten(&values.join(" | "))
                );
                self.report(&pair.name, problem, pair.declared_at, pair.code_at);
            }
            return;
        }
        if code.is_union() || declared.is_union() {
            return;
        }
        if self.is_promise_mistaken(pair) {
            return;
        }
        if given == Kinds::FUNCTION && is_callable(declared) {
            self.compare_functions(pair);
        }
        if given.has(Kinds::FUNCTION.or(Kinds::OBJECT)) {
            self.compare_members(pair);
        }
    }

    /// Whether only one of both is a promise, which is reported.
    fn is_promise_mistaken(&mut self, pair: &Pair<'c, 'd>) -> bool {
        let gives = is_promise(pair.code);
        let is_mistaken = if gives {
            pair.declared.has_flags(type_flags::OBJECT)
                && pair.declared.property("then").is_none()
                && !pair.declared.properties().is_empty()
        } else {
            is_promise(pair.declared)
                && pair.code.property("then").is_none()
                && self.completeness.is_known(pair.code)
        };
        if is_mistaken {
            let problem = format!(
                "is declared as `{}`, but the code gives {}",
                shorten(pair.declared.text()),
                if gives { "a promise" } else { "no promise" }
            );
            self.report(&pair.name, problem, pair.declared_at, pair.code_at);
        }
        is_mistaken
    }

    fn compare_functions(&mut self, pair: &Pair<'c, 'd>) {
        let (code, declared) = (pair.code, pair.declared);
        let (calls, news) = (code.call_signatures(), code.construct_signatures());
        let (declared_calls, declared_news) =
            (declared.call_signatures(), declared.construct_signatures());
        if !declared_calls.is_empty() && calls.is_empty() && !news.is_empty() {
            let problem = "is declared as a function, but it is a class, so calling it without `new` throws an error";
            self.report(
                &pair.name,
                problem.to_owned(),
                pair.declared_at,
                pair.code_at,
            );
        }
        if !declared_news.is_empty()
            && news.is_empty()
            && !calls.is_empty()
            && calls.iter().all(|&call| is_never_constructor(call))
        {
            let problem =
                "is declared as a class, but the code has a function that `new` cannot call";
            self.report(
                &pair.name,
                problem.to_owned(),
                pair.declared_at,
                pair.code_at,
            );
        }
        // Which of several signatures belong together is not known.
        if let (&[call], &[declared_call]) = (calls, declared_calls) {
            self.compare(&Pair {
                code: call.return_type(),
                declared: declared_call.return_type(),
                name: format!("{}()", pair.name),
                code_at: call.declaration().or(pair.code_at),
                declared_at: declared_call.declaration().or(pair.declared_at),
                depth: pair.depth + 1,
            });
        }
        if let (Some(new), Some(declared_new)) = (news.first(), declared_news.first()) {
            self.compare(&Pair {
                code: new.return_type(),
                declared: declared_new.return_type(),
                name: format!("new {}()", pair.name),
                ..pair.clone()
            });
        }
    }

    fn compare_members(&mut self, pair: &Pair<'c, 'd>) {
        let (code, declared) = (pair.code, pair.declared);
        let mut is_known = None;
        for &member in declared.properties() {
            let name = member.name();
            if !is_name(name) || is_internal(name) || is_hidden(member) {
                continue;
            }
            let is_standard = is_standard(member);
            let r#type = member.r#type();
            let path = format!("{}.{name}", pair.name);
            if let Some(found) = code.property(name) {
                // Code that can add members can also replace them.
                let completeness = &mut self.completeness;
                if !is_standard && *is_known.get_or_insert_with(|| completeness.is_known(code)) {
                    self.compare(&Pair {
                        code: found.r#type(),
                        declared: r#type,
                        name: path,
                        code_at: declaration_of(found),
                        declared_at: declaration_of(member),
                        depth: pair.depth + 1,
                    });
                }
                continue;
            }
            let can_be_missing = member.has_flags(symbol_flags::OPTIONAL)
                || of_declared(r#type).has(Kinds::UNDEFINED);
            if can_be_missing || !is_value(member) || is_standard {
                continue;
            }
            let completeness = &mut self.completeness;
            if *is_known.get_or_insert_with(|| completeness.is_known(code))
                && pair.code_at.is_none_or(|at| {
                    !at.is(K::VariableDeclaration) || completeness.are_uses_harmless(at)
                })
                && !completeness.is_set_somewhere(name)
            {
                let problem = "is declared, but the code never sets it".to_owned();
                self.report(&path, problem, declaration_of(member), pair.code_at);
            }
        }
        if let (Some(code), Some(declared)) =
            (code.number_index_type(), declared.number_index_type())
        {
            self.compare(&Pair {
                code,
                declared,
                name: format!("{}[number]", pair.name),
                depth: pair.depth + 1,
                ..pair.clone()
            });
        }
    }
}

/// A type in a message is there to recognize it.
fn shorten(text: &str) -> String {
    const MOST: usize = 80;
    if text.chars().count() <= MOST {
        return text.to_owned();
    }
    text.chars().take(MOST).chain(['…']).collect()
}
