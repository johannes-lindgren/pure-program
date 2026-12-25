//! Promises that get a name before something waits for them.

use pure_typescript::{Node, SyntaxKind as K};

use super::callbacks::is_parameter_property;
use super::{ErrorUnit, MAX_DEPTH, is_plain_async, may_be_promise};
use crate::context::Context;
use crate::syntax::{
    find_ancestor, is_assignment_operator, is_class_like, is_const, is_property_or_element,
    is_within, unwrap,
};
use crate::time_limit::OnDrop;

/// Whether both sides of an operator run, from left to right.
fn runs_both(operator: K) -> bool {
    !matches!(
        operator,
        K::AmpersandAmpersandToken
            | K::BarBarToken
            | K::QuestionQuestionToken
            | K::CommaToken
            // These end with `=` too.
            | K::LessThanEqualsToken
            | K::GreaterThanEqualsToken
            | K::EqualsEqualsToken
            | K::EqualsEqualsEqualsToken
            | K::ExclamationEqualsToken
            | K::ExclamationEqualsEqualsToken
    ) && !is_assignment_operator(operator)
}

impl<'a> Context<'a> {
    /// For a promise that gets a name: whether everything that is done with it takes
    /// care of it, and starts with that before anything else can happen. Otherwise,
    /// nothing waits for it if something goes wrong in between:
    /// `const a = load(); const b = load(); await a; await b;`
    pub(super) fn is_handled_by_name(self, declaration: Node<'a>, unit: ErrorUnit<'a>) -> bool {
        let is_fixed = if declaration.is(K::Parameter) {
            declaration.initializer().is_none() && !is_parameter_property(declaration)
        } else {
            is_const(declaration)
        };
        let Some(name) = declaration
            .name()
            .filter(|name| is_fixed && name.is(K::Identifier))
        else {
            return false;
        };
        let followed = &self.shared.errors.followed;
        if followed.borrow().contains(&declaration) || followed.borrow().len() >= MAX_DEPTH {
            return false;
        }
        let references = self.references_to(declaration);
        let is_use = |reference: &Node<'a>| {
            *reference != name
                && find_ancestor(*reference, |node| node.kind().is_type_node()).is_none()
        };
        let uses: Vec<_> = references.iter().copied().filter(is_use).collect();
        let first = uses.iter().copied().min_by_key(|node| node.pos());
        if !first.is_some_and(|first| self.is_reached_from(declaration, first)) {
            return false;
        }
        followed.borrow_mut().insert(declaration);
        let _done = OnDrop(|| {
            followed.borrow_mut().remove(&declaration);
        });
        uses.into_iter()
            .all(|reference| self.is_rejection_caught(reference, unit, false))
    }

    /// Whether the first use surely runs after the promise got its name, with nothing in between that waits, leaves or throws.
    fn is_reached_from(self, declaration: Node<'a>, used: Node<'a>) -> bool {
        let way = Way {
            context: self,
            used,
        };
        if declaration.is(K::Parameter) {
            let function = declaration.outer();
            let is_plain = function.parameters().iter().all(|parameter| {
                parameter.initializer().is_none()
                    && parameter.name().is_some_and(|name| name.is(K::Identifier))
            });
            return match function.body().filter(|_| is_plain) {
                None => false,
                Some(body) if body.is(K::Block) => way.in_statements(body.statements().iter()),
                Some(body) => is_within(used, body) && way.in_expression(body),
            };
        }
        let list = declaration.outer();
        let statement = list.outer();
        if !list.is(K::VariableDeclarationList) || !statement.is(K::VariableStatement) {
            return false;
        }
        let after = |all: pure_typescript::List<'a>, node: Node<'a>| -> Vec<Node<'a>> {
            let start = all.position(node).map_or(0, |index| index + 1);
            all.iter().skip(start).collect()
        };
        let others = after(list.declarations(), declaration);
        if others.iter().any(|&other| is_within(used, other)) {
            return way.in_variables(others.into_iter());
        }
        let block = statement.outer();
        let is_quiet = others
            .iter()
            .filter_map(|other| other.initializer())
            .all(|value| self.is_harmless(value));
        block.is(K::Block)
            && is_quiet
            && way.in_statements(after(block.statements(), statement).into_iter())
    }

    /// Whether code neither waits, leaves nor throws. The only calls in it are of functions that give their errors to a promise.
    fn is_harmless(self, node: Node<'a>) -> bool {
        let kind = node.kind();
        if kind.is_function_like() || kind.is_type_node() {
            return true;
        }
        let is_plain_statement = matches!(
            kind,
            K::VariableStatement
                | K::ExpressionStatement
                | K::FunctionDeclaration
                | K::EmptyStatement
                | K::InterfaceDeclaration
                | K::TypeAliasDeclaration
        );
        if kind.is_statement() && !is_plain_statement {
            return false;
        }
        let may_do_more = matches!(
            kind,
            K::AwaitExpression
                | K::YieldExpression
                | K::NewExpression
                | K::TaggedTemplateExpression
                | K::SpreadElement
                | K::ObjectBindingPattern
                | K::ArrayBindingPattern
        );
        if may_do_more || is_class_like(node) {
            return false;
        }
        // `toString` in `${box}`, or a getter.
        if !self.implicit_calls_in(node).is_empty() {
            return false;
        }
        let is_accessor = |part: Node<'a>| matches!(part.kind(), K::GetAccessor | K::SetAccessor);
        if is_property_or_element(node) && self.has_property_with(node, is_accessor) {
            return false;
        }
        if node.is(K::CallExpression) {
            let targets = self.callee_of(node, None).targets;
            let is_answered = !targets.is_empty()
                && targets.iter().all(|target| {
                    target.function().is_some_and(|target| {
                        !target.is_bound
                            && (is_plain_async(target.declaration)
                                || (self.is_standard_library(target.declaration)
                                    && may_be_promise(self.type_at(node))))
                    })
                });
            if !is_answered {
                return false;
            }
        }
        node.children().all(|child| self.is_harmless(child))
    }
}

