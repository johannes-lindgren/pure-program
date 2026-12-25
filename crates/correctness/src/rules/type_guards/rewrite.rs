//! Writes the code of a guard so that there is a place for each way that it can end.

use std::cell::{Cell, RefCell};

use pure_typescript::{Node, Symbol, SyntaxKind as K, Type, element_flags, node_flags, type_flags};
use rustc_hash::FxHashMap;

use super::{Guard, Kind, Path};
use crate::syntax::{inside, is_assignment, is_function, logical_operator, written_name};
use crate::types::Types;

/// Its arguments are the values to look at.
pub const PROBE: &str = "__pure_probe";
/// Its type argument is the type that the guard is about.
pub const PROMISE: &str = "__pure_promise";
/// Whether a value has a type.
const HAS_TYPE: &str = "__pure_has_type";
/// The value, if its own type is `any`, which would hide what is known about it.
const VALUE: &str = "__pure_value";
/// The value as an object in which any property can be read.
const OPEN: &str = "__pure_open";
/// Has the type `1` in code that can run, and `1 | 2` in code that never runs.
const RUNS: &str = "__pure_runs";

pub const DECLARATIONS: &str = "
;declare function __pure_probe(...values: unknown[]): boolean;
declare function __pure_promise<T>(guard: number): void;
declare function __pure_has_type<T>(value: unknown): value is T;
declare function __pure_is_in<const T>(list: readonly T[] | ReadonlySet<T>, value: unknown): value is T;
declare function __pure_every<S>(list: unknown, check: (item: unknown, index: number, list: readonly unknown[]) => item is S): list is readonly S[];
declare function __pure_every<T, S extends T>(list: readonly T[], check: (item: T, index: number, list: readonly T[]) => item is S): list is readonly S[];
declare function __pure_every(list: unknown, check: unknown): boolean;
declare const __pure_condition: boolean;
interface __pure_open_object { [name: string]: unknown }
";

/// How many places there can be. Each `if` can double them.
const MANY_PLACES: usize = 250;

/// Values that are like `false`.
const FALSY: &str = r#"false | 0 | "" | 0n | null | undefined"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ending {
    /// It says that the value has the type. The value can be anything.
    Yes,
    /// It says that the value does not have the type. The value has that type.
    No,
    /// It says that the value is like `true`. The value is like `false`.
    YesForFalsy,
}

/// A place where the guard ends.
pub struct Probe {
    pub guard: usize,
    pub ending: Ending,
    /// Properties that are certainly missing there.
    pub missing: Vec<Path>,
}

/// The value or a part of it, as it is written in the code.
#[derive(Clone, Default)]
struct Part {
    /// Whether an assertion gave it a type that nothing checks, as in `(value as User).name`.
    is_open: bool,
    /// Each name, and whether there is a `?.` before it.
    names: Vec<(String, bool)>,
}

pub struct Rewrite<'c, 'a> {
    types: Types<'c, 'a>,
    guard: &'c Guard<'a>,
    index: usize,
    value: Option<Symbol<'a>>,
    is_any: bool,
    /// Other names in the code for the value and its parts.
    others: FxHashMap<Symbol<'a>, Part>,
    places: Cell<usize>,
    probes: &'c RefCell<Vec<Probe>>,
}

/// The code that goes on after a condition, given what is missing there.
type Then<'t> = &'t dyn Fn(&[Path]) -> String;

fn is_nested_function(node: Node<'_>) -> bool {
    is_function(node) || matches!(node.kind(), K::ClassDeclaration | K::ClassExpression)
}

/// Whether the guard can end inside of a statement.
fn can_end(statement: Node<'_>) -> bool {
    statement
        .walk(|node| !is_nested_function(node))
        .any(|node| matches!(node.kind(), K::ReturnStatement | K::ThrowStatement))
}

