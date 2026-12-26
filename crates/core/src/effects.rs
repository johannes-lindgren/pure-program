use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Something that a function does besides returning a value.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Effect {
    /// It changes something outside the function, or calls something like
    /// `Math.random`.
    SideEffect,
    /// It does something that the analyzer cannot follow.
    Unknown,
    /// It reads a value of which changes are tracked, such as a `Ref` in Vue.
    ReadsReactive,
    /// It reads something else outside the function that can change.
    ReadsMutable,
    /// It can end with an error, or return a promise that does.
    Throws,
    /// It changes something outside the function that can be named. In JSON, this is
    /// `{ "kind": "mutates", "target": { "kind": "global", "name": "fetch" } }`.
    #[serde(untagged, with = "mutates")]
    Mutates(Outside),
    /// An effect that the settings give a name of its own, such as `react:hook`.
    /// The analyzer only passes it on to callers. Any other text ends up here too,
    /// so that a mistake in a name never makes a function pure.
    #[serde(untagged)]
    Named(String),
}

/// What a function changes, if that is not from its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Outside {
    /// `fetch` for `window.fetch`, and `document.title`. If a part is not known, it is `*`, and
    /// something at any depth inside of an object is `**` at the end.
    Global { name: Arc<str> },
    /// A variable outside of the function, or something inside of its value.
    Variable { name: Arc<str>, file: Arc<str> },
}

impl Outside {
    /// Whether this stands for another one, where `*` in the name of a global is one name, and
    /// `**` is any number of them. With `is_possible`, a part of the other that is not known
    /// counts as well.
    pub fn covers(&self, other: &Self, is_possible: bool) -> bool {
        match (self, other) {
            (Self::Global { name }, Self::Global { name: other }) => {
                let parts: Vec<_> = name.split('.').collect();
                let others: Vec<_> = other.split('.').collect();
                is_match(&parts, &others, is_possible, true)
            }
            (
                Self::Variable { name, file },
                Self::Variable {
                    name: other_name,
                    file: other_file,
                },
            ) => (&**name == "*" || name == other_name) && file == other_file,
            _ => false,
        }
    }
}

/// `is_near` says whether what comes before is the same, and not only something that a `*` stands
/// for. Otherwise, a change of anything in `list` could be one of `*.prototype.*`.
fn is_match(pattern: &[&str], name: &[&str], is_possible: bool, is_near: bool) -> bool {
    match (pattern, name) {
        ([], []) => true,
        ([part, ..], ["**"]) if is_possible && (is_near || part.starts_with('*')) => true,
        (["**", rest @ ..], [_, others @ ..]) => {
            is_match(rest, others, is_possible, false)
                || is_match(pattern, others, is_possible, false)
        }
        ([part, rest @ ..], [other, others @ ..]) => {
            let is_same = part == other;
            let is_part =
                is_same || (*part == "*" && *other != "**") || (is_possible && *other == "*");
            is_part && is_match(rest, others, is_possible, is_same)
        }
        _ => false,
    }
}

mod mutates {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Outside;

    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum Kind {
        Mutates,
    }

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Mutates<Target> {
        kind: Kind,
        target: Target,
    }

    pub fn serialize<S: Serializer>(target: &Outside, serializer: S) -> Result<S::Ok, S::Error> {
        let kind = Kind::Mutates;
        Mutates { kind, target }.serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Outside, D::Error> {
        Mutates::deserialize(deserializer).map(|effect| effect.target)
    }
}

/// A set of effects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effects(BTreeSet<Effect>);

impl Effects {
    pub const NONE: Self = Self(BTreeSet::new());

    pub fn contains(&self, effect: &Effect) -> bool {
        self.0.contains(effect)
    }

    /// Adds the effects of a callee, without its errors if those are caught.
    pub fn add(&mut self, others: &Self, is_caught: bool) {
        for effect in &others.0 {
            if !(is_caught && *effect == Effect::Throws) && !self.contains(effect) {
                self.0.insert(effect.clone());
            }
        }
    }

    pub fn without(mut self, effect: &Effect) -> Self {
        self.0.remove(effect);
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = &Effect> {
        self.0.iter()
    }

    /// The type of a pure function tells everything about it, so each effect
    /// makes a function impure.
    pub fn purity(&self) -> Purity {
        if self.0.is_empty() {
            Purity::Pure
        } else if self.iter().all(|effect| *effect == Effect::Unknown) {
            Purity::Unknown
        } else {
            Purity::Impure
        }
    }
}

impl From<Effect> for Effects {
    fn from(effect: Effect) -> Self {
        Self(BTreeSet::from([effect]))
    }
}

impl FromIterator<Effect> for Effects {
    fn from_iter<I: IntoIterator<Item = Effect>>(effects: I) -> Self {
        Self(effects.into_iter().collect())
    }
}

/// A summary of the effects of a function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Purity {
    Pure,
    Impure,
    /// The analyzer cannot tell.
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global(name: &str) -> Outside {
        Outside::Global { name: name.into() }
    }

    #[test]
    fn a_star_is_one_name() {
        for (pattern, name, is_covered, is_possible) in [
            ("*", "fetch", true, true),
            ("*", "document.title", false, false),
            ("*", "*", true, true),
            ("fetch", "fetch", true, true),
            ("fetch", "alert", false, false),
            ("fetch", "*", false, true),
            ("*.prototype.*", "Array.prototype.at", true, true),
            ("*.prototype.*", "Array.from", false, false),
            ("document.*", "document.body.id", false, false),
            ("document.**", "document.body.id", true, true),
            ("document.**", "document", false, false),
            ("document.body.id", "document.**", false, true),
            ("document.*", "document.**", false, true),
            ("document.**", "document.**", true, true),
            ("*", "**", false, true),
            ("fetch", "**", false, true),
            ("*.prototype.*", "list.**", false, false),
            ("*.prototype.*", "Array.prototype.**", false, true),
            ("*", "document.**", false, false),
        ] {
            let (pattern, name) = (global(pattern), global(name));
            assert_eq!(
                pattern.covers(&name, false),
                is_covered,
                "{pattern:?} {name:?}"
            );
            assert_eq!(
                pattern.covers(&name, true),
                is_possible,
                "{pattern:?} {name:?}"
            );
        }
    }
}
