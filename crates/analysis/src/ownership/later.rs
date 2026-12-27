//! Whether code runs before or after other code.

use super::is_deferred;
use crate::syntax::call_in_place;
use pure_typescript::{Node, SyntaxKind as K, modifier_flags};

use crate::callees::is_run_in_place;
use crate::context::Context;
use crate::syntax::{
    assignment_targets, find_ancestor, function_around, is_class_like, is_first,
    is_function_literal, is_iteration_statement, is_property_or_element, is_within, unwrap,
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
    created_before(declaration, at, |_| false)
}

/// The same if all statements in between are like this.
fn created_before<'a>(
    declaration: Node<'a>,
    at: Node<'a>,
    is_harmless: impl Fn(Node<'a>) -> bool,
) -> Option<Node<'a>> {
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
    let after = block.statements().position(statement)? + 1;
    let find_next = |block: Node<'a>, after: usize| {
        let mut left = block.statements().iter().skip(after);
        left.find(|&next| is_within(at, next) || !(is_harmless(next) || only_sets_literals(next)))
    };
    let mut next = find_next(block, after)?;
    if next.is(K::TryStatement) && is_within(at, next.try_block()) {
        next = find_next(next.try_block(), 0)?;
    }
    let is_next = matches!(next.kind(), K::ExpressionStatement | K::ReturnStatement)
        && is_within(at, next)
        && is_first(at, Some(next));
    is_next.then_some(object)
}

/// `var isDone = false;`
fn only_sets_literals(statement: Node) -> bool {
    let is_literal = |variable: Node| {
        variable.name().is_some_and(|name| name.is(K::Identifier))
            && variable.initializer().is_none_or(|value| {
                let value = unwrap(value);
                value.kind().is_literal_expression()
                    || matches!(
                        value.kind(),
                        K::TrueKeyword | K::FalseKeyword | K::NullKeyword
                    )
            })
    };
    statement.is(K::VariableStatement)
        && statement
            .declaration_list()
            .declarations()
            .iter()
            .all(is_literal)
}

/// The value that a variable has for sure if this expression counts as true.
fn assigned_if_true<'a>(
    expression: Node<'a>,
    is_it: &impl Fn(Node<'a>) -> bool,
) -> Option<Node<'a>> {
    let node = unwrap(expression);
    if !node.is(K::BinaryExpression) {
        return None;
    }
    match node.operator() {
        K::EqualsToken if is_it(node.left()) => Some(unwrap(node.right())),
        K::EqualsToken => assigned_if_true(node.right(), is_it),
        K::AmpersandAmpersandToken => {
            assigned_if_true(node.right(), is_it).or_else(|| assigned_if_true(node.left(), is_it))
        }
        _ => None,
    }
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
            let is_repeated =
                is_iteration_statement(node) || (is_function && call_in_place(node).is_none());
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
        created_just_before(declaration, at).filter(|_| !self.runs_getter_before(at, declaration))
    }

    /// The same with statements in between that only put something in that object, as in
    /// `const entry = cache[id] = { box: {} }; entry.a = 1; entry.box.b = 2;`.
    pub fn stored_before(
        self,
        value: Node<'a>,
        declaration: Node<'a>,
        at: Node<'a>,
    ) -> Option<Node<'a>> {
        if !value.is(K::BinaryExpression) || declaration.initializer().map(unwrap) != Some(value) {
            return None;
        }
        let is_own = |place: Node<'a>| {
            let mut object = unwrap(place);
            while object.is(K::PropertyAccessExpression) {
                object = unwrap(object.expression());
            }
            object.is(K::Identifier)
                && self
                    .symbol_of(object)
                    .and_then(|symbol| symbol.value_declaration())
                    == Some(declaration)
        };
        let is_harmless = |statement: Node<'a>| {
            statement.is(K::ExpressionStatement) && {
                let write = unwrap(statement.expression());
                let is_plain = |value: Node<'a>| {
                    value.kind().is_literal_expression()
                        || is_function_literal(value)
                        || is_own(value)
                };
                write.is(K::BinaryExpression)
                    && write.operator() == K::EqualsToken
                    && unwrap(write.left()).is(K::PropertyAccessExpression)
                    && is_own(write.left())
                    && is_plain(unwrap(write.right()))
            }
        };
        created_before(declaration, at, is_harmless)
            .filter(|_| !self.runs_getter_before(at, declaration))
    }

    /// What a variable has at this place, if the condition around it has just assigned that:
    /// `map` in `if (map = maps[0]) { map.set(key, value); }`, or in `(map = maps[0]) && map.set(key, value)`.
    pub fn assigned_before(self, name: Node<'a>, variable: Node<'a>) -> Option<Node<'a>> {
        if !self.has_assignments(variable) || !name.is(K::Identifier) {
            return None;
        }
        let is_it = |target: Node<'a>| {
            let target = unwrap(target);
            target.is(K::Identifier)
                && target.text() == name.text()
                && self
                    .symbol_of(target)
                    .and_then(|symbol| symbol.value_declaration())
                    == Some(variable)
        };
        let mut inner = name;
        for around in name.ancestors().skip(1) {
            if around.kind().is_function_like() || is_class_like(around) {
                return None;
            }
            let condition = match around.kind() {
                K::IfStatement if around.then_statement() == inner => Some(around.expression()),
                K::ConditionalExpression if around.when_true() == inner => Some(around.condition()),
                K::BinaryExpression
                    if around.operator() == K::AmpersandAmpersandToken
                        && around.right() == inner =>
                {
                    Some(around.left())
                }
                _ => None,
            };
            if let Some(value) = condition.and_then(|condition| assigned_if_true(condition, &is_it))
            {
                let count = around
                    .walk(|_| true)
                    .flat_map(assignment_targets)
                    .filter(|&target| is_it(target))
                    .count();
                let is_only = count == 1 && !self.is_assigned_in_other_function(name, variable);
                return is_only.then_some(value);
            }
            inner = around;
        }
        None
    }

    /// Whether a function that could run in between assigns something to a variable of the one around this place.
    fn is_assigned_in_other_function(self, place: Node<'a>, variable: Node<'a>) -> bool {
        let own = function_around(place);
        function_around(variable) != own
            || self.references_to(variable).iter().any(|&reference| {
                function_around(reference) != own
                    && reference
                        .ancestors()
                        .take_while(|outer| !outer.kind().is_function_like())
                        .flat_map(assignment_targets)
                        .any(|target| unwrap(target) == reference)
            })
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
