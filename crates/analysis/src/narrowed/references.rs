//! Expressions that TypeScript remembers checks of, such as `user.name` and `list[0]`.

use std::ops::Range;

use pure_typescript::{File, Node, SyntaxKind as K, Type, symbol_flags, type_flags};

use crate::context::Context;
use crate::ownership::is_pattern_target;
use crate::syntax::{
    assignment_targets, is_class_like, is_const, is_property_or_element, outermost, unwrap,
};
use crate::widened::places::{Step, parts_of, types_at};

/// Values with nothing inside that can change.
const PLAIN: u32 = type_flags::STRING_LIKE
    | type_flags::NUMBER_LIKE
    | type_flags::BIG_INT_LIKE
    | type_flags::BOOLEAN_LIKE;

/// What an expression starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root<'a> {
    /// What declares the variable.
    Variable(Node<'a>),
    /// `this` in this function or class.
    This(Node<'a>),
}

#[derive(Clone, Debug)]
pub struct Reference<'a> {
    pub node: Node<'a>,
    pub root: Root<'a>,
    pub steps: Vec<Step<'a>>,
    /// The code of each step, after that of the root: `["user", ".name"]`.
    parts: Vec<String>,
    /// The code of the root, if a content mapper made something else of it, such as `user.value` in a template of Vue.
    made_root: Option<&'a str>,
}

/// What TypeScript knows about a value at one place.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub r#type: Type<'a>,
    /// Whether it only knows that there is something, out of everything that it can be.
    pub is_only_there: bool,
}

impl<'a> Reference<'a> {
    /// The objects that each step starts at.
    pub fn holders(&self) -> Vec<Node<'a>> {
        let node = self.node;
        let mut found = vec![];
        let mut next = if is_property_or_element(node) {
            Some(unwrap(node.expression()))
        } else if self.steps.is_empty() {
            None
        } else {
            // `const { name } = user`
            node.ancestors()
                .find(|around| around.is(K::VariableDeclaration))
                .and_then(Node::initializer)
                .map(unwrap)
        };
        while let Some(holder) = next {
            found.push(holder);
            next = is_property_or_element(holder).then(|| unwrap(holder.expression()));
        }
        found.reverse();
        found
    }

    /// A property without the object that has it.
    pub fn of_property(node: Node<'a>) -> Self {
        Self {
            node,
            root: Root::This(node),
            steps: vec![],
            parts: vec![],
            made_root: None,
        }
    }

    pub fn text(&self) -> String {
        self.parts.concat()
    }

    /// The code of it that TypeScript reads.
    pub fn made_text(&self) -> String {
        let root = self.made_root.unwrap_or(&self.parts[0]);
        root.to_owned() + &self.parts[1..].concat()
    }

    /// The code of only the first steps.
    pub fn text_until(&self, steps: usize) -> String {
        self.parts[..=steps].concat()
    }
}

