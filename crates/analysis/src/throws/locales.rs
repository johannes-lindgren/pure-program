//! Which locales and options the functions of `Intl` take. Whatever is not known here counts as wrong.

use super::values::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formatter {
    Collator,
    DateTime,
    /// `toLocaleDateString`, which takes no style for the time.
    Date,
    /// `toLocaleTimeString`, which takes no style for the date.
    Time,
    DisplayNames,
    List,
    Locale,
    Number,
    PluralRules,
    RelativeTime,
    Segmenter,
}

impl Formatter {
    /// The class of `Intl` with this name.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "Collator" => Self::Collator,
            "DateTimeFormat" => Self::DateTime,
            "DisplayNames" => Self::DisplayNames,
            "ListFormat" => Self::List,
            "Locale" => Self::Locale,
            "NumberFormat" => Self::Number,
            "PluralRules" => Self::PluralRules,
            "RelativeTimeFormat" => Self::RelativeTime,
            "Segmenter" => Self::Segmenter,
            _ => return None,
        })
    }

    fn takes(self, key: &str) -> Option<Takes> {
        const DIGITS: Takes = Takes::One(&["2-digit", "numeric"]);
        const LENGTH: Takes = Takes::One(&["narrow", "short", "long"]);
        const STYLE: Takes = Takes::One(&["full", "long", "medium", "short"]);
        if key == "localeMatcher" && self != Self::Locale {
            return Some(Takes::One(&["lookup", "best fit"]));
        }
        Some(match (self, key) {
            (Self::Collator, "usage") => Takes::One(&["sort", "search"]),
            (Self::Collator, "sensitivity") => Takes::One(&["base", "accent", "case", "variant"]),
            (Self::Collator, "ignorePunctuation")
            | (Self::Collator | Self::Locale, "numeric")
            | (Self::DateTime | Self::Date | Self::Time, "hour12") => Takes::Boolean,
            (Self::Collator | Self::Locale, "caseFirst") => {
                Takes::One(&["upper", "lower", "false"])
            }
            (Self::Collator | Self::Locale, "collation")
            | (Self::DateTime | Self::Date | Self::Time | Self::Locale, "calendar")
            | (
                Self::DateTime
                | Self::Date
                | Self::Time
                | Self::Locale
                | Self::Number
                | Self::RelativeTime,
                "numberingSystem",
            ) => Takes::Keyword,
            (Self::DateTime | Self::Date | Self::Time | Self::Locale, "hourCycle") => {
                Takes::One(&["h11", "h12", "h23", "h24"])
            }
            (Self::DateTime | Self::Date | Self::Time, _) => match key {
                "timeZone" => Takes::TimeZone,
                "weekday" | "era" | "dayPeriod" => LENGTH,
                "year" | "day" | "hour" | "minute" | "second" => DIGITS,
                "month" => Takes::One(&["2-digit", "numeric", "narrow", "short", "long"]),
                "fractionalSecondDigits" => Takes::Number(1, 3),
                "timeZoneName" => Takes::One(&[
                    "short",
                    "long",
                    "shortOffset",
                    "longOffset",
                    "shortGeneric",
                    "longGeneric",
                ]),
                "formatMatcher" => Takes::One(&["basic", "best fit"]),
                "dateStyle" if self != Self::Time => STYLE,
                "timeStyle" if self != Self::Date => STYLE,
                _ => return None,
            },
            (Self::DisplayNames, "type") => Takes::One(&[
                "language",
                "region",
                "script",
                "currency",
                "calendar",
                "dateTimeField",
            ]),
            (Self::DisplayNames | Self::List | Self::RelativeTime, "style") => LENGTH,
            (Self::DisplayNames, "fallback") => Takes::One(&["code", "none"]),
            (Self::DisplayNames, "languageDisplay") => Takes::One(&["dialect", "standard"]),
            (Self::List, "type") => Takes::One(&["conjunction", "disjunction", "unit"]),
            (Self::RelativeTime, "numeric") => Takes::One(&["always", "auto"]),
            (Self::Segmenter, "granularity") => Takes::One(&["grapheme", "word", "sentence"]),
            (Self::PluralRules, "type") => Takes::One(&["cardinal", "ordinal"]),
            (Self::Number, "style") => Takes::One(&["decimal", "percent", "currency", "unit"]),
            (Self::Number, "currency") => Takes::Currency,
            (Self::Number, "currencyDisplay") => {
                Takes::One(&["code", "symbol", "narrowSymbol", "name"])
            }
            (Self::Number, "currencySign") => Takes::One(&["standard", "accounting"]),
            (Self::Number, "unit") => Takes::Unit,
            (Self::Number, "unitDisplay") => LENGTH,
            (Self::Number, "notation") => {
                Takes::One(&["standard", "scientific", "engineering", "compact"])
            }
            (Self::Number, "compactDisplay") => Takes::One(&["short", "long"]),
            (Self::Number, "useGrouping") => Takes::BooleanOr(&["min2", "auto", "always"]),
            (Self::Number, "signDisplay") => {
                Takes::One(&["auto", "never", "always", "exceptZero", "negative"])
            }
            (Self::Number | Self::PluralRules, _) => match key {
                "minimumIntegerDigits"
                | "minimumSignificantDigits"
                | "maximumSignificantDigits" => Takes::Number(1, 21),
                "minimumFractionDigits" | "maximumFractionDigits" => Takes::Number(0, 100),
                "roundingMode" => Takes::One(&[
                    "ceil",
                    "floor",
                    "expand",
                    "trunc",
                    "halfCeil",
                    "halfFloor",
                    "halfExpand",
                    "halfTrunc",
                    "halfEven",
                ]),
                "roundingPriority" => Takes::One(&["auto", "morePrecision", "lessPrecision"]),
                "trailingZeroDisplay" => Takes::One(&["auto", "stripIfInteger"]),
                _ => return None,
            },
            _ => return None,
        })
    }
}

