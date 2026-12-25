//! Whose object an expression is, by its syntax.

use super::is_pattern_target;
use super::this::is_in_generator;
use crate::syntax::call_in_place;
use std::rc::Rc;

use pure_typescript::{List, Node, SyntaxKind as K, Visit};

use super::{Owners, Question, created};
use crate::callees::{Given, is_loop_variable};
use crate::context::Context;
use crate::effects::ValueEffects;
use crate::syntax::{
    assignment_targets, function_around, is_function_literal, is_property_or_element, is_within,
    unwrap,
};

pub fn is_named(node: Node, name: &str) -> bool {
    node.is(K::Identifier) && node.text() == name
}

fn is_assignment(node: Node) -> bool {
    node.is(K::BinaryExpression) && node.operator() == K::EqualsToken
}

/// Whether no code can run for this argument. Besides calls, there are getters,
/// setters, `toString` and iterators, so only what is written here is accepted:
/// `(mod = { exports: {} }).exports`, names, fixed values and functions.
fn is_plain_argument(argument: Node) -> bool {
    let node = unwrap(argument);
    match node.kind() {
        K::Identifier | K::ThisKeyword | K::NullKeyword | K::TrueKeyword | K::FalseKeyword => true,
        kind if kind.is_literal_expression() => true,
        _ if is_function_literal(node) => true,
        K::VoidExpression => is_plain_argument(node.expression()),
        K::ArrayLiteralExpression => node.elements().iter().all(is_plain_argument),
        K::ObjectLiteralExpression => node.properties().iter().all(|property| {
            let is_fixed_name = property.name().is_some_and(|name| {
                !name.is(K::ComputedPropertyName) && name.text() != "__proto__"
            });
            is_fixed_name
                && match property.kind() {
                    K::ShorthandPropertyAssignment | K::MethodDeclaration => true,
                    K::PropertyAssignment => property.initializer().is_some_and(is_plain_argument),
                    _ => false,
                }
        }),
        K::BinaryExpression => {
            is_assignment(node)
                && unwrap(node.left()).is(K::Identifier)
                && is_plain_argument(node.right())
        }
        // A property of an object that is written right here, which has no getters.
        K::PropertyAccessExpression => {
            let object = unwrap(node.expression());
            object.is(K::BinaryExpression)
                && unwrap(object.right()).is(K::ObjectLiteralExpression)
                && is_plain_argument(object)
        }
        _ => false,
    }
}