/// The function or class that `this` belongs to.
pub fn holder_of_this(node: Node<'_>) -> Option<Node<'_>> {
    node.ancestors().skip(1).find(|around| {
        is_class_like(*around) || (around.kind().is_function_like() && !around.is(K::ArrowFunction))
    })
}

fn is_variable(declaration: Node) -> bool {
    matches!(
        declaration.kind(),
        K::VariableDeclaration | K::Parameter | K::BindingElement
    )
}

pub fn has_nothing(r#type: Type) -> bool {
    r#type
        .members()
        .iter()
        .any(|part| part.has_flags(type_flags::UNDEFINED | type_flags::VOID | type_flags::NULL))
}

fn has_undefined(r#type: Type) -> bool {
    r#type
        .members()
        .iter()
        .any(|part| part.has_flags(type_flags::UNDEFINED | type_flags::VOID))
}

/// Whether something is written to it here, and not read.
pub fn is_target(node: Node) -> bool {
    let whole = outermost(node);
    whole.parent().is_some_and(|user| {
        assignment_targets(user)
            .into_iter()
            .any(|target| unwrap(target) == node)
            || is_pattern_target(whole)
    })
}

impl<'a> Context<'a> {
    pub fn reference_of(self, expression: Node<'a>) -> Option<Reference<'a>> {
        let node = unwrap(expression);
        let mut found = match node.kind() {
            K::ThisKeyword => Reference {
                node,
                root: Root::This(holder_of_this(node)?),
                steps: vec![],
                parts: vec!["this".to_owned()],
                made_root: None,
            },
            K::Identifier => {
                let declaration = self.symbol_of(node)?.value_declaration()?;
                Reference {
                    node,
                    root: Root::Variable(Some(declaration).filter(|each| is_variable(*each))?),
                    steps: vec![],
                    parts: vec![node.text().to_owned()],
                    made_root: node.is_wrapped_name().then(|| {
                        let Range { start, end } = node.made_range();
                        node.file.text.slice(start, end)
                    }),
                }
            }
            _ if is_property_or_element(node) => {
                let mut found = self.reference_of(node.expression())?;
                found.steps.push(Step::of_access(self, node));
                found.parts.push(if node.is(K::PropertyAccessExpression) {
                    format!(".{}", node.name()?.code())
                } else {
                    format!("[{}]", node.argument_expression().code())
                });
                found
            }
            _ => return None,
        };
        found.node = node;
        Some(found)
    }

    /// Everything that is read in a file at a place where TypeScript knows more about it than its declaration says.
    pub fn checked_references(self, file: &'a File) -> Vec<Reference<'a>> {
        let is_read = |node: Node<'a>| {
            if is_property_or_element(node) {
                return !is_target(node);
            }
            if !node.is(K::Identifier) {
                return false;
            }
            let parent = node.outer();
            (parent.kind().is_expression()
                || parent.kind().is_statement()
                || matches!(
                    parent.kind(),
                    K::VariableDeclaration
                        | K::PropertyAssignment
                        | K::PropertyDeclaration
                        | K::Parameter
                        | K::BindingElement
                        | K::ShorthandPropertyAssignment
                        | K::SpreadAssignment
                        | K::TemplateSpan
                        | K::CaseClause
                        | K::JsxExpression
                        | K::JsxSpreadAttribute
                ))
                && !(parent.is(K::PropertyAccessExpression) && parent.name() == Some(node))
                && (parent.is(K::ShorthandPropertyAssignment)
                    || !matches!(
                        parent.kind(),
                        K::VariableDeclaration
                            | K::PropertyAssignment
                            | K::PropertyDeclaration
                            | K::Parameter
                            | K::BindingElement
                    )
                    || parent.initializer() == Some(node))
                && !is_target(node)
        };
        file.root()
            .walk(|_| true)
            .flat_map(|node| {
                if node.is(K::VariableDeclaration) {
                    return self.references_in_pattern(node);
                }
                let is_checked = is_read(node) && self.knows_more(node);
                let found = is_checked.then(|| self.reference_of(node)).flatten();
                found.into_iter().collect()
            })
            .collect()
    }

    /// `const { name } = user` reads `user.name`.
    fn references_in_pattern(self, variable: Node<'a>) -> Vec<Reference<'a>> {
        let pattern = variable
            .name()
            .filter(|name| name.is(K::ObjectBindingPattern));
        let object = variable
            .initializer()
            .and_then(|value| self.reference_of(value));
        let (Some(pattern), Some(object)) = (pattern, object) else {
            return vec![];
        };
        let holder = self.type_at(object.node);
        let to_reference = |element: Node<'a>| {
            let name = element.name().filter(|name| name.is(K::Identifier))?;
            if element.dot_dot_dot_token().is_some() || element.initializer().is_some() {
                return None;
            }
            let key = element.property_name().unwrap_or(name);
            let step = key.is(K::Identifier).then(|| Step::of_name(self, key))?;
            if !self.knows_more_of(self.type_at(name), holder, step) {
                return None;
            }
            let mut found = object.clone();
            found.node = name;
            found.steps.push(step);
            found.parts.push(format!(".{}", key.text()));
            Some(found)
        };
        pattern.elements().iter().filter_map(to_reference).collect()
    }

    /// Whether the type of a value is not the one that it is declared with.
    fn knows_more(self, node: Node<'a>) -> bool {
        let known = self.type_at(node);
        if known.is_any() {
            return false;
        }
        if node.is(K::Identifier) {
            return self.symbol_of(node).is_some_and(|symbol| {
                // Only looking for the declaration can mean reading another file.
                symbol.has_flags(symbol_flags::VARIABLE)
                    && symbol.value_declaration().is_some_and(is_variable)
                    && self.is_less(symbol.r#type(), known)
            });
        }
        // The type has a private field under another name.
        let private = node
            .name()
            .filter(|name| name.is(K::PrivateIdentifier))
            .and_then(|name| self.symbol_at(name));
        if let Some(field) = private {
            return self.is_less(field.r#type(), known)
                || field.has_flags(symbol_flags::OPTIONAL) && !has_undefined(known);
        }
        let step = Step::of_access(self, node);
        self.knows_more_of(known, self.type_at(node.expression()), step)
    }

    fn knows_more_of(self, known: Type<'a>, holder: Type<'a>, step: Step<'a>) -> bool {
        let is_less = |declared: Type<'a>| self.is_less(declared, known);
        let is_there = !has_undefined(known);
        parts_of(holder)
            .into_iter()
            .filter(|part| !part.is_any())
            .any(|part| {
                let property = match step {
                    Step::Name(name) | Step::ItemAt(name) => part.property(name),
                    _ => None,
                };
                if let Some(property) = property {
                    return (is_there && property.has_flags(symbol_flags::OPTIONAL))
                        || is_less(property.r#type());
                }
                let index = part
                    .number_index_type()
                    .or_else(|| part.string_index_type());
                index.is_some_and(|index| is_there || is_less(index))
            })
    }

    /// Whether the declared type of a value allows more than what is known about it.
    fn is_less(self, declared: Type<'a>, known: Type<'a>) -> bool {
        if declared == known || declared.is_any() || known.is_any() {
            return false;
        }
        // Comparing types that depend on others can take very long.
        if declared.has_flags(type_flags::INSTANTIABLE) {
            return has_nothing(declared.apparent()) && !has_nothing(known.apparent());
        }
        if declared.is_union() {
            let (all, parts) = (declared.members(), known.members());
            if parts.iter().all(|part| all.contains(part)) {
                return parts.len() < all.len();
            }
        }
        !self.program.is_assignable(declared, known)
    }

    pub fn known_about(self, reference: &Reference<'a>) -> Known<'a> {
        let r#type = self.type_at(reference.node);
        let declared = match reference.steps.last() {
            Some(step) => {
                let holder = reference
                    .holders()
                    .last()
                    .map(|&holder| self.type_at(holder));
                holder.map_or(vec![], |holder| types_at(&[holder], &[*step]))
            }
            None => {
                let symbol = self.symbol_of(reference.node);
                symbol.map(|symbol| symbol.r#type()).into_iter().collect()
            }
        };
        let known = r#type.members();
        let mut parts = declared.iter().flat_map(|each| each.members());
        Known {
            r#type,
            is_only_there: !declared.is_empty()
                && !has_nothing(r#type)
                && parts.all(|part| has_nothing(part) || known.contains(&part)),
        }
    }

    /// Whether no other code can change what is known about a value: a variable that never gets another one,
    /// with nothing inside that tells which one of several types it has.
    pub fn is_fixed(self, reference: &Reference<'a>) -> bool {
        let Root::Variable(variable) = reference.root else {
            return false;
        };
        let is_kind = |part: &Type<'a>| !part.has_flags(PLAIN);
        reference.steps.is_empty()
            && (is_const(variable) || !self.has_assignments(variable))
            && self.symbol_of(reference.node).is_some_and(|symbol| {
                let declared = symbol.r#type();
                let is_own = |part| declared.members().contains(part);
                // A guard can tell more about what is inside.
                self.type_at(reference.node).members().iter().all(is_own)
                    && parts_of(declared)
                        .iter()
                        .filter(|part| is_kind(part))
                        .count()
                        < 2
            })
    }
}
