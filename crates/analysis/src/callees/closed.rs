//! Follows every value through the code that an import runs.
//!
//! What importing a library does only depends on the code that runs for that. If TypeScript does
//! not know what `box` is in `box.run()`, the call still runs a function that this code put
//! somewhere under the name `run`, or one that JavaScript or the platform has under that name.
//! So all of those count, and in the same way everything that a call passed counts for a parameter.
//!
//! Which code runs is not known before. So this starts with only the statements of the modules,
//! and is done again with what turned out to run too, until nothing is new. The first function
//! that would run without being looked at would have to be called by code that was looked at.
//!
//! An object that other code made, such as `globalThis.app`, can have any function. So code
//! that could get such an object is unknown, see [`Context::is_from_outside`]. For the functions
//! that a library exports, all of this would be wrong, because those can get any object.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use pure_typescript::{Node, Once, Symbol, SyntaxKind as K, modifier_flags, type_flags};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use super::outside::traps_of;
use super::writes::{Copy, ReplacingWrite};
use super::{FunctionTarget, Target, Value, is_global_getter, is_name_of_property};
use crate::builtins::Returns;
use crate::context::Context;
use crate::effects::Place;
use crate::ownership::{is_deferred, is_pattern_target, is_without_prototype};
use crate::syntax::{
    arguments_of, callee_of, find_ancestor, is_class_like, is_function_literal, is_indirect,
    is_property_or_element, is_string_literal_like, optional_expression, outermost, unwrap,
};

mod inside;
mod made;
mod texts;

/// Where a function runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RunBy<'a> {
    Call(Node<'a>),
    /// A function of JavaScript, such as `list.map`, calls it.
    BuiltIn,
    /// This function calls it, which got it as an argument.
    Passed(Node<'a>),
    /// Something that does not show what the function gets.
    Other,
}

/// What an import runs, as far as that is known.
#[derive(Clone, Debug, Default)]
pub struct Runs<'a> {
    functions: FxHashMap<Node<'a>, IndexSet<RunBy<'a>, FxBuildHasher>>,
    /// Functions that call something that they got, where it is not known what that can be.
    unclear: FxHashSet<Node<'a>>,
    /// Whether the import changes an object that only `made` tells to be its own.
    changes_made: bool,
}

impl<'a> Runs<'a> {
    /// Adds what others have, and tells whether there was anything new.
    fn add_all(&mut self, others: &Self) -> bool {
        let mut is_new = others.changes_made && !self.changes_made;
        self.changes_made |= others.changes_made;
        for &function in &others.unclear {
            is_new |= self.unclear.insert(function);
        }
        for (&function, runs) in &others.functions {
            let own = self.functions.entry(function).or_insert_with(|| {
                is_new = true;
                IndexSet::default()
            });
            for &run in runs {
                is_new |= own.insert(run);
            }
        }
        is_new
    }
}

/// Only for an analysis of nothing but an import.
#[derive(Debug, Default)]
pub struct ImportRuns<'a> {
    assumed: Runs<'a>,
    found: RefCell<Runs<'a>>,
    /// Whether a call runs nothing that is known.
    has_empty_call: Cell<bool>,
}

impl<'a> ImportRuns<'a> {
    pub fn assuming(assumed: Runs<'a>) -> Self {
        Self {
            assumed,
            ..Self::default()
        }
    }

    /// What was assumed, together with what turned out to run. `None` if there is nothing more.
    fn more(&self) -> Option<Runs<'a>> {
        let mut all = self.assumed.clone();
        all.add_all(&self.found.borrow()).then_some(all)
    }
}

#[derive(Default)]
pub struct ClosedMemory<'a> {
    is_searching: Cell<bool>,
    answers: RefCell<Answers<'a>>,
    /// The functions and properties of JavaScript and the platform, by their names.
    built_in: Once<FxHashMap<&'a str, Vec<Node<'a>>>>,
    /// What has a computed name in an object or class that is written in place.
    computed: Once<Vec<Node<'a>>>,
    proxies: Once<Vec<Node<'a>>>,
    takes_descriptions: Once<bool>,
    makes_iterators: Once<bool>,
    fills_names: Once<bool>,
    lists_properties: Once<bool>,
    shares_prototypes: Once<bool>,
    names_in_use: Once<FxHashSet<&'a str>>,
    stored: Once<Vec<Node<'a>>>,
    reads_data: Once<bool>,
    changes_prototypes: Once<bool>,
    uses_global_object: Once<bool>,
    storing: Once<Option<Vec<made::Storing<'a>>>>,
    /// Which objects things can be.
    objects: RefCell<made::Answers<'a>>,
    /// How many of these questions about keys wait for another one.
    texts_asked: Cell<u32>,
    /// What each key can be.
    texts: RefCell<FxHashMap<Node<'a>, Option<Rc<texts::Texts<'a>>>>>,
}

/// If a call can run more functions than this, some of them do something that is not known anyway.
const MOST_FUNCTIONS: usize = 50;

/// How many names to follow to where an object was created.
const MOST_STEPS: u32 = 5;

/// Marks that a search is going on, until it ends or fails.
struct Searching<'s>(&'s Cell<bool>);

impl<'s> Searching<'s> {
    fn new(is_searching: &'s Cell<bool>) -> Self {
        is_searching.set(true);
        Self(is_searching)
    }
}

impl Drop for Searching<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl ClosedMemory<'_> {
    pub(super) fn is_searching(&self) -> bool {
        self.is_searching.get()
    }
}

/// Whether a name tells what is called. The others are about the function itself, or give any object.
fn is_followed(name: &str) -> bool {
    !matches!(
        name,
        "__proto__"
            | "__defineGetter__"
            | "__defineSetter__"
            | "__lookupGetter__"
            | "__lookupSetter__"
            | "apply"
            | "arguments"
            | "bind"
            | "call"
            | "callee"
            | "caller"
            | "constructor"
            | "prototype"
            | "super_"
    ) && name.starts_with(|first: char| first.is_alphabetic() || matches!(first, '_' | '$' | '#'))
}

/// Something that is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key<'a> {
    Value(Node<'a>),
    /// What the calls that run pass for it, and what is assigned to it.
    Parameter(Node<'a>),
    /// What an object can have under a name.
    Named(&'a str),
    /// The same for an object that no variable of JavaScript itself can be in.
    Placed(&'a str),
    /// What a list, a map or something like that can hold.
    Stored,
    /// Everything that this code gives to something as a property.
    AnyProperty,
    /// What the import can put under a name in an object that has a built-in function there.
    Replacing(&'a str),
    /// What the object can have that this variable always has.
    Inside(Node<'a>),
}

/// What a value is, without what the other questions tell.
#[derive(Default)]
struct Part<'a> {
    functions: Vec<Known<'a>>,
    /// It can be all that these can be.
    others: Vec<Key<'a>>,
    /// It can be what these give, when they are called there.
    results: Vec<(Key<'a>, Option<Node<'a>>)>,
}

/// A function that something can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Known<'a> {
    declaration: Node<'a>,
    is_bound: bool,
}

struct Answer<'a> {
    key: Key<'a>,
    functions: IndexSet<Known<'a>, FxBuildHasher>,
    /// Whether it can be something that is not known.
    is_unclear: bool,
    /// The answers that this is a part of.
    used_by: Vec<usize>,
    /// The answers that have what this gives when it is called.
    called_by: Vec<(usize, Option<Node<'a>>)>,
}

/// Follows values from everything that can put something there. Each answer only grows, until nothing is new.
#[derive(Default)]
struct Answers<'a> {
    all: IndexMap<Key<'a>, Answer<'a>, FxBuildHasher>,
}

enum News<'a> {
    Asked(usize),
    Function(usize, Known<'a>),
    Unclear(usize),
}

impl<'a> Answers<'a> {
    fn ask(&mut self, key: Key<'a>, news: &mut Vec<News<'a>>) -> usize {
        if let Some(index) = self.all.get_index_of(&key) {
            return index;
        }
        let answer = Answer {
            key,
            functions: IndexSet::default(),
            is_unclear: false,
            used_by: vec![],
            called_by: vec![],
        };
        let (index, _) = self.all.insert_full(key, answer);
        news.push(News::Asked(index));
        index
    }

    fn answer(&mut self, context: Context<'a>, key: Key<'a>) -> &Answer<'a> {
        let mut news = vec![];
        let asked = self.ask(key, &mut news);
        while let Some(new) = news.pop() {
            match new {
                News::Asked(index) => {
                    let key = self.all[index].key;
                    let part = Search::part_of(context, key);
                    self.add(context, index, part, &mut news);
                }
                News::Unclear(index) => {
                    let answer = &mut self.all[index];
                    if std::mem::replace(&mut answer.is_unclear, true) {
                        continue;
                    }
                    let called_by = answer.called_by.iter().map(|&(user, _)| user);
                    news.extend(
                        answer
                            .used_by
                            .iter()
                            .copied()
                            .chain(called_by)
                            .map(News::Unclear),
                    );
                }
                News::Function(index, function) => {
                    let answer = &mut self.all[index];
                    if answer.is_unclear || !answer.functions.insert(function) {
                        continue;
                    }
                    let users = answer.used_by.iter();
                    news.extend(users.map(|&user| News::Function(user, function)));
                    for (user, call) in answer.called_by.clone() {
                        let part = Search::result_part(context, function, call);
                        self.add(context, user, part, &mut news);
                    }
                }
            }
        }
        &self.all[asked]
    }

    fn add(
        &mut self,
        context: Context<'a>,
        index: usize,
        part: Option<Part<'a>>,
        news: &mut Vec<News<'a>>,
    ) {
        let Some(part) = part else {
            return news.push(News::Unclear(index));
        };
        let functions = part.functions.into_iter();
        news.extend(functions.map(|function| News::Function(index, function)));
        for other in part.others {
            let other = self.ask(other, news);
            let answer = &mut self.all[other];
            answer.used_by.push(index);
            if answer.is_unclear {
                news.push(News::Unclear(index));
            }
            let known = answer.functions.iter();
            news.extend(known.map(|&function| News::Function(index, function)));
        }
        for (callee, call) in part.results {
            let callee = self.ask(callee, news);
            let answer = &mut self.all[callee];
            answer.called_by.push((index, call));
            if answer.is_unclear {
                news.push(News::Unclear(index));
            }
            for function in answer.functions.clone() {
                let part = Search::result_part(context, function, call);
                self.add(context, index, part, news);
            }
        }
    }
}

/// Finds one part of an answer.
struct Search<'a> {
    context: Context<'a>,
    part: Part<'a>,
}