fn statements_of(statement: Node<'_>) -> Vec<Node<'_>> {
    if statement.is(K::Block) {
        statement.statements().iter().collect()
    } else {
        vec![statement]
    }
}

fn is_identifier(name: &str) -> bool {
    let is_start = |first: char| first.is_ascii_alphabetic() || matches!(first, '_' | '$');
    name.starts_with(is_start)
        && name
            .chars()
            .all(|each| is_start(each) || each.is_ascii_digit())
}

/// JSON is JavaScript too, apart from what no name of a property has.
fn quoted(name: &str) -> String {
    let mut text = String::from("\"");
    for character in name.chars() {
        match character {
            '"' | '\\' => {
                text.push('\\');
                text.push(character);
            }
            '\n' => text += "\\n",
            '\r' => text += "\\r",
            _ => text.push(character),
        }
    }
    text + "\""
}

fn access<'n>(object: &str, names: impl Iterator<Item = (&'n str, bool)>) -> String {
    let mut code = object.to_owned();
    for (name, is_optional) in names {
        code += &match (is_identifier(name), is_optional) {
            (true, true) => format!("?.{name}"),
            (true, false) => format!(".{name}"),
            (false, true) => format!("?.[{}]", quoted(name)),
            (false, false) => format!("[{}]", quoted(name)),
        };
    }
    code
}

/// Whether a type has only one value.
fn is_unit(r#type: Type<'_>) -> bool {
    r#type.is_literal()
        || r#type.has_flags(type_flags::NULL | type_flags::UNDEFINED | type_flags::BOOLEAN_LITERAL)
}

impl<'c, 'a> Rewrite<'c, 'a> {
    /// Gives nothing if the name of the parameter can stand for another value in the code.
    pub fn new(
        types: Types<'c, 'a>,
        guard: &'c Guard<'a>,
        index: usize,
        probes: &'c RefCell<Vec<Probe>>,
    ) -> Option<Self> {
        let name = guard.parameter.and_then(Node::name);
        let mut rewrite = Self {
            types,
            guard,
            index,
            value: name.and_then(|name| types.program.symbol_at(name)),
            is_any: name.is_some_and(|name| types.at(name).is_any()),
            others: FxHashMap::default(),
            places: Cell::new(0),
            probes,
        };
        let mut is_changed = false;
        for node in guard.body.walk(|_| true) {
            match node.kind() {
                K::BinaryExpression if is_assignment(node.operator_token().kind()) => {
                    is_changed |= rewrite.is_changed_by(node.left());
                }
                K::PrefixUnaryExpression | K::PostfixUnaryExpression
                    if matches!(node.operator(), K::PlusPlusToken | K::MinusMinusToken) =>
                {
                    is_changed |= rewrite.is_changed_by(node.operand());
                }
                K::ForInStatement | K::ForOfStatement => {
                    is_changed |= node
                        .initializer()
                        .is_some_and(|target| rewrite.is_changed_by(target));
                }
                K::VariableDeclaration => rewrite.add_other_names(node),
                _ => {}
            }
            is_changed |= rewrite.is_hidden_by(node);
        }
        (!is_changed).then_some(rewrite)
    }

    /// Whether an assignment to this gives the parameter another value.
    fn is_changed_by(&self, target: Node<'a>) -> bool {
        let is_value = |node: Node<'a>| self.value.is_some() && self.symbol(node) == self.value;
        let target = inside(target);
        match target.kind() {
            K::Identifier => is_value(target),
            K::ArrayLiteralExpression | K::ObjectLiteralExpression => target
                .walk(|node| {
                    !matches!(
                        node.kind(),
                        K::PropertyAccessExpression | K::ElementAccessExpression
                    )
                })
                .any(|node| node.is(K::Identifier) && is_value(node)),
            _ => false,
        }
    }

    /// Whether this declares something else with the same name, where the guard can end.
    fn is_hidden_by(&self, node: Node<'a>) -> bool {
        let is_declaration = matches!(
            node.kind(),
            K::VariableDeclaration
                | K::BindingElement
                | K::FunctionDeclaration
                | K::ClassDeclaration
                | K::EnumDeclaration
        );
        is_declaration
            && node
                .name()
                .is_some_and(|name| name.is(K::Identifier) && name.text() == self.guard.value())
            && !node
                .ancestors()
                .skip(1)
                .take_while(|&outer| outer != self.guard.body)
                .any(is_nested_function)
    }

