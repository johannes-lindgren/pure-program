//! What `require` gives, and what CommonJS modules export.

use std::rc::Rc;
use std::sync::LazyLock;

use pure_typescript::{File, Memory, Node, SyntaxKind as K, Visit, symbol_flags};
use regex::Regex;

use super::contents::has_copy;
use super::writes::ByName;
use super::{Environment, Target, Value};
use crate::context::Context;
use crate::syntax::{
    add_to, assignment_targets, is_call_of, is_function_literal, is_indirect, is_javascript,
    is_property_or_element, is_within, optional_expression, outermost, unwrap,
};

type Values<'a> = ByName<'a, Node<'a>>;

/// Modules are their files.
#[derive(Default)]
pub struct CommonJsMemory<'a> {
    sharing: Memory<Node<'a>, bool>,
    module_values: Memory<Node<'a>, Rc<[Node<'a>]>>,
    exported: Memory<Node<'a>, Rc<Values<'a>>>,
    uses: Memory<Node<'a>, Rc<Values<'a>>>,
    read: Memory<Node<'a>, bool>,
}

/// Whether something is assigned to this, or to something that it is a part of.
pub fn is_assigned_to(node: Node) -> bool {
    node.ancestors().any(|ancestor| {
        assignment_targets(ancestor)
            .into_iter()
            .any(|target| is_within(node, target))
    })
}

/// Whether a CommonJS module was made from an ES module.
fn is_marked_module(file: Node) -> bool {
    static MARK: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = r#"^(Object\.defineProperty\(exports, ["']__esModule["'], \{ value: (true|!0) \}\)|exports\.__esModule = (true|!0));?$"#;
        Regex::new(pattern).expect("the pattern is valid")
    });
    file.statements()
        .iter()
        .any(|statement| MARK.is_match(statement.code()))
}

/// Whether a function gives back what it gets if that is such a module: `if (mod && mod.__esModule) return mod`.
fn returns_marked_module(declaration: Node) -> bool {
    fn is_marked(node: Node, name: &str) -> bool {
        let condition = unwrap(node);
        if condition.is(K::BinaryExpression) {
            return condition.operator() == K::AmpersandAmpersandToken
                && is_marked(condition.left(), name)
                && is_marked(condition.right(), name);
        }
        let code = condition.code();
        code == name || code.strip_suffix(".__esModule") == Some(name)
    }
    let name = declaration
        .parameters()
        .first()
        .and_then(|parameter| parameter.name())
        .filter(|name| name.is(K::Identifier));
    let first = declaration
        .body()
        .filter(|body| body.is(K::Block))
        .and_then(|body| body.statements().first());
    let (Some(name), Some(first)) = (name.map(|name| name.text()), first) else {
        return false;
    };
    if first.is(K::IfStatement) {
        let then = first.then_statement();
        let result = if then.is(K::Block) {
            then.statements().first()
        } else {
            Some(then)
        };
        return is_marked(first.expression(), name)
            && result
                .filter(|result| result.is(K::ReturnStatement))
                .and_then(optional_expression)
                .is_some_and(|value| value.code() == name);
    }
    first.is(K::ReturnStatement)
        && optional_expression(first).map(unwrap).is_some_and(|value| {
            value.is(K::ConditionalExpression)
                && is_marked(value.condition(), name)
                && unwrap(value.when_true()).code() == name
        })
}

/// Whether some code can get the object with the exports by this name.
fn shares(name: Node) -> bool {
    let parent = name.outer();
    if parent.is(K::PropertyAccessExpression) {
        return parent.expression() == name && name.text() == "module";
    }
    !is_marking_exports(name)
}

/// Whether this is `exports` in `Object.defineProperty(exports, "__esModule", { value: true })`.
pub fn is_marking_exports(exports: Node) -> bool {
    let call = exports.outer();
    is_call_of(call, &["Object.defineProperty"])
        && call
            .arguments()
            .get(1)
            .is_some_and(|key| key.code().trim_matches(['"', '\'', '`']) == "__esModule")
}

/// The last value in `exports = module.exports = run`.
fn last_assigned(value: Node) -> Node {
    let mut value = value;
    while value.is(K::BinaryExpression) && value.operator() == K::EqualsToken {
        value = value.right();
    }
    value
}

fn is_plain(node: Node) -> bool {
    node.is(K::BinaryExpression) && node.operator() == K::EqualsToken
}

impl<'a> Context<'a> {
    fn memory(self) -> &'a CommonJsMemory<'a> {
        &self.shared.callees.common_js
    }