/// Whether a function of JavaScript calls its first argument for everything in a list, with the
/// second one as `this`.
pub fn takes_this_for_callback(name: &str) -> bool {
    let method = name.rsplit_once('.').map(|(_, method)| method);
    matches!(
        method,
        Some(
            "every"
                | "filter"
                | "find"
                | "findIndex"
                | "findLast"
                | "findLastIndex"
                | "flatMap"
                | "forEach"
                | "map"
                | "some"
        )
    )
}

impl<'a> Context<'a> {
    pub(super) fn is_searching(self) -> bool {
        self.data().callees.closed.is_searching()
    }

    /// Whether this analysis is about nothing but what an import does.
    pub fn is_closed(self) -> bool {
        self.shared.import_runs.is_some()
    }

    /// Whether a call runs nothing that is known. That only counts once it is known what runs.
    pub fn has_empty_call(self) -> bool {
        let runs = self.shared.import_runs.as_ref();
        runs.is_some_and(|runs| runs.has_empty_call.get())
    }

    /// What the import runs, if that is more than was assumed.
    pub fn runs_to_add(self) -> Option<Runs<'a>> {
        self.shared.import_runs.as_ref()?.more()
    }

    /// Every function that something can be while an import runs. `None` if that is not clear.
    pub fn followed(self, node: Node<'a>) -> Option<Value<'a>> {
        let functions = self.answered(Key::Value(unwrap(node)))?;
        if functions.is_empty() && is_callee(node) && self.runs_in_import(node) {
            self.shared.import_runs.as_ref()?.has_empty_call.set(true);
        }
        // Calling a class only throws.
        let is_class = |function: &Known<'a>| is_class_like(function.declaration);
        if is_called(node) || !functions.iter().any(is_class) {
            let functions = functions.into_iter().filter(|known| !is_class(known));
            return self.value_of(functions);
        }
        None
    }

    /// Whether something can be a function while an import runs, although it looks like a text or number.
    pub(super) fn follows_function(self, node: Node<'a>) -> bool {
        self.is_closed()
            && !self.is_searching()
            && self.is_primitive(node)
            && self
                .followed(node)
                .is_none_or(|value| !value.targets.is_empty())
    }

    /// The functions that calls pass for a parameter.
    pub fn passed_in_import(self, parameter: Node<'a>) -> Option<Value<'a>> {
        let functions = self.answered(Key::Parameter(parameter))?;
        let mut declarations = functions.iter().map(|known| known.declaration);
        if declarations.any(is_class_like) {
            return None;
        }
        self.value_of(functions.into_iter())
    }

    fn answered(self, key: Key<'a>) -> Option<Vec<Known<'a>>> {
        let closed = &self.data().callees.closed;
        if closed.is_searching() {
            return None;
        }
        let _searching = Searching::new(&closed.is_searching);
        // What was not finished would look like an answer, so nothing is left if this fails.
        let mut answers = closed.answers.take();
        let answer = answers.answer(self, key);
        let functions =
            (!answer.is_unclear).then(|| answer.functions.iter().copied().collect::<Vec<_>>());
        closed.answers.replace(answers);
        functions
    }

    fn value_of(self, functions: impl Iterator<Item = Known<'a>>) -> Option<Value<'a>> {
        let functions: Vec<_> = functions.collect();
        // What these change can belong to another file, which the call does not show.
        if functions
            .iter()
            .any(|known| known.is_bound || keeps_this(known.declaration))
        {
            return None;
        }
        // Many types have the same method, such as `slice` of every kind of typed array.
        let mut entries = FxHashSet::default();
        let is_new = |known: &Known<'a>| {
            known.declaration.body().is_some()
                || self
                    .builtin_of(known.declaration)
                    .is_none_or(|builtin| entries.insert(builtin.name.clone()))
        };
        let functions = functions.into_iter().filter(is_new).map(|known| {
            Target::Function(FunctionTarget {
                declaration: known.declaration,
                is_created: false,
                is_bound: known.is_bound,
                env: None,
            })
        });
        let functions: Vec<_> = functions.collect();
        (functions.len() <= MOST_FUNCTIONS).then(|| Value::from(functions))
    }

    /// Notes that a function runs.
    pub fn note_run(self, function: Node<'a>, run: RunBy<'a>) {
        if let Some(runs) = &self.shared.import_runs
            && function.body().is_some()
        {
            let mut found = runs.found.borrow_mut();
            found.functions.entry(function).or_default().insert(run);
        }
    }

    /// Notes that a function calls something that it got, without knowing what.
    pub fn note_unclear(self, function: Node<'a>) {
        if let Some(runs) = &self.shared.import_runs {
            runs.found.borrow_mut().unclear.insert(function);
        }
    }

    /// Notes that the import changes an object that has another name where it was created.
    pub(super) fn note_change_of_made(self) {
        if let Some(runs) = &self.shared.import_runs {
            runs.found.borrow_mut().changes_made = true;
        }
    }

    /// Whether a function that is found by its type can be replaced through another name of its
    /// object. That is no effect if the import made the object, so only here it has to be asked.
    pub(super) fn may_be_replaced_in_made(self, node: Node<'a>, value: &Value<'a>) -> bool {
        let runs = self.shared.import_runs.as_ref();
        if !runs.is_some_and(|runs| runs.assumed.changes_made) {
            return false;
        }
        let is_access = is_property_or_element(node);
        let used = is_access.then(|| self.accessed_name(node));
        let own_name = |target: &Target<'a>| {
            let function = target.declaration()?;
            let whole = outermost(function);
            let holder = if function.name().is_some_and(is_name_of_property) {
                function
            } else {
                whole.outer()
            };
            match holder.kind() {
                K::BinaryExpression if is_property_or_element(unwrap(holder.left())) => {
                    Some(self.accessed_name(unwrap(holder.left())))
                }
                K::PropertyAssignment | K::MethodDeclaration | K::PropertyDeclaration => {
                    Some(self.name_written(holder.name()?))
                }
                _ => None,
            }
        };
        let mut names = used
            .into_iter()
            .chain(value.targets.iter().filter_map(own_name));
        names.any(|name| name.is_none_or(|name| self.has_other_named(name)))
    }

    /// `Object.keys`
    fn is_part_of_global(self, node: Node<'a>) -> bool {
        let node = unwrap(node);
        let object = is_property_or_element(node).then(|| unwrap(node.expression()));
        object.is_some_and(|object| {
            object.is(K::Identifier)
                && self.symbol_of(object).is_some_and(|symbol| {
                    let mut declarations = symbol.declarations().iter();
                    declarations.all(|declaration| self.is_standard_library(*declaration))
                })
        })
    }

    /// Whether the code has a function of its own that an object can have under this name.
    fn has_other_named(self, name: &str) -> bool {
        let writes = self.unclear_writes();
        let may_get = |write: &ReplacingWrite<'a>| {
            write.value.is_none_or(|value| self.may_be_function(value))
                && write
                    .target
                    .is_none_or(|target| self.may_become_key(target.argument_expression(), name))
        };
        writes.methods.contains_key(name)
            || self.may_be_replaced(name)
            || writes.unnamed.iter().any(may_get)
    }

    /// Notes that a function runs, if that is known to be all that calls it for now.
    pub fn note_visited(self, function: Node<'a>) {
        if let Some(runs) = &self.shared.import_runs
            && function.body().is_some()
        {
            runs.found
                .borrow_mut()
                .functions
                .entry(function)
                .or_default();
        }
    }

    /// Notes that a function was looked at. If nothing told what calls it, that is not known.
    pub fn note_visit(self, function: Node<'a>) {
        let is_noted =
            |runs: &ImportRuns<'a>| runs.found.borrow().functions.contains_key(&function);
        if !self.shared.import_runs.as_ref().is_none_or(is_noted) {
            self.note_run(function, RunBy::Other);
        }
    }

    fn is_assumed_to_run(self, function: Node<'a>) -> bool {
        let runs = self.shared.import_runs.as_ref();
        runs.is_none_or(|runs| runs.assumed.functions.contains_key(&function))
    }

    /// Whether code can run during the import, as far as that is known.
    fn runs_in_import(self, node: Node<'a>) -> bool {
        let mut inner = node;
        for outer in node.ancestors().skip(1) {
            // Its computed name is a part of the code around it.
            if outer.kind().is_function_like() && outer.name() != Some(inner) {
                return self.is_assumed_to_run(outer);
            }
            inner = outer;
        }
        true
    }

    /// Everything in the code that can run during the import.
    pub(super) fn running_code(self) -> impl Iterator<Item = Node<'a>> {
        let nodes = self.program.code_files().iter().flat_map(move |file| {
            file.root().walk(move |node| {
                !node.kind().is_function_like()
                    || self.is_assumed_to_run(node)
                    || node
                        .name()
                        .is_some_and(|name| name.is(K::ComputedPropertyName))
            })
        });
        nodes.filter(|node| !node.kind().is_type_node())
    }

    /// Whether the import does something with the object that has all global variables.
    fn uses_global_object(self) -> bool {
        *self.data().callees.closed.uses_global_object.get(|| {
            self.running_code().any(|node| {
                (self.is_global_object(node) && !is_name_of_property(node))
                    || (node.is(K::ThisKeyword) && self.is_from_outside(node))
            })
        })
    }

    /// What creates a `Proxy`.
    fn proxies(self) -> &'a [Node<'a>] {
        self.data().callees.closed.proxies.get(|| {
            let is_proxy = |node: &Node<'a>| {
                node.is(K::NewExpression)
                    && unwrap(node.expression()).is(K::Identifier)
                    && unwrap(node.expression()).text() == "Proxy"
            };
            self.running_code().filter(is_proxy).collect()
        })
    }

    /// Whether the import can get an iterator, of which every method changes it.
    pub(super) fn makes_iterators(self) -> bool {
        *self.data().callees.closed.makes_iterators.get(|| {
            self.running_code().any(|node| {
                if node.kind().is_function_like() {
                    return node.asterisk_token().is_some() && self.is_assumed_to_run(node);
                }
                let is_name = node.is(K::Identifier) || is_string_literal_like(node);
                if !is_name || !gives_iterator(node.text()) || self.is_own_variable(node) {
                    return false;
                }
                // `Object.keys(box)` gives a list.
                let access = node.outer();
                !(access.is(K::PropertyAccessExpression) && self.is_of_object(access))
            })
        })
    }

    /// Whether a name is only that of a variable that the import has itself.
    fn is_own_variable(self, name: Node<'a>) -> bool {
        name.is(K::Identifier)
            && !is_name_of_property(name)
            && !matches!(
                name.outer().kind(),
                K::BindingElement
                    | K::ShorthandPropertyAssignment
                    | K::ImportSpecifier
                    | K::ExportSpecifier
            )
            && self
                .symbol_of(name)
                .and_then(|symbol| symbol.value_declaration())
                .is_some_and(|declaration| {
                    !declaration.file.is_declaration_file()
                        && matches!(
                            declaration.kind(),
                            K::Parameter | K::VariableDeclaration | K::FunctionDeclaration
                        )
                })
    }

    /// Whether the import can get the description of a property with a getter.
    fn takes_descriptions(self) -> bool {
        *self.data().callees.closed.takes_descriptions.get(|| {
            self.running_code().any(|node| {
                let is_text = node.is(K::Identifier) || is_string_literal_like(node);
                is_text && node.text().starts_with("getOwnPropertyDescriptor")
            })
        })
    }

    fn built_in_names(self) -> &'a FxHashMap<&'a str, Vec<Node<'a>>> {
        self.data().callees.closed.built_in.get(|| {
            let mut found: FxHashMap<&'a str, Vec<Node<'a>>> = FxHashMap::default();
            let files = self.program.all_file_names().iter();
            let files = files
                .filter_map(|name| self.program.file(name))
                .filter(|file| file.is_declaration_file());
            for node in files.flat_map(|file| file.root().walk(|_| true)) {
                let is_member = matches!(
                    node.kind(),
                    K::MethodSignature
                        | K::MethodDeclaration
                        | K::PropertySignature
                        | K::PropertyDeclaration
                        | K::GetAccessor
                        | K::FunctionDeclaration
                        | K::VariableDeclaration
                );
                if is_member
                    && let Some(own) = node.name()
                    && !own.is(K::ComputedPropertyName)
                {
                    found.entry(own.text()).or_default().push(node);
                }
            }
            found
        })
    }

    fn computed_members(self) -> &'a [Node<'a>] {
        self.data().callees.closed.computed.get(|| {
            let files = self.program.code_files().iter();
            let nodes = files.flat_map(|file| file.root().walk(|_| true));
            let is_computed = |node: &Node<'a>| {
                let is_member = node.kind().is_class_element()
                    || matches!(
                        node.kind(),
                        K::PropertyAssignment
                            | K::MethodDeclaration
                            | K::GetAccessor
                            | K::SetAccessor
                    );
                is_member
                    && node.name().is_some_and(|name| {
                        name.is(K::ComputedPropertyName)
                            && self.constant_name(name.expression()).is_none()
                    })
            };
            nodes.filter(is_computed).collect()
        })
    }
}

