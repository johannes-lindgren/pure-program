//! Whose object something inside of another object is.

use super::this::is_in_generator;
use super::{Write, Written};
use pure_typescript::{Node, SyntaxKind as K, type_flags};

use super::contents::{contents_of, is_without_prototype};
use super::prototypes::may_have_static;
use super::{Owners, Question, created};
use crate::context::Context;
use crate::inherited::is_inherited;
use crate::syntax::{
    assignment_targets, find_ancestor, is_called, is_class_like, is_function_literal, is_indirect,
    is_property_or_element, is_within, unwrap,
};

/// Which property of an object.
#[derive(Clone, Copy)]
pub enum Key<'a> {
    Name(&'a str),
    Computed(Node<'a>),
}

fn is_assignment(node: Node) -> bool {
    node.is(K::BinaryExpression) && node.operator() == K::EqualsToken
}

impl<'a> Question<'a> {
    /// Whether what is inside an object is new too: with a key, that property, and
    /// otherwise any of them. This needs to know everything that was ever put in the
    /// object, so it only works for a variable that is used in simple ways.
    pub fn owners_inside(
        &self,
        object: Node<'a>,
        at: Node<'a>,
        key: Option<Key<'a>>,
    ) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let variable = unwrap(object);
        let name = match key {
            Some(Key::Name(name)) => Some(name),
            _ => None,
        };
        if let Some(name) = name {
            // `exports.Dates || (exports.Dates = {})`
            if context.is_exports(variable) && run == variable.file.root() {
                return self.owners_in_exports(variable, name);
            }
            // `(mod = { exports: {} }).exports`
            let literal = Some(variable)
                .filter(|&variable| is_assignment(variable))
                .map(|variable| unwrap(variable.right()))
                .filter(|literal| literal.is(K::ObjectLiteralExpression));
            if let Some(literal) = literal {
                return self.all_owners(contents_of(literal, Some(name))?);
            }
        }
        // `for (const group of Object.values(styles))`
        if key.is_none() && context.is_list_of(variable, "ObjectConstructor.values") {
            return self.owners_inside(variable.arguments().first()?, at, None);
        }
        if let Some(name) = name.filter(|_| is_property_or_element(variable)) {
            return self.owners_in_path(variable, at, name);
        }
        if !variable.is(K::Identifier) {
            return None;
        }
        let declaration = context
            .symbol_of(variable)?
            .value_declaration()
            .filter(|&declaration| is_within(declaration, run))?;
        if declaration.is(K::Parameter) {
            // The prototype of a function that is passed belongs to it, and so to whoever has the function.
            if name == Some("prototype")
                && context.gives_new_prototypes(true)
                && (declaration.outer() == run || context.gets_own_functions(declaration))
            {
                return self.owners(variable);
            }
            if let Some(name) = name.filter(|_| at.kind().is_expression())
                && let Some(set) = context.set_before(at, declaration, name)
            {
                return self.owners(set);
            }
            if let Some(Key::Computed(key)) = key
                && context.is_index(key)
                && context.gets_new_objects(declaration)
            {
                return created();
            }
        }
        if name == Some("prototype")
            && let Some(own) = self.owners_of_prototype(variable, declaration)
        {
            return Some(own);
        }
        self.owners_in_variable(variable, declaration, at, key)
    }

    fn owners_in_variable(
        &self,
        variable: Node<'a>,
        declaration: Node<'a>,
        at: Node<'a>,
        key: Option<Key<'a>>,
    ) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let name = match key {
            Some(Key::Name(name)) => Some(name),
            _ => None,
        };
        let is_prototype_asked = name == Some("prototype");
        let made: Vec<_> = match declaration.kind() {
            K::FunctionDeclaration | K::ClassDeclaration => vec![declaration],
            K::VariableDeclaration => context
                .values_of(variable, declaration)?
                .into_iter()
                .map(|value| {
                    context
                        .just_stored(value, declaration, at)
                        .or_else(|| context.stored_before(unwrap(value), declaration, at))
                        .unwrap_or_else(|| unwrap(value))
                })
                .collect(),
            _ => return None,
        };
        if made.is_empty() {
            return None;
        }

        // What every object has is not in what was put in this one.
        let is_shared = name.is_some_and(|name| !is_prototype_asked && is_inherited(name))
            && made
                .iter()
                .any(|&value| contents_of(value, name).is_none_or(|contents| contents.is_empty()));
        if is_shared {
            return None;
        }
        let mut values = vec![];
        let mut is_prototype = false;
        let mut is_new_record = false;
        for value in made {
            if value.kind().is_function_like() || is_class_like(value) {
                let name = name?;
                if is_class_like(value) && may_have_static(value, name) {
                    return None;
                }
                is_prototype |= is_prototype_asked && !value.is(K::ArrowFunction);
                continue;
            }
            let is_call = value.is(K::CallExpression);
            if is_prototype_asked && is_call && self.gives_function(value) {
                is_prototype = true;
                continue;
            }
            // `object["__proto__"]` is an object that everything shares.
            if let Some(Key::Computed(key)) = key
                && !context.is_safe_key(key)
                && !is_without_prototype(value)
            {
                return None;
            }
            let record = if is_call {
                self.record_made_by(value)
            } else {
                None
            };
            let contents = contents_of(record.unwrap_or(value), name)?;
            match record {
                // What another function made for it only counts if it is new.
                Some(record) => {
                    let is_new = |&content: &Node<'a>| {
                        context.is_primitive(content) || self.is_new_in(record, content)
                    };
                    if !contents.iter().all(is_new) {
                        return None;
                    }
                    is_new_record = true;
                }
                None => values.extend(contents),
            }
        }

        for &reference in context.references_to(declaration).iter() {
            if run == reference.file.root() && context.is_only_exported(reference) {
                continue;
            }
            let written = context.written_by(reference);
            if matches!(written, Written::Nothing)
                || context.is_later(reference, at, run, declaration)
            {
                continue;
            }
            let Written::These(writes) = written else {
                return None;
            };
            for write in writes {
                // `delete box.items` can uncover what it inherits.
                if write.name == Some("__proto__") {
                    return None;
                }
                let is_other = write.name.is_some() && name.is_some() && write.name != name;
                if is_other || write.is_new_function {
                    continue;
                }
                values.extend(Some(write.value?).filter(|&value| !context.is_primitive(value)));
            }
        }
        if values.is_empty() {
            return if is_prototype || is_new_record {
                created()
            } else {
                None
            };
        }
        self.all_owners(values)
    }

    /// The same for an object inside of a variable: whose `colors.to.rgb` is. All
    /// objects on the way have to be written in place, so that they have no other
    /// name, and nothing else may get hold of them.
    fn owners_in_path(&self, object: Node<'a>, at: Node<'a>, key: &'a str) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let (root, mut path) = context.path_of(object)?;
        let declaration = context.symbol_of(root)?.value_declaration()?;
        if !declaration.is(K::VariableDeclaration)
            || !is_within(declaration, run)
            || is_in_generator(declaration)
        {
            return None;
        }
        let mut holders: Vec<_> = context
            .values_of(root, declaration)?
            .into_iter()
            .map(unwrap)
            .map(|value| {
                let stored = context.stored_before(value, declaration, at);
                stored.unwrap_or(value)
            })
            .collect();
        let references: Vec<_> = context
            .references_to(declaration)
            .iter()
            .copied()
            .filter(|&reference| {
                !(run == reference.file.root() && context.is_only_exported(reference))
                    && !context.is_later(reference, at, run, declaration)
            })
            .collect();
        path.push(key);
        for (depth, name) in path.iter().copied().enumerate() {
            if holders.is_empty() {
                return None;
            }
            let is_last = depth + 1 == path.len();
            let mut values = vec![];
            let mut is_prototype = false;
            for holder in holders {
                let is_class = holder.is(K::ClassExpression);
                if is_class || is_function_literal(holder) {
                    if is_class && may_have_static(holder, name) {
                        return None;
                    }
                    is_prototype |= name == "prototype" && !holder.is(K::ArrowFunction);
                    if is_inherited(name) && !(is_prototype && is_last) {
                        return None;
                    }
                    continue;
                }
                if !holder.is(K::ObjectLiteralExpression) {
                    return None;
                }
                let contents = contents_of(holder, Some(name))?;
                if is_inherited(name) && contents.is_empty() {
                    return None;
                }
                values.extend(contents);
            }
            for &reference in &references {
                values.extend(context.written_in_path(reference, &path[..depth], name)?);
            }
            values.retain(|&value| !context.is_primitive(value));
            if is_last {
                return if !values.is_empty() {
                    self.all_owners(values)
                } else if is_prototype {
                    created()
                } else {
                    None
                };
            }
            holders = values.into_iter().map(unwrap).collect();
        }
        None
    }
}

