//! Enums, whose values are easily mixed up with other numbers and texts.

use std::cell::OnceCell;

use pure_typescript::{
    Memory, Node, Program, Signature, SyntaxKind as K, Type, element_flags, symbol_flags,
    type_flags,
};
use rustc_hash::FxHashSet;

use crate::check::Check;
use crate::syntax::{
    binary_operator, declared_name, function_around, heritage, inside, is_ambient, is_async,
    is_bitwise_assignment, is_comparison, is_pattern, is_plain_assignment, logical_operator,
};
use crate::types::{ANYTHING, Types, constrained, is_number_like, is_rest, is_string_like};

const ASSIGNED: &str = "no-unsafe-enum-assignment";

/// How deep to look into objects.
const DEPTH: u32 = 5;

/// What is remembered about the enums of a program.
#[derive(Default)]
pub struct KnownEnums<'a> {
    are_there: OnceCell<bool>,
    mismatches: Memory<(Type<'a>, Type<'a>), bool>,
    are_generic: Memory<Type<'a>, bool>,
}

impl<'a> KnownEnums<'a> {
    /// Whether any file has an enum. Most programs have none, and then there is nothing to check.
    fn are_there(&self, program: &'a Program<'a>) -> bool {
        *self.are_there.get_or_init(|| {
            program
                .own_file_names()
                .any(|name| program.text_of(name).contains("enum "))
        })
    }
}

/// The enum that a type or one of its values belongs to.
fn enum_of<'a>(types: Types<'_, 'a>, r#type: Type<'a>) -> Type<'a> {
    let declaration = r#type
        .symbol()
        .filter(|symbol| symbol.has_flags(symbol_flags::ENUM_MEMBER))
        .and_then(|symbol| symbol.value_declaration());
    declaration.map_or(r#type, |member| types.at(member.outer()))
}

fn enums_of<'a>(types: Types<'_, 'a>, r#type: Type<'a>) -> Vec<Type<'a>> {
    r#type
        .members()
        .into_iter()
        .filter(|part| part.has_flags(type_flags::ENUM_LITERAL))
        .map(|part| enum_of(types, part))
        .collect()
}

/// Whether a type has values of an enum that are numbers, and some that are texts.
fn kinds_of_values(parts: &[Type<'_>]) -> (bool, bool) {
    let is_enum = |part: &&Type<'_>| part.has_flags(type_flags::ENUM_LIKE);
    let is_number = |part: &Type<'_>| part.has_flags(type_flags::NUMBER_LITERAL);
    let mut values = parts.iter().filter(is_enum).peekable();
    if values.peek().is_none() {
        return (false, false);
    }
    let all: Vec<bool> = values.map(is_number).collect();
    (all.contains(&true), all.contains(&false))
}

/// Whether one side is an enum and the other one is not, though both are numbers or texts.
fn are_unrelated<'a>(types: Types<'_, 'a>, left: Type<'a>, right: Type<'a>) -> bool {
    let (left_enums, right_enums) = (enums_of(types, left), enums_of(types, right));
    if left_enums.is_empty() && right_enums.is_empty()
        || left_enums.iter().any(|each| right_enums.contains(each))
    {
        return false;
    }
    let (left_parts, right_parts) = (left.members(), right.members());
    if left_parts.iter().any(|part| right_parts.contains(part)) {
        return false;
    }
    let is_wrong = |parts: &[Type<'a>], other: Type<'a>| {
        let (has_numbers, has_texts) = kinds_of_values(parts);
        has_numbers && is_number_like(other) || has_texts && is_string_like(other)
    };
    is_wrong(&left_parts, right) || is_wrong(&right_parts, left)
}

fn arguments_of(r#type: Type<'_>) -> &[Type<'_>] {
    if r#type.is_reference() {
        r#type.arguments()
    } else {
        &[]
    }
}

/// The value of an enum member that is written as a number or a text.
#[derive(PartialEq)]
enum Value {
    Number(f64),
    Text(String),
}