impl<'a> Context<'a> {
    /// What a variable is because of a statement right before this one, or before one
    /// that this is in: `props` in `if (key) { props = {}; for (name in box) props[name] = box[name]; }`.
    /// Nothing else may give it another value on the way there.
    fn set_in_block(self, node: Node<'a>, declaration: Node<'a>) -> Option<Node<'a>> {
        if !matches!(declaration.kind(), K::Parameter | K::VariableDeclaration)
            || !declaration.name()?.is(K::Identifier)
            || !self
                .assignments_in(declaration.file)
                .variables
                .contains_key(&declaration)
        {
            return None;
        }
        let container = function_around(node);
        let is_target = |&reference: &Node<'a>| {
            let mut part = reference;
            while part.outer().kind().is_expression() && unwrap(part.outer()) == reference {
                part = part.outer();
            }
            is_pattern_target(reference)
                || assignment_targets(part.outer())
                    .into_iter()
                    .any(|target| unwrap(target) == reference)
        };
        let targets: Vec<_> = self
            .references_to(declaration)
            .iter()
            .copied()
            .filter(is_target)
            .collect();
        // Another function can run at any time.
        if function_around(declaration) != container
            || targets
                .iter()
                .any(|&target| function_around(target) != container)
        {
            return None;
        }
        let is_set_in = |part: Node<'a>| targets.iter().any(|&target| is_within(target, part));
        for part in node.ancestors() {
            if Some(part) == container {
                return None;
            }
            let parent = part.parent()?;
            let is_block = matches!(
                parent.kind(),
                K::Block | K::SourceFile | K::CaseClause | K::DefaultClause
            );
            if !is_block || !part.kind().is_statement() {
                continue;
            }
            if is_set_in(part) {
                return None;
            }
            let statements: Vec<_> = parent
                .statements()
                .iter()
                .take_while(|&each| each != part)
                .collect();
            let Some(before) = statements.into_iter().rev().find(|&each| is_set_in(each)) else {
                continue;
            };
            let assignment = Some(before)
                .filter(|before| before.is(K::ExpressionStatement))
                .map(|before| unwrap(before.expression()))
                .filter(|&assignment| is_assignment(assignment))?;
            let target = targets
                .iter()
                .copied()
                .find(|&target| is_within(target, before));
            let is_set =
                Some(unwrap(assignment.left())) == target && !is_set_in(assignment.right());
            return is_set.then(|| assignment.right());
        }
        None
    }

    /// The object that a variable was set to by an argument that goes before, which
    /// is how bundlers write a CommonJS module: `run((mod = { exports: {} }).exports, mod)`.
    fn assigned_just_before(self, node: Node<'a>, declaration: Node<'a>) -> Option<Node<'a>> {
        let call = node.parent().filter(|call| call.is(K::CallExpression))?;
        let before: Vec<_> = match call.arguments().position(node) {
            Some(index) => call.arguments().iter().take(index).collect(),
            None => vec![],
        };
        // Nothing may set it to something else after that.
        let is_set = |argument: Node<'a>| {
            let mut is_found = false;
            argument.visit(&mut |part| {
                is_found = is_found
                    || assignment_targets(part).into_iter().any(|target| {
                        let target = unwrap(target);
                        target.is(K::Identifier) && target.code() == node.text()
                    });
                if is_found {
                    Visit::Skip
                } else {
                    Visit::Continue
                }
            });
            is_found
        };
        if before.iter().filter(|&&argument| is_set(argument)).count() != 1
            || !before.iter().all(|&argument| is_plain_argument(argument))
        {
            return None;
        }
        before.into_iter().find_map(|argument| {
            let mut part = unwrap(argument);
            while part.is(K::PropertyAccessExpression) {
                part = unwrap(part.expression());
            }
            if !is_assignment(part) {
                return None;
            }
            let (target, value) = (unwrap(part.left()), unwrap(part.right()));
            let is_it = target.is(K::Identifier)
                && self.symbol_of(target)?.value_declaration() == Some(declaration)
                && value.is(K::ObjectLiteralExpression);
            is_it.then_some(value)
        })
    }

    /// Whether this is a parameter of a function, or something inside of it: `api.items` in `(api) => ...`.
    fn is_part_of_parameter(self, expression: Node<'a>, run: Node<'a>) -> bool {
        let mut node = unwrap(expression);
        while is_property_or_element(node) {
            node = unwrap(node.expression());
        }
        if !node.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        declaration.is_some_and(|mut whole| {
            while whole.is(K::BindingElement) {
                whole = whole.outer().outer();
            }
            whole.is(K::Parameter) && whole.outer() == run
        })
    }

    /// What a function gets from the wrapper that it is passed to, as `exports` in
    /// `(function (factory) { factory({}); })(function (exports) { ... })`. Only if
    /// the wrapper does nothing else with it than calling it.
    fn passed_by_wrapper(self, parameter: Node<'a>) -> Option<Vec<Node<'a>>> {
        let function = parameter.outer();
        let call = function.parent()?;
        let has_spread = |arguments: List<'a>, count: usize| {
            arguments
                .iter()
                .take(count)
                .any(|each| each.is(K::SpreadElement))
        };
        if !is_function_literal(function)
            || parameter.dot_dot_dot_token().is_some()
            || !call.is(K::CallExpression)
            || has_spread(call.arguments(), usize::MAX)
        {
            return None;
        }
        let wrapper = unwrap(call.expression());
        if !is_function_literal(wrapper) || call_in_place(wrapper) != Some(call) {
            return None;
        }
        let to = wrapper
            .parameters()
            .get(call.arguments().position(function)?)?;
        if to.dot_dot_dot_token().is_some()
            || to.initializer().is_some()
            || !to.name()?.is(K::Identifier)
            || self.uses_arguments(wrapper)
        {
            return None;
        }
        let index = function.parameters().position(parameter)?;
        let mut passed = vec![];
        for &reference in self.references_to(to).iter() {
            if to.name() == Some(reference) {
                continue;
            }
            let parent = reference.outer();
            if !parent.is(K::CallExpression)
                || parent.expression() != reference
                || has_spread(parent.arguments(), index + 1)
            {
                return None;
            }
            // Without an argument, there is no object to change.
            passed.extend(parent.arguments().get(index));
        }
        Some(passed)
    }
}