impl<'a> Search<'a> {
    fn part_of(context: Context<'a>, key: Key<'a>) -> Option<Part<'a>> {
        let mut search = Self::new(context);
        let found = match key {
            Key::Value(node) => search.add_value_of(node),
            Key::Parameter(parameter) => search.add_parameter(parameter),
            Key::Named(name) => search.add_named(name, Some(true)),
            Key::Placed(name) => search.add_named(name, Some(false)),
            Key::Replacing(name) => search.add_named(name, None),
            Key::Stored => search.add_all_stored(),
            Key::AnyProperty => search.add_all_properties(),
            Key::Inside(variable) => search.add_all_inside(variable),
        };
        found.map(|()| search.part)
    }

    /// What a function gives when it is called there.
    fn result_part(
        context: Context<'a>,
        function: Known<'a>,
        call: Option<Node<'a>>,
    ) -> Option<Part<'a>> {
        let mut search = Self::new(context);
        let Known {
            declaration,
            is_bound,
        } = function;
        let found = if is_bound {
            None
        } else if is_class_like(declaration) {
            Some(())
        } else if declaration.body().is_some() {
            search.add_returned(declaration)
        } else {
            search.add_result_of_built_in(call, declaration)
        };
        found.map(|()| search.part)
    }

    fn new(context: Context<'a>) -> Self {
        Self {
            context,
            part: Part::default(),
        }
    }

    fn add_function(&mut self, declaration: Node<'a>) {
        self.part.functions.push(Known {
            declaration,
            is_bound: false,
        });
    }

    fn add_other(&mut self, key: Key<'a>) -> Option<()> {
        self.part.others.push(key);
        Some(())
    }

    fn add_value(&mut self, expression: Node<'a>) -> Option<()> {
        self.add_other(Key::Value(unwrap(expression)))
    }

    fn add_name(&mut self, name: &'a str) -> Option<()> {
        self.add_other(Key::Named(name))
    }

    /// Adds everything that a list, a map or something like that can hold.
    fn add_stored(&mut self) -> Option<()> {
        self.add_other(Key::Stored)
    }

    fn add_any_property(&mut self) -> Option<()> {
        self.add_other(Key::AnyProperty)
    }

    /// Adds everything that an object can have under a name.
    /// What the import can have put in the place of a function of JavaScript itself.
    fn add_replacing(&mut self, node: Node<'a>) -> Option<()> {
        if !is_property_or_element(node) {
            return None;
        }
        let name = self.context.accessed_name(node);
        self.add_other(Key::Replacing(name.filter(|name| is_followed(name))?))
    }

    fn add_named(&mut self, name: &'a str, has_globals: Option<bool>) -> Option<()> {
        let context = self.context;
        if context.gets_open_type() {
            return None;
        }
        // `Object.fromEntries` and a function for `JSON.parse` can put anything under any name.
        if context.fills_names() {
            self.add_stored()?;
        }
        for &creation in context.proxies() {
            for trap in traps_of(creation)? {
                if named_get(trap) {
                    self.add_returned(trap)?;
                }
            }
        }
        for &declaration in context.built_in_names().get(name).into_iter().flatten() {
            let is_global =
                declaration.is(K::VariableDeclaration) && context.is_standard_library(declaration);
            if has_globals.is_some_and(|has_globals| has_globals || !is_global) {
                self.add_built_in(declaration)?;
            }
        }
        let writes = context.unclear_writes();
        for write in writes.by_name.get(name).into_iter().flatten() {
            // The others are described, see below.
            if let Some(target) = write.target {
                self.add_write(target, write.value)?;
            }
        }
        for &member in writes.methods.get(name).into_iter().flatten() {
            self.add_member(member)?;
        }
        // Something that takes a whole module can call what that exports.
        for &own in writes.names.get(name).into_iter().flatten() {
            if is_exported(own) {
                self.add_value(own)?;
            }
        }
        if name == "default" {
            self.add_defaults()?;
        }
        let may_be_it = |key: Node<'a>| context.may_become_key(key, name);
        for write in &writes.unnamed {
            let target = write.target?;
            if may_be_it(target.argument_expression()) {
                match context.renamed_by(write) {
                    Some(values) => {
                        for value in values {
                            self.add_write(target, Some(value))?;
                        }
                    }
                    None => self.add_write(target, write.value)?,
                }
            }
        }
        for &member in context.computed_members() {
            if may_be_it(member.name()?.expression()) {
                self.add_member(member)?;
            }
        }
        for copy in &writes.copies {
            self.add_copied(copy, Some(name))?;
        }
        // Otherwise, this code expects something that is not known here, such as a function that is newer than the types.
        let is_known = context.built_in_names().contains_key(name)
            || writes.by_name.contains_key(name)
            || writes.methods.contains_key(name)
            || writes.names.contains_key(name)
            || writes.unnamed.iter().any(|write| {
                write
                    .target
                    .is_some_and(|target| may_be_it(target.argument_expression()))
            })
            || context
                .computed_members()
                .iter()
                .any(|member| member.name().is_some_and(|own| may_be_it(own.expression())))
            || !context.proxies().is_empty();
        is_known.then_some(())
    }

    fn add_all_stored(&mut self) -> Option<()> {
        let context = self.context;
        let stored = context.stored_values();
        for &value in stored {
            self.add_value(value)?;
        }
        for function in context.functions_with_lists() {
            for run in context.runs_of(function) {
                let RunBy::Call(call) = run else {
                    return None;
                };
                for argument in arguments_of(call) {
                    // What a list has is there anyway.
                    if !argument.is(K::SpreadElement) {
                        self.add_value(argument)?;
                    }
                }
            }
            // Outside of strict code, `arguments[0]` is what the parameter is now.
            for parameter in function.parameters().iter() {
                self.add_assigned(parameter)?;
            }
        }
        for write in &context.unclear_writes().unnamed {
            let target = write.target?;
            let key = context.texts_of(target.argument_expression());
            if key.is_some_and(|texts| !texts.has_numbers()) {
                continue;
            }
            match context.renamed_by(write) {
                Some(values) => {
                    for value in values {
                        self.add_write(target, Some(value))?;
                    }
                }
                None => self.add_write(target, write.value)?,
            }
        }
        // `list[0]` is also what `{ 0: run }` has.
        let is_number = |name: &str| name.starts_with(|first: char| first.is_ascii_digit());
        let writes = context.unclear_writes();
        for write in writes.by_name.all_named(is_number) {
            if let Some(target) = write.target {
                self.add_write(target, write.value)?;
            }
        }
        for &member in writes.methods.all_named(is_number) {
            self.add_member(member)?;
        }
        for &member in context.computed_members() {
            self.add_member(member)?;
        }
        for copy in &writes.copies {
            let names = copy.names.as_ref();
            if names.is_none_or(|names| names.iter().any(|name| is_number(name))) {
                self.add_copied(copy, None)?;
            }
        }
        // An iterator of its own gives `{ value }`, and `Object.values` gives all properties.
        if context.takes("next") {
            self.add_name("value")?;
        }
        if context.lists_properties() {
            self.add_any_property()?;
        }
        Some(())
    }

    fn add_all_properties(&mut self) -> Option<()> {
        let context = self.context;
        self.add_stored()?;
        let writes = context.unclear_writes();
        for write in &writes.unnamed {
            self.add_write(write.target?, write.value)?;
        }
        for write in writes.by_name.all() {
            if let Some(target) = write.target {
                self.add_write(target, write.value)?;
            }
        }
        for &member in writes.methods.all() {
            self.add_member(member)?;
        }
        for &member in context.computed_members() {
            self.add_member(member)?;
        }
        for &own in writes.names.all() {
            if is_exported(own) {
                self.add_value(own)?;
            }
        }
        self.add_defaults()?;
        for copy in &writes.copies {
            self.add_copied(copy, None)?;
        }
        Some(())
    }

    /// What modules have after `export default`.
    fn add_defaults(&mut self) -> Option<()> {
        for file in self.context.program.code_files() {
            for statement in file.root().statements().iter() {
                if statement.is(K::ExportAssignment) {
                    self.add_value(statement.expression())?;
                } else if statement.is(K::FunctionDeclaration)
                    && statement.combined_modifier_flags() & modifier_flags::DEFAULT != 0
                {
                    self.add_function(statement);
                }
            }
        }
        Some(())
    }

    fn add_write(&mut self, target: Node<'a>, value: Option<Node<'a>>) -> Option<()> {
        if !self.context.runs_in_import(target) {
            return Some(());
        }
        match value {
            Some(value) => self.add_value(value),
            None => self.add_other_write(target),
        }
    }

    /// `box.size += 1`, `box.run ||= run`, or something with a pattern.
    fn add_other_write(&mut self, target: Node<'a>) -> Option<()> {
        let parent = outermost(target).outer();
        match parent.kind() {
            K::PrefixUnaryExpression | K::PostfixUnaryExpression => Some(()),
            K::BinaryExpression if unwrap(parent.left()) == target => match parent.operator() {
                K::EqualsToken => None,
                K::BarBarEqualsToken
                | K::AmpersandAmpersandEqualsToken
                | K::QuestionQuestionEqualsToken => self.add_value(parent.right()),
                _ => Some(()),
            },
            _ => None,
        }
    }

    /// What `Object.assign` and the like put in an object.
    fn add_copied(&mut self, copy: &Copy<'a>, name: Option<&str>) -> Option<()> {
        let context = self.context;
        // Then everything keeps its name.
        if copy.names.is_none() && copy.sources.is_some() {
            return Some(());
        }
        let is_other = |names: &Vec<&str>| name.is_some_and(|name| !names.contains(&name));
        if copy.names.as_ref().is_some_and(is_other) {
            return Some(());
        }
        let place = copy.place?;
        if !context.runs_in_import(place) || context.keeps_names(place) {
            return Some(());
        }
        let arguments = arguments_of(place);
        let is_plain = place.is(K::CallExpression)
            && !is_indirect(place)
            && !arguments.iter().any(|each| each.is(K::SpreadElement));
        if !is_plain {
            // `util.inherits` gives an object the methods of another one, which have the same names there.
            let is_inherits = (place.is(K::Identifier) && place.text() == "inherits")
                || (is_property_or_element(place)
                    && context.accessed_name(place) == Some("inherits"));
            return is_inherits.then_some(());
        }
        match arguments[..] {
            [_, _] => {
                let described = unwrap(arguments[1]);
                if context.keeps_descriptions(described) {
                    return Some(());
                }
                if !described.is(K::ObjectLiteralExpression) {
                    return self.add_any_description();
                }
                for property in described.properties().iter() {
                    let own = property.name().and_then(|own| context.name_written(own));
                    if own.is_some_and(|own| name.is_some_and(|name| own != name)) {
                        continue;
                    }
                    if property.is(K::SpreadAssignment) {
                        self.add_any_description()?;
                        continue;
                    }
                    if !property.is(K::PropertyAssignment) {
                        return None;
                    }
                    self.add_described(property.initializer()?)?;
                }
                Some(())
            }
            [_, key, given] => {
                if name.is_some_and(|name| !context.may_become_key(key, name)) {
                    return Some(());
                }
                let method = unwrap(callee_of(place));
                let is_set =
                    is_property_or_element(method) && context.accessed_name(method) == Some("set");
                if is_set {
                    self.add_value(given)
                } else {
                    self.add_described(given)
                }
            }
            _ => None,
        }
    }

    /// What a property is of which the description comes from somewhere else.
    fn add_any_description(&mut self) -> Option<()> {
        self.add_name("value")?;
        self.part.results.push((Key::Named("get"), None));
        Some(())
    }

    /// What a property is that is described by `{ value: run }` or `{ get: () => run }`.
    fn add_described(&mut self, description: Node<'a>) -> Option<()> {
        let node = unwrap(description);
        if self.context.keeps_descriptions(node) {
            return Some(());
        }
        if let Some(always) = self.initial_value_of(node) {
            // Something can be put in it later.
            self.add_any_description()?;
            return self.add_described(always);
        }
        if !node.is(K::ObjectLiteralExpression) {
            return None;
        }
        for property in node.properties().iter() {
            let name = property
                .name()
                .and_then(|name| self.context.name_written(name))?;
            match (name, property.kind()) {
                ("value", K::PropertyAssignment) => self.add_value(property.initializer()?)?,
                ("value", K::ShorthandPropertyAssignment) => self.add_value(property.name()?)?,
                ("value", K::MethodDeclaration) => self.add_function(property),
                ("get", K::PropertyAssignment) => self.add_result_of(property.initializer()?)?,
                ("get", K::MethodDeclaration) => self.add_returned(property)?,
                ("get", K::ShorthandPropertyAssignment) => self.add_result_of(property.name()?)?,
                ("value" | "get", _) => return None,
                _ => {}
            }
        }
        Some(())
    }

    fn initial_value_of(&self, node: Node<'a>) -> Option<Node<'a>> {
        if !node.is(K::Identifier) {
            return None;
        }
        let variable = self.context.symbol_of(node)?.value_declaration()?;
        let is_fixed = variable.is(K::VariableDeclaration)
            && variable.name()?.is(K::Identifier)
            && self.context.keeps_initial_value(variable);
        variable.initializer().filter(|_| is_fixed)
    }

    fn add_member(&mut self, member: Node<'a>) -> Option<()> {
        if !self.context.runs_in_import(member) {
            return Some(());
        }
        match member.kind() {
            K::MethodDeclaration => {
                if member.body().is_some() {
                    self.add_function(member);
                }
                Some(())
            }
            K::PropertyAssignment | K::PropertyDeclaration => member
                .initializer()
                .map_or(Some(()), |value| self.add_value(value)),
            K::ShorthandPropertyAssignment => self.add_value(member.name()?),
            K::GetAccessor => self.add_returned(member),
            K::SetAccessor => Some(()),
            _ => None,
        }
    }

    fn add_built_in(&mut self, declaration: Node<'a>) -> Option<()> {
        if !self.context.is_in_reach(declaration) {
            return Some(());
        }
        // `description.get()` calls a getter, if the description was taken from an object.
        let around = declaration.outer().name().map(Node::text);
        let is_never_given = match around {
            Some("PropertyDescriptor" | "TypedPropertyDescriptor") => {
                !self.context.takes_descriptions()
            }
            Some("PromiseWithResolvers") => !self.context.takes("withResolvers"),
            _ => false,
        };
        if is_never_given {
            return Some(());
        }
        if matches!(
            declaration.kind(),
            K::MethodSignature | K::MethodDeclaration | K::FunctionDeclaration
        ) {
            self.add_function(declaration);
            return Some(());
        }
        // `onclick` can be any function that the page set.
        let r#type = self.context.type_at(declaration);
        (!r#type.is_any() && !self.context.is_function_type(r#type)).then_some(())
    }

    /// Adds the functions that an expression can be. `None` if that is not clear.
    fn add_value_of(&mut self, node: Node<'a>) -> Option<()> {
        let context = self.context;
        if context.gives_no_function(node) {
            return Some(());
        }
        if is_function_literal(node) || node.is(K::ClassExpression) {
            self.add_function(node);
            return Some(());
        }
        if node.is(K::BinaryExpression) && node.operator() == K::EqualsToken {
            return self.add_value(node.right());
        }
        if let Some(branches) = context.branches_of(node) {
            return branches
                .into_iter()
                .try_for_each(|branch| self.add_value(branch));
        }
        // `Object.create(box).run()` changes `box` after `this.run = this.run.bind(this)`.
        let callee = node
            .is(K::CallExpression)
            .then(|| unwrap(node.expression()));
        if callee.is_some_and(|callee| {
            is_property_or_element(callee) && context.accessed_name(callee) == Some("bind")
        }) {
            return None;
        }
        let value = context.evaluate_open(node, None);
        let functions = value.targets.iter().map(Target::function);
        let functions = functions
            .collect::<Option<Vec<_>>>()
            .filter(|functions| !functions.is_empty());
        if let Some(functions) = functions {
            let may_be_replaced = context.may_be_replaced_in_made(node, &value);
            let is_built_in = functions
                .iter()
                .all(|function| context.is_standard_library(function.declaration));
            if !may_be_replaced || is_built_in {
                self.part
                    .functions
                    .extend(functions.into_iter().map(|function| Known {
                        declaration: function.declaration,
                        is_bound: function.is_bound,
                    }));
                // The import can only have replaced it in an object of its own, not in `Object`.
                return if may_be_replaced && !context.is_part_of_global(node) {
                    self.add_replacing(node)
                } else {
                    Some(())
                };
            }
        }
        match node.kind() {
            K::ElementAccessExpression
                if context.constant_name(node.argument_expression()).is_none() =>
            {
                if context.is_sure_index(node.argument_expression()) {
                    return self.add_stored();
                }
                // Then only what the import puts there later is missing, see above.
                let inherits_none = value.targets.is_empty() && value.captured.is_empty();
                if !inherits_none && !context.has_own_key(node) {
                    // What nothing in the import puts there, such as a function that all objects
                    // inherit, is never known.
                    self.part.functions.push(Known {
                        declaration: node,
                        is_bound: true,
                    });
                }
                if let Some(functions) = context.functions_in_fixed_list(node.expression()) {
                    for function in functions {
                        if context.runs_in_import(function) {
                            self.add_function(function);
                        }
                    }
                    return Some(());
                }
                match context.holder_of(node.expression(), node.argument_expression()) {
                    Some(variable) => self.add_other(Key::Inside(variable)),
                    None => self.add_any_property(),
                }
            }
            K::ElementAccessExpression
                if context
                    .constant_name(node.argument_expression())
                    .is_some_and(|name| name.starts_with(|first: char| first.is_ascii_digit())) =>
            {
                self.add_stored()
            }
            K::CallExpression | K::Identifier
                if let Some(module) = context.required_module(node) =>
            {
                self.add_exported_by(module)
            }
            // What is in the list.
            K::SpreadElement => self.add_stored(),
            K::AwaitExpression => {
                self.add_stored()?;
                self.add_value(node.expression())
            }
            // `Error.prototype`
            K::PropertyAccessExpression if context.is_standard_prototype(node) => Some(()),
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                let name = context
                    .accessed_name(node)
                    .filter(|name| is_followed(name))?;
                // `global.Function` and copies of that are the only way to them.
                if context.is_plain_object(node.expression()) && !context.uses_global_object() {
                    return self.add_other(Key::Placed(name));
                }
                self.add_name(name)
            }
            K::CallExpression | K::TaggedTemplateExpression => self.add_result(node),
            K::NewExpression => self.add_created(node),
            K::Identifier => self.add_variable(node),
            _ => None,
        }
    }

    fn add_variable(&mut self, node: Node<'a>) -> Option<()> {
        let context = self.context;
        let declaration = context.symbol_of(node)?.value_declaration()?;
        // Then it always is a text, a number or something like that.
        if context.texts_of(node).is_some() {
            return Some(());
        }
        match declaration.kind() {
            K::VariableDeclaration if declaration.name()?.is(K::Identifier) => {
                if declaration.outer().outer().is(K::ForInStatement) {
                    return Some(());
                }
                if declaration.file.is_declaration_file() {
                    return None;
                }
                // What is thrown is stored too.
                if declaration.outer().outer().is(K::ForOfStatement)
                    || declaration.outer().is(K::CatchClause)
                {
                    self.add_stored()?;
                }
                for each in context.all_declarations_of(declaration).iter() {
                    match each.kind() {
                        K::VariableDeclaration => {}
                        K::FunctionDeclaration => self.add_function(*each),
                        _ => return None,
                    }
                    if let Some(value) = each.initializer() {
                        self.add_value(value)?;
                    }
                }
                self.add_assigned(declaration)
            }
            K::Parameter => self.add_other(Key::Parameter(declaration)),
            K::BindingElement if declaration.outer().is(K::ObjectBindingPattern) => {
                if declaration.dot_dot_dot_token().is_some() {
                    return Some(());
                }
                let name = declaration.property_name().or(declaration.name())?;
                let name = context
                    .name_written(name)
                    .filter(|name| is_followed(name))?;
                self.add_name(name)?;
                if let Some(value) = declaration.initializer() {
                    self.add_value(value)?;
                }
                self.add_assigned(declaration)
            }
            K::BindingElement => {
                self.add_stored()?;
                if let Some(value) = declaration.initializer() {
                    self.add_value(value)?;
                }
                self.add_assigned(declaration)
            }
            K::ClassDeclaration => {
                self.add_function(declaration);
                self.add_assigned(declaration)
            }
            K::ExportAssignment => self.add_value(declaration.expression()),
            // `require("library")`
            K::SourceFile => self.add_exported_by(declaration),
            _ => None,
        }
    }

    /// Adds what `module.exports` is.
    fn add_exported_by(&mut self, module: Node<'a>) -> Option<()> {
        let file = module.file;
        if file.is_declaration_file() {
            return None;
        }
        for &value in &self.context.assignments_in(file).exports {
            self.add_value(value)?;
        }
        Some(())
    }

    fn add_assigned(&mut self, declaration: Node<'a>) -> Option<()> {
        let context = self.context;
        let assignments = context.assignments_in(declaration.file);
        for value in assignments
            .variables
            .get(&declaration)
            .into_iter()
            .flatten()
        {
            self.add_value((*value)?)?;
        }
        Some(())
    }

    /// Adds what all calls pass for a parameter.
    fn add_parameter(&mut self, parameter: Node<'a>) -> Option<()> {
        let context = self.context;
        if !parameter.name()?.is(K::Identifier) {
            return None;
        }
        // That is a list.
        if parameter.dot_dot_dot_token().is_some() {
            return self.add_assigned(parameter);
        }
        let function = parameter.outer();
        if context.uses_arguments(function) {
            return None;
        }
        if let Some(value) = parameter.initializer() {
            self.add_value(value)?;
        }
        self.add_assigned(parameter)?;
        let index = function.parameters().position(parameter)?;
        let runs = &context.shared.import_runs.as_ref()?.assumed.functions;
        for run in runs.get(&function).into_iter().flatten() {
            let call = match *run {
                RunBy::Call(call) => call,
                RunBy::BuiltIn => {
                    self.add_stored()?;
                    continue;
                }
                // Its own calls of what it got are there too.
                RunBy::Passed(by) => {
                    let unclear = &context.shared.import_runs.as_ref()?.assumed.unclear;
                    if unclear.contains(&by) {
                        return None;
                    }
                    continue;
                }
                RunBy::Other => return None,
            };
            let arguments = arguments_of(call);
            // `run.call(object, x)`
            let method = unwrap(callee_of(call));
            let skipped = match is_indirect(call) {
                true if context.accessed_name(method) == Some("call") => 1,
                true => return None,
                false => 0,
            };
            if call.is(K::TaggedTemplateExpression) {
                if index > 0 {
                    return None;
                }
                continue;
            }
            let position = index + skipped;
            if arguments
                .iter()
                .take(position + 1)
                .any(|each| each.is(K::SpreadElement))
            {
                return None;
            }
            if let Some(&argument) = arguments.get(position) {
                self.add_value(argument)?;
            }
        }
        Some(())
    }

    /// Adds what a call gives.
    fn add_result(&mut self, call: Node<'a>) -> Option<()> {
        let context = self.context;
        if is_global_getter(call) {
            return None;
        }
        let known = context.callee_of(call, None);
        let known = known.targets.iter().map(|target| {
            let target = target.function()?;
            Some(Known {
                declaration: target.declaration,
                is_bound: target.is_bound,
            })
        });
        match known.collect::<Option<Vec<_>>>() {
            Some(known) if !known.is_empty() => {
                for function in known {
                    self.add_part(Self::result_part(context, function, Some(call))?);
                }
            }
            _ => {
                let callee = Key::Value(unwrap(callee_of(call)));
                self.part.results.push((callee, Some(call)));
            }
        }
        Some(())
    }

    fn add_part(&mut self, part: Part<'a>) {
        self.part.functions.extend(part.functions);
        self.part.others.extend(part.others);
        self.part.results.extend(part.results);
    }

    fn add_result_of_built_in(
        &mut self,
        call: Option<Node<'a>>,
        declaration: Node<'a>,
    ) -> Option<()> {
        let context = self.context;
        let builtin = context.builtin_of(declaration)?;
        // These give the getter itself.
        if builtin.name.contains("__lookup") || builtin.name.contains("__define") {
            return None;
        }
        match builtin.returns? {
            Returns::Primitive | Returns::New => Some(()),
            Returns::Callback => self.add_stored(),
            // `Reflect.get(box, key)`
            Returns::Inside
                if builtin.name == "Reflect.get"
                    && let Some(call) = call.filter(|call| !is_indirect(*call))
                    && let [object, key] = arguments_of(call)[..]
                    && context.is_never_inherited(object, key)
                    && let Some(variable) = context.holder_of(object, key) =>
            {
                self.add_other(Key::Inside(variable))
            }
            Returns::Inside => {
                self.add_stored()?;
                if builtin.name.starts_with("Object") || builtin.name.starts_with("Reflect") {
                    self.add_any_property()?;
                }
                Some(())
            }
            Returns::Place(place) => {
                let call = call.filter(|call| !is_indirect(*call))?;
                match place {
                    Place::At(index) => {
                        let arguments = arguments_of(call);
                        let mut before = arguments.iter().take(index + 1);
                        let is_spread = before.any(|each| each.is(K::SpreadElement));
                        self.add_value(*arguments.get(index).filter(|_| !is_spread)?)
                    }
                    Place::This => {
                        let callee = unwrap(callee_of(call));
                        is_property_or_element(callee).then_some(())?;
                        self.add_value(callee.expression())
                    }
                    Place::Every => None,
                }
            }
        }
    }

    /// Adds what a function gives when it is called.
    fn add_result_of(&mut self, function: Node<'a>) -> Option<()> {
        self.part.results.push((Key::Value(unwrap(function)), None));
        Some(())
    }

    fn add_returned(&mut self, function: Node<'a>) -> Option<()> {
        // A promise or an iterator.
        if is_deferred(function) || function.asterisk_token().is_some() {
            return Some(());
        }
        for &value in self.context.returned_by(function).iter() {
            self.add_value(value)?;
        }
        Some(())
    }

    /// `new Box()` is no function, unless `Box` returns one.
    fn add_created(&mut self, node: Node<'a>) -> Option<()> {
        let context = self.context;
        let created = node.expression();
        let Some(mut class) = context.class_of(created) else {
            let callee = context.callee_of(node, None);
            if callee.targets.is_empty() {
                return None;
            }
            return callee.targets.iter().try_for_each(|target| {
                let declaration = target.declaration()?;
                if declaration.body().is_some() {
                    return self.add_returned(declaration);
                }
                let name = &context.builtin_of(declaration)?.name;
                let is_plain = !name.contains("FunctionConstructor") && !name.contains("Proxy");
                is_plain.then_some(())
            });
        };
        loop {
            let constructors = class.members().iter();
            for constructor in constructors.filter(|member| member.is(K::Constructor)) {
                self.add_returned(constructor)?;
            }
            let Some(base) = super::extended_by(class) else {
                return Some(());
            };
            let Some(next) = context.class_of(base) else {
                self.part.results.push((Key::Value(unwrap(base)), None));
                return Some(());
            };
            if next.file.is_declaration_file() || next == class {
                let name = next.name().map_or("", Node::text);
                return (!matches!(name, "Function" | "Proxy")).then_some(());
            }
            class = next;
        }
    }
}

