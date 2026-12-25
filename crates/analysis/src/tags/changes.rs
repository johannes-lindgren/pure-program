//! Finds where a function changes what it gets.

use indexmap::IndexSet;
use pure_typescript::{Node, SyntaxKind as K};
use rustc_hash::FxBuildHasher;

use super::is_this;
use crate::callees::{Change, extended_by, is_run_in_place};
use crate::context::Context;
use crate::syntax::{assignment_targets, is_property_or_element, is_within, unwrap};

pub struct ArgumentChange<'a> {
    pub site: Node<'a>,
    /// If it changes an object of which the origin is not clear, that counts too, but is not certain.
    pub is_certain: bool,
}

/// Where an object comes from that a function changes.
#[derive(PartialEq, Eq)]
enum Origin {
    Argument,
    Elsewhere,
    Unclear,
}

fn runs_code(node: Node) -> bool {
    if node.kind().is_function_like() {
        return false;
    }
    node.is(K::CallExpression)
        || assignment_targets(node)
            .into_iter()
            .any(|target| is_property_or_element(unwrap(target)))
        || node.children().any(runs_code)
}

impl<'a> Context<'a> {
    /// Whether a function gets anything that can be changed.
    pub fn takes_objects(self, declaration: Node<'a>) -> bool {
        // The declaration of one that is described has no parameters.
        self.effects_in(declaration).is_some()
            || declaration.parameters().iter().any(|parameter| {
                !is_this(parameter)
                    && !parameter
                        .name()
                        .is_some_and(|name| name.is(K::Identifier) && self.is_primitive(name))
            })
    }

    /// Finds a place where a function changes an object that was passed to it, itself
    /// or through the functions that it calls. It may change what is `allowed`, and what
    /// is inside of that.
    pub fn change_of_argument(
        self,
        declaration: Node<'a>,
        reached: impl FnOnce() -> Vec<Node<'a>>,
        allowed: &[Node<'a>],
        may_change_this: bool,
    ) -> Option<ArgumentChange<'a>> {
        if !self.takes_objects(declaration) {
            return None;
        }
        let mut all: IndexSet<Node<'a>, FxBuildHasher> = IndexSet::default();
        all.insert(declaration);
        all.extend(reached());
        let mut unclear: Option<Node<'a>> = None;
        for unit in all {
            if !unit.kind().is_function_like() || unit.body().is_none() {
                continue;
            }
            let own = self.context_of(unit.file);
            for change in own.changes_made_in(unit) {
                let site = match change {
                    Change::Object { object, by } => {
                        let is_harmless = by.is_some_and(|(by, source)| {
                            !own.context_of(by.file).changes(by, source)
                        });
                        let is_allowed = may_change_this
                            && unit == declaration
                            && own.is_inside_this(declaration, object);
                        if is_harmless || is_allowed {
                            continue;
                        }
                        match own.origin_of(declaration, unit, object, allowed) {
                            Origin::Argument => {
                                return Some(ArgumentChange {
                                    site: object,
                                    is_certain: true,
                                });
                            }
                            Origin::Elsewhere => continue,
                            Origin::Unclear => object,
                        }
                    }
                    Change::Callback {
                        declaration: callback,
                        site,
                        is_on_new_object,
                    } => {
                        // What one that is written in place changes is among the changes here.
                        if is_run_in_place(callback) || callback.body().is_none() {
                            continue;
                        }
                        let other = own.context_of(callback.file);
                        let this = (!is_on_new_object).then_some(callback);
                        let mut sources = callback.parameters().iter().chain(this);
                        if !sources.any(|source| other.changes(callback, source)) {
                            continue;
                        }
                        site
                    }
                    Change::Instance { site } => {
                        if !own.do_fields_run_code(site.expression()) {
                            continue;
                        }
                        site
                    }
                };
                unclear.get_or_insert(site);
            }
        }
        unclear.map(|site| ArgumentChange {
            site,
            is_certain: false,
        })
    }

    /// Where an object comes from that `unit` changes while `declaration` runs.
    fn origin_of(
        self,
        declaration: Node<'a>,
        unit: Node<'a>,
        object: Node<'a>,
        allowed: &[Node<'a>],
    ) -> Origin {
        let Some(owners) = self.owners_of(unit, object) else {
            if self.is_primitive(object) || self.is_made_elsewhere(object) {
                return Origin::Elsewhere;
            }
            let parameter = is_within(unit, declaration)
                .then(|| self.parameter_around(declaration, object))
                .flatten();
            return match parameter {
                None => Origin::Unclear,
                // If the function puts something else in an argument, that is not a part of it.
                Some(parameter) if !allowed.contains(&parameter) => Origin::Argument,
                Some(_) if self.keeps_part(declaration, object) => Origin::Elsewhere,
                Some(_) => Origin::Unclear,
            };
        };
        let mut is_unclear = false;
        for &source in owners.iter() {
            let owner = if source.is(K::Parameter) {
                source.outer()
            } else {
                source
            };
            // `this` is not an argument.
            if owner == declaration && source != declaration {
                if allowed.contains(&source) {
                    continue;
                }
                return Origin::Argument;
            }
            // The callers of `unit` are looked at too. What a function around `declaration` got is not an argument of this call.
            if owner != unit && !is_within(declaration, owner) {
                is_unclear = true;
            }
        }
        if is_unclear {
            Origin::Unclear
        } else {
            Origin::Elsewhere
        }
    }

    /// Whether the fields of a class, or of one that it extends, do more than holding a new value.
    fn do_fields_run_code(self, expression: Node<'a>) -> bool {
        let Some(declaration) = self
            .class_of(expression)
            .filter(|declaration| !declaration.file.is_declaration_file())
        else {
            return false;
        };
        declaration.members().iter().any(|member| {
            member.is(K::PropertyDeclaration) && member.initializer().is_some_and(runs_code)
        }) || extended_by(declaration).is_some_and(|base| self.do_fields_run_code(base))
    }
}
