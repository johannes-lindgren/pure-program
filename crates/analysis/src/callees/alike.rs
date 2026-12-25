//! The methods that a variable can hold instead of the one in its class: those
//! of classes that extend it, and those of other objects that look the same.

use std::cell::OnceCell;
use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use pure_typescript::{Memory, Node, SyntaxKind as K, Type, Visit, modifier_flags};
use rustc_hash::FxBuildHasher;

use super::extended_by;
use super::writes::ByName;
use crate::context::Context;
use crate::paths::installed_at;
use crate::portable::{Named, PART, Place, Portable, Reader, Stored, ToIndex, Writer, index_of};
use crate::syntax::{
    add_to, is_class_like, is_javascript, is_object_element, unwrap, without_alias,
};
use crate::together::Together;

#[derive(Debug, Default)]
pub struct Lookalikes<'a> {
    pub functions: Vec<Node<'a>>,
    /// Whether one of them has something else there, such as `run: makeRun()`.
    pub is_unclear: bool,
}

/// An object, a class or a module that has something.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Owner<'a> {
    pub node: Node<'a>,
    /// Whether this is about what a class has itself, and not its objects.
    pub is_static: bool,
}

#[derive(Clone, Copy)]
pub struct Member<'a> {
    pub owner: Owner<'a>,
    /// A function or an expression. `None` if it is not clear.
    pub value: Option<Node<'a>>,
}

#[derive(Default)]
pub struct AlikeMemory<'a> {
    own_files: OnceCell<Vec<Node<'a>>>,
    subclasses: OnceCell<IndexMap<Node<'a>, Vec<Node<'a>>, FxBuildHasher>>,
    lookalikes: Memory<(Node<'a>, Rc<str>), Rc<Lookalikes<'a>>>,
    members: OnceCell<Named<'a, MembersInFiles, Member<'a>>>,
}

impl<'a> Portable<'a> for Member<'a> {
    type Stored = (Place, bool, Option<Place>);

    fn store(self, writer: &mut Writer<'a>) -> Self::Stored {
        let Owner { node, is_static } = self.owner;
        (writer.place(node), is_static, self.value.store(writer))
    }

    fn load((node, is_static, value): &Self::Stored, reader: &Reader<'a>) -> Self {
        Self {
            owner: Owner {
                node: reader.node(*node),
                is_static: *is_static,
            },
            value: Portable::load(value, reader),
        }
    }
}

/// What a part of the files has, the same for all threads.
pub struct MembersInFiles {
    files: Vec<String>,
    members: Stored<<Member<'static> as Portable<'static>>::Stored>,
}

fn is_static(member: Node) -> bool {
    member.combined_modifier_flags() & modifier_flags::STATIC != 0
}

fn value_of_member(member: Node) -> Option<Node> {
    match member.kind() {
        K::MethodDeclaration if member.body().is_some() => Some(member),
        K::ShorthandPropertyAssignment => member.name(),
        K::PropertyAssignment | K::PropertyDeclaration => member.initializer(),
        _ => None,
    }
}