impl<'a> Context<'a> {
    /// What `box[key] = value` puts there under another name than it had. In
    /// `box[key] = other[key] || run`, only `run` is new under that name.
    fn renamed_by(self, write: &ReplacingWrite<'a>) -> Option<Vec<Node<'a>>> {
        let key_of = |node: Node<'a>| {
            let node = unwrap(node);
            node.is(K::ElementAccessExpression)
                .then(|| unwrap(node.argument_expression()))
                .filter(|key| key.is(K::Identifier))
                .and_then(|key| self.symbol_of(key))
        };
        let key = key_of(write.target?)?;
        let mut left = vec![unwrap(write.value?)];
        let mut renamed = vec![];
        while let Some(value) = left.pop() {
            if let Some(branches) = self.branches_of(value) {
                left.extend(branches.into_iter().map(unwrap));
            } else if key_of(value) != Some(key) {
                renamed.push(value);
            }
        }
        Some(renamed)
    }

    /// Whether this is `Object.assign(box, ...others)`, by which everything keeps its name.
    fn keeps_names(self, call: Node<'a>) -> bool {
        let callee = call
            .is(K::CallExpression)
            .then(|| unwrap(call.expression()));
        callee.is_some_and(|callee| {
            is_property_or_element(callee)
                && self.accessed_name(callee) == Some("assign")
                && self.is_of_object(callee)
        })
    }

