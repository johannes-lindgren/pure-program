//! Which names a key can be, as in `box[key]`, while nothing but an import is analysed.

use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K, modifier_flags};
use rustc_hash::FxHashSet;

use super::{RunBy, is_logical_assignment};
use crate::callees::is_name_of_property;
use crate::context::Context;
use crate::inherited::{OF_EVERY_OBJECT, is_inherited};
use crate::ownership::is_pattern_target;
use crate::syntax::{
    arguments_of, assignment_targets, callee_of, is_function_literal, is_indirect,
    is_property_or_element, is_string_literal_like, outermost, unwrap,
};

/// More steps than this are not worth the time.
const MOST_STEPS: usize = 2000;

/// So many keys can depend on each other.
const MOST_DEPTH: u32 = 3;

/// A text that a key can be.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Text<'a> {
    Fixed(&'a str),
    /// All of these are in it: `"get" + name + "Value"`.
    With(Vec<&'a str>),
    Number,
}

impl Text<'_> {
    fn may_be(&self, name: &str) -> bool {
        match self {
            Self::Fixed(text) => *text == name,
            Self::With(parts) => parts.iter().all(|part| name.contains(part)),
            Self::Number => {
                name.starts_with(|first: char| first.is_ascii_digit() || first == '-')
                    || matches!(name, "NaN" | "Infinity")
            }
        }
    }
}

/// All texts that a key can be.
#[derive(Debug, Default)]
pub struct Texts<'a> {
    all: FxHashSet<Text<'a>>,
}

