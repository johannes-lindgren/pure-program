//! Goes through a file once, and lets each rule look at the places that it is about.

use std::cell::RefCell;

use pure_typescript::{File, Node, SyntaxKind as K, Visit};
use rustc_hash::FxHashSet;

use crate::rules::claimed_types::KnownClaims;
use crate::rules::enums::KnownEnums;
use crate::rules::methods::KnownMethods;
use crate::syntax::is_assignment;
use crate::types::Types;
use crate::{Errors, Options, Problem};

pub struct Check<'c, 'a> {
    pub types: Types<'c, 'a>,
    pub file: &'a File,
    pub enums: &'c KnownEnums<'a>,
    pub methods: &'c KnownMethods<'a>,
    pub claims: &'c KnownClaims<'a>,
    pub options: Options,
    /// Those that are on.
    pub errors: Errors,
    pub problems: RefCell<Vec<Problem>>,
    /// Values with an error, whose parts need none of their own.
    pub reported_values: RefCell<FxHashSet<Node<'a>>>,
    /// Conditions that were checked as a part of a larger one.
    pub checked_conditions: RefCell<FxHashSet<Node<'a>>>,
}

impl<'c, 'a> Check<'c, 'a> {
    pub fn new(
        types: Types<'c, 'a>,
        file: &'a File,
        enums: &'c KnownEnums<'a>,
        methods: &'c KnownMethods<'a>,
        claims: &'c KnownClaims<'a>,
        options: Options,
        errors: Errors,
    ) -> Self {
        Self {
            types,
            file,
            enums,
            methods,
            claims,
            options,
            errors,
            problems: RefCell::default(),
            reported_values: RefCell::default(),
            checked_conditions: RefCell::default(),
        }
    }

    /// Rules ask this first, because most of the time goes to working out types.
    pub fn is_off(&self, error: Errors) -> bool {
        !self.errors.has(error)
    }

    /// What a content mapper added is not reported, since nobody can change it.
    pub fn report(&self, name: &'static str, node: Node<'a>, message: impl Into<String>) {
        let written = self.file.written.as_ref();
        if written.is_none_or(|written| written.is_written(node)) {
            self.add(name, node.start(), node.end(), message);
        }
    }

    pub fn report_range(
        &self,
        name: &'static str,
        start: u32,
        end: u32,
        message: impl Into<String>,
    ) {
        let (text, written) = (&self.file.text, self.file.written.as_ref());
        if written.is_none_or(|written| written.has_written(text, start..end)) {
            self.add(name, start, end, message);
        }
    }

    fn add(&self, name: &'static str, start: u32, end: u32, message: impl Into<String>) {
        if self.errors.has(Errors::one(name)) {
            self.problems.borrow_mut().push(Problem {
                name,
                start,
                end,
                message: message.into(),
            });
        }
    }

    pub fn run(&self) {
        self.types.program.prepare_types(self.file);
        self.comments();
        self.expected_types();
        self.file.root().visit(&mut |node| {
            self.look_at(node);
            Visit::Continue
        });
        self.type_guards();
        self.deprecated();
    }