    /// Whether this only takes over descriptions, by which everything keeps its name.
    fn keeps_descriptions(self, node: Node<'a>) -> bool {
        let callee = node
            .is(K::CallExpression)
            .then(|| unwrap(node.expression()));
        callee
            .filter(|callee| is_property_or_element(*callee))
            .is_some_and(|callee| {
                matches!(
                    self.accessed_name(callee),
                    Some("getOwnPropertyDescriptors")
                ) && self.is_of_object(callee)
            })
    }

    /// All calls of a function that runs.
    fn runs_of(self, function: Node<'a>) -> impl Iterator<Item = RunBy<'a>> {
        let runs = self.shared.import_runs.as_ref();
        let runs = runs.and_then(|runs| runs.assumed.functions.get(&function));
        runs.into_iter().flatten().copied()
    }

    /// Whether something gives a list of the values that an object has, as `Object.values` does.
    fn lists_properties(self) -> bool {
        let lists_values =
            |name: &str| matches!(name, "values" | "entries" | "getOwnPropertyDescriptors");
        *self.data().callees.closed.lists_properties.get(|| {
            self.running_code().any(|node| {
                if is_property_or_element(node) {
                    return self.is_of_object(node)
                        && self.accessed_name(node).is_none_or(lists_values);
                }
                // `const { values } = Object`
                let is_object =
                    node.is(K::Identifier) && node.text() == "Object" && !is_name_of_property(node);
                if !is_object {
                    return false;
                }
                let parent = node.outer();
                // `const { freeze } = Object`
                if parent.is(K::VariableDeclaration)
                    && let Some(names) = parent.name()
                    && names.is(K::ObjectBindingPattern)
                {
                    return names.elements().iter().any(|element| {
                        let name = element.property_name().or(element.name());
                        element.dot_dot_dot_token().is_some()
                            || name
                                .and_then(|name| self.name_written(name))
                                .is_none_or(lists_values)
                    });
                }
                let is_plain = (is_property_or_element(parent) && parent.expression() == node)
                    || (matches!(parent.kind(), K::CallExpression | K::NewExpression)
                        && parent.expression() == node)
                    || parent.is(K::BinaryExpression)
                        && !matches!(
                            parent.operator(),
                            K::EqualsToken
                                | K::BarBarToken
                                | K::AmpersandAmpersandToken
                                | K::QuestionQuestionToken
                                | K::CommaToken
                        );
                !is_plain
            })
        })
    }

    /// Whether an import does something with `Box.prototype` itself, such as making it that of another class.
    pub fn shares_prototypes(self) -> bool {
        self.is_closed()
            && *self.data().callees.closed.shares_prototypes.get(|| {
                self.running_code().any(|node| {
                    let is_name = node.is(K::Identifier) || is_string_literal_like(node);
                    if !is_name || node.text() != "prototype" {
                        return false;
                    }
                    let access = node.outer();
                    let whole = outermost(access);
                    let parent = whole.outer();
                    let is_plain = is_property_or_element(access)
                        && ((is_property_or_element(parent) && parent.expression() == whole)
                            || (parent.is(K::BinaryExpression)
                                && parent.operator() == K::EqualsToken
                                && parent.left() == whole));
                    !is_plain
                })
            })
    }

    /// Whether something can put values under names that are not in the code.
    fn fills_names(self) -> bool {
        *self.data().callees.closed.fills_names.get(|| {
            self.takes("fromEntries")
                || self.running_code().any(|node| {
                    if !node.is(K::Identifier) || node.text() != "JSON" || is_name_of_property(node)
                    {
                        return false;
                    }
                    let access = node.outer();
                    let call = access.outer();
                    let is_plain = access.is(K::PropertyAccessExpression)
                        && call.is(K::CallExpression)
                        && call.expression() == access
                        && (access.name().is_some_and(|name| name.text() == "stringify")
                            || arguments_of(call).len() < 2);
                    !is_plain
                })
        })
    }

    /// Whether a name is used in the code that runs.
    pub(super) fn takes(self, name: &str) -> bool {
        let known = &self.data().callees.closed.names_in_use;
        let names = known.get(|| {
            let names = self
                .running_code()
                .filter(|node| node.is(K::Identifier) || is_string_literal_like(*node));
            names.map(Node::text).collect()
        });
        names.contains(name)
    }

    /// Functions that run and take their arguments as a list.
    fn functions_with_lists(self) -> impl Iterator<Item = Node<'a>> {
        let runs = self.shared.import_runs.as_ref();
        let functions = runs
            .into_iter()
            .flat_map(|runs| runs.assumed.functions.keys());
        let mut functions: Vec<_> = functions
            .copied()
            .filter(|&function| {
                let mut parameters = function.parameters().iter();
                self.uses_arguments(function)
                    || parameters.any(|parameter| parameter.dot_dot_dot_token().is_some())
            })
            .collect();
        functions.sort_by_key(|function| (function.file.file_name.as_str(), function.pos()));
        functions.into_iter()
    }

