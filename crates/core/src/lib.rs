//! Purity inference, independent of TypeScript, ESLint and Oxlint.
//!
//! The analyzer never sees source code. It asks a [`Host`] for facts about one
//! function at a time, and remembers each answer in a lazily filled map.

mod analyzer;
mod effects;

pub use analyzer::Analyzer;
pub use effects::{Effect, Effects, Outside, Purity};

use serde::{Deserialize, Serialize};

/// Identifies a function. The host chooses the numbers; one function must
/// always get the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FunctionId(pub u32);

/// What the host knows about a function.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FunctionFacts {
    /// Functions called in the body, and named functions passed to those calls,
    /// each listed once. A callback written in place is not listed, but treated
    /// as a part of the body.
    pub callees: Vec<FunctionId>,
    /// Functions of which the function catches the errors. If it also calls one
    /// without doing so, that one is in `callees` instead.
    #[serde(default)]
    pub caught: Vec<FunctionId>,
    /// Effects of the function itself, without those of the callees.
    pub effects: Vec<Effect>,
}

/// Supplies facts about functions. Implemented once per TypeScript backend.
pub trait Host {
    type Error;

    fn facts(&self, function: FunctionId) -> Result<FunctionFacts, Self::Error>;

    /// Whether the facts that it just gave stay the same for as long as the analyzer lives.
    fn is_kept(&self, _function: FunctionId) -> bool {
        true
    }
}