    fn look_at(&self, node: Node<'a>) {
        match node.kind() {
            K::Identifier => {
                self.any_value(node);
                self.primitive_constructor(node);
            }
            K::PropertyAccessExpression | K::ElementAccessExpression => {
                self.any_use(node);
                self.any_value(node);
                self.unnecessary_optional_chain(node);
                self.unbound_method(node);
                self.enum_key(node);
            }
            K::CallExpression => {
                self.any_use(node);
                self.any_value(node);
                self.awaited_list(node);
                self.implied_eval(node);
                self.text_of_object_in_call(node);
                self.void_expression(node);
                self.misused_promise_in_call(node);
                self.rejection_of_call(node);
                self.catch_callback(node);
                self.unnecessary_condition_in_call(node);
                self.loose_condition_in_call(node);
                self.sorted_as_text(node);
                self.unnecessary_optional_chain(node);
                self.claimed_type(node);
                self.enum_arguments(node);
                self.assigned_properties(node);
            }
            K::NewExpression => {
                self.any_use(node);
                self.any_value(node);
                self.implied_eval(node);
                self.misused_promise_in_call(node);
                self.rejection_in_executor(node);
                self.claimed_type(node);
                self.enum_arguments(node);
            }
            K::TaggedTemplateExpression => {
                self.any_use(node);
                self.any_value(node);
                self.void_expression(node);
                self.claimed_type(node);
                self.enum_arguments(node);
            }
            K::AwaitExpression => {
                self.any_value(node);
                self.awaited(node);
                self.void_expression(node);
            }
            K::BinaryExpression => self.binary(node),
            K::PrefixUnaryExpression => self.prefix(node),
            K::PostfixUnaryExpression => self.enum_mutation(node.operand(), node),
            K::DeleteExpression => self.deleted_element(node),
            K::TemplateExpression => {
                self.text_of_object_in_template(node);
                self.template_values(node);
            }
            K::ArrowFunction => {
                self.returned_by_arrow(node);
                self.type_parameters(node);
            }
            K::SpreadElement | K::SpreadAssignment | K::JsxSpreadAttribute => self.spread(node),
            K::ConditionalExpression => self.condition(node.condition()),
            K::IfStatement => self.condition(node.expression()),
            K::WhileStatement | K::DoStatement => self.loop_condition(node.expression()),
            K::ForStatement => {
                if let Some(condition) = node.try_condition() {
                    self.loop_condition(condition);
                }
            }
            K::ForInStatement => self.for_in(node),
            K::ForOfStatement => self.for_await(node),
            K::SwitchStatement => self.missing_cases(node),
            K::CaseClause => {
                self.compared_case(node);
                self.enum_case(node);
            }
            K::ExpressionStatement => {
                self.floating_promise(node);
                self.unused_expression(node);
            }
            K::ReturnStatement => self.returned(node),
            K::ThrowStatement => self.thrown(node.expression()),
            K::VariableDeclarationList => self.variables(node),
            K::VariableDeclaration => {
                self.any_pattern(node);
                self.unchecked_declaration(node);
                self.misused_promise_in_variable(node);
                self.enum_declaration_value(node);
            }
            K::Parameter | K::BindingElement => {
                if node.is(K::Parameter) {
                    self.any_pattern(node);
                }
                self.default_value(node);
                self.enum_declaration_value(node);
            }
            K::ShorthandPropertyAssignment | K::PropertyAssignment => {
                self.misused_promise_in_property(node);
            }
            K::ObjectBindingPattern => self.unbound_methods_in_pattern(node),
            K::ObjectLiteralExpression => {
                self.unbound_methods_in_pattern(node);
                self.enum_properties(node);
                self.computed_keys(node);
            }
            K::ArrayLiteralExpression => self.enum_elements(node),
            K::JsxAttribute => {
                self.misused_promise_in_attribute(node);
                self.enum_attribute(node);
            }
            K::PropertyDeclaration => {
                self.unchecked_declaration(node);
                self.enum_member_value(node);
            }
            K::ClassDeclaration | K::ClassExpression | K::InterfaceDeclaration => {
                self.merged_class(node);
                self.misused_promise_in_members(node);
                self.narrowed_members(node);
                self.getters_and_setters(node);
                self.misnamed_constructor(node);
                self.empty_interface(node);
                self.banned_heritage(node);
            }
            K::EnumDeclaration => {
                self.duplicate_enum_values(node);
                self.mixed_enum(node);
            }
            K::AsExpression | K::TypeAssertionExpression => {
                self.assertion(node);
                self.enum_assertion(node);
            }
            K::NonNullExpression => self.non_null(node),
            K::AnyKeyword => self.any_type(node),
            K::DeclareKeyword => self.declared(node),
            K::VoidKeyword => self.void_type(node),
            K::TypeLiteral => {
                self.empty_object_type(node);
                self.getters_and_setters(node);
            }
            K::IntersectionType => self.generated_type(node),
            K::TypeReference => {
                self.generated_type(node);
                self.banned_type(node.type_name());
            }
            K::MethodSignature => {
                self.method_named_constructor(node);
                self.type_parameters(node);
            }
            K::MethodDeclaration => {
                self.misused_promise_in_method(node);
                self.type_parameters(node);
            }
            K::FunctionDeclaration | K::FunctionExpression | K::FunctionType | K::CallSignature => {
                self.type_parameters(node)
            }
            _ => {}
        }
    }

    fn binary(&self, node: Node<'a>) {
        let operator = node.operator_token().kind();
        self.compared(node, operator);
        self.logical(node, operator);
        self.replaced_values(node, operator);
        if matches!(operator, K::AmpersandAmpersandToken | K::BarBarToken) {
            self.loose_condition(node.left());
        }
        self.enum_comparison(node, operator);
        if matches!(operator, K::PlusToken | K::PlusEqualsToken) {
            self.text_of_object_in_sum(node);
            self.sum(node);
        }
        if is_assignment(operator) {
            self.misused_promise_in_assignment(node);
            self.enum_assignment(node, operator);
        }
    }

    fn prefix(&self, node: Node<'a>) {
        match node.operator() {
            K::MinusToken => self.negated(node),
            K::ExclamationToken => {
                self.promise_as_condition(node.operand(), true);
                self.loose_condition(node.operand());
            }
            K::PlusPlusToken | K::MinusMinusToken => self.enum_mutation(node.operand(), node),
            _ => {}
        }
    }

    fn returned(&self, node: Node<'a>) {
        let Some(value) = node.try_expression() else {
            return;
        };
        self.misused_promise_in_return(value);
        self.unawaited_return(value);
        self.enum_result(value, node);
    }

    fn returned_by_arrow(&self, node: Node<'a>) {
        if let Some(value) = node.body().filter(|body| !body.is(K::Block)) {
            self.unawaited_return(value);
            self.enum_result(value, value);
        }
    }
}