    fn symbol(&self, name: Node<'a>) -> Option<Symbol<'a>> {
        let outer = name.outer();
        if outer.is(K::ShorthandPropertyAssignment) && outer.name() == Some(name) {
            self.types.program.shorthand_value_symbol(outer)
        } else {
            self.types.program.symbol_at(name)
        }
    }

    /// `const user = value as User` and `const { name } = value as User`
    fn add_other_names(&mut self, declaration: Node<'a>) {
        let is_const = declaration.combined_flags() & node_flags::BLOCK_SCOPED == node_flags::CONST;
        let (Some(name), Some(value)) = (declaration.name(), declaration.initializer()) else {
            return;
        };
        let Some(part) = self.part(value).filter(|_| is_const) else {
            return;
        };
        self.add_name(name, part);
    }

    fn add_name(&mut self, name: Node<'a>, part: Part) {
        if name.is(K::Identifier) {
            if let Some(symbol) = self.types.program.symbol_at(name) {
                self.others.insert(symbol, part);
            }
        } else if name.is(K::ObjectBindingPattern) {
            for element in name.elements().iter() {
                let Some(target) = element.name() else {
                    continue;
                };
                let key = element.property_name().unwrap_or(target);
                let is_plain =
                    element.initializer().is_none() && element.dot_dot_dot_token().is_none();
                let key = match key.kind() {
                    K::Identifier => Some(key.text()),
                    _ => written_name(key),
                };
                if let Some(key) = key.filter(|_| is_plain) {
                    let mut part = part.clone();
                    part.names.push((key.to_owned(), false));
                    self.add_name(target, part);
                }
            }
        }
    }

    /// The part of the value that an expression stands for.
    fn part(&self, node: Node<'a>) -> Option<Part> {
        match node.kind() {
            K::Identifier => {
                let symbol = self.symbol(node)?;
                if Some(symbol) == self.value {
                    return Some(Part {
                        is_open: self.is_any,
                        ..Part::default()
                    });
                }
                self.others.get(&symbol).cloned()
            }
            K::ThisKeyword if self.guard.parameter.is_none() => {
                let has_other = node
                    .ancestors()
                    .take_while(|&outer| outer != self.guard.body)
                    .any(|outer| is_nested_function(outer) && !outer.is(K::ArrowFunction));
                (!has_other).then(Part::default)
            }
            K::ParenthesizedExpression | K::NonNullExpression | K::SatisfiesExpression => {
                self.part(node.expression())
            }
            K::AsExpression | K::TypeAssertionExpression => {
                let mut part = self.part(node.expression())?;
                part.is_open = true;
                Some(part)
            }
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                let name = if node.is(K::PropertyAccessExpression) {
                    node.name()
                        .filter(|name| name.is(K::Identifier))
                        .map(|name| name.text())
                } else {
                    written_name(inside(node.argument_expression()))
                }?;
                let mut part = self.part(node.expression())?;
                part.names
                    .push((name.to_owned(), node.question_dot_token().is_some()));
                Some(part)
            }
            _ => None,
        }
    }

    fn value_code(&self) -> &str {
        if self.is_any {
            VALUE
        } else {
            self.guard.value()
        }
    }

    fn part_code(&self, part: &Part) -> String {
        let object = if part.is_open && !part.names.is_empty() {
            OPEN
        } else {
            self.value_code()
        };
        let names = part.names.iter();
        access(
            object,
            names.map(|(name, is_optional)| (name.as_str(), *is_optional)),
        )
    }