/// The way through the code to the first use of a promise.
struct Way<'a> {
    context: Context<'a>,
    used: Node<'a>,
}

impl<'a> Way<'a> {
    fn in_statements(&self, statements: impl Iterator<Item = Node<'a>>) -> bool {
        for statement in statements {
            if is_within(self.used, statement) {
                return self.in_statement(statement);
            }
            if !self.context.is_harmless(statement) {
                return false;
            }
        }
        false
    }

    fn in_statement(&self, statement: Node<'a>) -> bool {
        match statement.kind() {
            K::Block => self.in_statements(statement.statements().iter()),
            K::TryStatement => {
                let block = statement.try_block();
                is_within(self.used, block) && self.in_statements(block.statements().iter())
            }
            K::VariableStatement => {
                self.in_variables(statement.declaration_list().declarations().iter())
            }
            K::ExpressionStatement | K::ReturnStatement => statement
                .try_expression()
                .is_some_and(|expression| self.in_expression(expression)),
            _ => false,
        }
    }

    fn in_variables(&self, all: impl Iterator<Item = Node<'a>>) -> bool {
        for initializer in all.filter_map(|variable| variable.initializer()) {
            if is_within(self.used, initializer) {
                return self.in_expression(initializer);
            }
            if !self.context.is_harmless(initializer) {
                return false;
            }
        }
        false
    }

    /// From the inside to the outside. What is on the left goes first.
    fn in_expression(&self, expression: Node<'a>) -> bool {
        let mut node = self.used;
        while node != expression {
            let parent = node.outer();
            let is_passed_on = match parent.kind() {
                K::AwaitExpression
                | K::VoidExpression
                | K::ArrayLiteralExpression
                | K::PropertyAccessExpression
                | K::CallExpression => true,
                K::BinaryExpression => runs_both(parent.operator()),
                _ => unwrap(parent) == unwrap(node),
            };
            if !is_passed_on {
                return false;
            }
            let before: Vec<Node<'a>> = match parent.kind() {
                K::BinaryExpression => vec![parent.left()],
                K::ArrayLiteralExpression => parent.elements().iter().collect(),
                K::CallExpression => std::iter::once(parent.expression())
                    .chain(parent.arguments().iter())
                    .collect(),
                _ => vec![],
            };
            let is_quiet = before
                .into_iter()
                .filter(|other| other.end() <= node.pos())
                .all(|other| self.context.is_harmless(other));
            if !is_quiet {
                return false;
            }
            node = parent;
        }
        true
    }
}
