//! Whether the import of a file made an object itself, and only it can change that object there.
//!
//! [`ownership`](crate::ownership) looks at one function at a time, and what a parameter has in it
//! is up to the callers. While nothing but an import is analysed, all of those are known. So this
//! follows an object back to every place that can create it, also through what other objects
//! and lists have in them. Everything that is not understood counts as created by something else.

use indexmap::{IndexMap, IndexSet};
use pure_typescript::{Node, SyntaxKind as K, type_flags};
use rustc_hash::{FxBuildHasher, FxHashSet};

use super::{Key, Known, RunBy, is_followed, is_logical_assignment, named_get};
use crate::builtins::{Builtin, Returns};
use crate::callees::extended_by;
use crate::callees::outside::traps_of;
use crate::context::Context;
use crate::effects::Place;
use crate::inherited::is_inherited;
use crate::ownership::is_deferred;
use crate::syntax::{
    arguments_of, callee_of, find_ancestor, function_around, is_class_like, is_function_literal,
    is_indirect, is_property_or_element, is_string_literal_like, outermost, unwrap,
};

/// More questions than this are not worth the time.
const MOST_QUESTIONS: usize = 50_000;

/// Where an object was created.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Object<'a> {
    /// By this literal, function or call.
    At(Node<'a>),
    /// Something else. Changes of it can be changes of any other object too.
    Other,
    /// What a module gives, which is no object that something else could be.
    Module,
    /// What all objects inherit: `Object.prototype`, the functions in it, and what those have.
    Inherited,
    /// No object, but a text that can be the name of something that all objects inherit.
    Name,
    /// No object, and no such text.
    Plain,
}

/// A part of an object.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Part<'a> {
    Named(&'a str),
    /// Everything that it has: the items of a list, or what `box[key]` can give.
    Any,
    /// What only its prototype has, for `box[key]`.
    Prototype,
    /// What it is in a list that `list.concat(it)` gives.
    Item,
}

