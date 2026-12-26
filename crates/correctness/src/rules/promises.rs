//! Promises that nothing waits for, or that are used as if they were the value itself.

use pure_typescript::{
    Node, SyntaxKind as K, Type, modifier_flags, node_flags, symbol_flags, type_flags,
};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{
    around, binary_operator, declared_name, function_around, has_modifier, heritage, inside,
    is_assignment, is_async, is_call_or_new, is_function, is_function_value, logical_operator,
    parameters,
};
use crate::types::{Awaitable, constrained, is_rest, well_known_property};

const MISUSED: &str = "no-misused-promises";
const IGNORED_RESULT: &str = "This function returns a promise, but nothing waits for its result here, so an error in it gets lost.";

/// `return value` in the block of a `try` that handles its errors, or before a resource is closed.
fn runs_code_after(node: Node<'_>) -> bool {
    let mut part = node;
    for outer in node.ancestors().skip(1) {
        if is_function(outer) || outer.is(K::ClassStaticBlockDeclaration) {
            return false;
        }
        let is_in_try = outer.is(K::TryStatement) && outer.try_block() == part;
        let is_before_finally = outer.is(K::TryStatement)
            && outer.catch_clause() == Some(part)
            && outer.finally_block().is_some();
        if is_in_try || is_before_finally || closes_resource(outer, node) {
            return true;
        }
        part = outer;
    }
    false
}

/// Whether a block has `using resource = ...` before a place in it.
fn closes_resource(block: Node<'_>, before: Node<'_>) -> bool {
    let is_using = |list: Node<'_>| {
        list.is(K::VariableDeclarationList)
            && list.has_flags(node_flags::USING)
            && list.end() < before.start()
    };
    match block.kind() {
        K::ForStatement | K::ForOfStatement => block.initializer().is_some_and(is_using),
        K::Block | K::CaseClause | K::DefaultClause => block.statements().iter().any(|statement| {
            statement.is(K::VariableStatement) && is_using(statement.declaration_list())
        }),
        _ => false,
    }
}

