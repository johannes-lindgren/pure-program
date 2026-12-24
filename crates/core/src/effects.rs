use serde::{Deserialize, Serialize};

/// Something that a function does besides returning a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
}

impl Effect {
    pub const ALL: [Self; 5] = [
        Self::SideEffect,
        Self::Unknown,
        Self::ReadsReactive,
        Self::ReadsMutable,
        Self::Throws,
    ];
}

/// A set of effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(u8);

impl Effects {
    pub const NONE: Self = Self(0);

    pub fn contains(self, effect: Effect) -> bool {
        self.0 & Self::from(effect).0 != 0
    }

    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn without(self, effect: Effect) -> Self {
        Self(self.0 & !Self::from(effect).0)
    }

    pub fn iter(self) -> impl Iterator<Item = Effect> {
        Effect::ALL
            .into_iter()
            .filter(move |&effect| self.contains(effect))
    }

    /// The type of a pure function tells everything about it, so each effect
    /// makes a function impure.
    pub fn purity(self) -> Purity {
        if self == Self::NONE {
            Purity::Pure
        } else if self == Effect::Unknown.into() {
            Purity::Unknown
        } else {
            Purity::Impure
        }
    }
}

impl From<Effect> for Effects {
    fn from(effect: Effect) -> Self {
        Self(1 << effect as u8)
    }
}

impl FromIterator<Effect> for Effects {
    fn from_iter<I: IntoIterator<Item = Effect>>(effects: I) -> Self {
        effects
            .into_iter()
            .fold(Self::NONE, |all, effect| all.union(effect.into()))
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