impl Texts<'_> {
    pub fn may_be(&self, name: &str) -> bool {
        self.all.iter().any(|text| text.may_be(name))
    }

    /// Whether one of them can be the text of a number.
    pub(super) fn has_numbers(&self) -> bool {
        self.all.iter().any(|text| match text {
            Text::Fixed(text) => text.starts_with(|first: char| first.is_ascii_digit()),
            Text::With(parts) => {
                let is_in_number = |char: char| char.is_ascii_digit() || "+-.e".contains(char);
                parts.iter().all(|part| part.chars().all(is_in_number))
            }
            Text::Number => true,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Step<'a> {
    Value(Node<'a>),
    /// What anything can have under a name.
    Named(&'a str),
    /// The items of a list.
    Items(Node<'a>),
    /// The names that an object has itself.
    Names(Node<'a>),
}

struct Search<'a> {
    context: Context<'a>,
    left: Vec<Step<'a>>,
    seen: FxHashSet<Step<'a>>,
    found: Texts<'a>,
}

impl<'a> Context<'a> {
    /// Every text that a key can be. `None` if that is not known.
    pub(super) fn texts_of(self, key: Node<'a>) -> Option<Rc<Texts<'a>>> {
        let known = &self.data().callees.closed.texts;
        let key = unwrap(key);
        if let Some(texts) = known.borrow().get(&key) {
            return texts.clone();
        }
        // Two keys can depend on each other. Then this goes by how they are written.
        let asked = &self.data().callees.closed.texts_asked;
        if asked.get() >= MOST_DEPTH {
            return None;
        }
        asked.set(asked.get() + 1);
        let search = Search {
            context: self,
            left: vec![Step::Value(key)],
            seen: FxHashSet::default(),
            found: Texts::default(),
        };
        let texts = search.find().map(Rc::new);
        asked.set(asked.get() - 1);
        // Others may have been cut short.
        if asked.get() == 0 {
            known.borrow_mut().insert(key, texts.clone());
        }
        texts
    }

    /// Whether a key is never the name of something that all objects have.
    pub(super) fn is_never_inherited(self, object: Node<'a>, key: Node<'a>) -> bool {
        let Some(texts) = self.texts_of(key) else {
            return false;
        };
        if self.is_plain_object(object) {
            return !texts.may_be("__proto__")
                && !OF_EVERY_OBJECT.iter().any(|name| texts.may_be(name));
        }
        !texts.all.iter().any(|text| match text {
            Text::Fixed(name) => is_inherited(name) || self.built_in_names().contains_key(name),
            text => self.built_in_names().keys().any(|name| text.may_be(name)),
        })
    }

    /// Whether a value that is no object can be the name of something that all objects have.
    pub(super) fn may_be_inherited_name(self, value: Node<'a>) -> bool {
        self.texts_of(value).is_none_or(|texts| {
            texts.may_be("__proto__") || OF_EVERY_OBJECT.iter().any(|name| texts.may_be(name))
        })
    }

    /// Whether this is a variable that always has the same object, with the prototype of all
    /// objects or none.
    pub(super) fn is_plain_object(self, object: Node<'a>) -> bool {
        self.literal_in(object).is_some_and(|(_, literal)| {
            let is_prototype = |property: &Node<'a>| {
                property
                    .name()
                    .is_some_and(|name| name.text() == "__proto__")
                    && !super::made::is_no_prototype(*property)
            };
            literal.is(K::ObjectLiteralExpression)
                && !literal
                    .properties()
                    .iter()
                    .any(|property| is_prototype(&property))
                && !self.changes_prototypes()
        })
    }

    /// Whether something in the import gives an object that is there another prototype.
    pub(super) fn changes_prototypes(self) -> bool {
        *self.data().callees.closed.changes_prototypes.get(|| {
            self.running_code().any(|node| {
                let is_name = node.is(K::Identifier) || is_string_literal_like(node);
                is_name
                    && match node.text() {
                        "setPrototypeOf" => true,
                        // `{ __proto__: null }` is about a new object.
                        "__proto__" => !node.outer().is(K::PropertyAssignment),
                        _ => false,
                    }
            })
        })
    }

    /// Whether this is a property of the `Object` that JavaScript has.
    fn is_named_object(self, access: Node<'a>) -> bool {
        is_property_or_element(access)
            && unwrap(access.expression()).is(K::Identifier)
            && unwrap(access.expression()).text() == "Object"
            && self
                .symbol_of(unwrap(access.expression()))
                .is_none_or(|symbol| {
                    let mut declarations = symbol.declarations().iter();
                    declarations.all(|declaration| declaration.file.is_declaration_file())
                })
    }

    /// The object or list that a variable always has, and the variable.
    pub(super) fn literal_in(self, name: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
        let name = Some(unwrap(name)).filter(|name| name.is(K::Identifier))?;
        let variable = self.symbol_of(name)?.value_declaration()?;
        let is_fixed = variable.is(K::VariableDeclaration)
            && variable.name()?.is(K::Identifier)
            && self.keeps_initial_value(variable);
        let mut literal = unwrap(variable.initializer().filter(|_| is_fixed)?);
        // `Object.freeze({ ... })` and `Object.defineProperty({ ... }, name, description)` give
        // the object back.
        while literal.is(K::CallExpression) && !is_indirect(literal) {
            let callee = unwrap(literal.expression());
            let gives_it = self.is_named_object(callee)
                && matches!(
                    self.accessed_name(callee),
                    Some("defineProperty" | "freeze" | "preventExtensions" | "seal")
                );
            let first = literal.arguments().first().filter(|_| gives_it)?;
            literal = unwrap(first);
        }
        matches!(
            literal.kind(),
            K::ObjectLiteralExpression | K::ArrayLiteralExpression
        )
        .then_some((variable, literal))
    }
}

impl<'a> Search<'a> {
    fn find(mut self) -> Option<Texts<'a>> {
        while let Some(step) = self.left.pop() {
            if !self.seen.insert(step) {
                continue;
            }
            if self.seen.len() > MOST_STEPS {
                return None;
            }
            match step {
                Step::Value(node) => self.add_value(node)?,
                Step::Named(name) => {
                    let context = self.context;
                    let may_become = |key: Node<'a>| context.may_become_key(key, name);
                    let values = context.values_named(name, may_become, |_| false)?;
                    values.into_iter().for_each(|value| self.add(value));
                }
                Step::Items(list) => self.add_items(list)?,
                Step::Names(object) => self.add_names(object)?,
            }
        }
        Some(self.found)
    }

    fn add(&mut self, value: Node<'a>) {
        self.left.push(Step::Value(unwrap(value)));
    }

    fn add_text(&mut self, text: Text<'a>) -> Option<()> {
        self.found.all.insert(text);
        Some(())
    }

    fn add_value(&mut self, node: Node<'a>) -> Option<()> {
        let context = self.context;
        if context.is_number(node, 0) {
            return self.add_text(Text::Number);
        }
        if is_string_literal_like(node) {
            return self.add_text(Text::Fixed(node.text()));
        }
        if let Some(branches) = context.branches_of(node) {
            // What is on the left of `&&` can be the value too.
            if node.is(K::BinaryExpression) && node.operator() == K::AmpersandAmpersandToken {
                self.add(node.left());
            }
            branches.into_iter().for_each(|branch| self.add(branch));
            return Some(());
        }
        match node.kind() {
            K::NullKeyword => self.add_text(Text::Fixed("null")),
            K::TrueKeyword => self.add_text(Text::Fixed("true")),
            K::FalseKeyword => self.add_text(Text::Fixed("false")),
            K::TemplateExpression => {
                let spans = node.template_spans().iter();
                let parts = spans.map(|span| span.literal().text());
                let parts = std::iter::once(node.head().text()).chain(parts);
                self.add_text(Text::With(parts.collect()))
            }
            K::BinaryExpression if node.operator() == K::PlusToken => {
                let mut parts = vec![];
                let mut left = vec![node];
                while let Some(part) = left.pop().map(unwrap) {
                    if part.is(K::BinaryExpression) && part.operator() == K::PlusToken {
                        left.extend([part.left(), part.right()]);
                    } else if is_string_literal_like(part) {
                        parts.push(part.text());
                    }
                }
                (!parts.is_empty()).then(|| self.add_text(Text::With(parts)))?
            }
            K::Identifier if node.text() == "undefined" => self.add_text(Text::Fixed("undefined")),
            K::Identifier => self.add_variable(node),
            K::PropertyAccessExpression => {
                let name = node.name()?;
                super::is_followed(name.text()).then_some(())?;
                self.left.push(Step::Named(name.text()));
                self.add_text(Text::Fixed("undefined"))
            }
            K::ElementAccessExpression => self.add_from_table(node),
            _ => None,
        }
    }

    /// Adds what `names[key]` can be, for an object with texts that nothing changes.
    fn add_from_table(&mut self, access: Node<'a>) -> Option<()> {
        let context = self.context;
        let (variable, literal) = context.literal_in(access.expression())?;
        let mut keys = vec![];
        let is_table = literal.is(K::ObjectLiteralExpression)
            && self.is_only_read(variable, &mut keys)
            && keys.is_empty()
            && context.is_plain_object(access.expression())
            && context.is_never_inherited(access.expression(), access.argument_expression());
        is_table.then_some(())?;
        for property in literal.properties().iter() {
            property.is(K::PropertyAssignment).then_some(())?;
            self.add(property.initializer()?);
        }
        self.add_text(Text::Fixed("undefined"))
    }

    fn add_variable(&mut self, node: Node<'a>) -> Option<()> {
        let context = self.context;
        let declaration = context.symbol_of(node)?.value_declaration()?;
        let is_plain = !declaration.file.is_declaration_file()
            && declaration.name()?.is(K::Identifier)
            && declaration.dot_dot_dot_token().is_none();
        is_plain.then_some(())?;
        match declaration.kind() {
            K::VariableDeclaration => {
                for each in context.all_declarations_of(declaration).iter() {
                    each.is(K::VariableDeclaration).then_some(())?;
                    if each.outer().is(K::CatchClause) {
                        return None;
                    }
                    let around = each.outer().outer();
                    match around.kind() {
                        K::ForInStatement => {
                            self.left.push(Step::Names(unwrap(around.expression())))
                        }
                        K::ForOfStatement => {
                            self.left.push(Step::Items(unwrap(around.expression())))
                        }
                        _ => {}
                    }
                    if let Some(value) = each.initializer() {
                        self.add(value);
                    }
                }
                self.add_text(Text::Fixed("undefined"))?;
            }
            K::Parameter => self.add_passed(declaration)?,
            _ => return None,
        }
        let assignments = context.assignments_in(declaration.file);
        for value in assignments
            .variables
            .get(&declaration)
            .into_iter()
            .flatten()
        {
            self.add((*value)?);
        }
        Some(())
    }

    fn add_passed(&mut self, parameter: Node<'a>) -> Option<()> {
        let context = self.context;
        let function = parameter.outer();
        if context.uses_arguments(function) {
            return None;
        }
        if let Some(value) = parameter.initializer() {
            self.add(value);
        }
        self.add_text(Text::Fixed("undefined"))?;
        let index = function.parameters().position(parameter)?;
        for run in context.runs_of(function) {
            match run {
                RunBy::Call(call) => {
                    let arguments = arguments_of(call);
                    let mut before = arguments.iter().take(index + 1);
                    if is_indirect(call)
                        || call.is(K::TaggedTemplateExpression)
                        || before.any(|each| each.is(K::SpreadElement))
                    {
                        return None;
                    }
                    if let Some(&argument) = arguments.get(index) {
                        self.add(argument);
                    }
                }
                RunBy::BuiltIn => {
                    let list = self.list_with_callback(function, index)?;
                    self.left.push(Step::Items(list));
                }
                RunBy::Passed(by) => context.is_clear(by).then_some(())?,
                RunBy::Other => return None,
            }
        }
        Some(())
    }

    /// `list` in `list.map((item) => ...)`, for the function and the place of the item there. Only
    /// if it is clear without knowing the type that this is a list.
    fn list_with_callback(&self, function: Node<'a>, index: usize) -> Option<Node<'a>> {
        let whole = outermost(function);
        let call = whole.outer();
        let is_first = call.is(K::CallExpression)
            && call.arguments().first() == Some(whole)
            && !is_indirect(call);
        // By its name, a function can be passed on again.
        if !is_first || function.name().is_some() {
            return None;
        }
        let callee = Some(unwrap(callee_of(call)))
            .filter(|callee| callee.is(K::PropertyAccessExpression))?;
        let place = match callee.name()?.text() {
            "every" | "filter" | "find" | "findIndex" | "flatMap" | "forEach" | "map" | "some" => 0,
            "reduce" | "reduceRight" if call.arguments().len() > 1 => 1,
            _ => return None,
        };
        let list = unwrap(callee.expression());
        (index == place && self.is_list(list)).then_some(list)
    }

    fn is_list(&self, list: Node<'a>) -> bool {
        list.is(K::ArrayLiteralExpression)
            || self.object_with_names(list).is_some()
            || self
                .context
                .literal_in(list)
                .is_some_and(|(_, literal)| literal.is(K::ArrayLiteralExpression))
    }

    /// `box` in `Object.keys(box)`
    fn object_with_names(&self, list: Node<'a>) -> Option<Node<'a>> {
        let context = self.context;
        let callee = unwrap(list.is(K::CallExpression).then(|| list.expression())?);
        let is_names = is_property_or_element(callee)
            && context.accessed_name(callee) == Some("keys")
            && context.is_of_object(callee);
        let [object] = arguments_of(list)[..] else {
            return None;
        };
        is_names.then(|| unwrap(object))
    }

    fn add_items(&mut self, list: Node<'a>) -> Option<()> {
        if let Some(object) = self.object_with_names(list) {
            self.left.push(Step::Names(object));
            return Some(());
        }
        let literal = if list.is(K::ArrayLiteralExpression) {
            list
        } else {
            let (variable, literal) = self.context.literal_in(list)?;
            let is_list = literal.is(K::ArrayLiteralExpression);
            (is_list && self.is_only_read(variable, &mut vec![])).then_some(literal)?
        };
        for item in literal.elements().iter() {
            if item.is(K::SpreadElement) {
                self.left.push(Step::Items(unwrap(item.expression())));
            } else {
                self.add(item);
            }
        }
        Some(())
    }

    fn add_names(&mut self, object: Node<'a>) -> Option<()> {
        let mut keys = vec![];
        let literal = if object.is(K::ObjectLiteralExpression) {
            object
        } else {
            let (variable, literal) = self.context.literal_in(object)?;
            let is_object = literal.is(K::ObjectLiteralExpression);
            (is_object && self.is_only_read(variable, &mut keys)).then_some(literal)?
        };
        for property in literal.properties().iter() {
            let name = property.name()?;
            self.add_text(Text::Fixed(self.context.name_written(name)?))?;
        }
        for key in keys {
            self.add(key);
        }
        Some(())
    }

    /// Whether a list or object in a variable only gets something by `box[key] = value`, or not
    /// at all. Another file that changes it does something that is reported there.
    fn is_only_read(&self, variable: Node<'a>, keys: &mut Vec<Node<'a>>) -> bool {
        let context = self.context;
        let Some(name) = variable.name() else {
            return false;
        };
        // Not `Object.defineProperty(box, name, description)`.
        let is_whole = |value: Node<'a>| !unwrap(value).is(K::CallExpression);
        if !variable.initializer().is_some_and(is_whole) {
            return false;
        }
        let is_exported = variable.combined_modifier_flags() & modifier_flags::EXPORT != 0;
        let references = context.references_to(variable);
        let is_shown = is_exported
            || references
                .iter()
                .any(|reference| reference.outer().is(K::ExportSpecifier));
        // The file could import itself.
        let others = context.unclear_writes().names.get(name.text());
        if is_shown
            && others
                .into_iter()
                .flatten()
                .any(|other| std::ptr::eq(other.file, variable.file) && is_name_of_property(*other))
        {
            return false;
        }
        references.iter().all(|&reference| {
            let whole = outermost(reference);
            let user = whole.outer();
            match user.kind() {
                _ if reference == name => true,
                K::ExportSpecifier => true,
                K::ForInStatement | K::ForOfStatement => user.expression() == whole,
                K::SpreadElement | K::SpreadAssignment => true,
                K::ElementAccessExpression | K::PropertyAccessExpression => {
                    user.expression() == whole && self.is_plain_access(user, keys)
                }
                K::BinaryExpression => user.operator() == K::InKeyword && user.right() == whole,
                K::CallExpression => {
                    let callee = unwrap(user.expression());
                    user.expression() != whole
                        && is_property_or_element(callee)
                        && context.is_of_object(callee)
                        && matches!(
                            context.accessed_name(callee),
                            Some("entries" | "get" | "hasOwn" | "keys" | "values")
                        )
                }
                _ => false,
            }
        })
    }

    /// Whether `box[key]` or `list.forEach` puts nothing else in it than what `keys` tells.
    fn is_plain_access(&self, access: Node<'a>, keys: &mut Vec<Node<'a>>) -> bool {
        let whole = outermost(access);
        let user = whole.outer();
        let is_target = is_pattern_target(access)
            || assignment_targets(user)
                .into_iter()
                .any(|target| unwrap(target) == access);
        if is_target {
            let is_assigned = user.is(K::BinaryExpression)
                && (user.operator() == K::EqualsToken || is_logical_assignment(user.operator()));
            if access.is(K::ElementAccessExpression) && is_assigned {
                keys.push(access.argument_expression());
            }
            return access.is(K::ElementAccessExpression) && is_assigned;
        }
        let is_called = user.is(K::CallExpression) && user.expression() == whole;
        if !is_called {
            return true;
        }
        // A callback can get the list itself too.
        let is_plain = |argument: Node<'a>| {
            let node = unwrap(argument);
            !is_function_literal(node)
                || (node.parameters().len() < 3 && !self.context.uses_arguments(node))
        };
        let calls_back =
            |name: &str| !matches!(name, "concat" | "includes" | "indexOf" | "join" | "slice");
        let arguments = arguments_of(user);
        let name = self.context.accessed_name(access);
        let is_shown = arguments.iter().all(|&argument| {
            is_plain(argument)
                && (is_function_literal(unwrap(argument))
                    || !name.is_some_and(calls_back)
                    || arguments.first() != Some(&argument))
        });
        is_shown
            && matches!(
                name,
                Some(
                    "concat"
                        | "every"
                        | "filter"
                        | "find"
                        | "findIndex"
                        | "forEach"
                        | "includes"
                        | "indexOf"
                        | "join"
                        | "map"
                        | "reduce"
                        | "slice"
                        | "some"
                )
            )
    }
}
