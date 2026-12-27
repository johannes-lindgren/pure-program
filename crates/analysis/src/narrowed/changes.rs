//! What a call changes, seen from the code around it.

use std::cell::OnceCell;
use std::rc::Rc;

use pure_typescript::{Memory, Node, SyntaxKind as K, Type, modifier_flags, type_flags};

use super::references::{Known, Reference, Root, has_nothing, holder_of_this, is_target};
use super::runs::{Run, RunMemory};
use super::waits::WaitMemory;
use crate::context::Context;
use crate::explain::Analysis;
use crate::syntax::{
    arguments_of, callee_of, function_around, is_function_literal, is_indirect,
    is_property_or_element, is_within, member_name, outermost, unwrap,
};
use crate::trust::name_of_declaration;
use crate::widened::follow::{Fact, Start, Use, Value};
use crate::widened::places::{Step, accepts, needs, types_at};

/// Types with only one value, which can tell which one of several types an object has.
const TELLING: u32 = type_flags::STRING_LITERAL
    | type_flags::NUMBER_LITERAL
    | type_flags::BIG_INT_LITERAL
    | type_flags::BOOLEAN_LITERAL
    | type_flags::UNDEFINED
    | type_flags::NULL;

/// Something that has another value after a call.
#[derive(Clone, Debug)]
pub struct Change<'a> {
    pub root: Root<'a>,
    pub steps: Vec<Step<'a>>,
    pub site: Node<'a>,
    puts: Puts<'a>,
}

#[derive(Clone, Debug)]
enum Puts<'a> {
    Types(Vec<Type<'a>>),
    Nothing,
    Unclear,
}

impl<'a> Change<'a> {
    /// The same, for the property that is this step of a value.
    pub fn inside_of(&self, reference: &Reference<'a>, step: usize) -> Self {
        Self {
            root: reference.root,
            steps: [&reference.steps[..=step], &self.steps].concat(),
            ..self.clone()
        }
    }

    /// A value that something may have changed, but nobody knows to what.
    pub fn unclear(reference: &Reference<'a>, site: Node<'a>) -> Self {
        Self {
            root: reference.root,
            steps: reference.steps.clone(),
            site,
            puts: Puts::Unclear,
        }
    }

    /// Whether what TypeScript knows about a value can be wrong after this.
    pub fn undoes(&self, reference: &Reference<'a>, known: Known<'a>) -> bool {
        let Known {
            r#type: known,
            is_only_there,
        } = known;
        let (own, changed) = (&reference.steps, &self.steps);
        if self.root != reference.root || !are_near(own, changed) {
            return false;
        }
        if let Some(rest) = own.get(changed.len()..) {
            let Puts::Types(types) = &self.puts else {
                return true;
            };
            // Any other value that fits is as good. Comparing large types can take seconds.
            if is_only_there && rest.is_empty() {
                return types.iter().any(|&put| has_nothing(put));
            }
            return !types.iter().all(|&put| is_still(put, rest, known));
        }
        // It changes something inside, which can tell which one of several types the whole has.
        let (last, holder) = changed[own.len()..]
            .split_last()
            .expect("there is more, since the other is shorter");
        // TypeScript only goes by properties with a name.
        if changed[own.len()..].contains(&Step::Any) {
            return false;
        }
        let holders = types_at(&[known], holder);
        let places = types_at(&holders, &[*last]);
        match &self.puts {
            Puts::Nothing => holders.iter().any(|&holder| needs(holder, last)),
            Puts::Types(types) => {
                let fits = |put: Type<'a>| places.iter().any(|&place| accepts(&[place], put));
                let mut parts = types.iter().flat_map(|put| put.members());
                !places.is_empty() && parts.any(|part| !fits(part))
            }
            // Any number can be the length of a list, but not of `[string, string]`.
            Puts::Unclear => places
                .iter()
                .flat_map(|place| place.members())
                .any(|part| part.has_flags(TELLING)),
        }
    }
}

/// Whether one of these places can be the other, or inside of it.
fn are_near<'a>(one: &[Step<'a>], other: &[Step<'a>]) -> bool {
    let mut both = one.iter().zip(other);
    both.all(|(&one, &other)| one.matches(other))
}

/// Whether something inside of a new value certainly has the type that is known.
fn is_still<'a>(put: Type<'a>, steps: &[Step<'a>], known: Type<'a>) -> bool {
    let mut types = vec![put];
    for step in steps {
        let is_there = types
            .iter()
            .all(|&each| !has_nothing(each) && needs(each, step));
        if !is_there {
            return false;
        }
        types = types_at(&types, &[*step]);
    }
    types.iter().all(|&each| accepts(&[known], each))
}

/// A change by a function that sees a variable of the code around it.
#[derive(Clone, Debug)]
pub struct FarChange<'a> {
    /// Where the function uses the variable.
    node: Node<'a>,
    change: Change<'a>,
}

