//! Operators and built-in functions that give something surprising for some types.

use pure_typescript::{Node, SyntaxKind as K, Type, object_flags, symbol_flags, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{inside, is_access, is_function_value, is_pattern, shown};
use crate::types::{
    ANYTHING, HasText, MOST_INSIDE, any_has, constrained, is_text, itself_or_base, some_part,
    well_known_property,
};

/// Errors and addresses. As a text, they are what they say.
const READABLE: [&str; 4] = ["Error", "RegExp", "URL", "URLSearchParams"];

fn together(parts: impl Iterator<Item = HasText>) -> HasText {
    let mut parts = parts.peekable();
    let Some(&first) = parts.peek() else {
        return HasText::Always;
    };
    if parts.all(|part| part == first) {
        first
    } else {
        HasText::Sometimes
    }
}

fn worst(parts: impl Iterator<Item = HasText>) -> HasText {
    parts.fold(HasText::Always, |worst, part| match (worst, part) {
        (HasText::Never, _) | (_, HasText::Never) => HasText::Never,
        (HasText::Sometimes, _) | (_, HasText::Sometimes) => HasText::Sometimes,
        _ => HasText::Always,
    })
}

fn best(mut parts: impl Iterator<Item = HasText>) -> HasText {
    if parts.any(|part| part == HasText::Always) {
        HasText::Always
    } else {
        HasText::Never
    }
}

/// What an object without a method `toString` of its own gives.
fn has_text_of_its_own(r#type: Type<'_>) -> bool {
    if well_known_property(r#type, "toPrimitive").is_some() {
        return true;
    }
    let declarations: Vec<_> = ["toLocaleString", "toString", "valueOf"]
        .into_iter()
        .filter_map(|name| r#type.property(name))
        .flat_map(|property| property.declarations())
        .collect();
    let is_of_any_object = |declaration: &&Node<'_>| {
        let owner = declaration.outer();
        owner.is(K::InterfaceDeclaration)
            && owner.name().is_some_and(|name| name.text() == "Object")
    };
    declarations.is_empty() || !declarations.iter().all(is_of_any_object)
}

/// `seen` are the lists around it, which can contain themselves.
fn text_of<'a>(r#type: Type<'a>, seen: &[Type<'a>]) -> HasText {
    if seen.len() > MOST_INSIDE
        || seen.contains(&r#type)
        || r#type.has_flags(type_flags::PRIMITIVE | ANYTHING)
    {
        return HasText::Always;
    }
    if r#type.is_type_parameter() {
        return r#type
            .constraint()
            .map_or(HasText::Always, |constraint| text_of(constraint, seen));
    }
    let is_readable = |each: Type<'a>| {
        each.symbol()
            .is_some_and(|symbol| READABLE.contains(&symbol.name()))
    };
    if itself_or_base(r#type, &is_readable).is_some() {
        return HasText::Always;
    }
    if r#type.is_intersection() {
        return best(r#type.types().iter().map(|&part| text_of(part, seen)));
    }
    if r#type.is_union() {
        return together(r#type.types().iter().map(|&part| text_of(part, seen)));
    }
    if let Some(found) = text_of_list(r#type, seen) {
        return found;
    }
    if has_text_of_its_own(r#type) {
        HasText::Always
    } else {
        HasText::Never
    }
}

