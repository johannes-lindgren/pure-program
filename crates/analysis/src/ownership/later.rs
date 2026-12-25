//! Whether code runs before or after other code.

use crate::syntax::{call_in_place};
use super::{is_deferred};
use pure_typescript::{Node, SyntaxKind as K, modifier_flags};

use crate::callees::{is_run_in_place};
use crate::context::Context;
use crate::syntax::{
    find_ancestor, is_class_like, is_first, is_iteration_statement, is_property_or_element,
    is_within, unwrap,
};

/// Whether a call gets both, as in `run(box, box.items)`. It starts when it has all of its arguments.
fn is_passed_with<'a>(reference: Node<'a>, at: Node<'a>) -> bool {
    let parent = reference.outer();
    parent.is(K::CallExpression)
        && parent.arguments().position(reference).is_some()
        && parent
            .arguments()
            .iter()
            .any(|argument| unwrap(argument) == at)
}

/// The object that a variable gets in the statement before this one, if nothing is called in between.
pub fn created_just_before<'a>(declaration: Node<'a>, at: Node<'a>) -> Option<Node<'a>> {
    let value = unwrap(declaration.initializer()?);
    let object = if value.is(K::BinaryExpression) && value.operator() == K::EqualsToken {
        unwrap(value.right())
    } else {
        value
    };
    let list = declaration.outer();
    let statement = list.parent()?;
    let block = statement.parent()?;
    if !object.is(K::ObjectLiteralExpression)
        || !list.is(K::VariableDeclarationList)
        || !statement.is(K::VariableStatement)
        || !block.is(K::Block)
        || list.declarations().iter().last() != Some(declaration)
    {
        return None;
    }
    let next = block
        .statements()
        .get(block.statements().position(statement)? + 1)?;
    let is_next = matches!(next.kind(), K::ExpressionStatement | K::ReturnStatement)
        && is_within(at, next)
        && is_first(at, Some(next));
    is_next.then_some(object)
}

impl<'a> Context<'a> {
    /// The call of a function that only runs once: `const styles = fill();` is the only use of it, and no part of a function or loop.
    fn only_call_of(self, node: Node<'a>) -> Option<Node<'a>> {
        if !node.is(K::FunctionDeclaration)
            || is_deferred(node)
            || node.combined_modifier_flags() & modifier_flags::EXPORT != 0
            || !node.outer().is(K::SourceFile)
        {
            return None;
        }
        let name = node.name()?;
        let references = self.references_to(node);
        let mut uses = references.iter().copied().filter(|&each| each != name);
        let used = uses.next()?;
        let call = used.outer();
        if uses.next().is_some() || !call.is(K::CallExpression) || call.expression() != used {
            return None;
        }
        let is_once = self.symbol_of(name)?.declarations().len() == 1
            && !call.ancestors().any(|outer| {
                outer.kind().is_function_like()
                    || is_class_like(outer)
                    || is_iteration_statement(outer)
            });
        is_once.then_some(call)
    }

    /// Whether a reference to a variable is only reached after some other code that
    /// uses it. Every call of a function has its own variables, so no code around the
    /// function that has the variable matters.
    pub fn is_later(
        self,
        reference: Node<'a>,
        at: Node<'a>,
        run: Node<'a>,
        declaration: Node<'a>,
    ) -> bool {
        if reference.start() < at.end() && !is_passed_with(reference, at) {
            return false;
        }
        let is_outside = |node: Node<'a>| {
            node == run || (node.kind().is_function_like() && is_within(declaration.outer(), node))
        };
        for node in at.ancestors().take_while(|&node| !is_outside(node)) {
            if let Some(call) = self.only_call_of(node) {
                if is_within(reference, node) {
                    continue;
                }
                return self.is_later(reference, call, run, declaration);
            }
            let is_function = node.kind().is_function_like();
            // The next round comes back here.
            let is_repeated = is_iteration_statement(node)
                || (is_function && call_in_place(node).is_none());
            if is_repeated && is_within(reference, node) {
                return false;
            }
            if is_function && !is_run_in_place(node) {
                return false;
            }
        }
        // A function declaration can be called before its place in the file.
        let container = find_ancestor(reference, |node| {
            is_outside(node)
                || (node.is(K::FunctionDeclaration)
                    && !(is_within(at, node) && self.only_call_of(node).is_some()))
        });
        container.is_some_and(is_outside)
    }

    /// The object in `const entry = cache[id] = { items: [] }`, for the statement after it. Later on, the cache gives it to others.
    pub fn just_stored(
        self,
        value: Node<'a>,
        declaration: Node<'a>,
        at: Node<'a>,
    ) -> Option<Node<'a>> {
        if !unwrap(value).is(K::BinaryExpression) || declaration.initializer() != Some(value) {
            return None;
        }
        created_just_before(declaration, at)
            .filter(|_| !self.runs_getter_before(at, declaration))
    }

    /// Whether something may have a getter that runs before this. Not for `items[id].call(entry, entry.items)`, if `items` is a list that is only read.
    fn runs_getter_before(self, at: Node<'a>, declaration: Node<'a>) -> bool {
        find_ancestor(at, |node| node.kind().is_statement())
            .is_none_or(|statement| self.reads_before(statement, at, declaration))
    }

    fn reads_before(self, node: Node<'a>, at: Node<'a>, declaration: Node<'a>) -> bool {
        if node == at || node.start() >= at.start() || node.kind().is_function_like() {
            return false;
        }
        if !is_property_or_element(node) {
            return node
                .children()
                .any(|child| self.reads_before(child, at, declaration));
        }
        let mut object = node;
        while is_property_or_element(object) {
            if object.is(K::ElementAccessExpression)
                && self.reads_before(object.argument_expression(), at, declaration)
            {
                return true;
            }
            object = unwrap(object.expression());
        }
        if !object.is(K::Identifier) {
            return true;
        }
        let owner = self
            .symbol_of(object)
            .and_then(|symbol| symbol.value_declaration());
        owner != Some(declaration) && !owner.is_some_and(|owner| self.is_fixed_list(owner))
    }
}