    /// Whether this is a number, so that `list[index]` is no method.
    fn is_sure_index(self, index: Node<'a>) -> bool {
        self.is_number(index, 0)
    }

    /// Whether this is the prototype of a class of JavaScript, which is no function.
    fn is_standard_prototype(self, access: Node<'a>) -> bool {
        let class = unwrap(access.expression());
        self.accessed_name(access) == Some("prototype")
            && class.is(K::Identifier)
            && class.text() != "Function"
            && self.symbol_of(class).is_some_and(|symbol| {
                let declarations = symbol.declarations();
                !declarations.is_empty()
                    && declarations
                        .iter()
                        .all(|&declaration| self.is_standard_library(declaration))
            })
    }

    /// Whether this is `index` in `list.map((item, index) => ...)`.
    fn is_given_index(self, node: Node<'a>) -> bool {
        let Some(parameter) = Some(node)
            .filter(|node| node.is(K::Identifier))
            .and_then(|node| self.symbol_of(node)?.value_declaration())
            .filter(|declaration| {
                declaration.is(K::Parameter)
                    && declaration
                        .name()
                        .is_some_and(|name| name.is(K::Identifier))
                    && declaration.initializer().is_none()
                    && declaration.dot_dot_dot_token().is_none()
                    && !self.has_assignments(*declaration)
            })
        else {
            return false;
        };
        let function = parameter.outer();
        let whole = outermost(function);
        let call = whole.outer();
        let is_first = is_function_literal(function)
            && function.name().is_none()
            && call.is(K::CallExpression)
            && !is_indirect(call)
            && call.arguments().first() == Some(whole)
            && is_property_or_element(unwrap(call.expression()));
        if !is_first {
            return false;
        }
        // The callback of a map gets a key there.
        let position = match self.accessed_name(unwrap(call.expression())) {
            Some("reduce" | "reduceRight") => 2,
            Some("every" | "filter" | "find" | "findIndex" | "flatMap" | "map" | "some") => 1,
            _ => return false,
        };
        let mut runs = self.runs_of(function).peekable();
        function.parameters().position(parameter) == Some(position)
            && !self.uses_arguments(function)
            && runs.peek().is_some()
            && runs.all(|run| matches!(run, RunBy::BuiltIn))
    }