    /// Whether the code defines what `require` is in `require("./date")`, such as a parameter of a function around it.
    pub fn has_own_require(self, call: Node<'a>) -> bool {
        self.symbol_of(unwrap(call.expression()))
            .is_some_and(|symbol| {
                let mut declarations = symbol.declarations().iter();
                declarations.any(|declaration| !declaration.file.is_declaration_file())
            })
    }

    /// The CommonJS module of which an expression holds the exports.
    pub fn required_module(self, expression: Node<'a>) -> Option<Node<'a>> {
        let node = unwrap(expression);
        if !is_javascript(node.file) {
            return None;
        }
        if node.is(K::CallExpression) {
            let argument = node.arguments().first()?;
            let callee = node.expression();
            if callee.is(K::Identifier) && callee.text() == "require" {
                return Some(argument)
                    .filter(|argument| argument.is(K::StringLiteral) && !self.has_own_require(node))
                    .and_then(|argument| self.module_at(argument));
            }
            // `__importStar(require("./date"))`
            if node.arguments().len() != 1 {
                return None;
            }
            let module = self
                .required_module(argument)
                .filter(|&module| is_marked_module(module))?;
            let callee = self.direct_callee(node)?;
            return returns_marked_module(callee).then_some(module);
        }
        if !node.is(K::Identifier) {
            return None;
        }
        let symbol = self.symbol_at(node);
        let declarations = symbol.map_or(&[][..], |symbol| symbol.declarations());
        let is_own = |declaration: &Node<'a>| {
            matches!(
                declaration.kind(),
                K::SourceFile | K::BinaryExpression | K::PropertyAccessExpression
            )
        };
        if node.text() == "exports" && declarations.iter().all(is_own) {
            return Some(node.file.root());
        }
        let variable = declarations
            .iter()
            .copied()
            .find(|declaration| declaration.is(K::VariableDeclaration))?;
        let is_fixed = variable.name()?.is(K::Identifier) && self.keeps_initial_value(variable);
        self.required_module(variable.initializer().filter(|_| is_fixed)?)
    }

    /// Whether other code can get the object with the exports of a CommonJS module while that runs.
    pub fn shares_exports(self, file: &'a File) -> bool {
        self.memory().sharing.get(file.root(), || {
            let mut is_shared = false;
            file.root().visit(&mut |node| {
                let is_it = node.is(K::Identifier) && matches!(node.text(), "exports" | "module");
                is_shared = is_shared || (is_it && shares(node));
                if is_shared {
                    Visit::Skip
                } else {
                    Visit::Continue
                }
            });
            is_shared
        })
    }

