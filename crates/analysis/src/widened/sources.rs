//! Which values an expression gives, and whether others can have them too.

use pure_typescript::{Node, SyntaxKind as K, Type};

use super::places::Step;
use crate::context::Context;
use crate::syntax::{function_around, is_const, is_empty, is_function_literal, unwrap};

/// A value, or a part of one that is written in place: `dogs` in `{ pets: dogs }`.
pub struct Source<'a> {
    pub value: Node<'a>,
    pub from: Type<'a>,
    /// Where it is in the whole value.
    pub place: Vec<Step<'a>>,
    /// Whether nobody else has the object itself. Others can still have what is inside of it.
    pub is_new: bool,
}

impl<'a> Context<'a> {
    pub fn sources_of(self, value: Node<'a>) -> Vec<Source<'a>> {
        let mut found = vec![];
        self.add_sources(value, &[], false, &mut found, &mut vec![]);
        found
    }

    fn add_sources(
        self,
        expression: Node<'a>,
        place: &[Step<'a>],
        is_new: bool,
        found: &mut Vec<Source<'a>>,
        seen: &mut Vec<Node<'a>>,
    ) {
        let node = unwrap(expression);
        let after = |step: Step<'a>| [place, &[step]].concat();
        match node.kind() {
            K::ConditionalExpression => {
                self.add_sources(node.when_true(), place, is_new, found, seen);
                self.add_sources(node.when_false(), place, is_new, found, seen);
                return;
            }
            K::BinaryExpression => match node.operator() {
                K::BarBarToken | K::QuestionQuestionToken => {
                    self.add_sources(node.left(), place, is_new, found, seen);
                    self.add_sources(node.right(), place, is_new, found, seen);
                    return;
                }
                K::AmpersandAmpersandToken | K::CommaToken => {
                    self.add_sources(node.right(), place, is_new, found, seen);
                    return;
                }
                _ => {}
            },
            K::ArrayLiteralExpression => {
                for element in node.elements().iter() {
                    match element.kind() {
                        // It copies the items to the same place.
                        K::SpreadElement => {
                            self.add_sources(element.expression(), place, true, found, seen);
                        }
                        K::OmittedExpression => {}
                        _ => self.add_sources(element, &after(Step::Item), false, found, seen),
                    }
                }
                return;
            }
            K::ObjectLiteralExpression => {
                self.add_sources_in_object(node, place, found, seen);
                return;
            }
            _ if is_function_literal(node) || is_empty(node) => return,
            _ => {}
        }
        if self.is_primitive(node) {
            return;
        }
        if let Some(value) = self
            .value_used_once(node)
            .filter(|value| !seen.contains(value))
        {
            seen.push(value);
            self.add_sources(value, place, is_new, found, seen);
            return;
        }
        found.push(Source {
            value: node,
            from: self.declared_type(node),
            place: place.to_vec(),
            is_new: is_new || self.is_made_here(node),
        });
    }

    fn add_sources_in_object(
        self,
        object: Node<'a>,
        place: &[Step<'a>],
        found: &mut Vec<Source<'a>>,
        seen: &mut Vec<Node<'a>>,
    ) {
        let after = |name: Node<'a>| [place, &[Step::of_name(self, name)]].concat();
        for property in object.properties().iter() {
            match property.kind() {
                K::PropertyAssignment => {
                    if let (Some(name), Some(value)) = (property.name(), property.initializer()) {
                        self.add_sources(value, &after(name), false, found, seen);
                    }
                }
                K::ShorthandPropertyAssignment => {
                    if let Some(name) = property.name() {
                        self.add_sources(name, &after(name), false, found, seen);
                    }
                }
                K::SpreadAssignment => {
                    self.add_sources(property.expression(), place, true, found, seen);
                }
                _ => {}
            }
        }
    }

    /// The value of a variable that nothing else uses, so that nobody can see what happens to it.
    fn value_used_once(self, node: Node<'a>) -> Option<Node<'a>> {
        let variable = Some(node)
            .filter(|node| node.is(K::Identifier))
            .and_then(|node| self.symbol_of(node)?.value_declaration())
            .filter(|variable| variable.is(K::VariableDeclaration) && is_const(*variable))?;
        let is_only_here = variable.name()?.is(K::Identifier)
            && std::ptr::eq(variable.file, node.file)
            && variable.combined_modifier_flags() & pure_typescript::modifier_flags::EXPORT == 0
            && self.references_to(variable).len() == 2;
        let value = variable.initializer().filter(|_| is_only_here)?;
        // Its type is the only thing that the variable adds, so the value has to have the same.
        let is_written = matches!(
            unwrap(value).kind(),
            K::ObjectLiteralExpression | K::ArrayLiteralExpression
        );
        is_written.then_some(value)
    }

    /// Whether this is a call that creates an object, and nothing else has it.
    fn is_made_here(self, node: Node<'a>) -> bool {
        if node.is(K::NewExpression) {
            return true;
        }
        let run = function_around(node).unwrap_or(node.file.root());
        node.is(K::CallExpression) && self.is_created_by(run, node)
    }

    /// The type of a value, without what the code before it found out about it: a variable
    /// for one of several kinds of objects can get another one of them.
    fn declared_type(self, node: Node<'a>) -> Type<'a> {
        let known = self.type_at(node);
        let name = match node.kind() {
            K::Identifier => Some(node),
            K::PropertyAccessExpression => node.name(),
            _ => None,
        };
        let symbol = name.and_then(|name| {
            if name == node {
                self.symbol_of(name)
            } else {
                self.symbol_at(name)
            }
        });
        let declared = symbol.map(|symbol| symbol.r#type());
        declared
            .filter(|declared| declared.is_union() && *declared != known)
            .filter(|_| !known.is_any())
            .unwrap_or(known)
    }
}