    /// Whether something is a number for sure. TypeScript goes by the first value of a variable.
    fn is_number(self, expression: Node<'a>, depth: usize) -> bool {
        let node = unwrap(expression);
        let is_part = |part: Node<'a>| self.is_number(part, depth + 1);
        let is_untyped_parameter = || {
            let declaration = self.symbol_of(node).and_then(Symbol::value_declaration);
            self.type_at(node).is_any() && declaration.is_some_and(|own| own.is(K::Parameter))
        };
        match node.kind() {
            K::NumericLiteral | K::PostfixUnaryExpression => return true,
            K::PrefixUnaryExpression => return node.operator() != K::ExclamationToken,
            _ if self.is_given_index(node) => return true,
            _ if depth > 5 => return false,
            // `function run(key) { list[key](); }` has no type, but all calls can pass numbers.
            K::Identifier if is_untyped_parameter() => {}
            _ if !self.is_index(node) => return false,
            K::BinaryExpression => {
                return match node.operator() {
                    K::PlusToken
                    | K::BarBarToken
                    | K::QuestionQuestionToken
                    | K::AmpersandAmpersandToken => is_part(node.left()) && is_part(node.right()),
                    K::EqualsToken | K::CommaToken => is_part(node.right()),
                    operator => !is_logical_assignment(operator) && operator != K::PlusEqualsToken,
                };
            }
            K::ConditionalExpression => {
                return is_part(node.when_true()) && is_part(node.when_false());
            }
            K::CallExpression => return self.calls_standard(node, |_| true),
            K::PropertyAccessExpression => {
                let list = self.type_at(node.expression());
                let is_list =
                    list.is_array() || list.is_tuple() || list.has_flags(type_flags::STRING_LIKE);
                return is_list && self.accessed_name(node) == Some("length");
            }
            K::Identifier => {}
            _ => return false,
        }
        let Some(variable) = self.symbol_of(node).and_then(Symbol::value_declaration) else {
            return false;
        };
        let is_first = match variable.kind() {
            // The type of a list only comes from its first items.
            K::Parameter => self.gets_only(variable, is_part),
            K::VariableDeclaration => {
                let is_in_loop = matches!(
                    variable.outer().outer().kind(),
                    K::ForOfStatement | K::ForInStatement
                );
                !is_in_loop && variable.initializer().is_none_or(is_part)
            }
            _ => false,
        };
        is_first
            && (!self.has_assignments(variable)
                || self.references_to(variable).iter().all(|&name| {
                    let write = outermost(name).outer();
                    match write.kind() {
                        K::BinaryExpression if unwrap(write.left()) == name => {
                            match write.operator() {
                                K::EqualsToken | K::PlusEqualsToken => is_part(write.right()),
                                operator => {
                                    !is_logical_assignment(operator) || is_part(write.right())
                                }
                            }
                        }
                        K::ForOfStatement | K::ForInStatement => {
                            write.initializer() != Some(outermost(name))
                        }
                        _ => !is_pattern_target(name),
                    }
                }))
    }

