use std::collections::BTreeSet;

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
    /// An effect that the settings give a name of its own, such as `react:hook`.
    /// The analyzer only passes it on to callers. Any other text ends up here too,
    /// so that a mistake in a name never makes a function pure.
    #[serde(untagged)]
    Named(String),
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