#[derive(Default)]
pub struct NarrowedMemory<'a> {
    far: Memory<Root<'a>, Rc<[FarChange<'a>]>>,
    pub waits: WaitMemory<'a>,
    pub runs: RunMemory<'a>,
}

impl<'a> Analysis<'a> {
    /// For each of these values, how a call undoes what is known about it.
    pub fn undone_by(
        &self,
        call: Node<'a>,
        references: &[&Reference<'a>],
    ) -> Vec<Option<Change<'a>>> {
        let known: Vec<_> = references
            .iter()
            .map(|reference| self.context.known_about(reference))
            .collect();
        let mut found = vec![None; references.len()];
        // Most calls change nothing that matters, and finding out what else they run takes long.
        let run = OnceCell::new();
        let runs = |nodes: &[Node<'a>]| {
            let run = run.get_or_init(|| Run::of(self.context, call));
            nodes.iter().all(|&node| node == call || run.has(node))
        };
        let mut look = |change: &Change<'a>, node: Option<Node<'a>>| {
            for (index, reference) in references.iter().enumerate() {
                let is_new = found[index].is_none() && change.undoes(reference, known[index]);
                if is_new && runs(&[change.site]) {
                    let is_seen = node.is_none_or(|node| {
                        run.get()
                            .is_some_and(|run: &Run<'a>| run.sees(node, change.root))
                    });
                    if is_seen {
                        found[index] = Some(change.clone());
                    }
                }
            }
        };
        let mut roots: Vec<Root<'a>> = vec![];
        for reference in references {
            if !roots.contains(&reference.root) {
                roots.push(reference.root);
            }
        }
        for change in self.near_changes(call, references) {
            look(&change, None);
        }
        for &root in &roots {
            for FarChange { node, change } in self.far_changes(root).iter() {
                look(change, Some(*node));
            }
        }
        found
    }

    fn add_facts(&self, start: Start<'a>, reference: &Reference<'a>, found: &mut Vec<Change<'a>>) {
        for followed in self.context.facts_from(start) {
            for fact in &followed.facts {
                self.add_change(reference, fact, found);
            }
        }
    }

    /// What happens to the arguments of a call, and to the object of a method. Not all of it happens during the call.
    fn near_changes(&self, call: Node<'a>, wanted: &[&Reference<'a>]) -> Vec<Change<'a>> {
        let context = self.context;
        let mut found = vec![];
        if is_indirect(call) || callee_of(call).is(K::ImportKeyword) {
            return found;
        }
        let is_wanted = |reference: &Reference<'a>| {
            let mut wanted = wanted.iter();
            wanted.any(|wanted| {
                wanted.root == reference.root && are_near(&wanted.steps, &reference.steps)
            })
        };
        let arguments = arguments_of(call).into_iter();
        for argument in arguments.take_while(|argument| !argument.is(K::SpreadElement)) {
            if is_function_literal(unwrap(argument)) || context.is_primitive(argument) {
                continue;
            }
            for source in context.sources_of(argument) {
                let reference = context.reference_of(source.value).filter(is_wanted);
                let start = Start::of(argument).part(&source.place, source.is_new);
                if let (Some(reference), Some(start)) = (reference, start) {
                    self.add_facts(start, &reference, &mut found);
                }
            }
        }
        let callee = unwrap(callee_of(call));
        if !is_property_or_element(callee) || call.is(K::NewExpression) {
            return found;
        }
        let object = callee.expression();
        if let Some(reference) = context.reference_of(object).filter(is_wanted) {
            self.add_facts(Start::of(object), &reference, &mut found);
            if let Some(function) = context.function_written_in_field(callee) {
                let holder = holder_of_this(function);
                let is_same =
                    |node: &Node<'a>| node.is(K::ThisKeyword) && holder_of_this(*node) == holder;
                for this in function.walk(|_| true).filter(is_same) {
                    self.add_facts(Start::of(this), &reference, &mut found);
                }
            }
        }
        found
    }

    /// What functions change that see a variable, or `this`, of the code around them.
    fn far_changes(&self, root: Root<'a>) -> Rc<[FarChange<'a>]> {
        let context = self.context;
        context.shared.narrowed.far.get(root, || {
            let mut all = vec![];
            for node in context.far_uses_of(root) {
                let Some(reference) = context.reference_of(node) else {
                    continue;
                };
                let found = self.changes_at(&reference);
                all.extend(found.into_iter().map(|change| FarChange { node, change }));
            }
            all.into()
        })
    }

    /// What code does to a value where it uses it.
    pub fn changes_at(&self, reference: &Reference<'a>) -> Vec<Change<'a>> {
        let node = reference.node;
        let user = outermost(node).outer();
        let mut found = vec![];
        let (site, puts) = if user.is(K::DeleteExpression) {
            (user, Puts::Nothing)
        } else if !is_target(node) {
            self.add_facts(Start::of(node), reference, &mut found);
            return found;
        } else if user.is(K::BinaryExpression) && unwrap(user.left()) == node {
            // `+=` and `??=` give what they assign.
            let is_plain = user.operator() == K::EqualsToken;
            let value = if is_plain { user.right() } else { user };
            let put = Value::Of(self.context.type_at(value));
            (user, self.puts_of(&[put]))
        } else if is_counted(user) {
            let put = Value::Of(self.context.type_at(user));
            (user, self.puts_of(&[put]))
        } else {
            (node, Puts::Unclear)
        };
        found.push(Change {
            root: reference.root,
            steps: reference.steps.clone(),
            site,
            puts,
        });
        found
    }

    fn puts_of(&self, values: &[Value<'a>]) -> Puts<'a> {
        let program = self.context.program;
        let types: Option<Vec<_>> = values
            .iter()
            .map(|value| match *value {
                Value::Of(value) if std::ptr::eq(value.program(), program) => Some(value),
                // Code of a package has types that cannot be compared with those of the project.
                _ => None,
            })
            .collect();
        types.map_or(Puts::Unclear, Puts::Types)
    }

    fn add_change(&self, reference: &Reference<'a>, fact: &Fact<'a>, found: &mut Vec<Change<'a>>) {
        let steps = [&reference.steps[..], &fact.path].concat();
        let site = fact.site;
        let method = Some(site)
            .filter(|site| site.is(K::CallExpression))
            .map(|site| unwrap(site.expression()))
            .filter(|callee| callee.is(K::PropertyAccessExpression))
            .map_or("", member_name);
        let mut add = |steps: Vec<Step<'a>>, puts: Puts<'a>| {
            found.push(Change {
                root: reference.root,
                steps,
                site,
                puts,
            });
        };
        let with = |step: Step<'a>| [&steps[..], &[step]].concat();
        match &fact.r#use {
            Use::Put(values) => {
                let is_after_all = method == "push" && steps.last() == Some(&Step::Item);
                if !is_after_all {
                    add(steps, self.puts_of(values));
                }
            }
            Use::Remove => add(steps, Puts::Nothing),
            Use::Resize => {
                if method != "push" {
                    add(with(Step::Item), Puts::Unclear);
                }
                add(with(Step::Name("length")), Puts::Unclear);
            }
            Use::Reorder => add(with(Step::Item), Puts::Unclear),
            // Of 25 npm packages, nearly all functions that cannot be followed only read what they get.
            Use::Unknown { .. } | Use::Spread { .. } => {}
        }
    }
}

/// `count++`
fn is_counted(node: Node) -> bool {
    matches!(
        node.kind(),
        K::PrefixUnaryExpression | K::PostfixUnaryExpression
    )
}

impl<'a> Context<'a> {
    /// Where a variable is used, in all files.
    pub fn uses_of_variable(self, declaration: Node<'a>) -> Vec<Node<'a>> {
        let name = name_of_declaration(declaration).filter(|name| name.is(K::Identifier));
        let Some(name) = name else { return vec![] };
        let is_it = |node: &Node<'a>| {
            *node != name
                && self
                    .symbol_of(*node)
                    .and_then(|symbol| symbol.value_declaration())
                    == Some(declaration)
        };
        let is_exported = declaration.combined_modifier_flags() & modifier_flags::EXPORT != 0;
        let own = declaration.file;
        let others = if is_exported {
            self.program.code_files()
        } else {
            &[]
        };
        let others = others
            .iter()
            .filter(|&&file| !std::ptr::eq(file, own) && file.text.as_str().contains(name.text()));
        std::iter::once(own)
            .chain(others.copied())
            .flat_map(|file| {
                let identifiers = self.identifiers_in(file);
                let same = identifiers.get(name.text()).cloned();
                same.unwrap_or_default()
            })
            .filter(is_it)
            .collect()
    }

    /// Where functions use a variable, or `this`, of the code around them.
    fn far_uses_of(self, root: Root<'a>) -> Vec<Node<'a>> {
        let is_far = |node: Node<'a>, declaration: Node<'a>| {
            function_around(node).is_some_and(|function| !is_within(declaration, function))
        };
        match root {
            Root::Variable(declaration) => self
                .uses_of_variable(declaration)
                .into_iter()
                .filter(|&node| is_far(node, declaration))
                .collect(),
            Root::This(holder) => holder
                .walk(|_| true)
                .filter(|&node| {
                    node.is(K::ThisKeyword)
                        && holder_of_this(node) == Some(holder)
                        && function_around(node).is_some_and(|function| function != holder)
                })
                .collect(),
        }
    }
}

impl<'a> Run<'a> {
    /// Whether a function that runs uses a variable of the code around it here.
    fn sees(&self, node: Node<'a>, root: Root<'a>) -> bool {
        let (Root::Variable(outer) | Root::This(outer)) = root;
        self.function_of(node)
            .is_some_and(|function| function != outer && !is_within(outer, function))
    }
}