impl<'a> Context<'a> {
    /// What was put there by a statement that goes before, with nothing in between that
    /// could put something else there: `module.exports = Box; module.exports.Box = Box;`.
    fn set_before(self, place: Node<'a>, declaration: Node<'a>, key: &str) -> Option<Node<'a>> {
        let is_place = |expression: Node<'a>| {
            let node = unwrap(expression);
            is_property_or_element(node) && self.accessed_name(node) == Some(key) && {
                let object = unwrap(node.expression());
                object.is(K::Identifier)
                    && self
                        .symbol_of(object)
                        .and_then(|symbol| symbol.value_declaration())
                        == Some(declaration)
            }
        };
        let is_harmless = |value: Node<'a>| {
            let node = unwrap(value);
            node.is(K::Identifier)
                || (node.kind().is_literal_expression() && self.is_primitive(node))
                || is_function_literal(node)
                || (node.is(K::ObjectLiteralExpression) && node.properties().is_empty())
        };
        let assignment_in = |statement: Node<'a>| {
            Some(statement)
                .filter(|statement| statement.is(K::ExpressionStatement))
                .map(|statement| unwrap(statement.expression()))
                .filter(|&node| is_assignment(node) && is_harmless(node.right()))
        };
        // `module.exports.Box = Box`
        let is_part = |assignment: Node<'a>| {
            let target = assignment.left();
            target.is(K::PropertyAccessExpression) && is_place(target.expression())
        };
        let statement = find_ancestor(place, |node| node.kind().is_statement())?;
        let block = statement
            .parent()
            .filter(|block| matches!(block.kind(), K::Block | K::SourceFile))?;
        let own = assignment_in(statement).filter(|&own| is_part(own))?;
        if unwrap(own.left().expression()) != unwrap(place) || !self.is_plain_property(key) {
            return None;
        }
        let before: Vec<_> = block
            .statements()
            .iter()
            .take_while(|&each| each != statement)
            .filter(|each| !each.is(K::FunctionDeclaration))
            .collect();
        for before in before.into_iter().rev() {
            let assignment = assignment_in(before)?;
            if is_place(assignment.left()) {
                return Some(assignment.right());
            }
            if !is_part(assignment) {
                return None;
            }
        }
        None
    }

    /// `["to", "rgb"]` with `colors` for `colors.to.rgb`.
    fn path_of(self, expression: Node<'a>) -> Option<(Node<'a>, Vec<&'a str>)> {
        let node = unwrap(expression);
        if node.is(K::Identifier) {
            return Some((node, vec![]));
        }
        if !is_property_or_element(node) {
            return None;
        }
        let name = self.accessed_name(node)?;
        let (root, mut path) = self.path_of(node.expression())?;
        path.push(name);
        Some((root, path))
    }

    /// What the use of a variable puts in `name` of the object at a path in there, or `None` if that is not clear.
    fn written_in_path(
        self,
        reference: Node<'a>,
        path: &[&str],
        name: &str,
    ) -> Option<Vec<Node<'a>>> {
        let mut node = reference;
        for &step in path {
            while node.outer().kind().is_expression() && unwrap(node.outer()) == unwrap(node) {
                node = node.outer();
            }
            let parent = node.outer();
            // Its own declaration, and `typeof colors`.
            if parent.is(K::VariableDeclaration) && parent.name() == Some(node) {
                return Some(vec![]);
            }
            if !is_property_or_element(parent) || parent.expression() != node {
                return parent.is(K::TypeOfExpression).then(Vec::new);
            }
            let found = self.accessed_name(parent)?;
            // `colors.reset()` gets all of `colors` as `this`.
            if is_called(parent) && !matches!(self.written_by(node), Written::Nothing) {
                return None;
            }
            // What is written there is looked at as a value of its own.
            let is_target = || {
                assignment_targets(parent.outer())
                    .into_iter()
                    .any(|target| unwrap(target) == parent)
            };
            if found != step || is_target() {
                return Some(vec![]);
            }
            node = parent;
        }
        match self.written_by(node) {
            Written::Nothing => Some(vec![]),
            Written::Unknown => None,
            Written::These(writes) => writes
                .into_iter()
                .filter(|write: &Write<'a>| {
                    !write.is_new_function && write.name.is_none_or(|own| own == name)
                })
                .map(|write| write.value)
                .collect(),
        }
    }

    /// `Object.entries(object)` or `Object.values(object)`
    fn is_list_of(self, node: Node<'a>, name: &str) -> bool {
        node.is(K::CallExpression)
            && node.arguments().len() == 1
            && !node
                .arguments()
                .iter()
                .any(|argument| argument.is(K::SpreadElement))
            && !is_indirect(node)
            && self
                .direct_callee(node)
                .and_then(|callee| self.builtin_in(node, callee))
                .is_some_and(|builtin| builtin.name == name)
    }

    /// The object of which this is one of the values, in a loop over its entries.
    pub fn object_of_entry(self, element: Node<'a>) -> Option<Node<'a>> {
        let pattern = element.outer();
        let variable = pattern.outer();
        let name = element.name()?;
        if !pattern.is(K::ArrayBindingPattern)
            || pattern.elements().get(1) != Some(element)
            || element.dot_dot_dot_token().is_some()
            || element.initializer().is_some()
            || !name.is(K::Identifier)
            || !variable.is(K::VariableDeclaration)
            || !variable.outer().outer().is(K::ForOfStatement)
        {
            return None;
        }
        let list = unwrap(variable.outer().outer().expression());
        if !self.is_list_of(list, "ObjectConstructor.entries") || self.has_assignments(element) {
            return None;
        }
        // `var` could declare it twice.
        let is_only_one = self.symbol_of(name)?.declarations().len() == 1;
        list.arguments().first().filter(|_| is_only_one)
    }

    /// Whether this only exports a variable. During the import of a module, other
    /// modules can change what it exports, but then that is a side effect of theirs.
    pub fn is_only_exported(self, reference: Node<'a>) -> bool {
        let parent = reference.outer();
        let is_export = parent.is(K::ExportSpecifier)
            || (parent.is(K::ExportAssignment) && !parent.is_export_equals());
        // A module can import itself.
        let root = reference.file.root();
        is_export
            && !root.statements().iter().any(|statement| {
                statement.is(K::ImportDeclaration)
                    && statement
                        .module_specifier()
                        .and_then(|specifier| self.symbol_at(specifier)?.value_declaration())
                        == Some(root)
            })
    }

    pub fn is_index(self, key: Node<'a>) -> bool {
        self.type_at(key).has_flags(type_flags::NUMBER_LIKE)
    }
}