/// What an option can be.
#[derive(Clone, Copy)]
enum Takes {
    One(&'static [&'static str]),
    Boolean,
    BooleanOr(&'static [&'static str]),
    Number(u8, u8),
    Currency,
    /// The name of a calendar or the like, of which only the form matters.
    Keyword,
    TimeZone,
    Unit,
}

impl Takes {
    fn is_met(self, value: &Value) -> bool {
        match (self, value) {
            (Self::Boolean | Self::BooleanOr(_), Value::Boolean(_)) => true,
            (Self::One(names) | Self::BooleanOr(names), Value::Text(text)) => {
                names.contains(&text.as_str())
            }
            (Self::Number(least, most), Value::Number(value)) => {
                (f64::from(least)..=f64::from(most)).contains(value)
            }
            (Self::Currency, Value::Text(text)) => {
                is_word(text, 3, 3, |each| each.is_ascii_alphabetic())
            }
            (Self::Keyword, Value::Text(text)) => text.split('-').all(is_keyword_part),
            (Self::TimeZone, Value::Text(text)) => is_time_zone(text),
            (Self::Unit, Value::Text(text)) => match text.split_once("-per-") {
                Some((one, other)) => UNITS.contains(&one) && UNITS.contains(&other),
                None => UNITS.contains(&text.as_str()),
            },
            _ => false,
        }
    }
}

const UNITS: &[&str] = &[
    "acre",
    "bit",
    "byte",
    "celsius",
    "centimeter",
    "day",
    "degree",
    "fahrenheit",
    "fluid-ounce",
    "foot",
    "gallon",
    "gigabit",
    "gigabyte",
    "gram",
    "hectare",
    "hour",
    "inch",
    "kilobit",
    "kilobyte",
    "kilogram",
    "kilometer",
    "liter",
    "megabit",
    "megabyte",
    "meter",
    "microsecond",
    "mile",
    "mile-scandinavian",
    "milliliter",
    "millimeter",
    "millisecond",
    "minute",
    "month",
    "nanosecond",
    "ounce",
    "percent",
    "petabyte",
    "pound",
    "second",
    "stone",
    "terabit",
    "terabyte",
    "week",
    "yard",
    "year",
];

/// In lower case, since JavaScript does not look at that.
const TIME_ZONES: &str = include_str!("time_zones.txt");

fn is_time_zone(text: &str) -> bool {
    let name = text.to_ascii_lowercase();
    TIME_ZONES.lines().any(|zone| zone == name)
}

fn is_word(text: &str, least: usize, most: usize, test: impl Fn(char) -> bool) -> bool {
    (least..=most).contains(&text.len()) && text.chars().all(test)
}

fn is_keyword_part(part: &str) -> bool {
    is_word(part, 3, 8, |each| each.is_ascii_alphanumeric())
}

fn is_letter(character: char) -> bool {
    character.is_ascii_alphabetic()
}

fn is_letter_or_digit(character: char) -> bool {
    character.is_ascii_alphanumeric()
}

/// Whether this is a tag such as `en`, `zh-Hant-TW` or `de-DE-u-co-phonebk`.
fn is_locale(text: &str) -> bool {
    let mut parts = text.split('-').peekable();
    let is_language = |part: &str| is_word(part, 2, 3, is_letter) || is_word(part, 5, 8, is_letter);
    if !parts.next().is_some_and(is_language) {
        return false;
    }
    parts.next_if(|part| is_word(part, 4, 4, is_letter));
    parts.next_if(|part| {
        is_word(part, 2, 2, is_letter) || is_word(part, 3, 3, |each| each.is_ascii_digit())
    });
    let mut variants: Vec<String> = vec![];
    let is_variant = |part: &str| {
        is_word(part, 5, 8, is_letter_or_digit)
            || (is_word(part, 4, 4, is_letter_or_digit)
                && part.starts_with(|first: char| first.is_ascii_digit()))
    };
    while let Some(variant) = parts.next_if(|part| is_variant(part)) {
        let variant = variant.to_ascii_lowercase();
        if variants.contains(&variant) {
            return false;
        }
        variants.push(variant);
    }
    match parts.next() {
        None => true,
        // `-u-co-phonebk-kn`. The other extensions are rare.
        Some("u" | "U") => {
            let rest: Vec<_> = parts.collect();
            !rest.is_empty()
                && rest.into_iter().all(|part| {
                    is_keyword_part(part)
                        || (is_word(part, 2, 2, is_letter_or_digit) && part.ends_with(is_letter))
                })
        }
        Some(_) => false,
    }
}