/// Something of which the objects are asked for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Question<'a> {
    Value(Node<'a>),
    /// What a function gets as `this`.
    This(Node<'a>),
    /// What this has in it.
    Inside(Node<'a>, Part<'a>),
    /// What the items of a list have in them.
    InsideItems(Node<'a>, Part<'a>),
    /// What an object that is created there has in it.
    In(Node<'a>, Part<'a>),
    /// What anything can have under a name.
    Named(&'a str),
    Other,
}

#[derive(Default)]
pub(super) struct Answer<'a> {
    objects: IndexSet<Object<'a>, FxBuildHasher>,
    /// Those that can be the same.
    same: Vec<usize>,
    /// Those that are a part of this.
    parts: Vec<(Part<'a>, usize)>,
    /// `(object, value, there)`: if this is the object, the value is put there.
    stores: Vec<(Node<'a>, Question<'a>, usize)>,
    /// What `box[key]` gives for boxes, of which this is the key.
    keyed: Vec<usize>,
}

/// What is known, for each question.
pub(super) type Answers<'a> = IndexMap<Question<'a>, Answer<'a>, FxBuildHasher>;

struct Objects<'a> {
    context: Context<'a>,
    answers: Answers<'a>,
    /// Answers to look for, and objects that were found for one.
    asked: Vec<usize>,
    found: Vec<(usize, Object<'a>)>,
}

/// A call of a function of JavaScript that puts something in an object.
#[derive(Clone)]
pub struct Storing<'a> {
    target: Node<'a>,
    stored: Stored<'a>,
}

#[derive(Clone)]
enum Stored<'a> {
    /// These, or what is in those with `...`.
    Items(Vec<Node<'a>>),
    /// All properties of these objects.
    Properties(Vec<Node<'a>>),
    /// What is in this list.
    List(Node<'a>),
    /// This value, under a name.
    Named(Node<'a>, Node<'a>),
    Other,
}

impl<'a> Context<'a> {
    /// Whether something changes only objects of this import. Then it notes that, because the
    /// change can replace a function that is found by its type elsewhere.
    pub fn is_change_of_made(self, expression: Node<'a>, is_called: bool) -> bool {
        // `Object.defineProperty.call(Object, box, "size", { get() { ... } })`
        let user = outermost(expression).outer();
        let is_hidden = user.is(K::CallExpression)
            && is_indirect(user)
            && unwrap(user.expression()) != unwrap(expression);
        let sets_prototype = || {
            user.is(K::CallExpression)
                && !is_called
                && self
                    .evaluate_open(callee_of(user), None)
                    .targets
                    .iter()
                    .any(|target| {
                        let builtin = target.declaration().and_then(|own| self.builtin_of(own));
                        builtin.is_some_and(|builtin| builtin.name.ends_with(".setPrototypeOf"))
                    })
        };
        let is_made = !is_hidden
            && !self.replaces_by_symbol()
            && self.is_made_by_import(expression, is_called)
            && !sets_prototype();
        // `pattern.exec(text)` only changes a number. Other methods move what is in the object.
        let changes_number = || {
            let targets = self.evaluate_open(user, None).targets;
            !targets.is_empty()
                && targets.iter().all(|target| {
                    let builtin = target.declaration().and_then(|own| self.builtin_of(own));
                    builtin.is_some_and(|builtin| builtin.name.starts_with("RegExp."))
                })
        };
        if is_made && !(is_called && changes_number()) {
            self.note_change_of_made();
        }
        is_made
    }

    /// Whether the import puts a function under a name such as `Symbol.iterator` in an object that
    /// is there already. The syntax that calls those only goes by the type.
    fn replaces_by_symbol(self) -> bool {
        self.unclear_writes().unnamed.iter().any(|write| {
            let Some(target) = write.target else {
                return true;
            };
            let key = target.argument_expression();
            self.type_at(key).has_flags(type_flags::ES_SYMBOL_LIKE)
                && self.runs_in_import(target)
                && write.value.is_none_or(|value| self.may_be_function(value))
        })
    }

    /// Whether an import creates every object that this can be in the same file, and only that
    /// file runs the code around it. `is_called` is for the object of a method such as `push`,
    /// which nothing has that all objects inherit.
    fn is_made_by_import(self, expression: Node<'a>, is_called: bool) -> bool {
        self.is_closed()
            && !self.is_searching()
            && self.runs_only_for_file(expression, &mut FxHashSet::default())
            && self.objects_of(expression).is_some_and(|objects| {
                objects.iter().all(|object| match object {
                    Object::At(node) => std::ptr::eq(node.file, expression.file),
                    Object::Inherited => is_called,
                    Object::Name | Object::Plain => true,
                    Object::Other | Object::Module => false,
                })
            })
    }

    /// Every object that something can be.
    fn objects_of(self, expression: Node<'a>) -> Option<IndexSet<Object<'a>, FxBuildHasher>> {
        let known = &self.data().callees.closed.objects;
        let mut objects = Objects {
            context: self,
            answers: known.take(),
            asked: vec![],
            found: vec![],
        };
        let question = objects.ask(Question::Value(unwrap(expression)));
        let is_found = objects.find_all().is_some();
        let answer = objects.answers[question].objects.clone();
        // What was not finished would look like an answer.
        if is_found {
            known.replace(objects.answers);
        }
        is_found.then_some(answer)
    }

    /// Every call that puts something in an object that is there already. `None` if there are others.
    fn storing_calls(self) -> Option<&'a [Storing<'a>]> {
        let known = &self.data().callees.closed.storing;
        known.get(|| self.find_storing_calls()).as_deref()
    }

    fn find_storing_calls(self) -> Option<Vec<Storing<'a>>> {
        let mut storing = vec![];
        for call in self.running_code().filter(|node| {
            matches!(
                node.kind(),
                K::CallExpression | K::NewExpression | K::TaggedTemplateExpression
            )
        }) {
            let callee = unwrap(callee_of(call));
            let arguments = arguments_of(call);
            let method = Some(callee)
                .filter(|callee| is_property_or_element(*callee))
                .and_then(|callee| self.accessed_name(callee));
            // `push.apply(list, items)`
            let is_passed_on = matches!(method, Some("apply" | "bind" | "call"));
            let function = if is_passed_on {
                unwrap(callee.expression())
            } else {
                callee
            };
            // What is not known is reported where it is called.
            let Some(called) = self.answered(Key::Value(function)) else {
                continue;
            };
            for known in &called {
                let Some(builtin) = self.storing_function(known.declaration) else {
                    continue;
                };
                if known.is_bound || method == Some("bind") || call.is(K::NewExpression) {
                    if self.is_plain_collection(call) {
                        continue;
                    }
                    return None;
                }
                let receiver = if is_passed_on {
                    arguments.first().copied()
                } else {
                    method.map(|_| callee.expression())
                };
                let passed = if method == Some("apply") {
                    Err(arguments.get(1).copied())
                } else {
                    Ok(&arguments[usize::from(is_passed_on).min(arguments.len())..])
                };
                storing.extend(stored_by(&builtin, receiver, passed)?);
            }
            if called
                .iter()
                .all(|known| known.declaration.body().is_some())
            {
                continue;
            }
            // `list.forEach(set.add, set)`
            for (index, &argument) in arguments.iter().enumerate() {
                let is_called = called.iter().any(|known| {
                    known.declaration.body().is_none()
                        && self
                            .builtin_of(known.declaration)
                            .is_none_or(|builtin| builtin.is_callback_at(call, argument))
                });
                if !is_called {
                    continue;
                }
                let passed = self.answered(Key::Value(unwrap(argument)));
                let mut passed = passed.into_iter().flatten();
                let Some(builtin) =
                    passed.find_map(|known| self.storing_function(known.declaration))
                else {
                    continue;
                };
                let is_plain = index == 0
                    && method == Some("forEach")
                    && builtin.mutates.contains(&Place::This)
                    && !builtin.name.starts_with("Object");
                storing.push(Storing {
                    target: *arguments.get(1).filter(|_| is_plain)?,
                    stored: Stored::List(callee.expression()),
                });
            }
        }
        Some(storing)
    }

    /// `new Set(list)` does not change anything that was there.
    fn is_plain_collection(self, node: Node<'a>) -> bool {
        self.is_new_of(node, |name| {
            matches!(name, "Array" | "Map" | "Set" | "WeakMap" | "WeakSet")
        })
    }

    fn storing_function(self, declaration: Node<'a>) -> Option<std::rc::Rc<Builtin>> {
        if declaration.body().is_some() || is_class_like(declaration) {
            return None;
        }
        self.builtin_of(declaration)
            .filter(|builtin| !builtin.stores.is_empty() && !builtin.mutates.is_empty())
    }

    /// Whether code only runs because of the statements of its own file.
    fn runs_only_for_file(self, node: Node<'a>, seen: &mut FxHashSet<Node<'a>>) -> bool {
        let Some(function) = function_around(node) else {
            // The first value of a field is set by whatever creates an object.
            return !node
                .ancestors()
                .any(|outer| outer.is(K::PropertyDeclaration));
        };
        if !seen.insert(function) {
            return true;
        }
        self.runs_of(function).all(|run| match run {
            RunBy::Call(call) => {
                std::ptr::eq(call.file, node.file) && self.runs_only_for_file(call, seen)
            }
            RunBy::BuiltIn => self
                .call_with_callback(function)
                .is_some_and(|call| self.runs_only_for_file(call, seen)),
            RunBy::Passed(by) => self.is_clear(by),
            RunBy::Other => false,
        })
    }

    /// Whether everything that a function calls of what it got is known.
    pub(super) fn is_clear(self, function: Node<'a>) -> bool {
        let runs = self.shared.import_runs.as_ref();
        runs.is_some_and(|runs| !runs.assumed.unclear.contains(&function))
    }

    /// `list.map(...)` for the function that is written in it, if only JavaScript gets that function.
    fn call_with_callback(self, function: Node<'a>) -> Option<Node<'a>> {
        let whole = outermost(function);
        let call = whole.outer();
        // By its name, a function can be passed on again.
        let is_passed = is_function_literal(function)
            && function.name().is_none()
            && call.is(K::CallExpression)
            && call.arguments().iter().any(|argument| argument == whole);
        let called = is_passed.then(|| self.functions_called(call))??;
        called
            .iter()
            .all(|known| known.declaration.body().is_none())
            .then_some(call)
    }

    /// Everything that a call can run.
    fn functions_called(self, call: Node<'a>) -> Option<Vec<Known<'a>>> {
        let functions = self.answered(Key::Value(unwrap(callee_of(call))))?;
        let is_plain = !is_indirect(call) && !functions.iter().any(|known| known.is_bound);
        (is_plain && !functions.is_empty()).then_some(functions)
    }

    fn is_no_object(self, declaration: Node<'a>) -> bool {
        !declaration.is(K::MethodSignature) && self.is_primitive(declaration)
    }

    /// Whether what all objects inherit has an object or function under a name.
    fn is_of_every_function(self, name: &str) -> bool {
        is_inherited(name)
            || self.has_built_in(name, |r#type| {
                matches!(
                    r#type,
                    "CallableFunction" | "Function" | "NewableFunction" | "ObjectConstructor"
                )
            })
    }

    /// The same for lists, maps, sets and memory.
    fn is_of_collections(self, name: &str) -> bool {
        const ENDS: [&str; 6] = ["Array", "ArrayLike", "Buffer", "BufferLike", "Map", "Set"];
        self.has_built_in(name, |r#type| ENDS.iter().any(|end| r#type.ends_with(end)))
    }

    /// The same for texts, numbers and other values that are no objects.
    fn is_of_primitives(self, name: &str) -> bool {
        is_inherited(name)
            || self.has_built_in(name, |r#type| {
                matches!(
                    r#type,
                    "BigInt" | "Boolean" | "Number" | "String" | "Symbol"
                )
            })
    }

    fn has_built_in(self, name: &str, is_it: impl Fn(&str) -> bool) -> bool {
        let built_in = self.built_in_names().get(name);
        built_in.into_iter().flatten().any(|&declaration| {
            let around = declaration.outer().name().map_or("", Node::text);
            is_it(around) && !self.is_no_object(declaration)
        })
    }

    /// Whether something in the import reads a file with data, of which the objects are not in the code.
    fn reads_data(self) -> bool {
        *self.data().callees.closed.reads_data.get(|| {
            self.running_code().any(|node| {
                is_string_literal_like(node)
                    && node.text().ends_with(".json")
                    && matches!(
                        node.outer().kind(),
                        K::CallExpression | K::ImportDeclaration | K::ExportDeclaration
                    )
            })
        })
    }
}

fn is_list_of_numbers(class: &str) -> bool {
    class
        .strip_suffix("Array")
        .is_some_and(|start| start.starts_with(['B', 'F', 'I', 'U']))
}

/// `{ __proto__: null }`
pub(super) fn is_no_prototype(property: Node) -> bool {
    property.is(K::PropertyAssignment)
        && property
            .initializer()
            .is_some_and(|value| unwrap(value).is(K::NullKeyword))
}

/// `run` in `{ value: run, writable: true }`, if there is no getter or setter.
fn value_described(description: Node) -> Option<Node> {
    let literal = unwrap(description);
    let names = ["configurable", "enumerable", "value", "writable"];
    let is_plain = |property: Node| {
        let name = property.name().filter(|name| name.is(K::Identifier));
        property.is(K::PropertyAssignment) && name.is_some_and(|name| names.contains(&name.text()))
    };
    let is_clear =
        literal.is(K::ObjectLiteralExpression) && literal.properties().iter().all(is_plain);
    let mut properties = is_clear.then(|| literal.properties().iter())?;
    properties
        .find(|property| property.name().is_some_and(|name| name.text() == "value"))?
        .initializer()
}

/// What a function of JavaScript puts where, if it gets these arguments or a list with them.
fn stored_by<'a>(
    builtin: &Builtin,
    receiver: Option<Node<'a>>,
    passed: Result<&[Node<'a>], Option<Node<'a>>>,
) -> Option<Vec<Storing<'a>>> {
    let (class, method) = builtin.name.rsplit_once('.')?;
    let is_list = matches!(
        method,
        "add" | "fill" | "push" | "set" | "splice" | "unshift"
    ) && !class.starts_with("Object")
        && !class.starts_with("Reflect");
    let targets = builtin.mutates.iter().map(|place| match (place, passed) {
        (Place::This, _) => receiver,
        (Place::At(index), Ok(arguments)) => {
            let mut before = arguments.iter().take(index + 1);
            let is_spread = before.any(|each| each.is(K::SpreadElement));
            arguments.get(*index).copied().filter(|_| !is_spread)
        }
        _ => None,
    });
    let stored = match passed {
        Ok(arguments) if is_list => Stored::Items(arguments.to_vec()),
        Err(Some(list)) if is_list => Stored::List(list),
        Ok([_, sources @ ..]) if builtin.name == "ObjectConstructor.assign" => {
            Stored::Properties(sources.to_vec())
        }
        Ok([_, name, description]) if builtin.name == "ObjectConstructor.defineProperty" => {
            match value_described(*description) {
                Some(value) => Stored::Named(*name, value),
                None => Stored::Other,
            }
        }
        _ => Stored::Other,
    };
    targets
        .map(|target| {
            Some(Storing {
                target: target?,
                stored: stored.clone(),
            })
        })
        .collect()
}

impl<'a> Objects<'a> {
    fn ask(&mut self, question: Question<'a>) -> usize {
        let (index, _) = match self.answers.get_index_of(&question) {
            Some(index) => (index, None),
            None => {
                let new = self.answers.insert_full(question, Answer::default());
                self.asked.push(new.0);
                new
            }
        };
        index
    }

    fn find_all(&mut self) -> Option<()> {
        loop {
            if let Some((index, object)) = self.found.pop() {
                self.add_object(index, object);
            } else if let Some(index) = self.asked.pop() {
                if self.answers.len() > MOST_QUESTIONS {
                    return None;
                }
                let (&question, _) = self.answers.get_index(index)?;
                if self.answer(index, question).is_none() {
                    self.found.push((index, Object::Other));
                }
            } else {
                return Some(());
            }
        }
    }

    fn add_object(&mut self, index: usize, object: Object<'a>) {
        let answer = &mut self.answers[index];
        if !answer.objects.insert(object) {
            return;
        }
        let same = answer.same.iter().map(|&other| (other, object));
        self.found.extend(same);
        // An object can become any text.
        if object != Object::Plain {
            let keyed = answer.keyed.iter().map(|&there| (there, Object::Inherited));
            self.found.extend(keyed);
        }
        let parts = answer.parts.clone();
        let stores = answer.stores.clone();
        for (part, there) in parts {
            self.link_part(object, part, there);
        }
        for (target, value, there) in stores {
            self.link_store(object, target, value, there);
        }
    }

    /// Everything that the first can be, the second can be too.
    fn link(&mut self, from: Question<'a>, to: usize) {
        let from = self.ask(from);
        let answer = &mut self.answers[from];
        if from == to || answer.same.contains(&to) {
            return;
        }
        answer.same.push(to);
        let known = answer.objects.iter().map(|&object| (to, object));
        self.found.extend(known);
    }

    fn link_part(&mut self, object: Object<'a>, part: Part<'a>, there: usize) {
        match (object, part) {
            (Object::Name | Object::Plain, Part::Item) => {
                return self.found.push((there, object));
            }
            // A text has nothing in it but the functions of all texts.
            (Object::Name | Object::Plain, Part::Named(name)) => {
                if self.context.is_of_primitives(name) {
                    self.found.push((there, Object::Other));
                }
                return;
            }
            (Object::Name | Object::Plain, _) => return,
            (_, Part::Prototype) => {
                if !matches!(object, Object::At(node) if self.is_plain(node)) {
                    self.found.push((there, Object::Inherited));
                }
                return;
            }
            (Object::At(node), Part::Item) if self.gives_list(node) => {}
            (_, Part::Item) => self.found.push((there, object)),
            _ => {}
        }
        let part = if part == Part::Item { Part::Any } else { part };
        let question = match (object, part) {
            (Object::At(node), _) => Question::In(node, part),
            (Object::Inherited, Part::Named(name)) if !self.context.is_of_every_function(name) => {
                return;
            }
            // `Object.prototype.toString.constructor` is one of those too.
            (Object::Inherited, _) => return self.found.push((there, Object::Inherited)),
            (Object::Module, Part::Named(name)) => Question::Named(name),
            _ => Question::Other,
        };
        self.link(question, there);
    }

    fn link_store(
        &mut self,
        object: Object<'a>,
        target: Node<'a>,
        value: Question<'a>,
        there: usize,
    ) {
        if object == Object::At(target) || object == Object::Other {
            self.link(value, there);
        }
    }

    /// Whether this creates an object that only inherits what all objects do.
    fn is_plain(&self, object: Node<'a>) -> bool {
        let is_prototype = |property: Node<'a>| {
            let is_named = property
                .name()
                .is_some_and(|name| name.text() == "__proto__");
            is_named && !is_no_prototype(property)
        };
        object.is(K::ObjectLiteralExpression)
            && !object.properties().iter().any(is_prototype)
            && !self.context.changes_prototypes()
    }

    /// Whether this creates a list, of which `concat` takes the items.
    fn gives_list(&self, object: Node<'a>) -> bool {
        let is_list = |known: &Known<'a>| {
            let builtin = self.context.builtin_of(known.declaration);
            builtin.is_some_and(|builtin| {
                let method = builtin.name.rsplit_once('.');
                matches!(
                    method,
                    Some(
                        (
                            "Array" | "ReadonlyArray",
                            "concat" | "filter" | "map" | "slice"
                        ) | ("ObjectConstructor", "keys" | "getOwnPropertyNames")
                    )
                )
            })
        };
        // A parameter stands for the list that `...rest` collects.
        matches!(object.kind(), K::ArrayLiteralExpression | K::Parameter)
            || (object.is(K::CallExpression)
                && self
                    .context
                    .functions_called(object)
                    .is_some_and(|functions| functions.iter().all(is_list)))
    }

    /// Adds what `box[key]` can give that nothing put in the box.
    fn add_inherited(&mut self, access: Node<'a>, there: usize) {
        self.add_part(access.expression(), Part::Prototype, there);
        let key = self.ask(Question::Value(unwrap(access.argument_expression())));
        let answer = &mut self.answers[key];
        answer.keyed.push(there);
        let is_other = |object: &Object<'a>| *object != Object::Plain;
        if answer.objects.iter().any(is_other) {
            self.found.push((there, Object::Inherited));
        }
    }

    /// Adds a text, if it can be the name of something that all objects have.
    fn add_text(&mut self, node: Node<'a>, there: usize) {
        let is_name = self.context.may_be_inherited_name(node);
        let object = if is_name { Object::Name } else { Object::Plain };
        self.found.push((there, object));
    }

    /// Adds a part of everything that a value can be.
    fn add_part(&mut self, of: Node<'a>, part: Part<'a>, there: usize) {
        let index = self.ask(Question::Value(unwrap(of)));
        self.add_part_of(index, part, there);
    }

    fn add_part_of(&mut self, whole: usize, part: Part<'a>, there: usize) {
        let answer = &mut self.answers[whole];
        answer.parts.push((part, there));
        for object in answer.objects.clone() {
            self.link_part(object, part, there);
        }
    }

    /// Adds a value that is put in something, if that can be the object.
    fn add_store(&mut self, object: Node<'a>, to: Node<'a>, value: Question<'a>, there: usize) {
        let index = self.ask(Question::Value(unwrap(to)));
        let answer = &mut self.answers[index];
        answer.stores.push((object, value, there));
        for known in answer.objects.clone() {
            self.link_store(known, object, value, there);
        }
    }

    fn add_value(&mut self, value: Node<'a>, there: usize) {
        self.link(Question::Value(unwrap(value)), there);
    }

    fn add_created(&mut self, node: Node<'a>, there: usize) {
        self.found.push((there, Object::At(node)));
    }

    /// Finds everything that this can be. `None` if there can be something else.
    fn answer(&mut self, index: usize, question: Question<'a>) -> Option<()> {
        let context = self.context;
        match question {
            Question::Value(node) => self.answer_value(node, index),
            Question::This(function) => self.answer_this(function, index),
            Question::Inside(node, part) => {
                self.add_part(node, part, index);
                Some(())
            }
            Question::InsideItems(list, part) => {
                let items = self.ask(Question::Inside(list, Part::Any));
                self.add_part_of(items, part, index);
                Some(())
            }
            Question::In(node, part) => self.answer_in(node, part, index),
            Question::Named(name) => {
                // `value` is also what an iterator and a description of a property have.
                let is_plain =
                    is_followed(name) && !matches!(name, "default" | "get" | "set" | "value");
                is_plain.then_some(())?;
                let may_become = |key: Node<'a>| context.may_become_key(key, name);
                // A property of JavaScript or the platform can have an object that is not in this code.
                let is_no_object = |declaration: Node<'a>| context.is_no_object(declaration);
                if context.built_in_names().contains_key(name) {
                    self.found.push((index, Object::Name));
                }
                for value in context.values_named(name, may_become, is_no_object)? {
                    self.add_value(value, index);
                }
                Some(())
            }
            Question::Other => None,
        }
    }

    fn answer_value(&mut self, node: Node<'a>, index: usize) -> Option<()> {
        let context = self.context;
        if is_function_literal(node)
            || matches!(
                node.kind(),
                K::ObjectLiteralExpression
                    | K::ArrayLiteralExpression
                    | K::RegularExpressionLiteral
                    | K::ClassExpression
                    | K::MethodDeclaration
            )
        {
            self.add_created(node, index);
            return Some(());
        }
        if node.is(K::Identifier) && node.text() == "module" && context.is_of_module(node) {
            self.found.push((index, Object::Module));
            return Some(());
        }
        if context.is_exports(node) || context.required_module(node).is_some() {
            self.found.push((index, Object::Module));
            let module = context
                .required_module(node)
                .unwrap_or_else(|| node.file.root());
            for &value in &context.assignments_in(module.file).exports {
                self.add_value(value, index);
            }
            return Some(());
        }
        if let Some(branches) = context.branches_of(node) {
            for branch in branches {
                self.add_value(branch, index);
            }
            return Some(());
        }
        if context.is_number(node, 0) {
            self.found.push((index, Object::Plain));
            return Some(());
        }
        if node.is(K::CallExpression) && context.is_json(node) {
            return None;
        }
        if node.is(K::BinaryExpression) && is_logical_assignment(node.operator()) {
            self.add_value(node.left(), index);
            self.add_value(node.right(), index);
            return Some(());
        }
        if context.gives_no_function(node) {
            self.add_text(node, index);
            return Some(());
        }
        match node.kind() {
            K::ThisKeyword => {
                let function = find_ancestor(node, |outer| {
                    (outer.kind().is_function_like() && !outer.is(K::ArrowFunction))
                        || outer.kind().is_class_element()
                })?;
                function.kind().is_function_like().then_some(())?;
                self.link(Question::This(function), index);
                Some(())
            }
            K::Identifier => self.answer_variable(node, index),
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                let part = match context.accessed_name(node) {
                    Some(name) if name.starts_with(|first: char| first.is_ascii_digit()) => {
                        Part::Any
                    }
                    Some(name) => {
                        is_followed(name).then_some(())?;
                        Part::Named(name)
                    }
                    None => {
                        let key = node.argument_expression();
                        if !context.is_sure_index(key) && !context.has_own_key(node) {
                            self.add_inherited(node, index);
                        }
                        Part::Any
                    }
                };
                self.add_part(node.expression(), part, index);
                Some(())
            }
            K::CallExpression => self.answer_result(node, index),
            K::NewExpression => self.answer_instance(node, index),
            _ => None,
        }
    }

    fn answer_variable(&mut self, node: Node<'a>, index: usize) -> Option<()> {
        let context = self.context;
        let declaration = context.symbol_of(node)?.value_declaration()?;
        if declaration.is(K::SourceFile) {
            self.found.push((index, Object::Module));
            return Some(());
        }
        if declaration.file.is_declaration_file() || !declaration.name()?.is(K::Identifier) {
            return None;
        }
        let is_rest = declaration.dot_dot_dot_token().is_some();
        match declaration.kind() {
            K::FunctionDeclaration | K::ClassDeclaration => self.add_created(declaration, index),
            K::VariableDeclaration => {
                let around = declaration.outer().outer();
                if declaration.outer().is(K::CatchClause) {
                    return None;
                }
                if around.is(K::ForInStatement) {
                    self.add_text(node, index);
                }
                if around.is(K::ForOfStatement) {
                    self.add_part(around.expression(), Part::Any, index);
                }
                for each in context.all_declarations_of(declaration).iter() {
                    each.is(K::VariableDeclaration).then_some(())?;
                    if let Some(value) = each.initializer() {
                        self.add_value(value, index);
                    }
                }
            }
            // That is a new list.
            K::Parameter if is_rest => self.add_created(declaration, index),
            K::Parameter => self.answer_parameter(declaration, index)?,
            K::BindingElement if !is_rest && declaration.outer().is(K::ObjectBindingPattern) => {
                let name = declaration.property_name().or(declaration.name())?;
                let name = context.name_written(name)?;
                let whole = declaration.outer().outer();
                let around = whole.outer().outer();
                let is_item = whole.is(K::VariableDeclaration) && around.is(K::ForOfStatement);
                if is_item {
                    // `for (const { types } of all)`
                    let list = unwrap(around.expression());
                    self.link(Question::InsideItems(list, Part::Named(name)), index);
                } else if whole.is(K::VariableDeclaration) && whole.initializer().is_some() {
                    self.add_part(whole.initializer()?, Part::Named(name), index);
                } else {
                    self.link(Question::Named(name), index);
                }
                if let Some(value) = declaration.initializer() {
                    self.add_value(value, index);
                }
            }
            _ => return None,
        }
        let assignments = context.assignments_in(declaration.file);
        for value in assignments
            .variables
            .get(&declaration)
            .into_iter()
            .flatten()
        {
            self.add_value((*value)?, index);
        }
        Some(())
    }

    /// Finds what everything that runs a function passes for a parameter.
    fn answer_parameter(&mut self, parameter: Node<'a>, index: usize) -> Option<()> {
        let context = self.context;
        let function = parameter.outer();
        if context.uses_arguments(function) {
            return None;
        }
        if let Some(value) = parameter.initializer() {
            self.add_value(value, index);
        }
        let position = function.parameters().position(parameter)?;
        for run in context.runs_of(function) {
            match run {
                RunBy::Call(call) => {
                    if is_indirect(call) || call.is(K::TaggedTemplateExpression) {
                        return None;
                    }
                    let arguments = arguments_of(call);
                    let mut before = arguments.iter().take(position + 1);
                    if before.any(|each| each.is(K::SpreadElement)) {
                        return None;
                    }
                    if let Some(&argument) = arguments.get(position) {
                        self.add_value(argument, index);
                    }
                }
                RunBy::BuiltIn => self.answer_given(function, position, index)?,
                RunBy::Passed(by) => context.is_clear(by).then_some(())?,
                RunBy::Other => return None,
            }
        }
        Some(())
    }

    /// Finds what a function of JavaScript passes to its callback, as in `list.map((item) => ...)`.
    fn answer_given(&mut self, function: Node<'a>, position: usize, index: usize) -> Option<()> {
        let context = self.context;
        let call = context.call_with_callback(function)?;
        let arguments = arguments_of(call);
        let callee = unwrap(callee_of(call));
        let is_first = arguments.first().map(|&first| unwrap(first)) == Some(function);
        (is_first && is_property_or_element(callee)).then_some(())?;
        let mut position = position;
        for known in context.functions_called(call)? {
            let name = &context.builtin_of(known.declaration)?.name;
            let (_, method) = name.rsplit_once('.')?;
            if matches!(method, "reduce" | "reduceRight") {
                if position == 0 {
                    self.answer_reduced(call, index)?;
                    continue;
                }
                position -= 1;
            } else {
                let is_plain = matches!(
                    method,
                    "every"
                        | "filter"
                        | "find"
                        | "findIndex"
                        | "flatMap"
                        | "forEach"
                        | "map"
                        | "some"
                );
                // What the keys of a map are is not looked at.
                (is_plain && !(name.starts_with("Map.") && position == 1)).then_some(())?;
            }
            match position {
                0 => self.add_part(callee.expression(), Part::Any, index),
                1 => {}
                2 => self.add_value(callee.expression(), index),
                _ => return None,
            }
            if matches!(method, "reduce" | "reduceRight") {
                position += 1;
            }
        }
        Some(())
    }

    /// Finds what `list.reduce((all, item) => ..., {})` gives, and what the callback gets first.
    fn answer_reduced(&mut self, call: Node<'a>, index: usize) -> Option<()> {
        let [callback, first] = arguments_of(call)[..] else {
            return None;
        };
        let callback = unwrap(callback);
        let is_plain = is_function_literal(callback)
            && !is_deferred(callback)
            && callback.asterisk_token().is_none();
        is_plain.then_some(())?;
        self.add_value(first, index);
        self.add_returned(callback, index);
        Some(())
    }

    fn add_returned(&mut self, function: Node<'a>, index: usize) {
        for &value in self.context.returned_by(function).iter() {
            self.add_value(value, index);
        }
    }

    fn answer_result(&mut self, call: Node<'a>, index: usize) -> Option<()> {
        let context = self.context;
        for Known { declaration, .. } in context.functions_called(call)? {
            if is_class_like(declaration) {
                continue;
            }
            if declaration.body().is_some() {
                if is_deferred(declaration) || declaration.asterisk_token().is_some() {
                    return None;
                }
                self.add_returned(declaration, index);
                continue;
            }
            let builtin = context.builtin_of(declaration)?;
            match builtin.returns? {
                Returns::Primitive => self.found.push((index, Object::Name)),
                Returns::New => {
                    // `buffer.slice()` and `Buffer.from(memory)` have the same memory.
                    let (class, _) = builtin.name.rsplit_once('.')?;
                    let is_copy = matches!(
                        class,
                        "Array" | "IteratorConstructor" | "ObjectConstructor" | "ReadonlyArray"
                    );
                    for &place in builtin.shares.iter().filter(|_| !is_copy) {
                        self.add_place(call, place, index)?;
                    }
                    self.add_created(call, index);
                }
                Returns::Place(place) => self.add_place(call, place, index)?,
                Returns::Callback if is_reduce(&builtin.name) => {
                    self.answer_reduced(call, index)?;
                }
                Returns::Inside if !builtin.name.starts_with("Object") => {
                    let callee = unwrap(callee_of(call));
                    is_property_or_element(callee).then_some(())?;
                    if builtin.name.ends_with(".subarray") {
                        self.add_value(callee.expression(), index);
                    }
                    self.add_part(callee.expression(), Part::Any, index);
                }
                _ => return None,
            }
        }
        Some(())
    }

    /// Adds what a call has there, which the function that it calls gives back.
    fn add_place(&mut self, call: Node<'a>, place: Place, index: usize) -> Option<()> {
        match place {
            Place::This => {
                let callee = unwrap(callee_of(call));
                is_property_or_element(callee).then_some(())?;
                self.add_value(callee.expression(), index);
            }
            Place::At(position) => {
                let arguments = arguments_of(call);
                let mut before = arguments.iter().take(position + 1);
                if before.any(|each| each.is(K::SpreadElement)) {
                    return None;
                }
                self.add_value(*arguments.get(position)?, index);
            }
            _ => return None,
        }
        Some(())
    }

    fn answer_instance(&mut self, node: Node<'a>, index: usize) -> Option<()> {
        let context = self.context;
        self.add_created(node, index);
        if context.is_new_of(node, is_list_of_numbers) {
            // `new Uint8Array(buffer)` has the memory of something else.
            let first = arguments_of(node).first().map(|&first| unwrap(first));
            let is_new = first.is_none_or(|first| {
                first.is(K::ArrayLiteralExpression) || context.is_number(first, 0)
            });
            return is_new.then_some(());
        }
        if context.is_plain_collection(node) {
            return Some(());
        }
        let Some(mut class) = context.class_of(node.expression()) else {
            // `function Box() { this.size = 1 }`
            for Known { declaration, .. } in context.functions_called(node)? {
                declaration.body()?;
                self.add_returned(declaration, index);
            }
            return Some(());
        };
        for _ in 0..super::MOST_STEPS {
            if class.file.is_declaration_file() {
                return None;
            }
            // A constructor can return another object.
            for member in class.members().iter().filter(|it| it.is(K::Constructor)) {
                self.add_returned(member, index);
            }
            let Some(base) = extended_by(class) else {
                return Some(());
            };
            class = context.class_of(base)?;
        }
        None
    }

    fn answer_this(&mut self, function: Node<'a>, index: usize) -> Option<()> {
        if function.is(K::Constructor) && self.context.may_replace_this(function.outer()) {
            return None;
        }
        for run in self.context.runs_of(function) {
            match run {
                RunBy::Call(call) if call.is(K::NewExpression) => self.add_created(call, index),
                RunBy::Call(call) if call.is(K::CallExpression) && !is_indirect(call) => {
                    let callee = unwrap(call.expression());
                    is_property_or_element(callee).then_some(())?;
                    self.add_value(callee.expression(), index);
                }
                RunBy::Passed(by) => self.context.is_clear(by).then_some(())?,
                _ => return None,
            }
        }
        Some(())
    }

    /// Finds what an object that is created there can have in it.
    fn answer_in(&mut self, object: Node<'a>, part: Part<'a>, index: usize) -> Option<()> {
        let context = self.context;
        if let Part::Named(name) = part {
            // All objects have those, and only the one that is meant has another one.
            if is_inherited(name) {
                return None;
            }
            let is_function = matches!(
                object.kind(),
                K::FunctionDeclaration
                    | K::FunctionExpression
                    | K::ArrowFunction
                    | K::MethodDeclaration
            );
            // Functions have those too.
            if is_function
                && matches!(
                    name,
                    "apply"
                        | "arguments"
                        | "bind"
                        | "call"
                        | "caller"
                        | "length"
                        | "name"
                        | "prototype"
                )
            {
                return None;
            }
            let is_literal = matches!(
                object.kind(),
                K::ObjectLiteralExpression | K::ArrayLiteralExpression
            );
            if !is_function && !is_literal {
                let is_result = object.is(K::CallExpression);
                if is_result {
                    self.answer_in_result(object, None)?;
                }
                let is_list = object.is(K::Parameter) || context.is_plain_collection(object);
                if !is_result && !is_list {
                    self.link(Question::Named(name), index);
                    return Some(());
                }
                // Those only have what all of them have, and what is put there.
                if context.is_of_collections(name) {
                    return None;
                }
                return self.add_later(object, part, index);
            }
        }
        match object.kind() {
            K::ObjectLiteralExpression => {
                for property in object.properties().iter() {
                    self.add_property(property, part, index)?;
                }
            }
            K::ArrayLiteralExpression => self.add_items(object.elements().iter(), index),
            K::Parameter => {
                let function = object.outer();
                let position = function.parameters().position(object)?;
                for run in context.runs_of(function) {
                    let RunBy::Call(call) = run else {
                        return None;
                    };
                    (!is_indirect(call) && !call.is(K::TaggedTemplateExpression)).then_some(())?;
                    let arguments = arguments_of(call);
                    let mut before = arguments.iter().take(position);
                    let is_spread = before.any(|each| each.is(K::SpreadElement));
                    let skipped = if is_spread { 0 } else { position };
                    self.add_items(arguments.into_iter().skip(skipped), index);
                }
            }
            // Such as `run.name = ...`.
            K::FunctionDeclaration
            | K::FunctionExpression
            | K::ArrowFunction
            | K::MethodDeclaration => {}
            K::NewExpression if context.is_new_of(object, is_list_of_numbers) => {}
            K::NewExpression => match arguments_of(object)[..] {
                [] => {}
                [list] if context.is_new_of(object, |name| matches!(name, "Set")) => {
                    self.add_part(list, Part::Any, index);
                }
                _ => return None,
            },
            K::CallExpression => self.answer_in_result(object, Some(index))?,
            _ => return None,
        }
        self.add_later(object, part, index)
    }

    fn add_items(&mut self, items: impl Iterator<Item = Node<'a>>, index: usize) {
        for item in items {
            if item.is(K::SpreadElement) {
                self.add_part(item.expression(), Part::Any, index);
            } else if !item.is(K::OmittedExpression) {
                self.add_value(item, index);
            }
        }
    }

    fn add_property(&mut self, property: Node<'a>, part: Part<'a>, index: usize) -> Option<()> {
        let context = self.context;
        if property.is(K::SpreadAssignment) {
            self.add_part(property.expression(), part, index);
            return Some(());
        }
        let own = property.name()?;
        if own.text() == "__proto__" {
            return is_no_prototype(property).then_some(());
        }
        if let Part::Named(name) = part {
            let is_it = match context.name_written(own) {
                Some(written) => written == name,
                None => context.may_become_key(own.expression(), name),
            };
            if !is_it {
                return Some(());
            }
        }
        match property.kind() {
            K::MethodDeclaration => self.add_created(property, index),
            K::PropertyAssignment => self.add_value(property.initializer()?, index),
            K::ShorthandPropertyAssignment => self.add_value(own, index),
            K::GetAccessor => self.add_returned(property, index),
            K::SetAccessor => {}
            _ => return None,
        }
        Some(())
    }

    /// Finds what is in the new object that a function of JavaScript gives. Without a place for
    /// that, this only tells whether it has nothing under a name.
    fn answer_in_result(&mut self, call: Node<'a>, index: Option<usize>) -> Option<()> {
        let context = self.context;
        let callee = unwrap(callee_of(call));
        let arguments = arguments_of(call);
        for Known { declaration, .. } in context.functions_called(call)? {
            if declaration.body().is_some() {
                continue;
            }
            let builtin = context.builtin_of(declaration)?;
            if !matches!(builtin.returns, Some(Returns::New)) {
                continue;
            }
            let (class, method) = builtin.name.rsplit_once('.')?;
            let Some(index) = index else {
                let is_plain = match class {
                    "ObjectConstructor" if method == "create" => {
                        matches!(arguments[..], [base] if base.is(K::NullKeyword))
                    }
                    "ObjectConstructor" => {
                        matches!(method, "getOwnPropertyNames" | "keys" | "values")
                    }
                    "Array" | "ReadonlyArray" | "String" => true,
                    _ => class.ends_with("Array") || class.ends_with("Buffer"),
                };
                is_plain.then_some(())?;
                continue;
            };
            match (class, method) {
                ("ObjectConstructor", "keys" | "getOwnPropertyNames") | ("String", _) => {
                    self.found.push((index, Object::Name));
                }
                ("ObjectConstructor", "create") => {
                    let is_empty = matches!(arguments[..], [base] if base.is(K::NullKeyword));
                    is_empty.then_some(())?;
                }
                ("ObjectConstructor", "values") => {
                    self.add_part(*arguments.first()?, Part::Any, index);
                }
                ("Array" | "ReadonlyArray", "filter" | "slice" | "splice" | "toReversed") => {
                    self.add_part(callee.expression(), Part::Any, index);
                }
                ("Array" | "ReadonlyArray", "concat") => {
                    self.add_part(callee.expression(), Part::Any, index);
                    for &argument in &arguments {
                        if argument.is(K::SpreadElement) {
                            return None;
                        }
                        self.add_part(argument, Part::Item, index);
                    }
                }
                ("IteratorConstructor", "concat") => {
                    for &argument in &arguments {
                        (!argument.is(K::SpreadElement)).then_some(())?;
                        self.add_part(argument, Part::Any, index);
                    }
                }
                // `new Uint8Array(4).slice()` only has numbers.
                (class, "slice") if class.ends_with("Array") || class.ends_with("ArrayBuffer") => {}
                ("Array" | "ReadonlyArray", "map") => {
                    let callback = unwrap(*arguments.first()?);
                    is_function_literal(callback).then_some(())?;
                    self.add_returned(callback, index);
                }
                _ => return None,
            }
        }
        Some(())
    }

    /// Finds what is put in an object after it was created.
    fn add_later(&mut self, object: Node<'a>, part: Part<'a>, index: usize) -> Option<()> {
        let context = self.context;
        let writes = context.unclear_writes();
        let is_it = |name: &str| match part {
            Part::Named(own) => own == name,
            _ => true,
        };
        for write in writes.by_name.all_named(is_it) {
            // The others are described, see below.
            let Some(target) = write.target else { continue };
            if let Some(value) = context.value_written(target, write.value)? {
                let value = Question::Value(unwrap(value));
                self.add_store(object, target.expression(), value, index);
            }
        }
        // `box.__proto__ = other`
        for write in writes.by_name.get("__proto__").into_iter().flatten() {
            let target = write.target?;
            if let Some(value) = context.value_written(target, write.value)? {
                let value = Question::Inside(unwrap(value), part);
                self.add_store(object, target.expression(), value, index);
            }
        }
        for write in &writes.unnamed {
            let target = write.target?;
            let Some(value) = context.value_written(target, write.value)?.map(unwrap) else {
                continue;
            };
            let may_be = |name: &str| context.may_become_key(target.argument_expression(), name);
            if may_be("__proto__") {
                let inherited = Question::Inside(value, part);
                self.add_store(object, target.expression(), inherited, index);
            }
            if !matches!(part, Part::Named(name) if !may_be(name)) {
                self.add_store(object, target.expression(), Question::Value(value), index);
            }
        }
        for storing in context.storing_calls()? {
            let to = storing.target;
            match &storing.stored {
                Stored::Items(_) | Stored::List(_) if matches!(part, Part::Named(_)) => {}
                Stored::Items(items) => {
                    for &item in items {
                        let value = if item.is(K::SpreadElement) {
                            Question::Inside(unwrap(item.expression()), Part::Any)
                        } else {
                            Question::Value(unwrap(item))
                        };
                        self.add_store(object, to, value, index);
                    }
                }
                Stored::Properties(sources) => {
                    for &source in sources {
                        let value = if source.is(K::SpreadElement) {
                            Question::InsideItems(unwrap(source.expression()), part)
                        } else {
                            Question::Inside(unwrap(source), part)
                        };
                        self.add_store(object, to, value, index);
                    }
                }
                Stored::List(list) => {
                    let value = Question::Inside(unwrap(*list), Part::Any);
                    self.add_store(object, to, value, index);
                }
                Stored::Named(key, value) => {
                    if !matches!(part, Part::Named(name) if !context.may_become_key(*key, name)) {
                        self.add_store(object, to, Question::Value(unwrap(*value)), index);
                    }
                }
                Stored::Other => self.add_store(object, to, Question::Other, index),
            }
        }
        Some(())
    }
}