    /// The code of a node with the changes that `change` makes to what is inside of it.
    fn with_changes(
        &self,
        node: Node<'a>,
        change: &mut dyn FnMut(Node<'a>) -> Option<String>,
    ) -> String {
        let mut code = String::new();
        let mut position = node.start();
        let mut left = vec![node];
        while let Some(node) = left.pop() {
            if let Some(changed) = change(node) {
                code += node.file.text.slice(position, node.start());
                code += &changed;
                position = node.end();
            } else {
                let first = left.len();
                left.extend(node.children());
                left[first..].reverse();
            }
        }
        code + node.file.text.slice(position, node.end())
    }

    /// The same code, in which each part of the value has its own name.
    fn changed_part(&self, node: Node<'a>) -> Option<String> {
        let outer = node.parent()?;
        let is_name = node.is(K::Identifier)
            && (outer.name() == Some(node) && !outer.is(K::ShorthandPropertyAssignment)
                || outer.property_name() == Some(node));
        // In a declaration, this is no value.
        if is_name {
            return None;
        }
        let code = self.part_code(&self.part(node)?);
        Some(if outer.is(K::ShorthandPropertyAssignment) {
            format!("{}: {code}", node.text())
        } else {
            code
        })
    }

    fn code(&self, node: Node<'a>) -> String {
        self.with_changes(node, &mut |node| self.changed_part(node))
    }

    /// Code in which the guard can end, but that says nothing about the value by itself, such as a loop.
    fn code_with_endings(&self, node: Node<'a>, missing: &[Path], copy: Ending) -> String {
        self.with_changes(node, &mut |inner| {
            if is_nested_function(inner) {
                return Some(self.code(inner));
            }
            if inner.is(K::ReturnStatement) {
                return Some(format!("{{ {} }}", self.returned(inner, missing, copy)));
            }
            self.changed_part(inner)
        })
    }

    /// Calls that TypeScript learns nothing from.
    fn known_call(&self, call: Node<'a>, copy: Ending) -> Option<String> {
        if !call.is(K::CallExpression) {
            return None;
        }
        let callee = inside(call.expression());
        let argument = call.arguments().first()?;
        let count = call.arguments().len();
        if callee.is(K::Identifier) {
            let is_boolean =
                callee.text() == "Boolean" && count == 1 && !self.types.is_declared_here(callee);
            return is_boolean.then(|| self.code(argument));
        }
        let (object, method) = self.types.called_method(call)?;
        // For `false`, a property can still be there, but in the prototype.
        if copy != Ending::No {
            let (owner, name) = match method.as_str() {
                "hasOwn" if count == 2 && object.is(K::Identifier) && object.text() == "Object" => {
                    (argument, call.arguments().get(1)?)
                }
                "hasOwnProperty" if count == 1 => (object, argument),
                _ => return self.known_list(object, &method, argument, count, copy),
            };
            let owner = self.part(owner)?;
            written_name(inside(name))?;
            return Some(format!("{} in {}", self.code(name), self.part_code(&owner)));
        }
        // The callback only is a guard if it does not know yet what the items are.
        if method == "every" && count == 1 && self.types.is_search_in_array(call) {
            let list = self.part(object)?;
            return Some(format!(
                "__pure_every({}, {})",
                self.part_code(&list),
                self.code(argument)
            ));
        }
        self.known_list(object, &method, argument, count, copy)
    }

    /// `["a", "b"].includes(value)` and `names.has(value)`
    fn known_list(
        &self,
        list: Node<'a>,
        method: &str,
        argument: Node<'a>,
        count: usize,
        copy: Ending,
    ) -> Option<String> {
        if count != 1 {
            return None;
        }
        let value = self.part(argument)?;
        // The list often gets a wider type, because `includes` accepts nothing else.
        let mut list = list;
        while list.is(K::AsExpression)
            && !list
                .type_node()
                .is_some_and(|r#type| r#type.code() == "const")
            || list.is(K::ParenthesizedExpression)
        {
            list = list.expression();
        }
        let r#type = self.types.constrained_at(list);
        let is_list = match method {
            "includes" => r#type.is_tuple() || r#type.is_array(),
            "has" => self
                .types
                .is_built_in_named(r#type, &["Set", "ReadonlySet"]),
            _ => false,
        };
        // Only a list with all values says something about a value that is not in it.
        let is_complete = r#type.is_tuple()
            && r#type
                .element_flags()
                .iter()
                .all(|flags| flags & element_flags::REQUIRED != 0)
            && r#type.arguments().iter().copied().all(is_unit);
        if !is_list || copy == Ending::No && !is_complete {
            return None;
        }
        Some(format!(
            "__pure_is_in({}, {})",
            self.code(list),
            self.part_code(&value)
        ))
    }

    /// The property that is missing if a condition is false.
    fn missing_without(&self, condition: Node<'a>) -> Option<Path> {
        if !condition.is(K::BinaryExpression) || !condition.operator_token().is(K::InKeyword) {
            return None;
        }
        let name = written_name(inside(condition.left()))?;
        let owner = self.part(condition.right())?;
        let names = owner.names.into_iter().map(|(name, _)| name);
        Some(names.chain([name.to_owned()]).collect())
    }

    /// Takes a condition apart, so that each reason for its result has a branch of its own.
    fn branch(
        &self,
        condition: Node<'a>,
        missing: &[Path],
        copy: Ending,
        when_true: Then,
        when_false: Then,
    ) -> String {
        match condition.kind() {
            K::ParenthesizedExpression => {
                return self.branch(condition.expression(), missing, copy, when_true, when_false);
            }
            K::TrueKeyword => return when_true(missing),
            K::FalseKeyword => return when_false(missing),
            K::PrefixUnaryExpression if condition.operator() == K::ExclamationToken => {
                return self.branch(condition.operand(), missing, copy, when_false, when_true);
            }
            _ => {}
        }
        if self.places.get() < MANY_PLACES {
            let part = |part: Node<'a>, missing: &[Path], when_true: Then, when_false: Then| {
                self.branch(part, missing, copy, when_true, when_false)
            };
            match logical_operator(condition) {
                Some(K::AmpersandAmpersandToken) => {
                    let right =
                        |missing: &[Path]| part(condition.right(), missing, when_true, when_false);
                    return part(condition.left(), missing, &right, when_false);
                }
                Some(K::BarBarToken) => {
                    let right =
                        |missing: &[Path]| part(condition.right(), missing, when_true, when_false);
                    return part(condition.left(), missing, when_true, &right);
                }
                _ => {}
            }
            if condition.is(K::ConditionalExpression) {
                let first =
                    |missing: &[Path]| part(condition.when_true(), missing, when_true, when_false);
                let second =
                    |missing: &[Path]| part(condition.when_false(), missing, when_true, when_false);
                return part(condition.condition(), missing, &first, &second);
            }
        }
        self.places.set(self.places.get() + 1);
        let code = self
            .known_call(condition, copy)
            .unwrap_or_else(|| self.code(condition));
        let mut without = missing.to_vec();
        without.extend(self.missing_without(condition));
        format!(
            "if ({code}\n) {{ {} }} else {{ {} }}",
            when_true(missing),
            when_false(&without)
        )
    }

    /// A place where TypeScript says what the value is.
    fn probe(&self, ending: Ending, missing: &[Path]) -> String {
        let mut probes = self.probes.borrow_mut();
        let mut code = format!("{PROBE}({}, {RUNS}, {}", probes.len(), self.value_code());
        for path in &self.guard.paths {
            for object in [self.value_code(), OPEN] {
                code += ", ";
                code += &access(object, path.iter().map(|name| (name.as_str(), false)));
            }
        }
        probes.push(Probe {
            guard: self.index,
            ending,
            missing: missing.to_vec(),
        });
        code + ");"
    }

    fn returned(&self, statement: Node<'a>, missing: &[Path], copy: Ending) -> String {
        match statement.try_expression() {
            Some(value) if self.guard.kind == Kind::Is => self.result(value, missing, copy),
            _ => self.end(missing, copy),
        }
    }

    fn result(&self, value: Node<'a>, missing: &[Path], copy: Ending) -> String {
        let end = |is_true: bool, missing: &[Path]| {
            let probe = if is_true == (copy == Ending::No) {
                String::new()
            } else {
                self.probe(copy, missing)
            };
            format!("{probe} return {is_true};")
        };
        self.branch(
            value,
            missing,
            copy,
            &|missing| end(true, missing),
            &|missing| end(false, missing),
        )
    }

    /// Where the code ends without a result.
    fn end(&self, missing: &[Path], copy: Ending) -> String {
        let is_true = self.guard.kind != Kind::Is;
        if is_true == (copy == Ending::No) {
            return "return;".into();
        }
        self.probe(copy, missing) + " return;"
    }

    fn statements(&self, statements: &[Node<'a>], missing: &[Path], copy: Ending) -> String {
        let mut code = String::new();
        for (index, &statement) in statements.iter().enumerate() {
            let rest = &statements[index + 1..];
            let with_rest =
                |first: Option<Node<'a>>| [&first.map_or(vec![], statements_of), rest].concat();
            match statement.kind() {
                K::ReturnStatement => {
                    code += &self.returned(statement, missing, copy);
                    // Functions can be declared after it.
                    for &other in rest.iter().filter(|other| other.is(K::FunctionDeclaration)) {
                        code += "\n";
                        code += &self.code(other);
                    }
                    return code;
                }
                K::Block => {
                    let all = with_rest(Some(statement));
                    return format!("{code}{{ {} }}", self.statements(&all, missing, copy));
                }
                K::IfStatement if can_end(statement) && self.places.get() < MANY_PLACES => {
                    let first = with_rest(Some(statement.then_statement()));
                    let second = with_rest(statement.else_statement());
                    return code
                        + &self.branch(
                            statement.expression(),
                            missing,
                            copy,
                            &|missing| self.statements(&first, missing, copy),
                            &|missing| self.statements(&second, missing, copy),
                        );
                }
                _ => {
                    code += &self.code_with_endings(statement, missing, copy);
                    code += "\n";
                }
            }
            if statement.is(K::ThrowStatement) {
                return code;
            }
        }
        code + &self.end(missing, copy)
    }

    /// The new code of the function.
    pub fn body(&self) -> String {
        let body = self.guard.body;
        let copy = |ending: Ending| {
            self.places.set(0);
            if body.is(K::Block) {
                self.statements(&statements_of(body), &[], ending)
            } else {
                self.result(body, &[], ending)
            }
        };
        let value = self.guard.value();
        let given = |r#type: &str, ending: Ending| {
            format!(
                "if ({HAS_TYPE}<{type}>({value})) {{ const {VALUE} = {value}; const {OPEN} = {value}; {} }}",
                copy(ending)
            )
        };
        let start = format!("{{ let {RUNS}: 1 | 2 = 1; ");
        let promise = |r#type: &str| format!("{PROMISE}<{type}>({});", self.index);
        let Some(promised) = self.guard.promised else {
            let checked = given(FALSY, Ending::YesForFalsy);
            return format!("{start}{} {checked} }}", promise(FALSY));
        };
        let yes = format!(
            "const {VALUE}: unknown = {value}; const {OPEN} = {value} as __pure_open_object; {}",
            copy(Ending::Yes)
        );
        let no = if self.guard.kind == Kind::Is && !self.guard.is_filter {
            given(&self.possible(promised), Ending::No)
        } else {
            String::new()
        };
        let promise = promise(promised.code());
        format!("{start}{promise} if (__pure_condition) {{ {no} }} else {{ {yes} }} }}")
    }

    /// The type of the values for which the guard should return `true`. For a parameter
    /// with the type `T | undefined`, a caller gets a `T` that is never `undefined`.
    fn possible(&self, promised: Node<'a>) -> String {
        let code = promised.code();
        let name = self.guard.parameter.and_then(Node::name);
        let is_variable = self.types.at(promised).has_flags(type_flags::INSTANTIABLE);
        let Some(name) = name.filter(|_| is_variable) else {
            return code.to_owned();
        };
        let accepted = self.types.at(name).members();
        let accepts = |flag: u32| accepted.iter().any(|part| part.has_flags(flag));
        match (accepts(type_flags::NULL), accepts(type_flags::UNDEFINED)) {
            (true, true) => format!("({code}) & {{}}"),
            (true, false) => format!("({code}) & ({{}} | undefined)"),
            (false, true) => format!("({code}) & ({{}} | null)"),
            (false, false) => code.to_owned(),
        }
    }
}