/// The values that `a ? b : c` can give.
fn results_of(node: Node<'_>) -> Vec<Node<'_>> {
    let node = inside(node);
    if node.is(K::ConditionalExpression) {
        [node.when_true(), node.when_false()]
            .into_iter()
            .flat_map(results_of)
            .collect()
    } else {
        vec![node]
    }
}

impl<'a> Check<'_, 'a> {
    /// `await 5`
    pub fn awaited(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("await-thenable") }) {
            return;
        }
        let value = self.types.at(inside(node.expression()));
        if self.types.is_awaitable(value) == Awaitable::Never {
            self.report(
                "await-thenable",
                node,
                "This is no promise, so `await` does nothing here. Is a call missing?",
            );
        }
    }

    /// `Promise.all([1, 2])`
    pub fn awaited_list(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("await-thenable") }) {
            return;
        }
        let Some((object, name)) = self.types.called_method(node) else {
            return;
        };
        let is_meant = matches!(name.as_str(), "all" | "allSettled" | "any" | "race")
            && self
                .types
                .is_built_in_named(self.types.constrained_at(object), &["PromiseConstructor"]);
        let Some(list) = node.arguments().first().filter(|_| is_meant) else {
            return;
        };
        let list = inside(list);
        let is_never = |r#type: Type<'a>| self.types.is_awaitable(r#type) == Awaitable::Never;
        let report = |node| {
            self.report(
                "await-thenable",
                node,
                format!("This is no promise, so `Promise.{name}` does not wait for it."),
            );
        };
        if list.is(K::ArrayLiteralExpression) {
            for element in list.elements().iter() {
                let is_value = !element.is(K::OmittedExpression);
                if is_value
                    && self
                        .types
                        .constrained_at(inside(element))
                        .members()
                        .into_iter()
                        .all(is_never)
                {
                    report(inside(element));
                }
            }
            return;
        }
        let parts = self.types.constrained_at(list).members();
        if !parts
            .iter()
            .all(|&part| well_known_property(part, "iterator").is_some())
        {
            return;
        }
        let contains_other = |part: Type<'a>| {
            let values: Vec<Type<'a>> = if part.is_tuple() {
                part.arguments().to_vec()
            } else if part.is_array_like() {
                part.number_index_type().into_iter().collect()
            } else {
                part.arguments().iter().copied().take(1).collect()
            };
            values.into_iter().flat_map(Type::members).any(is_never)
        };
        if parts.into_iter().any(contains_other) {
            report(list);
        }
    }

    fn lacks_symbol(&self, value: Node<'a>, name: &str) -> bool {
        let r#type = self.types.at(value);
        !r#type.is_any()
            && !r#type
                .members()
                .into_iter()
                .any(|part| well_known_property(part, name).is_some())
    }

    /// `for await (const each of list)`
    pub fn for_await(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("await-thenable") }) {
            return;
        }
        let list = inside(node.expression());
        if node.await_modifier().is_some() && self.lacks_symbol(list, "asyncIterator") {
            let r#type = self.types.at(list);
            let has_promises = r#type
                .number_index_type()
                .or_else(|| r#type.arguments().first().copied())
                .is_some_and(|each| self.types.is_thenable(each));
            self.report_range(
                "await-thenable",
                node.start(),
                node.expression().end(),
                if has_promises {
                    "All of these promises have started already, so while one is awaited, nothing handles an error in the next one. Use `await Promise.all(...)`."
                } else {
                    "This gives its values at once, so `await` does nothing here."
                },
            );
        }
    }

    /// `await using file = open()`
    pub fn awaited_resource(&self, value: Node<'a>) {
        if self.is_off(const { Errors::one("await-thenable") }) {
            return;
        }
        let value = inside(value);
        if self.lacks_symbol(value, "asyncDispose") {
            self.report(
                "await-thenable",
                value,
                "This is closed at once, so `await` does nothing here.",
            );
        }
    }

    /// `return load()` in a `try`, whose errors the `catch` does not see.
    pub fn unawaited_return(&self, value: Node<'a>) {
        if self.is_off(const { Errors::one("return-await") }) {
            return;
        }
        if !function_around(value).is_some_and(is_async) {
            return;
        }
        for result in results_of(value) {
            if !result.is(K::AwaitExpression)
                && runs_code_after(result)
                && self.types.is_awaitable(self.types.at(result)) == Awaitable::Always
            {
                self.report(
                    "return-await",
                    result,
                    "The function leaves the block before this promise is done, so the code around does not see its errors. Use `return await`.",
                );
            }
        }
    }

    // Promises that nothing waits for.

    pub fn floating_promise(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-floating-promises") }) {
            return;
        }
        let message = match self.unhandled(node.expression()) {
            None => return,
            Some(Unhandled::Promise) => {
                "Nothing waits for this promise, so an error in it gets lost. Use `await`, or `.catch(...)`, or `void` if that is meant."
            }
            Some(Unhandled::List) => {
                "Nothing waits for these promises, so an error in them gets lost. Use `await Promise.all(...)`, or `void` if that is meant."
            }
            Some(Unhandled::NoHandler) => {
                "What handles the error of this promise is not a function, so it is ignored."
            }
        };
        self.report("no-floating-promises", node, message);
    }

    fn unhandled(&self, node: Node<'a>) -> Option<Unhandled> {
        let node = inside(node);
        let operator = binary_operator(node);
        if operator.is_some_and(is_assignment) {
            return None;
        }
        if operator == Some(K::CommaToken) {
            return self
                .unhandled(node.left())
                .or_else(|| self.unhandled(node.right()));
        }
        let r#type = self.types.at(node);
        if self.is_list_of_promises(r#type) {
            return Some(Unhandled::List);
        }
        if node.is(K::AwaitExpression) || !self.can_be_promise(r#type) {
            return None;
        }
        if node.is(K::ConditionalExpression) {
            return self
                .unhandled(node.when_false())
                .or_else(|| self.unhandled(node.when_true()));
        }
        if logical_operator(node).is_some() {
            return self
                .unhandled(node.left())
                .or_else(|| self.unhandled(node.right()));
        }
        let Some((object, name)) = self.types.called_method(node) else {
            return Some(Unhandled::Promise);
        };
        if name == "finally" {
            return self.unhandled(object);
        }
        let Some(handler) = rejection_handler(node, &name) else {
            return Some(Unhandled::Promise);
        };
        let is_function = !self.types.at(inside(handler)).call_signatures().is_empty();
        (!is_function).then_some(Unhandled::NoHandler)
    }

    fn can_be_promise(&self, r#type: Type<'a>) -> bool {
        !r#type.has_flags(type_flags::PRIMITIVE)
            && r#type
                .apparent()
                .members()
                .into_iter()
                .any(|part| self.types.is_built_in_named(part, &["Promise"]))
    }

    fn is_list_of_promises(&self, r#type: Type<'a>) -> bool {
        let is_meant = |part: Type<'a>| {
            let part = constrained(part);
            part.has_flags(type_flags::OBJECT)
                && (part.is_tuple() || part.is_array())
                && part
                    .arguments()
                    .iter()
                    .any(|&each| self.can_be_promise(each))
        };
        r#type.members().into_iter().any(is_meant)
    }

    // Errors.

    /// `throw "text"`
    pub fn thrown(&self, value: Node<'a>) {
        if self.is_off(const { Errors::one("only-throw-error") }) {
            return;
        }
        let value = inside(value);
        let r#type = self.types.at(value);
        if r#type.has_flags(type_flags::ANY | type_flags::UNKNOWN)
            || self.types.is_built_in_named(r#type, &["Error"])
            || self.is_caught(value)
        {
            return;
        }
        self.report(
            "only-throw-error",
            value,
            format!(
                "This throws a `{}`, which has no message and does not say where it comes from. Throw an `Error`.",
                r#type.text()
            ),
        );
    }

    /// Whether it is the error that a `catch` got, and that is thrown again.
    fn is_caught(&self, value: Node<'a>) -> bool {
        if !value.is(K::Identifier) {
            return false;
        }
        let symbol = self.types.program.symbol_at(value);
        let Some(declaration) = symbol.and_then(|symbol| symbol.value_declaration()) else {
            return false;
        };
        if declaration.outer().is(K::CatchClause) {
            return true;
        }
        let function = declaration.outer();
        if !declaration.is(K::Parameter)
            || declaration.dot_dot_dot_token().is_some()
            || !is_function_value(function)
            || parameters(function).next() != Some(declaration)
        {
            return false;
        }
        let (call, _) = around(function);
        self.types
            .called_method(call)
            .is_some_and(|(object, name)| {
                rejection_handler(call, &name).map(inside) == Some(function)
                    && self.types.is_thenable(self.types.at(object))
            })
    }

    fn is_error(&self, r#type: Type<'a>) -> bool {
        if self.types.is_built_in_named(r#type, &["Error"]) {
            return true;
        }
        // `Readonly<Error>` has no name of its own.
        let is_readonly = r#type
            .alias_symbol()
            .is_some_and(|alias| alias.name() == "Readonly" && self.types.is_built_in(alias));
        if is_readonly {
            let inner = r#type.alias_arguments().first();
            return inner.is_some_and(|&inner| self.is_error(inner));
        }
        if r#type.is_union() {
            r#type.types().iter().all(|&part| self.is_error(part))
        } else {
            r#type.is_intersection() && r#type.types().iter().any(|&part| self.is_error(part))
        }
    }

    fn rejection(&self, call: Node<'a>) {
        if let Some(value) = call.arguments().first() {
            let r#type = self.types.at(inside(value));
            if self.is_error(r#type) {
                return;
            }
        }
        self.report(
            "prefer-promise-reject-errors",
            call,
            "This rejects with something that is not an `Error`, so there is no message, and it is not clear where it comes from.",
        );
    }

    /// `Promise.reject("text")`
    pub fn rejection_of_call(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("prefer-promise-reject-errors") }) {
            return;
        }
        let Some((object, name)) = self.types.called_method(node) else {
            return;
        };
        if name == "reject"
            && self
                .types
                .is_built_in_named(self.types.at(object), &["Promise", "PromiseConstructor"])
        {
            self.rejection(node);
        }
    }

    /// `new Promise((resolve, reject) => reject("text"))`
    pub fn rejection_in_executor(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("prefer-promise-reject-errors") }) {
            return;
        }
        let Some(executor) = node.arguments().first().map(inside) else {
            return;
        };
        if !is_function_value(executor) {
            return;
        }
        let reject = executor.parameters().get(1).and_then(Node::name);
        let Some(reject) = reject.filter(|name| name.is(K::Identifier)) else {
            return;
        };
        let class = self.types.at(inside(node.expression()));
        if !self.types.is_built_in_named(class, &["PromiseConstructor"]) {
            return;
        }
        let (program, name) = (self.types.program, reject.text());
        let is_it = |callee: Node<'a>| {
            callee.is(K::Identifier)
                && callee.text() == name
                && program.symbol_at(callee) == program.symbol_at(reject)
        };
        for call in executor.walk(|_| true) {
            if call.is(K::CallExpression) && is_it(inside(call.expression())) {
                self.rejection(call);
            }
        }
    }

    /// `load().catch((error: Error) => ...)`
    pub fn catch_callback(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("use-unknown-in-catch-callback-variable") }) {
            return;
        }
        let Some((object, name)) = self.types.called_method(node) else {
            return;
        };
        let Some(handler) = rejection_handler(node, &name) else {
            return;
        };
        let functions = functions_in(handler);
        if functions.is_empty() || !self.types.is_thenable(self.types.at(object)) {
            return;
        }
        for function in functions {
            let is_wrong = self
                .types
                .at(function)
                .call_signatures()
                .iter()
                .filter_map(|signature| signature.parameters().first())
                .any(|&first| {
                    let r#type = first.r#type();
                    let r#type = if is_rest(first) {
                        r#type.arguments().first().copied()
                    } else {
                        Some(r#type)
                    };
                    !r#type.is_some_and(|each| each.has_flags(type_flags::UNKNOWN))
                });
            if let Some(parameter) = parameters(function).next().filter(|_| is_wrong) {
                self.report(
                    "use-unknown-in-catch-callback-variable",
                    parameter,
                    "A promise can fail with any value, not only with an error. Give this the type `unknown`, and check it.",
                );
            }
        }
    }

    // Promises in a place that does not expect one.

    /// `if (load())`
    pub fn promise_as_condition(&self, node: Node<'a>, is_condition: bool) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let node = inside(node);
        if !self.checked_conditions.borrow_mut().insert(node) {
            return;
        }
        if let Some(operator) = logical_operator(node) {
            if operator != K::QuestionQuestionToken || is_condition {
                self.promise_as_condition(node.left(), is_condition);
            }
            if is_condition {
                self.promise_as_condition(node.right(), true);
            }
            return;
        }
        let r#type = self.types.at(node);
        if !r#type.has_flags(type_flags::PRIMITIVE | type_flags::NEVER)
            && self.types.is_always_thenable(r#type)
        {
            self.report(
                MISUSED,
                node,
                "A promise is always true as a condition. Put `await` before it.",
            );
        }
    }

    fn gives_promise(&self, value: Node<'a>) -> bool {
        let value = inside(value);
        // Most callbacks are like `(each) => each.name`, whose result is known already.
        if value.is(K::ArrowFunction)
            && value.type_node().is_none()
            && !is_async(value)
            && let Some(result) = value.body().filter(|body| !body.is(K::Block))
        {
            return self.types.is_thenable(self.types.at(inside(result)));
        }
        self.types.returns_thenable(self.types.at(value))
    }

    /// Whether functions of a type give no result, and never a promise.
    fn expects_no_result(&self, r#type: Type<'a>) -> bool {
        let results: Vec<Type<'a>> = r#type
            .members()
            .into_iter()
            .flat_map(Type::call_signatures)
            .map(|signature| signature.return_type())
            .collect();
        results
            .iter()
            .any(|result| result.has_flags(type_flags::VOID))
            && !results.iter().any(|&result| self.types.is_thenable(result))
    }

    fn expects_promise(&self, r#type: Type<'a>) -> bool {
        r#type
            .members()
            .into_iter()
            .flat_map(Type::call_signatures)
            .any(|signature| self.types.is_thenable(signature.return_type()))
    }

    /// `list.filter(async (each) => ...)` and `list.forEach(async (each) => ...)`
    pub fn misused_promise_in_call(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let arguments = node.arguments();
        if arguments.is_empty() || !is_call_or_new(node) {
            return;
        }
        if let Some(callback) = arguments.first()
            && self.gives_promise(callback)
            && self.types.is_search_in_array(node)
        {
            self.report(
                MISUSED,
                inside(callback),
                "This function returns a promise, which is always true as a condition.",
            );
        }
        let is_finally = || {
            self.types
                .called_method(node)
                .is_some_and(|(object, name)| {
                    name == "finally"
                        && self
                            .types
                            .is_built_in_named(self.types.constrained_at(object), &["Promise"])
                })
        };
        for (position, argument) in arguments.iter().enumerate() {
            if self.gives_promise(argument)
                && self.is_result_ignored(node, position)
                && !is_finally()
            {
                self.report(MISUSED, inside(argument), IGNORED_RESULT);
            }
        }
    }

    /// Whether a function ignores what the one in an argument gives, in each way that it can be called.
    fn is_result_ignored(&self, call: Node<'a>, position: usize) -> bool {
        let callee = self.types.at(call.expression());
        let is_new = call.is(K::NewExpression);
        let mut expected: Vec<Type<'a>> = Vec::new();
        for part in callee.members() {
            let signatures = if is_new {
                part.construct_signatures()
            } else {
                part.call_signatures()
            };
            for signature in signatures {
                expected.extend(parameter_type(signature.parameters(), position));
            }
        }
        // The one that is used can be more exact.
        expected.extend(
            self.types
                .program
                .contextual_type_of_argument(call, position)
                .filter(|_| !expected.is_empty()),
        );
        !expected.iter().any(|&each| self.expects_promise(each))
            && expected.iter().any(|&each| self.expects_no_result(each))
    }

    pub fn misused_promise_in_assignment(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let value = node.right();
        if self.gives_promise(value) && self.expects_no_result(self.types.at(inside(node.left()))) {
            self.report(MISUSED, inside(value), IGNORED_RESULT);
        }
    }

    pub fn misused_promise_in_variable(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let (Some(value), Some(name), Some(_)) =
            (node.initializer(), node.name(), node.type_node())
        else {
            return;
        };
        let r#type = || self.types.at(name);
        let is_dispose_ignored = || {
            self.disposes(self.types.at(inside(value)), |dispose| {
                self.expects_promise(dispose)
            }) && self.disposes(r#type(), |dispose| self.expects_no_result(dispose))
        };
        if self.gives_promise(value) && self.expects_no_result(r#type()) || is_dispose_ignored() {
            self.report(MISUSED, inside(value), IGNORED_RESULT);
        }
    }

    fn disposes(&self, r#type: Type<'a>, is_meant: impl Fn(Type<'a>) -> bool) -> bool {
        r#type
            .members()
            .into_iter()
            .filter(|part| part.has_flags(type_flags::OBJECT | type_flags::INTERSECTION))
            .filter_map(|part| well_known_property(part, "dispose"))
            .any(|dispose| is_meant(dispose.r#type()))
    }

    /// `using file = open()`, if closing it gives a promise.
    pub fn promise_from_dispose(&self, value: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let value = inside(value);
        if self.disposes(self.types.at(value), |dispose| {
            self.expects_promise(dispose)
        }) {
            self.report(
                MISUSED,
                value,
                "Closing this gives a promise, and nothing waits for it. Use `await using`.",
            );
        }
    }

    pub fn misused_promise_in_property(&self, node: Node<'a>) {
        // Vue passes the function in `@click="save"` as `onClick`, and handles its errors.
        let written = self.file.written.as_ref();
        if let (Some(written), Some(name)) = (written, node.name())
            && written.is_renamed(name)
        {
            return;
        }
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let value = if node.is(K::ShorthandPropertyAssignment) {
            node.name()
        } else {
            node.initializer()
        };
        let Some(value) = value.filter(|&value| self.gives_promise(value)) else {
            return;
        };
        let expected = self.types.program.contextual_type(value);
        if expected.is_some_and(|expected| self.expects_no_result(expected)) {
            self.report(MISUSED, inside(value), IGNORED_RESULT);
        }
    }

    /// `{ async close() {} }`
    pub fn misused_promise_in_method(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let object = node.outer();
        let name = node.name().filter(|name| !name.is(K::ComputedPropertyName));
        let Some(name) = name.filter(|_| object.is(K::ObjectLiteralExpression)) else {
            return;
        };
        if !self.types.returns_thenable(self.types.at(node)) {
            return;
        }
        let expected = self
            .types
            .program
            .contextual_type(object)
            .into_iter()
            .flat_map(Type::members)
            .find_map(|part| part.property(declared_name(name)?));
        if expected.is_some_and(|property| self.expects_no_result(property.r#type())) {
            self.report(MISUSED, name, IGNORED_RESULT);
        }
    }

    pub fn misused_promise_in_return(&self, value: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        if !self.gives_promise(value) {
            return;
        }
        let expected = self.types.program.contextual_type(value);
        if expected.is_some_and(|expected| self.expects_no_result(expected)) {
            self.report(MISUSED, inside(value), IGNORED_RESULT);
        }
    }

    /// `<button onClick={async () => ...} />`
    pub fn misused_promise_in_attribute(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let Some(container) = node
            .initializer()
            .filter(|value| value.is(K::JsxExpression))
        else {
            return;
        };
        let Some(value) = container.try_expression() else {
            return;
        };
        if self.gives_promise(value)
            && self
                .types
                .program
                .contextual_type(container)
                .is_some_and(|expected| self.expects_no_result(expected))
        {
            self.report(MISUSED, container, IGNORED_RESULT);
        }
    }

    /// `class File implements Closable { async close() {} }`
    pub fn misused_promise_in_members(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(MISUSED) }) {
            return;
        }
        let parents: Vec<Type<'a>> = heritage(node).map(|each| self.types.at(each)).collect();
        if parents.is_empty() {
            return;
        }
        for member in node.members().iter() {
            let Some(name) = member.name() else { continue };
            if has_modifier(member, modifier_flags::STATIC)
                || !self.types.returns_thenable(self.types.at(member))
            {
                continue;
            }
            for parent in &parents {
                let inherited = declared_name(name).and_then(|name| parent.property(name));
                if inherited.is_some_and(|inherited| {
                    !inherited.has_flags(symbol_flags::PROTOTYPE)
                        && self.expects_no_result(inherited.r#type())
                }) {
                    self.report(
                        MISUSED,
                        member,
                        format!(
                            "This returns a promise, but in `{}` it returns nothing, so nothing waits for it there.",
                            parent.text()
                        ),
                    );
                }
            }
        }
    }
}

enum Unhandled {
    Promise,
    List,
    NoHandler,
}

/// What a call of `catch` or `then` does with an error.
fn rejection_handler<'a>(call: Node<'a>, name: &str) -> Option<Node<'a>> {
    let position = match name {
        "catch" => 0,
        "then" => 1,
        _ => return None,
    };
    let arguments = call.arguments();
    let has_spread = arguments
        .iter()
        .take(position + 1)
        .any(|argument| argument.is(K::SpreadElement));
    arguments.get(position).filter(|_| !has_spread)
}

/// The functions that an expression can give.
fn functions_in(node: Node<'_>) -> Vec<Node<'_>> {
    let node = inside(node);
    if is_function_value(node) {
        return vec![node];
    }
    if binary_operator(node) == Some(K::CommaToken) {
        return functions_in(node.right());
    }
    let parts = if logical_operator(node).is_some() {
        [node.left(), node.right()]
    } else if node.is(K::ConditionalExpression) {
        [node.when_true(), node.when_false()]
    } else {
        return vec![];
    };
    parts.into_iter().flat_map(functions_in).collect()
}

/// The type of the parameter that gets the argument at a position.
fn parameter_type<'a>(
    parameters: &[pure_typescript::Symbol<'a>],
    position: usize,
) -> Option<Type<'a>> {
    let last = parameters.len().checked_sub(1)?;
    let parameter = parameters[position.min(last)];
    let r#type = parameter.r#type();
    if !is_rest(parameter) {
        return (position <= last).then_some(r#type);
    }
    if r#type.is_tuple() {
        r#type.arguments().get(position - last).copied()
    } else {
        r#type.arguments().first().copied()
    }
}
