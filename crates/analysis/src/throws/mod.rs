//! Tells whether a call of a standard function can throw. The catalog says when, and here, the arguments can rule that out.

mod locales;
mod types;
mod values;

use pure_typescript::{Node, SyntaxKind as K, Type, type_flags};

use crate::builtins::Builtin;
use crate::context::Context;
use crate::syntax::{arguments_of, is_indirect, unwrap};
use locales::{Formatter, are_valid, is_locale_list};
use values::Value;

/// The largest text and the longest list that this counts as normal.
const LARGE: f64 = 1e6;

fn may_be_number(r#type: Type) -> bool {
    if r#type.is_union_or_intersection() {
        return r#type.types().iter().any(|&part| may_be_number(part));
    }
    r#type.has_flags(
        type_flags::ANY | type_flags::UNKNOWN | type_flags::NUMBER_LIKE | type_flags::INSTANTIABLE,
    )
}

fn is_of_type(r#type: Type, flags: u32) -> bool {
    r#type
        .members()
        .into_iter()
        .all(|part| part.has_flags(flags))
}

/// Whether `method` of a number takes this argument.
fn is_in_range(method: &str, value: Option<&Value>) -> bool {
    let range = match method {
        "toFixed" | "toExponential" => 0.0..=100.0,
        "toPrecision" => 1.0..=100.0,
        "toString" => 2.0..=36.0,
        _ => return false,
    };
    match value {
        None | Some(Value::Undefined) => true,
        Some(Value::Number(value)) => range.contains(&value.trunc()),
        _ => false,
    }
}

fn is_big_int(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Boolean(_)) => true,
        Some(Value::Number(value)) => value.fract() == 0.0,
        Some(Value::Text(text)) => {
            let text = text.trim();
            let digits = |start: [&str; 2], radix: u32| {
                start
                    .iter()
                    .find_map(|start| text.strip_prefix(start))
                    .is_some_and(|rest| {
                        !rest.is_empty() && rest.chars().all(|digit| digit.is_digit(radix))
                    })
            };
            let plain = text.strip_prefix(['+', '-']);
            let is_decimal = plain
                .unwrap_or(text)
                .chars()
                .all(|digit| digit.is_ascii_digit())
                && plain != Some("");
            is_decimal
                || digits(["0x", "0X"], 16)
                || digits(["0o", "0O"], 8)
                || digits(["0b", "0B"], 2)
        }
        _ => false,
    }
}

fn is_reg_exp(values: &[Value]) -> bool {
    let (pattern, flags) = match values {
        [] | [Value::Undefined] => return true,
        [Value::Text(pattern)] | [Value::Text(pattern), Value::Undefined] => (pattern, ""),
        [Value::Text(pattern), Value::Text(flags)] => (pattern, flags.as_str()),
        _ => return false,
    };
    let are_flags_valid = flags
        .chars()
        .enumerate()
        .all(|(index, flag)| "dgimsuvy".contains(flag) && !flags[..index].contains(flag))
        && !(flags.contains('u') && flags.contains('v'));
    are_flags_valid && regress::Regex::with_flags(pattern, flags).is_ok()
}

/// `%41` for each byte, and all of them together have to be text.
fn is_encoded(text: &str) -> bool {
    let mut bytes = vec![];
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        bytes.extend_from_slice(&rest.as_bytes()[..at]);
        let code = rest.get(at + 1..at + 3);
        let byte = code
            .filter(|code| code.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|code| u8::from_str_radix(code, 16).ok());
        let Some(byte) = byte else {
            return false;
        };
        bytes.push(byte);
        rest = &rest[at + 3..];
    }
    bytes.extend_from_slice(rest.as_bytes());
    std::str::from_utf8(&bytes).is_ok()
}