fn value_of(node: Node<'_>) -> Option<Value> {
    let node = inside(node);
    match node.kind() {
        K::StringLiteral | K::NoSubstitutionTemplateLiteral => {
            Some(Value::Text(node.text().to_owned()))
        }
        K::NumericLiteral => node.text().parse().ok().map(Value::Number),
        K::PrefixUnaryExpression if matches!(node.operator(), K::MinusToken | K::PlusToken) => {
            let value = match value_of(node.operand())? {
                Value::Number(number) => number,
                Value::Text(text) => text.trim().parse().ok()?,
            };
            Some(Value::Number(if node.operator() == K::MinusToken {
                -value
            } else {
                value
            }))
        }
        _ => None,
    }
}

/// The parameters that are left for the next arguments.
struct Parameters<'a> {
    types: Vec<Type<'a>>,
    rest: Rest<'a>,
    next: usize,
    are_places_known: bool,
}

enum Rest<'a> {
    None,
    Each(Type<'a>),
    Tuple(&'a [Type<'a>]),
}

impl<'a> Parameters<'a> {
    fn new(signature: Signature<'a>) -> Self {
        let mut types = Vec::new();
        let mut rest = Rest::None;
        for &parameter in signature.parameters() {
            let r#type = parameter.r#type();
            if is_rest(parameter) {
                let list = constrained(r#type);
                rest = if list.is_tuple() {
                    Rest::Tuple(list.arguments())
                } else {
                    Rest::Each(list.number_index_type().unwrap_or(list))
                };
                break;
            }
            types.push(r#type);
        }
        Self {
            types,
            rest,
            next: 0,
            are_places_known: true,
        }
    }

    fn next(&mut self) -> Option<Type<'a>> {
        let position = self.next;
        self.next += 1;
        if let Some(&found) = self.types.get(position).filter(|_| self.are_places_known) {
            return Some(found);
        }
        match self.rest {
            Rest::None => None,
            Rest::Each(each) => Some(each),
            Rest::Tuple(parts) => position
                .checked_sub(self.types.len())
                .filter(|_| self.are_places_known)
                .and_then(|place| parts.get(place))
                .or(parts.last())
                .copied(),
        }
    }
}

impl<'a> Check<'_, 'a> {
    /// `enum Size { Small = 1, Large = 1 }`
    pub fn duplicate_enum_values(&self, node: Node<'a>) {
        let mut seen = Vec::new();
        for member in node.members().iter() {
            let Some(value) = member.initializer().and_then(value_of) else {
                continue;
            };
            if seen.contains(&value) {
                self.report(
                    "no-duplicate-enum-values",
                    member,
                    "Another member of this enum has the same value, so the two cannot be told apart.",
                );
            } else {
                seen.push(value);
            }
        }
    }

    /// `enum Size { Small, Large = 'large' }`
    pub fn mixed_enum(&self, node: Node<'a>) {
        // An enum can be declared in several places.
        let earlier = node.name().and_then(|name| {
            let symbol = self.types.program.symbol_at(name)?;
            symbol.declarations().iter().copied().find(|other| {
                other.is(K::EnumDeclaration)
                    && !other.members().is_empty()
                    && (!std::ptr::eq(other.file, node.file) || other.start() < node.start())
            })
        });
        let Some(first) = earlier.unwrap_or(node).members().first() else {
            return;
        };
        let Some(is_text) = self.is_text_member(first) else {
            return;
        };
        for member in node.members().iter() {
            match self.is_text_member(member) {
                None => return,
                Some(found) if found != is_text => {
                    self.report(
                        "no-mixed-enums",
                        member.initializer().map_or(member, inside),
                        "This enum has both numbers and texts, so its values cannot all be compared or listed in the same way.",
                    );
                    return;
                }
                _ => {}
            }
        }
    }