impl<'a> Question<'a, '_> {
    pub fn owners_of_node(&self, node: Node<'a>) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        match node.kind() {
            K::ObjectLiteralExpression | K::ArrayLiteralExpression => return created(),
            K::NewExpression => return self.owners_of_instance(node),
            // There is no object to change.
            K::NullKeyword => return created(),
            kind if kind.is_literal_expression() || is_named(node, "undefined") => {
                return created();
            }
            // Functions are objects too: `Component.displayName = "Component"`.
            K::ClassExpression => return created(),
            _ if is_function_literal(node) => return created(),
            _ => {}
        }
        if context.is_exports(node) {
            if run != node.file.root() {
                return None;
            }
            // Assigning to `module.exports` does not change what `exports` is.
            let is_of_name = is_named(node, "exports");
            let assignments = context.assignments_in(node.file);
            let mut assigned = assignments
                .exports
                .iter()
                .copied()
                .filter(|value| {
                    !is_of_name || !context.is_module_exports(unwrap(value.outer().left()))
                })
                .peekable();
            return if assigned.peek().is_some() {
                self.all_owners(assigned)
            } else {
                created()
            };
        }
        match node.kind() {
            K::ThisKeyword | K::SuperKeyword => context.owners_of_this(node, run),
            K::ConditionalExpression => self.all_owners([node.when_true(), node.when_false()]),
            K::BinaryExpression => match node.operator() {
                // For `&&`, if the left side is not an object, changing it does nothing.
                K::EqualsToken | K::CommaToken | K::AmpersandAmpersandToken => {
                    self.owners(node.right())
                }
                K::BarBarToken
                | K::QuestionQuestionToken
                | K::BarBarEqualsToken
                | K::QuestionQuestionEqualsToken => self.all_owners([node.left(), node.right()]),
                _ => None,
            },
            K::CallExpression => self.owners_of_result(node),
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                self.owners_of_property(node)
            }
            K::Identifier => self.owners_of_name(node),
            _ => None,
        }
    }

    fn owners_of_name(&self, node: Node<'a>) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let declaration = context.symbol_of(node)?.value_declaration()?;
        let set = context
            .assigned_just_before(node, declaration)
            .or_else(|| context.set_in_block(node, declaration));
        if let Some(set) = set {
            return self.owners(set);
        }
        let others = || {
            let assignments = context.assignments_in(declaration.file);
            assignments
                .variables
                .get(&declaration)
                .cloned()
                .unwrap_or_default()
        };
        match declaration.kind() {
            K::FunctionDeclaration | K::ClassDeclaration => {
                if !is_within(declaration.outer(), run) {
                    return None;
                }
                let others = others();
                if others.is_empty() {
                    return created();
                }
                let others: Option<Vec<_>> = others.into_iter().collect();
                return self.all_owners(others?);
            }
            K::Parameter => return self.owners_of_parameter(declaration),
            K::BindingElement => {
                if let Some(given) = self.owners_of_given(node) {
                    return Some(given);
                }
                if !is_within(declaration, run) || is_in_generator(declaration) {
                    return None;
                }
                // `group` in `for (const [name, group] of Object.entries(styles))`
                if let Some(styles) = context.object_of_entry(declaration) {
                    return self
                        .answer_once(declaration, || self.owners_inside(styles, node, None));
                }
                // `rest` in `const { name, ...rest } = item` is a new object.
                let is_rest = declaration.dot_dot_dot_token().is_some()
                    && declaration.name()?.is(K::Identifier);
                return if is_rest && others().is_empty() {
                    created()
                } else {
                    None
                };
            }
            _ => {}
        }
        if !declaration.is(K::VariableDeclaration)
            || !is_within(declaration, run)
            || is_in_generator(declaration)
        {
            return None;
        }
        if is_loop_variable(declaration) {
            let list = declaration.outer().outer().expression();
            return self.owners_inside(list, node, None);
        }
        // Everything that uses the variable has the same answer. Without this, `text = trim(text)` a few times would take forever.
        self.answer_once(declaration, || {
            self.all_owners(context.values_of(node, declaration)?)
        })
    }

    fn owners_of_parameter(&self, parameter: Node<'a>) -> Owners<'a> {
        let assignments = self.context.assignments_in(parameter.file);
        let assigned = assignments.variables.get(&parameter);
        let mut others: Vec<_> = assigned
            .into_iter()
            .flatten()
            .copied()
            .collect::<Option<_>>()?;
        if !parameter.name()?.is(K::Identifier) {
            return None;
        }
        others.extend(parameter.initializer());
        let own = self.owners_of_passed(parameter)?;
        if others.is_empty() {
            return Some(own);
        }
        let rest = self.all_owners(others)?;
        Some(Rc::new(own.iter().chain(rest.iter()).copied().collect()))
    }

    /// The same without what else is assigned to the parameter.
    fn owners_of_passed(&self, parameter: Node<'a>) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let function = parameter.outer();
        let is_rest = parameter.dot_dot_dot_token().is_some();
        // `(function (Action) { ... })(Action || (Action = {}))`
        if let Some(call) = call_in_place(function).filter(|_| function != run) {
            if is_rest {
                return created();
            }
            let index = function.parameters().position(parameter)?;
            let mut passed = call.arguments().iter().take(index + 1);
            if passed.any(|each| each.is(K::SpreadElement)) {
                return None;
            }
            // Without an argument, there is no object to change.
            return match call.arguments().get(index) {
                Some(argument) => self.owners(argument),
                None => created(),
            };
        }
        let call = function.parent().filter(|call| {
            function.parameters().first() == Some(parameter)
                && call.is(K::CallExpression)
                && call.arguments().first() == Some(function)
        });
        if let Some(results) = call.and_then(|call| context.results_of_reduce(call)) {
            return self.all_owners(results);
        }
        if let Some(list) = context.list_of_callback(parameter) {
            return self.owners_inside(list, parameter.name()?, None);
        }
        if let Some(given) = self.owners_of_given(parameter.name()?) {
            return Some(given);
        }
        if function != run
            && let Some(passed) = context.passed_by_wrapper(parameter)
        {
            return self.all_owners(passed);
        }
        // A rest parameter is a new list.
        if is_rest {
            created()
        } else {
            Some(Rc::new([parameter].into_iter().collect()))
        }
    }

    /// For something that a described function gives: its entry can say whose object it is.
    pub fn owners_of_given(&self, node: Node<'a>) -> Owners<'a> {
        let &Self { context, run, .. } = self;
        let mut all = vec![];
        for item in context.given_for(node, self.env.as_ref())?.iter() {
            let Given::Value(called, given) = item else {
                return None;
            };
            // What this run did not ask for or get itself is not its own.
            let is_called_here = is_within(called.call, run);
            if !is_called_here && !context.is_part_of_parameter(node, run) {
                return None;
            }
            let entry = match given {
                ValueEffects::New | ValueEffects::Primitive => continue,
                ValueEffects::Object(entry) if entry.new == Some(true) => continue,
                ValueEffects::Object(entry) if is_called_here => entry,
                _ => return None,
            };
            let own = Self {
                context: called.context,
                env: called.env.clone(),
                ..self.clone()
            };
            for argument in called.arguments_given(&[entry.param?]) {
                all.extend(own.owners(argument?)?.iter().copied());
            }
        }
        Some(Rc::new(all.into_iter().collect()))
    }
}
