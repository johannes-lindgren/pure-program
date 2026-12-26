//! Values for a property of another type, in places where TypeScript does not check them.
//!
//! It checks nothing in `Object.assign(user, { age: "old" })`. And it forgets `[key]: value` in `{ ...form, [key]: value }` if `key` can be one of several
//! names: the result has the type of `form`, also if the value fits none of its properties.

use pure_typescript::{Literal, Node, SyntaxKind as K, Type, symbol_flags, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{
    around, declared_name, function_around, inside, is_assignment, is_pattern, logical_operator,
    shown,
};
use crate::types::{ANYTHING, constrained, intersected};

const NAME: &str = "no-unsafe-property-value";

/// How deep to follow type parameters that extend others.
const DEPTH: usize = 5;

/// The names that a key can have.
#[derive(Default)]
struct Names {
    known: Vec<String>,
    /// Any text, as for a `string`.
    are_any: bool,
    are_any_number: bool,
}

impl Names {
    fn of(key: Type<'_>) -> Self {
        let mut names = Self::default();
        for part in constrained(key).members() {
            for each in intersected(part) {
                match each.value() {
                    Some(Literal::Text(text)) => names.known.push(text.clone()),
                    Some(Literal::Number(number)) => names.known.push(number.to_string()),
                    _ => names.known.extend(each.property_key().map(str::to_owned)),
                }
                names.are_any |= each.has_flags(type_flags::STRING | type_flags::INDEX);
                names.are_any_number |= each.has_flags(type_flags::NUMBER);
            }
        }
        names
    }

    fn has(&self, name: &str) -> bool {
        self.are_any && !name.starts_with("__@")
            || self.are_any_number && name.parse::<f64>().is_ok()
            || self.known.iter().any(|known| known == name)
    }
}

struct Key<'a> {
    node: Node<'a>,
    r#type: Type<'a>,
    names: Names,
}