/// Whether this is one locale, a list of those, or left out.
pub fn is_locale_list(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Undefined) => true,
        Some(Value::Text(text)) => is_locale(text),
        Some(Value::List(all)) => all
            .iter()
            .all(|each| matches!(each, Value::Text(text) if is_locale(text))),
        Some(_) => false,
    }
}

/// Whether a class or method takes this locale and these options.
pub fn are_valid(formatter: Formatter, locales: Option<&Value>, options: Option<&Value>) -> bool {
    if formatter == Formatter::Locale && !matches!(locales, Some(Value::Text(_))) {
        return false;
    }
    if !is_locale_list(locales) {
        return false;
    }
    let entries = match options {
        None | Some(Value::Undefined) => return formatter != Formatter::DisplayNames,
        Some(Value::Object(entries)) => entries,
        Some(_) => return false,
    };
    // The last one with a name counts.
    let value_of = |name: &str| {
        let found = entries.iter().rev().find(|(key, _)| key == name);
        found
            .map(|(_, value)| value)
            .filter(|value| **value != Value::Undefined)
    };
    let are_met = entries.iter().all(|(key, value)| {
        *value == Value::Undefined
            || formatter
                .takes(key)
                .is_some_and(|takes| takes.is_met(value))
    });
    are_met && fit_together(formatter, value_of)
}

/// Whether no option asks for another one that is not there, or that is.
fn fit_together<'v>(formatter: Formatter, value_of: impl Fn(&str) -> Option<&'v Value>) -> bool {
    let has = |name: &str| value_of(name).is_some();
    let is = |name: &str, text: &str| matches!(value_of(name), Some(Value::Text(value)) if value == text);
    let is_ordered = |least: &str, most: &str| match (value_of(least), value_of(most)) {
        (Some(Value::Number(least)), Some(Value::Number(most))) => least.floor() <= most.floor(),
        _ => true,
    };
    match formatter {
        Formatter::DisplayNames => has("type"),
        Formatter::Number | Formatter::PluralRules => {
            (!is("style", "currency") || has("currency"))
                && (!is("style", "unit") || has("unit"))
                && is_ordered("minimumFractionDigits", "maximumFractionDigits")
                && is_ordered("minimumSignificantDigits", "maximumSignificantDigits")
        }
        Formatter::DateTime | Formatter::Date | Formatter::Time => {
            let has_style = has("dateStyle") || has("timeStyle");
            let has_part = [
                "weekday",
                "era",
                "year",
                "month",
                "day",
                "dayPeriod",
                "hour",
                "minute",
                "second",
                "fractionalSecondDigits",
                "timeZoneName",
            ]
            .into_iter()
            .any(has);
            !(has_style && has_part)
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Value {
        Value::Text(text.to_owned())
    }

    fn options(entries: &[(&str, &str)]) -> Value {
        let entry = |&(name, value): &(&str, &str)| (name.to_owned(), text(value));
        Value::Object(entries.iter().map(entry).collect())
    }

    #[test]
    fn knows_valid_locales() {
        for valid in [
            "en",
            "en-US",
            "zh-Hant-TW",
            "de-DE-u-co-phonebk",
            "sl-rozaj-biske",
        ] {
            assert!(is_locale(valid), "{valid}");
        }
        for wrong in ["", "not a locale", "e", "en_US", "en-", "root", "en-US-US"] {
            assert!(!is_locale(wrong), "{wrong}");
        }
    }

    #[test]
    fn knows_valid_options() {
        let en = text("en");
        let is_valid = |formatter, entries: &[(&str, &str)]| {
            are_valid(formatter, Some(&en), Some(&options(entries)))
        };
        assert!(is_valid(Formatter::Number, &[("style", "percent")]));
        assert!(!is_valid(Formatter::Number, &[("style", "currency")]));
        assert!(is_valid(
            Formatter::Number,
            &[("style", "currency"), ("currency", "EUR")]
        ));
        assert!(is_valid(
            Formatter::DateTime,
            &[("timeZone", "Europe/Stockholm")]
        ));
        assert!(!is_valid(Formatter::DateTime, &[("timeZone", "Mars/Base")]));
        assert!(!is_valid(
            Formatter::DateTime,
            &[("dateStyle", "short"), ("year", "numeric")]
        ));
        assert!(!is_valid(Formatter::Date, &[("timeStyle", "short")]));
        assert!(!are_valid(Formatter::DisplayNames, Some(&en), None));
    }
}