impl<'a> Context<'a> {
    /// The files of the project, without those of packages. If there are only packages, their files.
    pub fn own_files(self) -> &'a [Node<'a>] {
        self.data().callees.alike.own_files.get_or_init(|| {
            let all = self.program.code_files().iter().map(|file| file.root());
            let own: Vec<_> = all
                .clone()
                .filter(|file| installed_at(&file.file.file_name).is_none())
                .collect();
            if own.is_empty() { all.collect() } else { own }
        })
    }

    /// The classes in the project that extend a class. For the code of a package, those in the packages it uses.
    pub fn subclasses(self) -> &'a IndexMap<Node<'a>, Vec<Node<'a>>, FxBuildHasher> {
        self.data().callees.alike.subclasses.get_or_init(|| {
            let mut known = IndexMap::default();
            let base_of = |node: Node<'a>| {
                let base = extended_by(node).filter(|base| base.is(K::Identifier))?;
                self.symbol_of(base)?.value_declaration()
            };
            for &file in self.own_files() {
                file.visit(&mut |node| {
                    if is_class_like(node)
                        && let Some(extended) = base_of(node)
                    {
                        add_to(&mut known, extended, node);
                    }
                    Visit::Continue
                });
            }
            known
        })
    }

    /// The same method in classes that extend its class, which a variable of that type can hold too.
    pub fn overrides_of(self, definition: Node<'a>) -> Vec<Node<'a>> {
        self.overrides_from(definition, definition.parent())
    }

    /// Only those of the classes that extend its class.
    pub fn inherited_overrides(self, definition: Node<'a>) -> Vec<Node<'a>> {
        match (definition.name(), definition.parent()) {
            (Some(name), Some(parent)) if is_class_like(parent) => {
                self.overrides_in(parent, name.code())
            }
            _ => vec![],
        }
    }

    /// The same for a class that inherits the method.
    pub fn overrides_from(self, definition: Node<'a>, parent: Option<Node<'a>>) -> Vec<Node<'a>> {
        let (Some(name), Some(parent)) = (
            definition.name(),
            parent.filter(|&each| is_class_like(each)),
        ) else {
            return vec![];
        };
        let mut found: IndexSet<_, FxBuildHasher> =
            self.overrides_in(parent, name.code()).into_iter().collect();
        found.extend(&self.lookalikes_of(parent, name.code()).functions);
        found.into_iter().collect()
    }

    /// The same method in everything else that TypeScript accepts for a class or an
    /// object, since it only compares what they have: `{ go() {} }`, or a module with
    /// a function `go`, for `class Robot { go() {} }`.
    pub fn lookalikes_of(self, parent: Node<'a>, name: &str) -> Rc<Lookalikes<'a>> {
        // In JavaScript, nothing says that a value has the type of a class, unless it is made from that class.
        let may_have = (is_class_like(parent) || parent.is(K::ObjectLiteralExpression))
            && !parent.file.is_declaration_file()
            && !is_javascript(parent.file);
        if !may_have {
            return Rc::default();
        }
        let known = &self.data().callees.alike.lookalikes;
        known.get((parent, name.into()), || {
            Rc::new(self.find_lookalikes(parent, name))
        })
    }

    fn find_lookalikes(self, parent: Node<'a>, name: &str) -> Lookalikes<'a> {
        const HIDDEN: u32 = modifier_flags::PRIVATE | modifier_flags::PROTECTED;
        let members = self.members_named(name);
        let is_other = |member: &&Member<'a>| {
            (member.owner.node != parent || member.owner.is_static) && member.value != Some(parent)
        };
        // Most names are there once, so that there is nothing to compare.
        if !members.iter().any(|member| is_other(&member)) {
            return Lookalikes::default();
        }
        let wanted = self.type_at(parent);
        let properties = wanted.properties();
        // No other class can have its private parts.
        let is_closed = properties.iter().any(|property| {
            property.declarations().iter().any(|declaration| {
                declaration.combined_modifier_flags() & HIDDEN != 0
                    || (matches!(
                        declaration.kind(),
                        K::PropertyDeclaration | K::MethodDeclaration
                    ) && declaration
                        .name()
                        .is_some_and(|name| name.is(K::PrivateIdentifier)))
            })
        });
        if is_closed {
            return Lookalikes::default();
        }
        let is_generic = is_class_like(parent) && parent.type_parameters().exists();
        let is_accepted = |r#type: Type<'a>| {
            if is_generic {
                properties
                    .iter()
                    .all(|property| r#type.property(property.name()).is_some())
            } else {
                self.program.is_assignable(r#type, wanted)
            }
        };
        let mut functions: IndexSet<Node<'a>, FxBuildHasher> = IndexSet::default();
        let mut is_unclear = false;
        for member in members.iter().filter(is_other) {
            if !is_accepted(self.type_of_owner(member.owner)) {
                continue;
            }
            let found = match member.value {
                None => vec![],
                Some(value) if value.kind().is_function_like() => vec![value],
                Some(value) => self.resolve_functions(value).to_vec(),
            };
            is_unclear |= found.is_empty();
            functions.extend(found);
        }
        Lookalikes {
            functions: functions.into_iter().collect(),
            is_unclear,
        }
    }

    pub fn type_of_owner(self, owner: Owner<'a>) -> Type<'a> {
        let node = owner.node;
        if !owner.is_static && (node.is(K::ObjectLiteralExpression) || is_class_like(node)) {
            return self.type_at(node);
        }
        let name = if node.is(K::SourceFile) {
            node
        } else {
            node.name().unwrap_or(node)
        };
        match self.symbol_at(name) {
            Some(symbol) => symbol.type_at(node),
            None => self.type_at(node),
        }
    }

    /// Everything with this name that the objects, classes and modules of the project have.
    pub fn members_named(self, name: &str) -> &'a [Member<'a>] {
        let members = self.data().callees.alike.members.get_or_init(|| {
            let files: Vec<_> = self.own_files().chunks(PART).collect();
            let search_part = |part: usize| {
                let mut members = ByName::default();
                for file in files[part] {
                    file.visit(&mut |node| {
                        self.add_members(node, &mut members);
                        Visit::Continue
                    });
                }
                let mut writer = Writer::new(self);
                MembersInFiles {
                    members: writer.write_all(members),
                    files: writer.finish(),
                }
            };
            let index: ToIndex<MembersInFiles> =
                |parts| index_of(parts.iter().map(|part| &part.members));
            let own = Together::default();
            let worker = &self.shared.worker;
            let together = if self.is_main() {
                &worker.together
            } else {
                &own
            };
            let searched = together
                .members
                .run(worker, files.len(), search_part, &[index]);
            let (parts, mut indexes) = searched;
            let readers = parts
                .iter()
                .map(|part| Reader::new(self, &part.files))
                .collect();
            let index = indexes.remove(0);
            Named::new(parts, readers, index, |part| &part.members)
        });
        members.get(name).map(Vec::as_slice).unwrap_or_default()
    }

    fn add_members(self, node: Node<'a>, members: &mut ByName<'a, Member<'a>>) {
        let owner = Owner {
            node,
            is_static: false,
        };
        let mut add = |owner: Owner<'a>, key: &'a str, value: Option<Node<'a>>| {
            add_to(members, key, Member { owner, value });
        };
        if node.is(K::ObjectLiteralExpression) {
            let properties = node.properties();
            for property in properties.iter() {
                if let Some(name) = property.name() {
                    add(owner, name.code(), value_of_member(property));
                }
            }
            // What it gets from another object may only fit together with the rest.
            if properties.len() > 1 && properties.iter().any(|each| each.is(K::SpreadAssignment)) {
                for property in self.type_at(node).properties() {
                    let declaration = property
                        .value_declaration()
                        .filter(|declaration| declaration.parent() != Some(node));
                    if let Some(declaration) = declaration {
                        let value = Some(declaration)
                            .filter(|&each| is_object_element(each))
                            .and_then(value_of_member);
                        add(owner, property.name(), value);
                    }
                }
            }
        }
        if is_class_like(node) {
            for member in node.members().iter() {
                let is_overload = member.is(K::MethodDeclaration) && member.body().is_none();
                if let Some(name) = member.name().filter(|_| !is_overload) {
                    let owner = Owner {
                        node,
                        is_static: is_static(member),
                    };
                    add(owner, name.code(), value_of_member(member));
                }
                if member.is(K::Constructor) {
                    for parameter in member.parameters().iter() {
                        let is_property = parameter.modifier_flags()
                            & modifier_flags::PARAMETER_PROPERTY_MODIFIER
                            != 0;
                        if let Some(name) = parameter.name().filter(|_| is_property) {
                            add(owner, name.code(), None);
                        }
                    }
                }
            }
        }
        if matches!(node.kind(), K::SourceFile | K::ModuleDeclaration) {
            let symbol = if node.is(K::SourceFile) {
                self.symbol_at(node)
            } else {
                node.name().and_then(|name| self.symbol_at(name))
            };
            for &exported in symbol.iter().flat_map(|symbol| symbol.module_exports()) {
                if let Some(declaration) = without_alias(exported).value_declaration() {
                    let value = match declaration.kind() {
                        K::FunctionDeclaration if declaration.body().is_some() => Some(declaration),
                        K::VariableDeclaration => declaration.initializer(),
                        _ => None,
                    };
                    add(owner, exported.name(), value);
                }
            }
        }
    }

    /// Whether an object can only be the one that is written or created there: `new Box()`, or a variable for that.
    pub fn is_exactly(self, object: Node<'a>, parent: Node<'a>) -> bool {
        let node = unwrap(object);
        if node == parent || node.is(K::NewExpression) {
            return true;
        }
        if !matches!(node.kind(), K::Identifier | K::PropertyAccessExpression) {
            return false;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        let Some((declaration, value)) =
            declaration.and_then(|declaration| Some((declaration, declaration.initializer()?)))
        else {
            return false;
        };
        match declaration.kind() {
            K::PropertyAssignment => {
                node.is(K::PropertyAccessExpression)
                    && self.is_exactly(node.expression(), declaration.outer())
                    && self.is_exactly(value, parent)
            }
            K::VariableDeclaration => {
                declaration.type_node().is_none()
                    && self.keeps_initial_value(declaration)
                    && self.is_exactly(value, parent)
            }
            _ => false,
        }
    }

    pub fn class_declaration_of(self, object: Node<'a>) -> Option<Node<'a>> {
        self.type_at(object).symbol()?.value_declaration()
    }

    /// For a class that does not have the method itself, those of the classes that extend it.
    pub fn overrides_in(self, class: Node<'a>, name: &str) -> Vec<Node<'a>> {
        let mut found = vec![];
        for &other in self.subclasses().get(&class).into_iter().flatten() {
            let is_it = |member: &Node<'a>| {
                let has_value = match member.kind() {
                    K::MethodDeclaration => member.body().is_some(),
                    K::PropertyDeclaration => member.initializer().is_some(),
                    _ => false,
                };
                has_value && member.name().is_some_and(|own| own.code() == name)
            };
            // `run = () => ...` can be there too, for a method `run() { ... }`.
            match other.members().iter().find(is_it) {
                Some(own) if own.is(K::MethodDeclaration) => found.push(own),
                Some(own) => {
                    if let Some(value) = own.initializer() {
                        found.extend(self.resolve_functions(value).iter());
                    }
                }
                None => {}
            }
            found.extend(self.overrides_in(other, name));
        }
        found
    }

    /// Whether a class that extends the one of a method has a function in its place that cannot be found: `run = makeRun()`.
    pub fn has_unclear_override(self, definition: Node<'a>) -> bool {
        match (definition.name(), definition.parent()) {
            (Some(name), Some(parent)) if is_class_like(parent) => {
                self.has_unclear_in(parent, name.code())
            }
            _ => false,
        }
    }

    fn has_unclear_in(self, class: Node<'a>, name: &str) -> bool {
        let is_unclear = |member: Node<'a>| {
            member.is(K::PropertyDeclaration)
                && member.name().is_some_and(|own| own.code() == name)
                && member
                    .initializer()
                    .is_some_and(|value| self.resolve_functions(value).is_empty())
        };
        let mut others = self.subclasses().get(&class).into_iter().flatten();
        others.any(|&other| {
            other.members().iter().any(is_unclear) || self.has_unclear_in(other, name)
        })
    }
}
