//! Variables that can lead to the same object.

use std::rc::Rc;

use pure_typescript::{Node, SyntaxKind as K, Visit};
use rustc_hash::FxHashMap;

use super::Set;
use crate::context::Context;
use crate::syntax::{assignment_targets, is_property_or_element, is_within};

/// For each variable, all that are linked to it, also through others.
pub struct Links<'a>(FxHashMap<Node<'a>, Rc<[Node<'a>]>>);

impl<'a> Links<'a> {
    fn new(links: impl IntoIterator<Item = Vec<Node<'a>>>) -> Self {
        let mut group_of: FxHashMap<Node<'a>, usize> = FxHashMap::default();
        let mut groups: Vec<Vec<Node<'a>>> = vec![];
        for link in links {
            let mut own = groups.len();
            groups.push(vec![]);
            for variable in link {
                match group_of.get(&variable).copied() {
                    Some(other) if other == own => {}
                    Some(other) => {
                        // The smaller one moves.
                        let (from, to) = if groups[other].len() > groups[own].len() {
                            (own, other)
                        } else {
                            (other, own)
                        };
                        let moved = std::mem::take(&mut groups[from]);
                        for &each in &moved {
                            group_of.insert(each, to);
                        }
                        groups[to].extend(moved);
                        own = to;
                    }
                    None => {
                        group_of.insert(variable, own);
                        groups[own].push(variable);
                    }
                }
            }
        }
        let groups: Vec<Rc<[Node<'a>]>> = groups.into_iter().map(Rc::from).collect();
        let entries = group_of.into_iter();
        Self(
            entries
                .map(|(variable, group)| (variable, groups[group].clone()))
                .collect(),
        )
    }

    /// These variables, and all that are linked to them.
    pub fn connected(&self, from: impl IntoIterator<Item = Node<'a>>) -> Set<'a> {
        let mut found = Set::default();
        for variable in from {
            if !found.insert(variable) {
                continue;
            }
            if let Some(group) = self.0.get(&variable) {
                found.extend(group.iter().copied());
            }
        }
        found
    }
}

impl<'a> Context<'a> {
    /// The variables of a function that something uses, other than for what is in them that cannot be changed.
    pub(super) fn mentioned_in(self, declaration: Node<'a>, whole: Node<'a>) -> Vec<Node<'a>> {
        let mut found = vec![];
        whole.visit(&mut |node| {
            if node.kind().is_type_node()
                || (node != whole && is_property_or_element(node) && self.is_primitive(node))
            {
                return Visit::Skip;
            }
            if node.is(K::Identifier) {
                let variable = self
                    .variable_used(node)
                    .filter(|&variable| is_within(variable, declaration));
                found.extend(variable.filter(|_| !self.is_primitive(node)));
            }
            Visit::Continue
        });
        found
    }

    /// The variables that can lead to the same object, because of one place in the code: `const same = item`, or `list.push(item)`.
    pub(super) fn links_in(self, declaration: Node<'a>) -> Links<'a> {
        let mut links = vec![];
        declaration.visit(&mut |node| {
            if node.kind().is_type_node() {
                return Visit::Skip;
            }
            let link = if node.is(K::ForOfStatement) {
                let mut link = node
                    .initializer()
                    .map(|variable| self.mentioned_in(declaration, variable))
                    .unwrap_or_default();
                link.extend(self.mentioned_in(declaration, node.expression()));
                link
            } else if matches!(
                node.kind(),
                K::VariableDeclaration | K::CallExpression | K::NewExpression
            ) || !assignment_targets(node).is_empty()
            {
                self.mentioned_in(declaration, node)
            } else {
                return Visit::Continue;
            };
            if link.len() > 1 {
                links.push(link);
            }
            Visit::Continue
        });
        Links::new(links)
    }
}