/// Whether a function takes these values. If it is not known, it does not.
fn takes(name: &str, values: &[Value]) -> bool {
    let first = values.first();
    match name {
        "BigIntConstructor" => is_big_int(first),
        "RegExpConstructor" => is_reg_exp(values),
        "JSON.parse" => matches!(first, Some(Value::Text(text))
            if serde_json::from_str::<serde_json::Value>(text).is_ok()),
        "String.normalize" => match first {
            None | Some(Value::Undefined) => true,
            Some(Value::Text(form)) => matches!(form.as_str(), "NFC" | "NFD" | "NFKC" | "NFKD"),
            _ => false,
        },
        "StringConstructor.fromCodePoint" => values.iter().all(|value| {
            matches!(value, Value::Number(code)
                if code.fract() == 0.0 && (0.0..=1_114_111.0).contains(code))
        }),
        "decodeURI" | "decodeURIComponent" => {
            matches!(first, Some(Value::Text(text)) if is_encoded(text))
        }
        // Half a character, which throws, is this character here.
        "encodeURI" | "encodeURIComponent" => match first {
            Some(Value::Text(text)) => !text.contains('\u{fffd}'),
            Some(Value::Number(_) | Value::Boolean(_)) => true,
            _ => false,
        },
        _ => false,
    }
}