/// A list is the texts of what is inside.
fn text_of_list<'a>(r#type: Type<'a>, seen: &[Type<'a>]) -> Option<HasText> {
    if r#type.is_tuple() {
        let inside = [seen, &[r#type]].concat();
        let parts = r#type.arguments().iter();
        return Some(worst(parts.map(|&part| text_of(part, &inside))));
    }
    if !r#type.has_flags(type_flags::OBJECT) || !r#type.is_array() {
        return None;
    }
    let inside = [seen, &[r#type]].concat();
    Some(
        r#type
            .number_index_type()
            .map_or(HasText::Always, |each| text_of(each, &inside)),
    )
}

fn text_of_joined(r#type: Type<'_>) -> HasText {
    if r#type.is_union() {
        return together(r#type.types().iter().copied().map(text_of_joined));
    }
    if r#type.is_intersection() {
        return best(r#type.types().iter().copied().map(text_of_joined));
    }
    text_of_list(r#type, &[]).unwrap_or(HasText::Always)
}

impl<'a> Check<'_, 'a> {
    fn text_of_object(&self, node: Node<'a>) {
        let r#type = self.types.at(node);
        let found = self
            .types
            .answers
            .have_text
            .get(r#type, || text_of(r#type, &[]));
        self.report_text(node, found);
    }

    fn report_text(&self, node: Node<'a>, found: HasText) {
        let how = match found {
            HasText::Always => return,
            HasText::Never => "is",
            HasText::Sometimes => "can be",
        };
        self.report(
            "no-base-to-string",
            node,
            format!(
                "{} {how} an object without a text of its own, so this gives `[object Object]`.",
                shown(node)
            ),
        );
    }

    /// `text + value`
    pub fn text_of_object_in_sum(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-base-to-string") }) {
            return;
        }
        let (left, right) = (inside(node.left()), inside(node.right()));
        if is_text(self.types.at(left)) {
            self.text_of_object(right);
        } else if is_text(self.types.at(right)) {
            self.text_of_object(left);
        }
    }

    /// `${value}`
    pub fn text_of_object_in_template(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-base-to-string") }) {
            return;
        }
        if !node.outer().is(K::TaggedTemplateExpression) {
            for span in node.template_spans().iter() {
                self.text_of_object(inside(span.expression()));
            }
        }
    }

    /// `String(value)`, `value.toString()` and `list.join()`
    pub fn text_of_object_in_call(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-base-to-string") }) {
            return;
        }
        let callee = inside(node.expression());
        if callee.is(K::Identifier) && callee.text() == "String" {
            let first = node.arguments().first();
            if let Some(value) = first.filter(|value| !value.is(K::SpreadElement))
                && !self.types.is_declared_here(callee)
            {
                self.text_of_object(inside(value));
            }
            return;
        }
        let Some(name) = callee
            .is(K::PropertyAccessExpression)
            .then(|| callee.name())
            .flatten()
        else {
            return;
        };
        let object = inside(callee.expression());
        match name.text() {
            "toString" | "toLocaleString" => self.text_of_object(object),
            "join" => {
                self.report_text(object, text_of_joined(self.types.constrained_at(object)));
            }
            _ => {}
        }
    }

    /// `left + right` for anything but two numbers or two texts.
    pub fn sum(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("restrict-plus-operands") }) {
            return;
        }
        let operands = [inside(node.left()), inside(node.right())];
        let types = operands.map(|operand| self.types.constrained_at(operand));
        let kind = |r#type: Type<'a>| {
            [
                type_flags::NUMBER_LIKE,
                type_flags::STRING_LIKE,
                type_flags::BIG_INT_LIKE,
            ]
            .into_iter()
            .find(|&flags| r#type.members().iter().all(|part| part.has_flags(flags)))
        };
        if let (Some(left), Some(right)) = (kind(types[0]), kind(types[1]))
            && left == right
        {
            return;
        }
        let mut has_wrong_side = false;
        for (operand, r#type) in operands.into_iter().zip(types) {
            const WRONG: u32 = ANYTHING
                | type_flags::ES_SYMBOL_LIKE
                | type_flags::NEVER
                | type_flags::BOOLEAN_LIKE
                | type_flags::NULL
                | type_flags::UNDEFINED;
            let is_object = |part: Type<'a>| {
                if part.is_intersection() {
                    let parts = part.types();
                    parts.iter().all(|each| each.has_flags(type_flags::OBJECT))
                } else {
                    part.has_flags(type_flags::OBJECT)
                }
            };
            if any_has(r#type, WRONG) || r#type.members().into_iter().any(is_object) {
                has_wrong_side = true;
                self.report(
                    "restrict-plus-operands",
                    operand,
                    format!(
                        "`+` is only for two numbers or two texts, and this has the type `{}`.",
                        r#type.text()
                    ),
                );
            }
        }
        if has_wrong_side {
            return;
        }
        let mixes = |one: u32, other: u32| {
            any_has(types[0], one) && any_has(types[1], other)
                || any_has(types[1], one) && any_has(types[0], other)
        };
        let is_text_with_number = mixes(
            type_flags::STRING_LIKE,
            type_flags::NUMBER_LIKE | type_flags::BIG_INT_LIKE,
        );
        if is_text_with_number || mixes(type_flags::NUMBER_LIKE, type_flags::BIG_INT_LIKE) {
            let reason = if is_text_with_number {
                "so the result can be a text instead of a sum. For a text, use a template"
            } else {
                "which cannot be added"
            };
            self.report(
                "restrict-plus-operands",
                node,
                format!(
                    "This adds a `{}` and a `{}`, {reason}.",
                    types[0].text(),
                    types[1].text()
                ),
            );
        }
    }

    /// `${value}` for a value that is no good text, such as `undefined`.
    pub fn template_values(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("restrict-template-expressions") }) {
            return;
        }
        if node.outer().is(K::TaggedTemplateExpression) {
            return;
        }
        for span in node.template_spans().iter() {
            let value = inside(span.expression());
            let r#type = self.types.constrained_at(value);
            if !self.is_good_in_template(r#type) {
                self.report(
                    "restrict-template-expressions",
                    value,
                    format!(
                        "This has the type `{}`, which is no text or number, so the result can be a text such as `undefined`.",
                        r#type.text()
                    ),
                );
            }
        }
    }

    fn is_good_in_template(&self, r#type: Type<'a>) -> bool {
        if r#type.is_union() {
            let parts = r#type.types();
            return parts.iter().all(|&part| self.is_good_in_template(part));
        }
        if r#type.is_intersection() {
            let parts = r#type.types();
            return parts.iter().any(|&part| self.is_good_in_template(part));
        }
        r#type
            .has_flags(type_flags::STRING_LIKE | type_flags::NUMBER_LIKE | type_flags::BIG_INT_LIKE)
            || self
                .types
                .is_built_in_named(r#type, &["Error", "URL", "URLSearchParams"])
    }

    /// `-value`
    pub fn negated(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-unsafe-unary-minus") }) {
            return;
        }
        let r#type = self.types.constrained_at(inside(node.operand()));
        let is_number = |part: &Type<'a>| {
            part.has_flags(
                type_flags::ANY
                    | type_flags::NEVER
                    | type_flags::BIG_INT_LIKE
                    | type_flags::NUMBER_LIKE,
            )
        };
        if !r#type.members().iter().all(is_number) {
            self.report(
                "no-unsafe-unary-minus",
                node,
                format!(
                    "`-` is only for numbers, and this has the type `{}`.",
                    r#type.text()
                ),
            );
        }
    }

    /// `delete list[0]`
    pub fn deleted_element(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-array-delete") }) {
            return;
        }
        let access = inside(node.expression());
        if !is_access(access) {
            return;
        }
        let r#type = self.types.constrained_at(inside(access.expression()));
        let is_list = |part: &Type<'a>| {
            part.is_tuple() || part.has_flags(type_flags::OBJECT) && part.is_array()
        };
        let is_meant = if r#type.is_union() {
            r#type.types().iter().all(is_list)
        } else if r#type.is_intersection() {
            r#type.types().iter().any(is_list)
        } else {
            is_list(&r#type)
        };
        if is_meant {
            self.report(
                "no-array-delete",
                node,
                "`delete` leaves a hole in the list, and does not change its length. Use `splice` or `filter`.",
            );
        }
    }

    /// `for (const index in list)`
    pub fn for_in(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-for-in-array") }) {
            return;
        }
        let r#type = self.types.constrained_at(inside(node.expression()));
        let is_list = |part: Type<'a>| {
            part.number_index_type().is_some()
                && part
                    .property("length")
                    .is_some_and(|length| length.r#type().has_flags(type_flags::NUMBER_LIKE))
        };
        if some_part(r#type, &is_list) {
            self.report_range(
                "no-for-in-array",
                node.start(),
                node.expression().end(),
                "`for (... in ...)` gives the indexes of a list as texts, leaves out holes, and gives other properties too. Use `for (... of ...)`.",
            );
        }
    }

    /// `[...text]` and `{ ...value }`
    pub fn spread(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-misused-spread") }) {
            return;
        }
        let value = inside(node.expression());
        let is_string = |part: Type<'a>| part.has_flags(type_flags::STRING_LIKE);
        if node.is(K::SpreadElement) {
            let outer = node.outer();
            let is_meant = outer.is(K::CallExpression)
                || outer.is(K::ArrayLiteralExpression) && !is_pattern(outer);
            if is_meant && some_part(self.types.constrained_at(value), &is_string) {
                self.report(
                    "no-misused-spread",
                    node,
                    "`...` takes a text apart into code points, which breaks some emojis and letters into pieces. Use `Intl.Segmenter`.",
                );
            }
            return;
        }
        if node.is(K::SpreadAssignment) && is_pattern(node.outer()) {
            return;
        }
        let r#type = self.types.constrained_at(value);
        if let Some(message) = self.lost_by_spread(r#type) {
            self.report("no-misused-spread", node, message);
        }
    }

    fn lost_by_spread(&self, r#type: Type<'a>) -> Option<&'static str> {
        let is_object = |part: Type<'a>| part.has_flags(type_flags::OBJECT);
        let is_named = |names: &'static [&'static str]| {
            move |part: Type<'a>| self.types.is_built_in_named(part, names)
        };
        let is_function =
            |part: Type<'a>| !part.call_signatures().is_empty() && part.properties().is_empty();
        let is_list = |part: Type<'a>| is_object(part) && (part.is_tuple() || part.is_array());
        let is_iterable =
            |part: Type<'a>| is_object(part) && well_known_property(part, "iterator").is_some();
        if !some_part(r#type, &is_object) {
            return None;
        }
        if some_part(r#type, &is_named(&["Promise"])) {
            Some("This is a promise, which has no properties. Put `await` before it.")
        } else if some_part(r#type, &is_function) {
            Some("This is a function without properties. Did you mean to call it?")
        } else if some_part(r#type, &is_named(&["Map", "ReadonlyMap", "WeakMap"])) {
            Some(
                "The entries of a `Map` are no properties, so this gives nothing. Use `Object.fromEntries`.",
            )
        } else if some_part(r#type, &is_list) {
            Some("A list in an object gives a property for each index. Did you mean `[...list]`?")
        } else if some_part(r#type, &is_iterable) {
            Some("What this contains is not in its properties, so it gets lost here.")
        } else if some_part(r#type, &is_class_instance) {
            Some("This is made by a class, and loses its methods here.")
        } else if some_part(r#type, &is_class) {
            Some("This is a class. Only its static properties are kept here.")
        } else {
            None
        }
    }

    /// `setTimeout("run()")` and `new Function("return 1")`
    pub fn implied_eval(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-implied-eval") }) {
            return;
        }
        let callee = inside(node.expression());
        let Some(name) = self.global_name(callee) else {
            return;
        };
        if name == "Function" {
            let r#type = self.types.at(callee);
            if r#type.symbol().is_none()
                || self
                    .types
                    .is_built_in_named(r#type, &["FunctionConstructor"])
            {
                self.report(
                    "no-implied-eval",
                    node,
                    "This runs a text as code, which nothing checks. Write a function.",
                );
            }
            return;
        }
        let takes_function = matches!(
            name,
            "execScript" | "setImmediate" | "setInterval" | "setTimeout"
        );
        let Some(handler) = node.arguments().first().filter(|_| takes_function) else {
            return;
        };
        let handler = inside(handler);
        if !self.is_function(handler) {
            self.report(
                "no-implied-eval",
                handler,
                format!("`{name}` runs a text as code, which nothing checks. Give it a function."),
            );
        }
    }

    /// The name of a global function that is called, also as `window.name`.
    fn global_name(&self, callee: Node<'a>) -> Option<&'a str> {
        let (name, first) = if callee.is(K::Identifier) {
            (callee.text(), callee)
        } else if is_access(callee) {
            let object = inside(callee.expression());
            let is_global = object.is(K::Identifier)
                && matches!(object.text(), "global" | "globalThis" | "window");
            let name = callee.name().or_else(|| {
                callee
                    .is(K::ElementAccessExpression)
                    .then(|| inside(callee.argument_expression()))
                    .filter(|name| name.is(K::StringLiteral))
            });
            (name.filter(|_| is_global)?.text(), object)
        } else {
            return None;
        };
        let is_known = matches!(
            name,
            "Function" | "execScript" | "setImmediate" | "setInterval" | "setTimeout"
        );
        (is_known && !self.types.is_declared_here(first)).then_some(name)
    }

    fn is_function(&self, node: Node<'a>) -> bool {
        if is_function_value(node) {
            return true;
        }
        let r#type = self.types.at(node);
        r#type
            .symbol()
            .is_some_and(|symbol| symbol.has_flags(symbol_flags::FUNCTION | symbol_flags::METHOD))
            || self.types.is_built_in_named(r#type, &["Function"])
            || !constrained(r#type).call_signatures().is_empty()
    }
}

/// Whether a value is made with `new`.
fn is_class_instance(r#type: Type<'_>) -> bool {
    let Some(symbol) = r#type
        .symbol()
        .filter(|_| r#type.construct_signatures().is_empty())
    else {
        return false;
    };
    // A built-in one such as `Date` is an interface, and a variable with the same name makes it.
    symbol.has_flags(symbol_flags::VALUE)
        && !r#type.has_object_flags(object_flags::ANONYMOUS)
        && !symbol.r#type().construct_signatures().is_empty()
}

fn is_class(r#type: Type<'_>) -> bool {
    r#type.has_object_flags(object_flags::INSTANTIATION_EXPRESSION_TYPE)
        || r#type
            .symbol()
            .and_then(|symbol| symbol.value_declaration())
            .is_some_and(|declaration| {
                matches!(declaration.kind(), K::ClassDeclaration | K::ClassExpression)
            })
}
