//! Finds out what the functions of a program do besides returning a value.
//!
//! It asks TypeScript about the types, and gives [`pure_core`] the facts about one
//! function at a time. What it cannot follow is unknown, which is never pure.

mod builtins;
mod callees;
mod checker;
mod context;
mod digest;
mod effect_files;
mod effect_list;
mod effect_mistakes;
mod effects;
mod errors;
mod escapes;
mod implicit;
mod inherited;
mod library_source;
mod modules;
mod ownership;
mod paths;
mod react;
mod reads;
mod resolve;
mod scopes;
mod spelling;
mod syntax;
mod tags;
mod throws;
mod time_limit;
mod trust;
mod vue;

pub use context::{Context, Room};
pub use trust::Settings;

// To be replaced by the modules that come next.
impl<'a> Context<'a> {
    fn describe_value(
        self,
        _node: pure_typescript::Node<'a>,
    ) -> Option<std::rc::Rc<effects::FunctionEffects>> {
        todo!()
    }
}