/// What a value has to fit to.
#[derive(Clone, Copy)]
enum Goal<'g, 'a> {
    /// The type of a property. It has no name if that can be any other one.
    Property(Option<&'g str>, Type<'a>),
    /// Every property of a type that depends on the call, such as `T`.
    Open(Type<'a>),
}

/// Whether TypeScript itself knows the name of a property with such a key.
fn is_one_name(key: Type<'_>) -> bool {
    key.is_literal()
        || key.has_flags(type_flags::UNIQUE_ES_SYMBOL | type_flags::ENUM_LITERAL) && !key.is_union()
}

/// Whether a type is about the keys of a type parameter, such as `K extends keyof T`.
fn is_key_of_open(key: Type<'_>, depth: usize) -> bool {
    if depth > DEPTH {
        return false;
    }
    let is_inside =
        |r#type: Option<Type<'_>>| r#type.is_some_and(|each| is_key_of_open(each, depth + 1));
    key.has_flags(type_flags::INDEX)
        || is_inside(key.own_constraint())
        || is_inside(key.checked())
        || key.is_union_or_intersection()
            && key
                .types()
                .iter()
                .any(|&part| is_key_of_open(part, depth + 1))
}

/// Whether both are the same name or the same property of one, so that both have the same value.
fn are_same(one: Node<'_>, other: Node<'_>) -> bool {
    let (one, other) = (inside(one), inside(other));
    one.kind() == other.kind()
        && match one.kind() {
            K::ThisKeyword => true,
            K::Identifier | K::PrivateIdentifier => one.text() == other.text(),
            K::PropertyAccessExpression => {
                are_same(one.expression(), other.expression())
                    && matches!((one.name(), other.name()), (Some(one), Some(other)) if are_same(one, other))
            }
            _ => false,
        }
}

impl<'a> Check<'_, 'a> {
    /// `{ ...form, [key]: value }`
    pub fn computed_keys(&self, literal: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let mut is_known_as_value = false;
        for (position, property) in literal.properties().iter().enumerate() {
            let Some(name) = property
                .name()
                .filter(|name| name.is(K::ComputedPropertyName))
            else {
                continue;
            };
            let node = inside(name.expression());
            let value = match property.kind() {
                K::PropertyAssignment => property.initializer(),
                K::MethodDeclaration => Some(property),
                _ => None,
            };
            let Some(value) = value else { continue };
            let r#type = self.types.at(node);
            if is_one_name(r#type) || r#type.is_any() {
                continue;
            }
            if !is_known_as_value && is_pattern(literal) {
                return;
            }
            is_known_as_value = true;
            let key = Key {
                node,
                r#type,
                names: Names::of(r#type),
            };
            if let Some((name, expected)) = self.misplaced(literal, position, &key, value) {
                self.report_misplaced(property, &key, value, name, expected);
            }
        }
    }

    /// `Object.assign(user, { age: "old" })`
    pub fn assigned_properties(&self, call: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let callee = inside(call.expression());
        if !callee.is(K::PropertyAccessExpression)
            || callee.name().is_none_or(|name| name.text() != "assign")
        {
            return;
        }
        let object = inside(callee.expression());
        if !object.is(K::Identifier)
            || object.text() != "Object"
            || self.types.is_declared_here(object)
        {
            return;
        }
        let mut arguments = call.arguments().iter();
        let Some(target) = arguments
            .next()
            .filter(|target| !target.is(K::SpreadElement))
        else {
            return;
        };
        let target = self.types.constrained_at(inside(target));
        if target.has_flags(ANYTHING) {
            return;
        }
        for source in arguments.filter(|source| !source.is(K::SpreadElement)) {
            self.assigned(source, target, None);
        }
    }

    /// Checks what `Object.assign` copies from one value. `place` is the object that it is spread in.
    fn assigned(&self, source: Node<'a>, target: Type<'a>, place: Option<(Node<'a>, usize)>) {
        let source = inside(source);
        match source.kind() {
            K::ConditionalExpression => {
                self.assigned(source.when_true(), target, place);
                self.assigned(source.when_false(), target, place);
            }
            K::BinaryExpression if logical_operator(source).is_some() => {
                // What `&&` gives of its left side has no properties.
                if logical_operator(source) != Some(K::AmpersandAmpersandToken) {
                    self.assigned(source.left(), target, place);
                }
                self.assigned(source.right(), target, place);
            }
            K::ObjectLiteralExpression => self.assigned_literal(source, target),
            _ => self.assigned_type(source, target, place),
        }
    }

    fn assigned_literal(&self, literal: Node<'a>, target: Type<'a>) {
        for (position, property) in literal.properties().iter().enumerate() {
            if property.is(K::SpreadAssignment) {
                self.assigned(property.expression(), target, Some((literal, position)));
                continue;
            }
            let value = match property.kind() {
                K::PropertyAssignment => property.initializer(),
                K::ShorthandPropertyAssignment => property.name(),
                K::MethodDeclaration => Some(property),
                _ => None,
            };
            let (Some(value), Some(name)) = (value, property.name()) else {
                continue;
            };
            let mut names = vec![];
            if name.is(K::ComputedPropertyName) {
                let node = inside(name.expression());
                let r#type = self.types.at(node);
                if r#type.is_any() {
                    continue;
                }
                let key = Key {
                    node,
                    r#type,
                    names: Names::of(r#type),
                };
                if !is_one_name(r#type) {
                    let found = self.misplaced_in(target, literal, position, &key, value);
                    if let Some((name, expected)) = found {
                        self.report_misplaced(property, &key, value, name, expected);
                    }
                    continue;
                }
                names = key.names.known;
            } else if let Some(name) = declared_name(name) {
                names.push(name.to_owned());
            }
            for name in names {
                let expected = self.assigned_property(target, &name);
                if let Some(expected) = expected
                    && !self.fits(value, None, Goal::Property(Some(&name), expected))
                    && !self.is_replaced(literal, position, &name)
                {
                    self.report_assigned(
                        property,
                        &shown_name(&name),
                        self.types.at(value),
                        expected,
                    );
                }
            }
        }
    }

    fn assigned_type(&self, source: Node<'a>, target: Type<'a>, place: Option<(Node<'a>, usize)>) {
        let program = self.types.program;
        for part in self.types.constrained_at(source).members() {
            if part.has_flags(type_flags::PRIMITIVE | ANYTHING) || part == target {
                continue;
            }
            for &own in part.properties() {
                // `Object.assign` does not copy the methods of a class, or the `length` of a list.
                let is_not_copied = self.types.is_built_in(own)
                    || own.declarations().iter().any(|declaration| {
                        matches!(
                            declaration.kind(),
                            K::MethodDeclaration | K::GetAccessor | K::SetAccessor
                        ) && matches!(
                            declaration.outer().kind(),
                            K::ClassDeclaration | K::ClassExpression
                        )
                    });
                if is_not_copied {
                    continue;
                }
                let name = own.escaped_name();
                let Some(expected) = self.assigned_property(target, name) else {
                    continue;
                };
                let actual = own.r#type();
                // One that is not there is not copied.
                let is_fine = program.is_assignable(actual, expected)
                    || own.has_flags(symbol_flags::OPTIONAL)
                        && actual.members().into_iter().all(|value| {
                            value.has_flags(type_flags::UNDEFINED)
                                || program.is_assignable(value, expected)
                        });
                let is_replaced = || {
                    place.is_some_and(|(literal, position)| {
                        self.is_replaced(literal, position, name)
                    })
                };
                if !is_fine && !is_replaced() {
                    self.report_assigned(source, &shown_name(name), actual, expected);
                    return;
                }
            }
            if let (Some(actual), Some(expected)) =
                (part.string_index_type(), target.string_index_type())
                && !program.is_assignable(actual, expected)
            {
                self.report_assigned(source, "a property", actual, expected);
                return;
            }
        }
    }

    /// The type that a property of the target of `Object.assign` has to have.
    fn assigned_property(&self, target: Type<'a>, name: &str) -> Option<Type<'a>> {
        self.property_of(target, name).or_else(|| {
            target
                .string_index_type()
                .filter(|_| !name.starts_with("__@"))
        })
    }

    fn report_assigned(&self, node: Node<'a>, name: &str, actual: Type<'a>, expected: Type<'a>) {
        let (actual, expected) = (actual.text(), expected.text());
        self.report(
            NAME,
            node,
            format!(
                "This gives {name} a value of the type `{actual}`, but it has the type `{expected}`. TypeScript does not check that in `Object.assign`."
            ),
        );
    }

    fn report_misplaced(
        &self,
        property: Node<'a>,
        key: &Key<'a>,
        value: Node<'a>,
        name: Option<String>,
        expected: Type<'a>,
    ) {
        let (shown_key, expected, actual) = (
            shown(key.node),
            expected.text(),
            self.types.at(value).text(),
        );
        let subject = if shown_key == "This" {
            "This key"
        } else {
            &shown_key
        };
        let message = match name {
            Some(name) => format!(
                "{subject} can be {name}, which has the type `{expected}`, but this value has the type `{actual}`. TypeScript does not check that for a computed key. Tie the type of the value to the key, as in `<K extends keyof T>(key: K, value: T[K])`, or check in code which key it is."
            ),
            None => format!(
                "{subject} can be any key of `{expected}`, but this value has the type `{actual}`, which does not have to fit all of them. TypeScript does not check that for a computed key. Tie the type of the value to the key, as in `<K extends keyof T>(key: K, value: T[K])`."
            ),
        };
        self.report(NAME, property, message);
    }

    /// The first property that the key can name and that the value does not fit.
    fn misplaced(
        &self,
        literal: Node<'a>,
        position: usize,
        key: &Key<'a>,
        value: Node<'a>,
    ) -> Option<(Option<String>, Type<'a>)> {
        let program = self.types.program;
        let own = self.types.at(literal);
        let is_kept = around(literal).0.is(K::SatisfiesExpression);
        let expected = program.contextual_type(literal).filter(|_| !is_kept);
        if expected.is_some_and(|expected| expected.has_flags(ANYTHING)) {
            return None;
        }
        let parts = expected.map(Type::members).unwrap_or_default();
        // Who infers the type of `T` from this object gets that of the object itself.
        let is_own = expected.is_none()
            || parts
                .iter()
                .any(|part| part.has_flags(type_flags::INSTANTIABLE));
        for made in own.members() {
            let fitting = parts.iter().copied().filter(|part| {
                !part.has_flags(type_flags::PRIMITIVE | type_flags::INSTANTIABLE)
                    && program.is_assignable(made, *part)
            });
            let mut first = None;
            // It is enough if a value fits to one part of a union.
            for goal in fitting.chain(is_own.then_some(made)) {
                let found = self.misplaced_in(goal, literal, position, key, value);
                if found.is_none() {
                    first = None;
                    break;
                }
                first = first.or(found);
            }
            if first.is_some() {
                return first;
            }
        }
        None
    }

    fn misplaced_in(
        &self,
        goal: Type<'a>,
        literal: Node<'a>,
        position: usize,
        key: &Key<'a>,
        value: Node<'a>,
    ) -> Option<(Option<String>, Type<'a>)> {
        let fits = |goal: Goal<'_, 'a>| self.fits(value, Some(key), goal);
        if is_key_of_open(key.r#type, 0) {
            let is_open = |part: &Type<'a>| {
                part.is_type_parameter()
                    // Its keys are only known in the call.
                    || part.template().is_some() && part.properties().is_empty()
            };
            let mut open = intersected(goal).into_iter().filter(is_open);
            if let Some(part) = open.find(|&part| !fits(Goal::Open(part))) {
                return Some((None, part));
            }
        }
        // Another name than those that the type has is what an index signature is for.
        let index = goal.string_index_type();
        if let Some(index) = index.filter(|_| key.names.are_any) {
            return (!fits(Goal::Property(None, index)))
                .then(|| (Some("another name".to_owned()), index));
        }
        let wrong = |name: &str, r#type: Type<'a>| {
            (!fits(Goal::Property(Some(name), r#type))
                && !self.is_replaced(literal, position, name))
            .then(|| (Some(shown_name(name)), r#type))
        };
        if !key.names.are_any && !key.names.are_any_number {
            return key.names.known.iter().find_map(|name| {
                let property = self.property_of(goal, name);
                wrong(name, property.or(index)?)
            });
        }
        goal.properties().iter().find_map(|property| {
            let name = property.escaped_name();
            // Such as `#name`, which no key can be.
            (key.names.has(name)
                && !name.starts_with("__#")
                // Such as the methods of a list or a `CSSStyleDeclaration`.
                && !self.types.is_built_in(*property))
            .then(|| wrong(name, property.r#type()))?
        })
    }

    /// The type of a property with the name as TypeScript has it, also for a symbol.
    fn property_of(&self, r#type: Type<'a>, name: &str) -> Option<Type<'a>> {
        let found = if name.starts_with("__@") {
            let mut all = r#type.properties().iter().copied();
            all.find(|property| property.escaped_name() == name)
        } else {
            r#type.property(name)
        };
        found.map(|property| property.r#type())
    }

    /// Whether something later in the object always has the same name.
    fn is_replaced(&self, literal: Node<'a>, position: usize, name: &str) -> bool {
        let mut later = literal.properties().iter().skip(position + 1);
        later.any(|property| {
            if property.is(K::SpreadAssignment) {
                let spread = self.types.constrained_at(property.expression());
                return spread.members().into_iter().all(|part| {
                    let mut own = part.properties().iter();
                    own.any(|own| {
                        own.escaped_name() == name && !own.has_flags(symbol_flags::OPTIONAL)
                    })
                });
            }
            let Some(own) = property.name() else {
                return false;
            };
            if own.is(K::ComputedPropertyName) {
                let r#type = self.types.at(inside(own.expression()));
                return is_one_name(r#type) && Names::of(r#type).has(name);
            }
            declared_name(own) == Some(name)
        })
    }

    /// Whether a value fits, or each of the values that it can be.
    fn fits(&self, value: Node<'a>, key: Option<&Key<'a>>, goal: Goal<'_, 'a>) -> bool {
        let value = inside(value);
        if self.type_fits(self.types.at(value), key, goal) {
            return true;
        }
        match value.kind() {
            K::ConditionalExpression => {
                return self.fits(value.when_true(), key, goal)
                    && self.fits(value.when_false(), key, goal);
            }
            K::BinaryExpression
                if matches!(
                    logical_operator(value),
                    Some(K::BarBarToken | K::QuestionQuestionToken)
                ) =>
            {
                return self.fits_without_nothing(value.left(), key, goal)
                    && self.fits(value.right(), key, goal);
            }
            _ => {}
        }
        if let Some(key) = key
            && (self.is_same_place(value, key, goal, false) || self.is_pair(value, key, goal))
        {
            return true;
        }
        matches!(goal, Goal::Property(_, r#type) if self.written_fits(value, r#type))
    }

    /// Whether the left side of `value ?? other` fits if it is not `null` or `undefined`.
    fn fits_without_nothing(
        &self,
        value: Node<'a>,
        key: Option<&Key<'a>>,
        goal: Goal<'_, 'a>,
    ) -> bool {
        self.type_fits(self.types.at(inside(value)).non_nullable(), key, goal)
            || key.is_some_and(|key| self.is_same_place(inside(value), key, goal, true))
            || self.fits(value, key, goal)
    }

    fn type_fits(&self, r#type: Type<'a>, key: Option<&Key<'a>>, goal: Goal<'_, 'a>) -> bool {
        if r#type.has_flags(type_flags::ANY | type_flags::NEVER) {
            return true;
        }
        let is_assignable = |to| self.types.program.is_assignable(r#type, to);
        if matches!(goal, Goal::Property(_, to) if is_assignable(to)) {
            return true;
        }
        key.is_some_and(|key| {
            let mut members = r#type.members().into_iter();
            members.all(|part| self.tied_type_fits(part, key, goal, 0))
        })
    }

    /// `Form[K]` fits if `K` is the type of the key.
    fn tied_type_fits(
        &self,
        part: Type<'a>,
        key: &Key<'a>,
        goal: Goal<'_, 'a>,
        depth: usize,
    ) -> bool {
        let program = self.types.program;
        match goal {
            Goal::Property(_, to) if program.is_assignable(part, to) => return true,
            Goal::Open(open)
                if open
                    .template()
                    .is_some_and(|to| program.is_assignable(part, to)) =>
            {
                return true;
            }
            _ => {}
        }
        intersected(part).into_iter().any(|each| {
            if let Some((object, index)) = each.accessed() {
                let is_tied = index.is_type_parameter() && intersected(key.r#type).contains(&index);
                return is_tied && self.object_fits(object, goal);
            }
            // `V extends Form[K]`
            depth < DEPTH
                && each.own_constraint().is_some_and(|wider| {
                    let mut members = wider.members().into_iter();
                    members.all(|wider| self.tied_type_fits(wider, key, goal, depth + 1))
                })
        })
    }

    /// Whether what an object has under a key fits what is expected under the same one.
    fn object_fits(&self, object: Type<'a>, goal: Goal<'_, 'a>) -> bool {
        match goal {
            Goal::Property(None, _) => false,
            Goal::Property(Some(name), to) => object.members().into_iter().all(|part| {
                self.property_of(part, name)
                    .is_some_and(|own| self.types.program.is_assignable(own, to))
            }),
            Goal::Open(open) => {
                let is_accessed = |part: Type<'a>| {
                    part.accessed()
                        .is_some_and(|(from, _)| intersected(object).contains(&from))
                };
                intersected(object).contains(&open)
                    || open
                        .template()
                        .is_some_and(|to| to.members().into_iter().any(is_accessed))
            }
        }
    }

    /// `[key]: form[key]`
    fn is_same_place(
        &self,
        value: Node<'a>,
        key: &Key<'a>,
        goal: Goal<'_, 'a>,
        is_never_nothing: bool,
    ) -> bool {
        if !value.is(K::ElementAccessExpression) || !are_same(value.argument_expression(), key.node)
        {
            return false;
        }
        let object = self.types.at(inside(value.expression()));
        let certain = object.non_nullable();
        if is_never_nothing && let Goal::Property(Some(name), to) = goal {
            return certain.members().into_iter().all(|part| {
                self.property_of(part, name).is_some_and(|own| {
                    let own = own.non_nullable();
                    self.types.program.is_assignable(own, to)
                })
            });
        }
        let may_be_missing = !is_never_nothing && certain != object && !object.is_type_parameter();
        let is_missing_fine = || {
            let undefined = self.types.program.undefined_type();
            matches!(goal, Goal::Property(_, to) if self.types.program.is_assignable(undefined, to))
        };
        self.object_fits(certain, goal) && (!may_be_missing || is_missing_fine())
    }

    /// `[change.key]: change.value`, where each part of the type of `change` has both.
    fn is_pair(&self, value: Node<'a>, key: &Key<'a>, goal: Goal<'_, 'a>) -> bool {
        let Goal::Property(Some(name), to) = goal else {
            return false;
        };
        let Some((whole, key_name, value_name)) = self.pair(key.node, value) else {
            return false;
        };
        let mut is_found = false;
        let are_fine = constrained(whole).members().into_iter().all(|part| {
            let Some(own_key) = self.property_of(part, &key_name) else {
                return false;
            };
            if !Names::of(own_key).has(name) {
                return true;
            }
            is_found = true;
            self.property_of(part, &value_name)
                .is_some_and(|own| self.types.program.is_assignable(own, to))
        });
        is_found && are_fine
    }

    /// The type of the object that a key and a value are from, and their names in it.
    fn pair(&self, key: Node<'a>, value: Node<'a>) -> Option<(Type<'a>, String, String)> {
        let name = |access: Node<'a>| access.name().map(|name| name.text().to_owned());
        if key.is(K::PropertyAccessExpression) && value.is(K::PropertyAccessExpression) {
            let object = key.expression();
            return are_same(object, value.expression())
                .then(|| Some((self.types.at(inside(object)), name(key)?, name(value)?)))?;
        }
        let (key, value) = (self.unpacked(key)?, self.unpacked(value)?);
        let pattern = key.outer();
        if value.outer() != pattern {
            return None;
        }
        Some((
            self.types.at(pattern),
            name_in_pattern(key)?,
            name_in_pattern(value)?,
        ))
    }

    /// Where a name is declared in `{ key, value }`, if it always keeps that value.
    fn unpacked(&self, name: Node<'a>) -> Option<Node<'a>> {
        if !name.is(K::Identifier) {
            return None;
        }
        let symbol = self.types.program.symbol_at(name)?;
        let &[element] = symbol.declarations() else {
            return None;
        };
        if !element.is(K::BindingElement)
            || element.initializer().is_some()
            || element.dot_dot_dot_token().is_some()
        {
            return None;
        }
        let holder = element.outer().outer();
        let scope = match holder.kind() {
            K::Parameter => holder.outer(),
            _ => function_around(holder).unwrap_or(holder.file.root()),
        };
        let is_changed = scope.walk(|_| true).any(|node| {
            let target = match node.kind() {
                K::BinaryExpression if is_assignment(node.operator_token().kind()) => node.left(),
                K::ForOfStatement | K::ForInStatement => match node.initializer() {
                    Some(target) if !target.is(K::VariableDeclarationList) => target,
                    _ => return false,
                },
                _ => return false,
            };
            target
                .walk(|_| true)
                .any(|part| part.is(K::Identifier) && part.text() == name.text())
        });
        (!is_changed).then_some(element)
    }

    /// Whether a list or an object that is written here fits. TypeScript does not know what is
    /// expected of it, and says that `{ kind: "circle" }` has a `kind: string`.
    fn written_fits(&self, value: Node<'a>, to: Type<'a>) -> bool {
        let fits = |value: Node<'a>, to: Type<'a>| self.fits(value, None, Goal::Property(None, to));
        let parts = constrained(to).members();
        match value.kind() {
            K::ArrayLiteralExpression => parts.into_iter().any(|part| {
                let elements = value.elements();
                if part.is_tuple() {
                    let expected = part.arguments();
                    return elements.len() == expected.len()
                        && elements.iter().zip(expected).all(|(element, &to)| {
                            !element.is(K::SpreadElement) && fits(element, to)
                        });
                }
                part.is_array_like()
                    && part.number_index_type().is_some_and(|each| {
                        elements.iter().all(|element| {
                            if !element.is(K::SpreadElement) {
                                return fits(element, each);
                            }
                            let list = self.types.at(inside(element.expression()));
                            list.number_index_type()
                                .is_some_and(|own| self.types.program.is_assignable(own, each))
                        })
                    })
            }),
            K::ObjectLiteralExpression => parts.into_iter().any(|part| {
                if part.has_flags(type_flags::PRIMITIVE) {
                    return false;
                }
                let mut written = vec![];
                for property in value.properties().iter() {
                    let own = match property.kind() {
                        K::PropertyAssignment => property.initializer(),
                        K::ShorthandPropertyAssignment => property.name(),
                        _ => None,
                    };
                    let (Some(own), Some(name)) = (own, property.name().and_then(declared_name))
                    else {
                        return false;
                    };
                    let expected = self.property_of(part, name).or(part.string_index_type());
                    if !expected.is_some_and(|expected| fits(own, expected)) {
                        return false;
                    }
                    written.push(name);
                }
                part.properties().iter().all(|property| {
                    property.has_flags(symbol_flags::OPTIONAL) || written.contains(&property.name())
                })
            }),
            _ => false,
        }
    }
}

fn name_in_pattern(element: Node<'_>) -> Option<String> {
    let pattern = element.outer();
    if pattern.is(K::ArrayBindingPattern) {
        return pattern
            .elements()
            .position(element)
            .map(|place| place.to_string());
    }
    let name = element.property_name().or(element.name())?;
    declared_name(name).map(str::to_owned)
}

/// The name of a property for a message.
fn shown_name(name: &str) -> String {
    match name
        .strip_prefix("__@")
        .and_then(|rest| rest.split('@').next())
    {
        Some(symbol) => format!("`[{symbol}]`"),
        None => format!("`{name}`"),
    }
}
