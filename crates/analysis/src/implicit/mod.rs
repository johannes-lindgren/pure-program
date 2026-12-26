//! Finds functions that run without a call in the code: getters, setters and conversions such as `toString`.

mod calls;
mod hidden;
mod iterators;
mod names;
mod triggers;

use pure_typescript::{Memory, Node};

pub use calls::ImplicitCall;
pub use hidden::HiddenFunction;
pub use triggers::{HiddenName, Triggers, is_followed};

use crate::callees::Value;
use crate::context::Context;

#[derive(Default)]
pub struct ImplicitMemory<'a> {
    gives_names: Memory<Node<'a>, bool>,
}

impl<'a> Context<'a> {
    /// What a hidden function can be.
    pub fn hidden_value(self, hidden: &HiddenFunction<'a>) -> Value<'a> {
        match (&hidden.targets, hidden.value) {
            (Some(targets), _) => Value::from(targets.clone()),
            (None, Some(value)) if value.kind().is_function_like() => Value::of(value),
            (None, Some(value)) => self.evaluate(value, None),
            (None, None) => Value::unresolved(),
        }
    }
}