    /// What `require("./create")` gives if that module does `module.exports = function () { ... }`.
    pub fn module_value_of(self, call: Node<'a>) -> Option<Value<'a>> {
        let callee = call.expression();
        if !callee.is(K::Identifier) || callee.text() != "require" {
            return None;
        }
        let value = self.only_value_in(self.required_module(call)?)?;
        Some(self.context_of(value.file).evaluate(value, None))
    }

    /// Everything that a CommonJS module sets `module.exports` to.
    fn values_of_module(self, file: Node<'a>) -> Rc<[Node<'a>]> {
        self.memory().module_values.get(file, || {
            let mut values: Vec<Node<'a>> = vec![];
            file.visit(&mut |node| {
                for target in assignment_targets(node) {
                    let target = unwrap(target);
                    let is_exports = self.is_module_exports(target)
                        || (target.is(K::Identifier) && target.text() == "exports");
                    if !is_exports {
                        continue;
                    }
                    let mut value = if is_plain(node) {
                        unwrap(node.right())
                    } else {
                        target
                    };
                    // `exports = module.exports = run`
                    while is_plain(value) {
                        value = unwrap(value.right());
                    }
                    if !values.contains(&value) {
                        values.push(value);
                    }
                }
                Visit::Continue
            });
            values.into()
        })
    }

    /// What a CommonJS module sets `module.exports` to, if it does that once.
    pub fn only_value_in(self, file: Node<'a>) -> Option<Node<'a>> {
        match self.values_of_module(file)[..] {
            [value] => Some(value),
            _ => None,
        }
    }

    /// What a function from another CommonJS module is, if TypeScript only tells about
    /// one of its values: `run` after `var run = require("./run"); run = other;`, or
    /// from a module that sets `module.exports` twice.
    pub fn replaced_import(
        self,
        node: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<Value<'a>> {
        if !is_javascript(node.file) {
            return None;
        }
        let is_access = is_property_or_element(node);
        let object = if is_access {
            unwrap(node.expression())
        } else {
            node
        };
        let symbol = match object.kind() {
            K::Identifier => Some(
                self.symbol_at(object)
                    .filter(|symbol| symbol.has_flags(symbol_flags::ALIAS))?,
            ),
            K::CallExpression => None,
            _ => return None,
        };
        let variable = symbol.and_then(|symbol| {
            let mut declarations = symbol.declarations().iter().copied();
            declarations
                .find(|each| matches!(each.kind(), K::VariableDeclaration | K::BindingElement))
        });
        if variable.is_some_and(|variable| self.is_assigned_variable(variable)) {
            return Some(Value::unresolved());
        }
        let file = self.required_module(object).or_else(|| {
            symbol?;
            let declaration = self.symbol_of(object)?.value_declaration()?;
            Some(declaration.file.root())
        })?;
        if !is_javascript(file.file) {
            return None;
        }
        let values: Vec<_> = self
            .values_of_module(file)
            .iter()
            .copied()
            .filter(|&value| is_access || self.may_be_function(value))
            .collect();
        if values.len() < 2 {
            return None;
        }
        if !is_access {
            let own = self.context_of(file.file);
            return Some(Value::merge(
                values.into_iter().map(|value| own.evaluate(value, env)),
            ));
        }
        let name = self.accessed_name(node);
        let has = |&value: &Node<'a>| {
            name.is_none_or(|name| self.type_at(value).property(name).is_some())
        };
        (values.iter().copied().filter(has).count() > 1).then(Value::unresolved)
    }

    /// What a CommonJS module sets each of its exports to. Before that, TypeScript sets all of them to `void 0`.
    pub fn exported_by(self, file: Node<'a>) -> Rc<Values<'a>> {
        self.memory().exported.get(file, || {
            let mut found = Values::default();
            file.visit(&mut |node| {
                for target in assignment_targets(node) {
                    let target = unwrap(target);
                    let name = Some(target)
                        .filter(|target| target.is(K::PropertyAccessExpression))
                        .filter(|target| target.expression().code() == "exports")
                        .and_then(|target| target.name());
                    let Some(name) = name else {
                        continue;
                    };
                    let value = is_plain(node).then(|| last_assigned(node.right()));
                    if value.is_none_or(|value| !value.is(K::VoidExpression)) {
                        // Without a clear value, the target itself stands for something unknown.
                        add_to(&mut found, name.text(), value.unwrap_or(target));
                    }
                }
                Visit::Continue
            });
            Rc::new(found)
        })
    }

    /// The value of `exports.parse`, or of `dates.parse` with `const dates = require("./dates")`.
    pub fn exports_of(self, expression: Node<'a>, name: &str) -> Option<Value<'a>> {
        let file = self.required_module(expression)?;
        if self.shares_exports(file.file) {
            return None;
        }
        let exported = self.exported_by(file);
        let own = self.context_of(file.file);
        let values = exported.get(name)?.iter();
        Some(Value::merge(values.map(|&value| own.evaluate(value, None))))
    }

    /// What a CommonJS module exports under a name, if that is an object that only
    /// holds what is written there. Changing it in another module is a side effect.
    pub fn exported_object(self, node: Node<'a>) -> Option<(Context<'a>, Node<'a>)> {
        let name = self.accessed_name(node)?;
        let file = self.required_module(node.expression())?;
        let own = self.context_of(file.file);
        if self.shares_exports(file.file) || own.adds_functions(file) {
            return None;
        }
        let exported = self.exported_by(file);
        let [value] = exported.get(name)?[..] else {
            return None;
        };
        let uses = self.uses_of_exports(file);
        let is_fixed = unwrap(value).is(K::ObjectLiteralExpression)
            && uses
                .get(name)
                .is_none_or(|uses| uses.iter().all(|&each| own.is_only_read(each)));
        is_fixed.then_some((own, value))
    }

    /// Whether using an object in this way cannot change it: `object.run`, or passing it to a function that does not.
    pub fn is_only_read(self, place: Node<'a>) -> bool {
        let read = &self.memory().read;
        // If this depends on itself, assume the worst.
        read.get_or(place, || false, || self.finds_only_read(place))
    }

    fn finds_only_read(self, place: Node<'a>) -> bool {
        let node = outermost(place);
        let parent = node.outer();
        match parent.kind() {
            K::PropertyAccessExpression | K::ElementAccessExpression
                if parent.expression() == node =>
            {
                let access = outermost(parent);
                let call = access.outer();
                if !call.is(K::CallExpression) || call.expression() != access {
                    return !is_assigned_to(access);
                }
                // `object.run()` gets the object as `this`.
                let callee = self.callee_of(call, None);
                callee.targets.iter().all(|target| match target {
                    Target::Parameter(_) => true,
                    Target::Function(function) => {
                        let declaration = function.declaration;
                        declaration.body().is_some()
                            && !self
                                .context_of(declaration.file)
                                .changes(declaration, declaration)
                    }
                    _ => false,
                })
            }
            K::Parameter | K::PropertyAssignment => parent.name() == Some(node),
            K::BinaryExpression => parent.right() == node && parent.operator() == K::InKeyword,
            K::TypeOfExpression => true,
            K::CallExpression => {
                let arguments = parent.arguments();
                if is_indirect(parent) || arguments.iter().any(|each| each.is(K::SpreadElement)) {
                    return false;
                }
                let Some(index) = arguments.position(node) else {
                    return false;
                };
                let callee = self.callee_of(parent, None);
                callee.targets.iter().all(|target| {
                    let declaration = target
                        .declaration()
                        .filter(|declaration| declaration.body().is_some());
                    let Some(declaration) = declaration else {
                        return false;
                    };
                    let own = self.context_of(declaration.file);
                    let parameters = self.parameters_for(declaration, parent, index);
                    !parameters.is_empty()
                        && parameters.into_iter().all(|parameter| {
                            parameter.dot_dot_dot_token().is_none()
                                && parameter.name().is_some_and(|name| name.is(K::Identifier))
                                && own
                                    .references_to(parameter)
                                    .iter()
                                    .all(|&reference| own.is_only_read(reference))
                        })
                })
            }
            _ => false,
        }
    }

    /// Where a CommonJS module uses its own exports, except for assigning to them.
    fn uses_of_exports(self, file: Node<'a>) -> Rc<Values<'a>> {
        self.memory().uses.get(file, || {
            let mut found = Values::default();
            file.visit(&mut |node| {
                if node.is(K::PropertyAccessExpression) && node.expression().code() == "exports" {
                    let parent = node.outer();
                    let is_target = parent.is(K::BinaryExpression) && parent.left() == node;
                    if let Some(name) = node.name().filter(|_| !is_target) {
                        add_to(&mut found, name.text(), node);
                    }
                }
                Visit::Continue
            });
            Rc::new(found)
        })
    }

    /// Whether a CommonJS module may put functions in an object, other than the one with its exports.
    fn adds_functions(self, file: Node<'a>) -> bool {
        self.property_writes(file.file).all.iter().any(|write| {
            write.value.is_none_or(|value| self.is_callable(value))
                && write.object.code() != "exports"
                && !self.is_only_new_object(write.object)
        }) || has_copy(file, |object| self.is_only_new_object(object))
    }

    /// Whether this is a parameter of a function in the same file that only ever gets
    /// `{}` for it, like the functions that TypeScript adds to build the object for
    /// `import * as dates`.
    pub fn is_only_new_object(self, object: Node<'a>) -> bool {
        let declaration_of = |node: Node<'a>| {
            let node = unwrap(node);
            if node.is(K::Identifier) {
                self.symbol_of(node)?.value_declaration()
            } else {
                None
            }
        };
        let parameter = declaration_of(object).filter(|parameter| {
            parameter.is(K::Parameter) && is_function_literal(parameter.outer())
        });
        let Some(parameter) = parameter else {
            return false;
        };
        let function = parameter.outer();
        // `var __createBinding = (this && this.__createBinding) || (Object.create ? (function (o) { ... }) : (function (o) { ... }))`
        let mut value = function;
        let is_around = |parent: Node<'a>| match parent.kind() {
            K::ParenthesizedExpression | K::ConditionalExpression => true,
            K::BinaryExpression => parent.operator() == K::BarBarToken,
            _ => false,
        };
        while is_around(value.outer()) {
            value = value.outer();
        }
        let variable = value.outer();
        if !variable.is(K::VariableDeclaration)
            || variable.initializer() != Some(value)
            || !self.keeps_initial_value(variable)
        {
            return false;
        }
        let Some(index) = function.parameters().position(parameter) else {
            return false;
        };
        self.references_to(variable).iter().all(|&reference| {
            let call = reference.outer();
            if call == variable {
                return true;
            }
            let arguments = call.arguments();
            let is_plain_call = call.is(K::CallExpression)
                && call.expression() == reference
                && !arguments.iter().any(|each| each.is(K::SpreadElement));
            if !is_plain_call {
                return false;
            }
            arguments
                .get(index)
                .and_then(declaration_of)
                .filter(|&given| {
                    given.is(K::VariableDeclaration) && self.keeps_initial_value(given)
                })
                .and_then(|given| given.initializer())
                .is_some_and(|first| unwrap(first).is(K::ObjectLiteralExpression))
        })
    }
}