/// Whether the function with this name takes these for the locale and options.
fn takes_locale(name: &str, values: &[Value]) -> bool {
    if name.starts_with("Temporal.") {
        return values.is_empty();
    }
    let name = name.strip_prefix("new ").unwrap_or(name);
    let mut parts = name.split('.');
    let (r#type, method) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let (locales, options) = (values.first(), values.get(1));
    match (r#type, method) {
        ("BigInt" | "Number", _) => are_valid(Formatter::Number, locales, options),
        ("Date", "toLocaleDateString") => are_valid(Formatter::Date, locales, options),
        ("Date", "toLocaleTimeString") => are_valid(Formatter::Time, locales, options),
        ("Date", _) => are_valid(Formatter::DateTime, locales, options),
        ("String", "localeCompare") => are_valid(Formatter::Collator, locales, options),
        ("String", _) | (_, "getCanonicalLocales") => is_locale_list(locales),
        _ => {
            let name = if r#type == "Intl" { method } else { r#type };
            Formatter::named(name.strip_suffix("Constructor").unwrap_or(name))
                .is_some_and(|formatter| are_valid(formatter, locales, options))
        }
    }
}

impl<'a> Context<'a> {
    /// Without a call, this is about the function itself, which can be called with anything that its type allows.
    pub fn can_throw(self, builtin: Option<&Builtin>, call: Option<Node<'a>>) -> bool {
        let Some(builtin) = builtin.filter(|builtin| builtin.may_throw()) else {
            return false;
        };
        let Some(rule) = &builtin.throws_unless else {
            return true;
        };
        let arguments = call.filter(|&call| !is_indirect(call)).map(arguments_of);
        let Some(arguments) =
            arguments.filter(|arguments| !arguments.iter().any(|each| each.is(K::SpreadElement)))
        else {
            return true;
        };
        !self.is_ruled_out(rule, &builtin.name, &arguments)
    }

    fn is_ruled_out(self, rule: &str, name: &str, arguments: &[Node<'a>]) -> bool {
        let first = arguments.first().copied();
        match rule {
            "it has argument 1" => arguments.len() > 1,
            "there is no argument 1" => arguments.len() < 2,
            "argument 0 is text" => first.is_some_and(|text| {
                let pattern = unwrap(text);
                is_of_type(self.type_at(text), type_flags::STRING_LIKE)
                    || (pattern.is(K::RegularExpressionLiteral)
                        && pattern
                            .text()
                            .rsplit_once('/')
                            .is_some_and(|(_, flags)| flags.contains('g')))
            }),
            "argument 0 can be JSON" => first.is_some_and(|value| {
                self.types_of(value)
                    .into_iter()
                    .all(|r#type| types::can_be_json(r#type))
            }),
            "the length is valid" => self.is_length_valid(name, arguments),
            "the number is in range" => self.values_in(arguments).is_some_and(|values| {
                let method = name.split('.').nth(1).unwrap_or_default();
                let first = values.first();
                if name.starts_with("IteratorObject.") || name.starts_with("String.") {
                    matches!(first, Some(Value::Number(value)) if (0.0..=LARGE).contains(value))
                } else {
                    is_in_range(method, first)
                }
            }),
            "the locale and options are valid" => {
                // These come after the text that is compared.
                let is_compared = name == "String.localeCompare";
                let arguments = arguments.get(usize::from(is_compared)..);
                self.values_in(arguments.unwrap_or_default())
                    .is_some_and(|values| takes_locale(name, &values))
            }
            "the arguments are valid" => {
                let is_plain = |argument: Node<'a>| {
                    if name == "BigIntConstructor" {
                        is_of_type(
                            self.type_at(argument),
                            type_flags::BIG_INT_LIKE | type_flags::BOOLEAN_LIKE,
                        )
                    } else {
                        name.ends_with("RegExpConstructor")
                            && arguments.len() == 1
                            && unwrap(argument).is(K::RegularExpressionLiteral)
                    }
                };
                first.is_some_and(is_plain)
                    || self.values_in(arguments).is_some_and(|values| {
                        takes(name.strip_prefix("new ").unwrap_or(name), &values)
                    })
            }
            _ => false,
        }
    }

    fn is_length_valid(self, name: &str, arguments: &[Node<'a>]) -> bool {
        let Some((&length, others)) = arguments.split_first() else {
            return true;
        };
        let is_array = matches!(name, "ArrayConstructor" | "new ArrayConstructor");
        if (is_array && !others.is_empty()) || self.is_length_of_list(length) {
            return true;
        }
        if let Some(Value::Number(value)) = self.value_of_literal(length) {
            return value.fract() == 0.0 && (0.0..2_147_483_648.0).contains(&value);
        }
        let r#type = self.type_at(length);
        if is_array {
            return !may_be_number(r#type);
        }
        others.is_empty()
            && (r#type.is_array()
                || r#type.is_tuple()
                || r#type
                    .symbol()
                    .is_some_and(|symbol| symbol.name().ends_with("Array")))
    }

    /// `list.length` is always a valid length.
    fn is_length_of_list(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if !node.is(K::PropertyAccessExpression)
            || node.name().is_none_or(|name| name.text() != "length")
        {
            return false;
        }
        let r#type = self.type_at(node.expression());
        r#type.is_array() || r#type.is_tuple() || r#type.has_flags(type_flags::STRING_LIKE)
    }

    /// Whether dividing these can throw, as `1n / 0n` does.
    pub fn can_division_throw(self, node: Node<'a>) -> bool {
        let operator = node.operator();
        let is_power = matches!(
            operator,
            K::AsteriskAsteriskToken | K::AsteriskAsteriskEqualsToken
        );
        let is_division = matches!(
            operator,
            K::SlashToken | K::SlashEqualsToken | K::PercentToken | K::PercentEqualsToken
        );
        if !is_power && !is_division {
            return false;
        }
        let may_be_big = self
            .type_at(node.right())
            .members()
            .into_iter()
            .any(|part| part.has_flags(type_flags::BIG_INT_LIKE));
        if !may_be_big || !self.is_primitive(node.right()) {
            return false;
        }
        let divisor = unwrap(node.right());
        let is_zero = || {
            divisor
                .text()
                .strip_suffix('n')
                .is_some_and(|digits| digits.chars().all(|digit| digit == '0'))
        };
        !(divisor.is(K::BigIntLiteral) && (is_power || !is_zero()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Value {
        Value::Text(text.to_owned())
    }

    #[test]
    fn knows_which_values_are_valid() {
        assert!(takes("decodeURIComponent", &[text("a%20b%C3%A9")]));
        assert!(!takes("decodeURIComponent", &[text("100%")]));
        assert!(!takes("decodeURI", &[text("%C3")]));
        assert!(takes("RegExpConstructor", &[text("^a+$"), text("gi")]));
        assert!(!takes("RegExpConstructor", &[text("(")]));
        assert!(!takes("RegExpConstructor", &[text("a"), text("gg")]));
        assert!(takes("BigIntConstructor", &[text("0xff")]));
        assert!(takes("BigIntConstructor", &[text("")]));
        assert!(!takes("BigIntConstructor", &[text("-")]));
        assert!(!takes("BigIntConstructor", &[Value::Number(1.5)]));
        assert!(!takes("JSON.parse", &[text("{a: 1}")]));
        assert!(is_in_range("toFixed", None));
        assert!(!is_in_range("toString", Some(&Value::Number(1.0))));
    }
}