impl<'a> Context<'a> {
    /// Every value that something in an import can have under a name, and methods with that name.
    /// `None` if there can be others.
    pub(super) fn values_named(
        self,
        name: &'a str,
        may_become: impl Fn(Node<'a>) -> bool,
        is_harmless: impl Fn(Node<'a>) -> bool,
    ) -> Option<Vec<Node<'a>>> {
        if self.gets_open_type() || self.fills_names() || self.reads_data() {
            return None;
        }
        for &creation in self.proxies() {
            if traps_of(creation)?.into_iter().any(named_get) {
                return None;
            }
        }
        let built_in = self.built_in_names().get(name);
        let mut built_in = built_in.into_iter().flatten();
        if built_in.any(|&declaration| self.is_in_reach(declaration) && !is_harmless(declaration)) {
            return None;
        }
        let mut values = vec![];
        let writes = self.unclear_writes();
        for write in writes.by_name.get(name).into_iter().flatten() {
            // The others are described, see below.
            if let Some(target) = write.target {
                values.extend(self.value_written(target, write.value)?);
            }
        }
        for write in &writes.unnamed {
            let target = write.target?;
            if !may_become(target.argument_expression()) {
                continue;
            }
            match self.renamed_by(write) {
                Some(renamed) if self.runs_in_import(target) => values.extend(renamed),
                Some(_) => {}
                None => values.extend(self.value_written(target, write.value)?),
            }
        }
        let computed = self
            .computed_members()
            .iter()
            .filter(|member| member.name().is_none_or(|own| may_become(own.expression())));
        let members = writes.methods.get(name).into_iter().flatten();
        for &member in members.chain(computed) {
            if !self.runs_in_import(member) {
                continue;
            }
            match member.kind() {
                K::MethodDeclaration => values.push(member),
                K::PropertyAssignment | K::PropertyDeclaration => {
                    values.extend(member.initializer());
                }
                K::ShorthandPropertyAssignment => values.push(member.name()?),
                K::GetAccessor => values.extend(self.returned_by(member).iter().copied()),
                K::SetAccessor => {}
                _ => return None,
            }
        }
        let names = writes.names.get(name).into_iter().flatten().copied();
        values.extend(names.filter(|&own| super::is_exported(own)));
        for copy in &writes.copies {
            // Then everything keeps its name.
            let is_kept = copy.names.is_none() && copy.sources.is_some();
            let is_other = copy
                .names
                .as_ref()
                .is_some_and(|names| !names.contains(&name));
            if is_kept || is_other {
                continue;
            }
            let place = copy.place?;
            if self.runs_in_import(place) && !self.keeps_names(place) {
                return None;
            }
        }
        Some(values)
    }

    /// What an assignment puts in a property, if that can be an object or a text.
    fn value_written(self, target: Node<'a>, value: Option<Node<'a>>) -> Option<Option<Node<'a>>> {
        if !self.runs_in_import(target) {
            return Some(None);
        }
        if value.is_some() {
            return Some(value);
        }
        let parent = outermost(target).outer();
        let is_logical = parent.is(K::BinaryExpression)
            && unwrap(parent.left()) == target
            && is_logical_assignment(parent.operator());
        is_logical.then(|| Some(parent.right()))
    }
}

fn is_reduce(name: &str) -> bool {
    name.ends_with(".reduce") || name.ends_with(".reduceRight")
}