    fn is_text_member(&self, member: Node<'a>) -> Option<bool> {
        let Some(value) = member.initializer().map(inside) else {
            return Some(false);
        };
        match value.kind() {
            K::StringLiteral | K::NoSubstitutionTemplateLiteral | K::TemplateExpression => {
                Some(true)
            }
            K::NumericLiteral => Some(false),
            K::TrueKeyword
            | K::FalseKeyword
            | K::NullKeyword
            | K::BigIntLiteral
            | K::RegularExpressionLiteral => None,
            _ => Some(self.types.at(value).has_flags(type_flags::STRING_LIKE)),
        }
    }

    fn has_enums(&self) -> bool {
        self.enums.are_there(self.types.program)
    }

    pub fn enum_comparison(&self, node: Node<'a>, operator: K) {
        if is_comparison(operator) && self.has_enums() {
            let sides = [node.left(), node.right()].map(|side| self.types.at(inside(side)));
            self.report_unrelated(node, sides);
        }
    }

    pub fn enum_case(&self, node: Node<'a>) {
        if self.has_enums() {
            let switch = node.outer().outer();
            let sides =
                [switch.expression(), node.expression()].map(|side| self.types.at(inside(side)));
            self.report_unrelated(node, sides);
        }
    }

    fn report_unrelated(&self, node: Node<'a>, [left, right]: [Type<'a>; 2]) {
        if are_unrelated(self.types, left, right) {
            self.report(
                "no-unsafe-enum-comparison",
                node,
                format!(
                    "This compares a `{}` and a `{}`, which is not in the same enum. Compare with a member of the enum.",
                    left.text(),
                    right.text()
                ),
            );
        }
    }

    // What follows is about values that get a type with an enum.

    fn is_generic(&self, r#type: Type<'a>) -> bool {
        let known = &self.enums.are_generic;
        if let Some(found) = known.known(&r#type) {
            return found;
        }
        known.know(r#type, false);
        let found = r#type.has_flags(type_flags::INSTANTIABLE)
            || r#type
                .types()
                .iter()
                .chain(r#type.alias_arguments())
                .chain(arguments_of(r#type))
                .any(|&part| self.is_generic(part));
        known.know(r#type, found);
        found
    }

    /// Whether a value of the type `from` is a number or a text where `to` has an enum.
    fn is_mismatch_itself(&self, from: Type<'a>, to: Type<'a>) -> bool {
        let targets = to.members();
        let (has_numbers, has_texts) = kinds_of_values(&targets);
        if !has_numbers && !has_texts {
            return false;
        }
        let expected = enums_of(self.types, to);
        let others: Vec<Type<'a>> = targets
            .into_iter()
            .filter(|target| !target.has_flags(type_flags::ENUM_LITERAL))
            .collect();
        from.members().into_iter().any(|part| {
            let is_same_kind =
                has_numbers && is_number_like(part) || has_texts && is_string_like(part);
            is_same_kind
                && !enums_of(self.types, part)
                    .iter()
                    .any(|each| expected.contains(each))
                && !others
                    .iter()
                    .any(|&other| self.types.program.is_assignable(part, other))
        })
    }

    fn is_mismatch(&self, from: Type<'a>, to: Type<'a>) -> bool {
        if from == to {
            return false;
        }
        self.enums.mismatches.get((from, to), || {
            self.is_mismatch_inside(from, to, &mut FxHashSet::default(), 0, false)
        })
    }

    fn is_mismatch_inside(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        seen: &mut FxHashSet<(Type<'a>, Type<'a>)>,
        depth: u32,
        is_in_generic: bool,
    ) -> bool {
        let (from, to) = (constrained(from), constrained(to));
        if depth > DEPTH || from == to || !seen.insert((from, to)) {
            return false;
        }
        if self.is_mismatch_itself(from, to) {
            return true;
        }
        if from.has_flags(type_flags::PRIMITIVE) || to.has_flags(type_flags::PRIMITIVE | ANYTHING) {
            return false;
        }
        let (from_arguments, to_arguments) = (arguments_of(from), arguments_of(to));
        if from_arguments.len() == to_arguments.len()
            && from_arguments.iter().zip(to_arguments).any(|(&from, &to)| {
                self.is_mismatch_inside(from, to, seen, depth + 1, is_in_generic)
            })
        {
            return true;
        }
        let is_generic = self.is_generic(from) || self.is_generic(to);
        if is_generic && is_in_generic {
            return false;
        }
        let is_in_generic = is_generic || is_in_generic;
        if let (Some(from), Some(to)) = (from.number_index_type(), to.number_index_type())
            && self.is_mismatch_inside(from, to, seen, depth + 1, is_in_generic)
        {
            return true;
        }
        // What belongs to JavaScript itself only has the enums of its type arguments.
        if to
            .symbol()
            .is_some_and(|symbol| self.types.is_built_in(symbol))
        {
            return false;
        }
        to.properties().iter().any(|&property| {
            from.property(property.name())
                .filter(|&found| found != property)
                .is_some_and(|found| {
                    self.is_mismatch_inside(
                        found.r#type(),
                        property.r#type(),
                        seen,
                        depth + 1,
                        is_in_generic,
                    )
                })
        })
    }

    /// `Flags.Read | Flags.Write` is fine for an enum of flags.
    fn is_combined_flags(&self, node: Node<'a>, to: Type<'a>) -> bool {
        let is_fine = |operand: Node<'a>| {
            let operand = inside(operand);
            self.is_combined_flags(operand, to)
                || !self.is_mismatch_itself(self.types.at(operand), to)
        };
        match node.kind() {
            K::BinaryExpression => {
                matches!(
                    binary_operator(node),
                    Some(K::AmpersandToken | K::BarToken | K::CaretToken)
                ) && is_fine(node.left())
                    && is_fine(node.right())
            }
            K::PrefixUnaryExpression => node.operator() == K::TildeToken && is_fine(node.operand()),
            _ => false,
        }
    }

    fn enum_value(&self, to: Type<'a>, value: Node<'a>, reported: Node<'a>) {
        let from = self.types.at(inside(value));
        self.enum_value_of_type(to, value, from, reported);
    }

    fn enum_value_of_type(
        &self,
        to: Type<'a>,
        value: Node<'a>,
        from: Type<'a>,
        reported: Node<'a>,
    ) {
        let value = inside(value);
        // The parts of a list or an object are checked one by one.
        if matches!(
            value.kind(),
            K::ArrayLiteralExpression | K::ObjectLiteralExpression
        ) || self.is_part_of_reported(value)
            || !self.is_mismatch(from, to)
            || self.is_combined_flags(value, to)
        {
            return;
        }
        self.report_enum(value, reported, from, to);
    }

    fn report_enum(&self, value: Node<'a>, reported: Node<'a>, from: Type<'a>, to: Type<'a>) {
        self.reported_values.borrow_mut().insert(value);
        self.report(
            ASSIGNED,
            reported,
            format!(
                "This has the type `{}`, and a `{}` is expected. Nothing checks that it is a value of the enum. Use a member of the enum.",
                from.text(),
                to.text()
            ),
        );
    }

    /// Whether it is inside of a value that already has an error.
    fn is_part_of_reported(&self, value: Node<'a>) -> bool {
        let reported = self.reported_values.borrow();
        if reported.is_empty() {
            return false;
        }
        let is_transparent = |outer: Node<'a>| {
            matches!(
                outer.kind(),
                K::ArrayLiteralExpression
                    | K::ConditionalExpression
                    | K::ObjectLiteralExpression
                    | K::PropertyAssignment
                    | K::ShorthandPropertyAssignment
                    | K::SpreadElement
                    | K::SpreadAssignment
                    | K::AsExpression
                    | K::NonNullExpression
                    | K::SatisfiesExpression
                    | K::TypeAssertionExpression
                    | K::ParenthesizedExpression
            ) || logical_operator(outer).is_some()
        };
        let mut node = value;
        loop {
            if reported.contains(&node) {
                return true;
            }
            node = node.outer();
            if !is_transparent(node) {
                return false;
            }
        }
    }

    /// The value of a variable or the default of a parameter.
    pub fn enum_declaration_value(&self, node: Node<'a>) {
        if let (Some(value), Some(name)) = (node.initializer(), node.name())
            && self.has_enums()
        {
            self.enum_value(self.types.at(name), value, node);
        }
    }

    pub fn enum_assignment(&self, node: Node<'a>, operator: K) {
        if !self.has_enums() {
            return;
        }
        if is_plain_assignment(operator) || is_bitwise_assignment(operator) {
            self.enum_value(self.types.at(inside(node.left())), node.right(), node);
        } else {
            self.enum_mutation(node.left(), node);
        }
    }

    /// `size++`
    pub fn enum_mutation(&self, target: Node<'a>, node: Node<'a>) {
        if !self.has_enums() {
            return;
        }
        let r#type = self.types.constrained_at(inside(target));
        if !enums_of(self.types, r#type).is_empty() {
            self.report(
                ASSIGNED,
                node,
                format!(
                    "This can give a value that is not in the enum `{}`.",
                    r#type.text()
                ),
            );
        }
    }

    pub fn enum_member_value(&self, node: Node<'a>) {
        let Some(value) = node.initializer().filter(|_| self.has_enums()) else {
            return;
        };
        // The type of a member does not come from the class or interface that it is in.
        let inherited: Vec<Type<'a>> = node
            .name()
            .and_then(declared_name)
            .map(|name| {
                heritage(node.outer())
                    .filter_map(|each| self.types.at(each).property(name))
                    .map(|property| property.r#type())
                    .collect()
            })
            .unwrap_or_default();
        let from = self.types.at(inside(value));
        let is_wrong = |to: &Type<'a>| {
            self.is_mismatch(from, *to) && !self.is_combined_flags(inside(value), *to)
        };
        if let Some(&first) = inherited.first()
            && inherited.iter().all(is_wrong)
        {
            self.report_enum(inside(value), node, from, first);
            return;
        }
        self.enum_value(self.types.at(node), value, node);
    }

    pub fn enum_arguments(&self, node: Node<'a>) {
        if !self.has_enums() {
            return;
        }
        let is_tagged = node.is(K::TaggedTemplateExpression);
        let arguments: Vec<Node<'a>> = if is_tagged {
            let template = node.template();
            template
                .template_spans()
                .iter()
                .map(Node::expression)
                .collect()
        } else {
            node.arguments().iter().collect()
        };
        if arguments.is_empty() {
            return;
        }
        let mut parameters = Parameters::new(self.types.program.resolved_signature(node));
        if is_tagged {
            // The first one is the list of texts.
            parameters.next();
        }
        for argument in arguments {
            if argument.is(K::SpreadElement) {
                let list = self.types.at(inside(argument.expression()));
                if list.is_tuple() {
                    self.enum_spread(argument, list, &mut parameters);
                    continue;
                }
            }
            if let Some(expected) = parameters.next() {
                let value = if argument.is(K::SpreadElement) {
                    argument.expression()
                } else {
                    argument
                };
                let from = self.types.at(if argument.is(K::SpreadElement) {
                    argument
                } else {
                    inside(value)
                });
                self.enum_value_of_type(expected, value, from, inside(argument));
            }
        }
    }

    fn enum_spread(&self, argument: Node<'a>, list: Type<'a>, parameters: &mut Parameters<'a>) {
        let mut wrong = None;
        for &from in list.arguments() {
            if let Some(to) = parameters.next()
                && self.is_mismatch(from, to)
            {
                wrong = wrong.or(Some((from, to)));
            }
        }
        if let Some((from, to)) = wrong {
            self.report_enum(argument.expression(), argument, from, to);
        }
        if list
            .element_flags()
            .iter()
            .any(|flags| flags & element_flags::VARIABLE != 0)
        {
            parameters.are_places_known = false;
        }
    }

    /// `[Size.Small, 1]`
    pub fn enum_elements(&self, node: Node<'a>) {
        if !self.has_enums() || is_pattern(node) {
            return;
        }
        for element in node.elements().iter() {
            if !element.is(K::OmittedExpression) {
                self.enum_where_expected(element, element, inside(element));
            }
        }
    }

    pub fn enum_properties(&self, node: Node<'a>) {
        if !self.has_enums() || is_pattern(node) {
            return;
        }
        for property in node.properties().iter() {
            match property.kind() {
                K::PropertyAssignment => {
                    if let Some(value) = property.initializer() {
                        self.enum_where_expected(value, value, property);
                    }
                }
                K::ShorthandPropertyAssignment => {
                    if let Some(name) = property.name() {
                        self.enum_where_expected(name, name, property);
                    }
                }
                K::SpreadAssignment => {
                    self.enum_where_expected(node, property.expression(), property);
                }
                _ => {}
            }
        }
    }

    pub fn enum_attribute(&self, node: Node<'a>) {
        let value = node
            .initializer()
            .filter(|value| value.is(K::JsxExpression))
            .and_then(Node::try_expression);
        if let Some(value) = value.filter(|_| self.has_enums()) {
            self.enum_where_expected(value, value, inside(value));
        }
    }

    fn enum_where_expected(&self, place: Node<'a>, value: Node<'a>, reported: Node<'a>) {
        if let Some(expected) = self.types.program.contextual_type(place) {
            self.enum_value(expected, value, reported);
        }
    }

    pub fn enum_assertion(&self, node: Node<'a>) {
        if let Some(to) = node.type_node().filter(|_| self.has_enums()) {
            self.enum_value(self.types.at(to), node.expression(), node);
        }
    }

    /// What a function returns.
    pub fn enum_result(&self, value: Node<'a>, reported: Node<'a>) {
        if !self.has_enums() {
            return;
        }
        let Some(function) = function_around(value) else {
            return;
        };
        let Some(signature) = self.types.program.signature_of(function) else {
            return;
        };
        let (mut to, mut from) = (signature.return_type(), self.types.at(inside(value)));
        if is_async(function) {
            let (Some(awaited_to), Some(awaited_from)) = (to.awaited(), from.awaited()) else {
                return;
            };
            (to, from) = (awaited_to, awaited_from);
        }
        self.enum_value_of_type(to, value, from, reported);
    }

    /// `names[1]` for `names: { [size in Size]: string }`
    pub fn enum_key(&self, node: Node<'a>) {
        if !node.is(K::ElementAccessExpression) || is_ambient(node) || !self.has_enums() {
            return;
        }
        let keys = |declaration: &Node<'a>| -> Vec<Type<'a>> {
            let is_typed = matches!(
                declaration.kind(),
                K::GetAccessor
                    | K::Parameter
                    | K::PropertyDeclaration
                    | K::PropertySignature
                    | K::VariableDeclaration
            );
            let Some(r#type) = declaration.type_node().filter(|_| is_typed) else {
                return vec![];
            };
            match r#type.kind() {
                K::MappedType => {
                    let constraint = r#type.type_parameter().constraint();
                    constraint
                        .map(|node| self.types.at(node))
                        .into_iter()
                        .collect()
                }
                K::TypeLiteral => r#type
                    .members()
                    .iter()
                    .filter_map(|member| member.name())
                    .filter(|name| name.is(K::ComputedPropertyName))
                    .map(|name| self.types.at(name.expression()))
                    .collect(),
                _ => vec![],
            }
        };
        let object = inside(node.expression());
        let Some(symbol) = self.types.program.symbol_at(object) else {
            return;
        };
        let expected: Vec<Type<'a>> = symbol.declarations().iter().flat_map(keys).collect();
        if !expected
            .iter()
            .any(|&each| !enums_of(self.types, each).is_empty())
        {
            return;
        }
        let key = inside(node.argument_expression());
        let from = self.types.at(key);
        let is_wrong = |to: &Type<'a>| {
            self.is_mismatch(from, *to) || !self.types.program.is_assignable(from, *to)
        };
        if expected.iter().all(is_wrong) {
            self.report_enum(key, key, from, expected[0]);
        }
    }
}