    /// Whether everything that is passed for a parameter is like this, in all calls that run.
    fn gets_only(self, parameter: Node<'a>, is_like: impl Fn(Node<'a>) -> bool) -> bool {
        let function = parameter.outer();
        let index = function.parameters().position(parameter);
        let is_plain = parameter.dot_dot_dot_token().is_none()
            && parameter.initializer().is_none_or(&is_like)
            && !self.uses_arguments(function);
        let Some(index) = index.filter(|_| is_plain) else {
            return false;
        };
        let passes_it = |run: RunBy<'a>| match run {
            RunBy::Call(call) => {
                let arguments = arguments_of(call);
                let mut before = arguments.iter().take(index + 1);
                !is_indirect(call)
                    && !call.is(K::TaggedTemplateExpression)
                    && !before.any(|each| each.is(K::SpreadElement))
                    && arguments
                        .get(index)
                        .is_none_or(|&argument| is_like(argument))
            }
            _ => false,
        };
        let mut runs = self.runs_of(function).peekable();
        runs.peek().is_some() && runs.all(passes_it)
    }

    /// Whether a text such as `"get" + key` can be this one, by how it starts.
    fn may_start(self, text: Node<'a>, name: &str) -> bool {
        let node = unwrap(text);
        match node.kind() {
            K::BinaryExpression if node.operator() == K::PlusToken => {
                self.may_start(node.left(), name)
            }
            K::TemplateExpression => name.starts_with(node.head().text()),
            _ if is_string_literal_like(node) => name.starts_with(node.text()),
            _ => true,
        }
    }

    /// Whether `box[key]` can be about this name, whatever the type of the key says.
    fn may_become_key(self, key: Node<'a>, name: &str) -> bool {
        self.may_start_key(key, name) && self.texts_of(key).is_none_or(|texts| texts.may_be(name))
    }

    /// The same, as far as the key itself shows it.
    fn may_start_key(self, key: Node<'a>, name: &str) -> bool {
        match self.constant_name(key) {
            Some(known) => known == name,
            None => !self.is_number(key, 0) && self.may_start(key, name),
        }
    }

    /// Whether this is `box[key]`, with a key of `box` itself, so that it is nothing that all objects have:
    /// `for (const key of Object.keys(box))`.
    fn has_own_key(self, access: Node<'a>) -> bool {
        let object = unwrap(access.expression());
        let key = unwrap(access.argument_expression());
        if self.is_written_before(access, object, key)
            || self.has_no_prototype(object, 0)
            || self.is_never_inherited(object, key)
        {
            return true;
        }
        let is_same = |other: Node<'a>| {
            let other = unwrap(other);
            other.is(K::Identifier)
                && object.is(K::Identifier)
                && self.symbol_of(other).is_some()
                && self.symbol_of(other) == self.symbol_of(object)
        };
        let is_keys = |list: Node<'a>| {
            // `const keys = Object.keys(box)`
            let variable = Some(unwrap(list))
                .filter(|list| list.is(K::Identifier))
                .and_then(|list| self.symbol_of(list)?.value_declaration())
                .filter(|variable| {
                    variable.is(K::VariableDeclaration)
                        && self.keeps_initial_value(*variable)
                        && self.is_only_looped(*variable)
                });
            let list = variable.and_then(Node::initializer).unwrap_or(list);
            let list = unwrap(list);
            list.is(K::CallExpression)
                && is_property_or_element(unwrap(list.expression()))
                && matches!(
                    self.accessed_name(unwrap(list.expression())),
                    Some("getOwnPropertyNames" | "keys")
                )
                && self.is_of_object(unwrap(list.expression()))
                && matches!(arguments_of(list)[..], [other] if is_same(other))
        };
        let Some(variable) = Some(key)
            .filter(|key| key.is(K::Identifier))
            .and_then(|key| self.symbol_of(key)?.value_declaration())
            .filter(|&variable| {
                let assignments = self.assignments_in(variable.file);
                !assignments.variables.contains_key(&variable)
            })
        else {
            return false;
        };
        if variable.is(K::Parameter) {
            let function = variable.outer();
            let call = outermost(function).outer();
            return is_function_literal(function)
                && function.parameters().first() == Some(variable)
                && call.is(K::CallExpression)
                && is_property_or_element(unwrap(call.expression()))
                && self.accessed_name(unwrap(call.expression())) == Some("forEach")
                && is_keys(unwrap(call.expression()).expression());
        }
        let around = variable.outer().outer();
        match around.kind() {
            K::ForInStatement => is_same(around.expression()),
            K::ForOfStatement => is_keys(around.expression()),
            _ => false,
        }
    }

    /// Whether a list is only used in `for (const key of keys)`.
    fn is_only_looped(self, variable: Node<'a>) -> bool {
        self.references_to(variable).iter().all(|&reference| {
            let user = outermost(reference).outer();
            Some(reference) == variable.name()
                || (user.is(K::ForOfStatement) && user.expression() == outermost(reference))
        })
    }

    /// Whether an object only has what this code puts in it, because it always comes from `Object.create(null)`.
    fn has_no_prototype(self, object: Node<'a>, depth: u32) -> bool {
        let is_one = |value: Node<'a>| self.has_no_prototype(value, depth + 1);
        let node = unwrap(object);
        if depth > MOST_STEPS {
            return false;
        }
        if is_property_or_element(node) {
            let exports = unwrap(node.expression());
            let values = Some(exports)
                .filter(|&exports| self.is_exports(exports))
                .and_then(|exports| self.values_in_exports(exports, self.accessed_name(node)?));
            return values
                .is_some_and(|values| !values.is_empty() && values.into_iter().all(is_one));
        }
        if !node.is(K::Identifier) {
            return is_without_prototype(node) && !self.takes("setPrototypeOf");
        }
        let variable = self.symbol_of(node).and_then(Symbol::value_declaration);
        let Some(variable) = variable.filter(|&variable| {
            variable.name().is_some_and(|name| name.is(K::Identifier))
                && !self.has_assignments(variable)
        }) else {
            return false;
        };
        match variable.kind() {
            K::VariableDeclaration => {
                self.keeps_initial_value(variable) && variable.initializer().is_some_and(is_one)
            }
            K::Parameter => {
                let function = variable.outer();
                let is_plain = variable.dot_dot_dot_token().is_none()
                    && variable.initializer().is_none()
                    && !self.uses_arguments(function);
                let passes_one = |run: RunBy<'a>| {
                    let RunBy::Call(call) = run else {
                        return false;
                    };
                    let arguments = arguments_of(call);
                    let index = function.parameters().position(variable);
                    let is_clear = !is_indirect(call)
                        && !call.is(K::TaggedTemplateExpression)
                        && !arguments.iter().any(|each| each.is(K::SpreadElement));
                    let argument = index.and_then(|index| arguments.get(index));
                    is_clear && argument.is_some_and(|&argument| is_one(argument))
                };
                let mut runs = self.runs_of(function).peekable();
                is_plain && runs.peek().is_some() && runs.all(passes_one)
            }
            _ => false,
        }
    }

    /// Whether a statement in front of this one puts something there: `box[key] = value; use(box[key]);`
    fn is_written_before(self, access: Node<'a>, object: Node<'a>, key: Node<'a>) -> bool {
        let is_same = |one: Node<'a>, other: Node<'a>| {
            let (one, other) = (unwrap(one), unwrap(other));
            let is_fixed = |symbol: Symbol<'a>| {
                symbol.value_declaration().is_some_and(|variable| {
                    variable.is(K::Parameter)
                        || variable.is(K::BindingElement)
                        || variable.is(K::VariableDeclaration)
                })
            };
            one.is(K::Identifier)
                && other.is(K::Identifier)
                && self
                    .symbol_of(one)
                    .is_some_and(|symbol| Some(symbol) == self.symbol_of(other) && is_fixed(symbol))
        };
        let Some(statement) = find_ancestor(access, |outer| {
            outer.parent().is_some_and(|parent| parent.is(K::Block))
        }) else {
            return false;
        };
        let is_never_assigned = |name: Node<'a>| {
            let variable = self.symbol_of(name).and_then(Symbol::value_declaration);
            variable.is_some_and(|variable| {
                let assignments = self.assignments_in(variable.file);
                !assignments.variables.contains_key(&variable)
            })
        };
        let before = statement.outer().statements().iter();
        let mut before = before.take_while(|&other| other != statement);
        before.any(|other| {
            if !other.is(K::ExpressionStatement) {
                return false;
            }
            let write = unwrap(other.expression());
            if !write.is(K::BinaryExpression) || write.operator() != K::EqualsToken {
                return false;
            }
            let target = unwrap(write.left());
            target.is(K::ElementAccessExpression)
                && is_same(target.expression(), object)
                && is_same(target.argument_expression(), key)
        }) && is_never_assigned(object)
            && is_never_assigned(key)
    }

    /// What this code puts in lists, maps and the like, or gives to something that can do that.
    fn stored_values(self) -> &'a [Node<'a>] {
        let known = &self.data().callees.closed.stored;
        known.get(|| {
            let mut stored = vec![];
            for node in self.running_code() {
                match node.kind() {
                    K::ArrayLiteralExpression => stored.extend(node.elements().iter()),
                    K::ThrowStatement => stored.push(node.expression()),
                    K::YieldExpression => stored.extend(optional_expression(node)),
                    K::CallExpression | K::NewExpression | K::TaggedTemplateExpression => {
                        self.add_stored_by(node, &mut stored);
                    }
                    _ if node.kind().is_function_like() && self.is_assumed_to_run(node) => {
                        // What a callback gives, and what a promise holds.
                        let is_kept = is_deferred(node)
                            || self.runs_of(node).any(|run| !matches!(run, RunBy::Call(_)));
                        if is_kept {
                            stored.extend(self.returned_by(node).iter().copied());
                        }
                    }
                    _ => {}
                }
            }
            stored.retain(|value| !matches!(value.kind(), K::SpreadElement | K::OmittedExpression));
            stored
        })
    }

    /// Adds the arguments that a call can put into something.
    fn add_stored_by(self, call: Node<'a>, stored: &mut Vec<Node<'a>>) {
        let arguments = arguments_of(call);
        if arguments.is_empty() {
            return;
        }
        let callee = unwrap(callee_of(call));
        let value = self.evaluate_open(callee, None);
        let is_known = !is_indirect(call)
            && !value.targets.is_empty()
            && value
                .targets
                .iter()
                .all(|target| target.function().is_some_and(|it| !it.is_bound));
        let mut built_in: Vec<Node<'a>> = vec![];
        if is_known {
            // Those with a body are in the calls that run.
            built_in.extend(value.targets.iter().filter_map(Target::declaration));
        } else if let Some(name) = Some(callee)
            .filter(|callee| is_property_or_element(*callee) && !is_indirect(call))
            .and_then(|callee| self.accessed_name(callee))
        {
            built_in.extend(self.built_in_names().get(name).into_iter().flatten());
        } else {
            return stored.extend(arguments);
        }
        built_in
            .retain(|declaration| declaration.body().is_none() && self.is_in_reach(*declaration));
        for (index, &argument) in arguments.iter().enumerate() {
            let is_kept = |declaration: &Node<'a>| {
                self.builtin_of(*declaration).is_none_or(|builtin| {
                    let index = builtin.rest.map_or(index, |rest| index.min(rest));
                    // What `reduce` and `setTimeout` pass on, and what a promise holds.
                    let is_passed_on = !builtin.is_callback_at(call, argument)
                        && !(index == 1 && takes_this_for_callback(&builtin.name))
                        && !(builtin.calls.is_empty() && builtin.later.is_empty());
                    let mut kept = builtin.stores.iter().chain(&builtin.shares);
                    is_passed_on
                        || builtin.name.starts_with("Promise")
                        || kept.any(|&place| {
                            matches!(place, Place::Every) || place == Place::At(index)
                        })
                })
            };
            if built_in.iter().any(is_kept) {
                stored.push(argument);
            }
        }
    }

    /// Whether something has its type for sure. TypeScript takes `[1].concat(run)[1]` for a number.
    fn is_type_sure(self, node: Node<'a>) -> bool {
        match node.kind() {
            K::CallExpression => {
                let returns_text = |declaration: &Node<'a>| {
                    let builtin = self.builtin_of(*declaration);
                    builtin.is_some_and(|it| matches!(it.returns, Some(Returns::Primitive)))
                };
                let called = self.evaluate_open(callee_of(node), None);
                let mut called = called.targets.iter().map(Target::declaration).peekable();
                called.peek().is_some()
                    && called.all(|called| called.as_ref().is_some_and(returns_text))
            }
            K::PropertyAccessExpression => self.accessed_name(node) == Some("length"),
            _ => false,
        }
    }

    /// Whether this is `require("./data.json")`, which gives data without functions.
    fn is_json(self, call: Node<'a>) -> bool {
        let require = unwrap(call.expression());
        let path = call.arguments().first();
        require.is(K::Identifier)
            && require.text() == "require"
            && path
                .is_some_and(|path| is_string_literal_like(path) && path.text().ends_with(".json"))
            && !self.has_own_require(call)
    }

    /// Whether a value is no function, whatever else it is.
    fn gives_no_function(self, node: Node<'a>) -> bool {
        match node.kind() {
            K::ObjectLiteralExpression
            | K::ArrayLiteralExpression
            | K::RegularExpressionLiteral
            | K::NullKeyword
            | K::TrueKeyword
            | K::FalseKeyword
            | K::TypeOfExpression
            | K::VoidExpression
            | K::DeleteExpression
            | K::PrefixUnaryExpression
            | K::PostfixUnaryExpression
            | K::TemplateExpression => true,
            K::Identifier if node.text() == "undefined" => true,
            K::CallExpression if self.is_json(node) => true,
            K::BinaryExpression => !matches!(
                node.operator(),
                K::EqualsToken
                    | K::CommaToken
                    | K::BarBarToken
                    | K::AmpersandAmpersandToken
                    | K::QuestionQuestionToken
                    | K::BarBarEqualsToken
                    | K::AmpersandAmpersandEqualsToken
                    | K::QuestionQuestionEqualsToken
            ),
            _ => {
                is_string_literal_like(node)
                    || node.is(K::NumericLiteral)
                    || (self.is_primitive(node) && self.is_type_sure(node))
            }
        }
    }
}

/// Whether an arrow function uses the `this` of a function or class around it.
fn keeps_this(function: Node) -> bool {
    let has_own = |node: Node| node.kind().is_function_like() && !node.is(K::ArrowFunction);
    function.is(K::ArrowFunction)
        && function
            .walk(|node| !has_own(node) && !is_class_like(node))
            .any(|node| matches!(node.kind(), K::ThisKeyword | K::SuperKeyword))
}

/// Whether this is `Box` in `Box()`, `new Box()` or `class extends Box`.
fn is_callee(node: Node) -> bool {
    let whole = outermost(node);
    let parent = whole.outer();
    parent.is(K::ExpressionWithTypeArguments)
        || (matches!(
            parent.kind(),
            K::CallExpression | K::NewExpression | K::TaggedTemplateExpression
        ) && callee_of(parent) == whole)
}

/// Whether this is `run` in `run()`, and nothing else happens to it.
fn is_called(node: Node) -> bool {
    let whole = outermost(node);
    let call = whole.outer();
    call.is(K::CallExpression) && call.expression() == whole
}

/// `Iterator` and `Symbol.iterator` too.
fn gives_iterator(name: &str) -> bool {
    matches!(
        name,
        "values" | "keys" | "entries" | "matchAll" | "Iterator" | "iterator" | "asyncIterator"
    )
}

fn named_get(trap: Node) -> bool {
    let member = if trap.is(K::MethodDeclaration) {
        trap
    } else {
        find_ancestor(trap, |outer| outer.is(K::PropertyAssignment)).unwrap_or(trap)
    };
    member.name().is_some_and(|name| name.text() == "get")
}

/// Whether the name is that of something that a module exports.
fn is_exported(name: Node) -> bool {
    let parent = name.outer();
    match parent.kind() {
        K::ExportSpecifier => parent.name() == Some(name),
        K::FunctionDeclaration | K::ClassDeclaration | K::VariableDeclaration => {
            parent.name() == Some(name)
                && parent.combined_modifier_flags() & modifier_flags::EXPORT != 0
        }
        _ => false,
    }
}

pub(super) fn is_logical_assignment(operator: K) -> bool {
    matches!(
        operator,
        K::BarBarEqualsToken | K::AmpersandAmpersandEqualsToken | K::QuestionQuestionEqualsToken
    )
}
