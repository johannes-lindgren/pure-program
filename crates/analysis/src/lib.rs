//! Finds out what the functions of a program do besides returning a value.
//!
//! It asks TypeScript about the types, and gives [`pure_core`] the facts about one
//! function at a time. What it cannot follow is unknown, which is never pure.

mod builtins;
mod callees;
mod checker;
mod context;
mod describe;
mod digest;
mod effect_files;
mod effect_list;
mod effect_mistakes;
mod effects;
mod errors;
mod escapes;
mod explain;
mod facts;
mod implicit;
mod inherited;
mod library_source;
mod mapped;
mod modules;
mod narrowed;
mod ownership;
mod paths;
mod portable;
mod react;
mod reads;
mod resolve;
mod scopes;
mod shape;
mod spelling;
mod syntax;
mod tags;
mod throws;
mod time_limit;
mod together;
mod trust;
mod widened;

pub use context::{Context, Room};
pub use effect_files::Missing;
pub use effect_list::{EffectList, Requirement, TAGS, Tag, mistake_in};
pub use effects::{DeclaredEffect, EFFECTS, Place, effect_name, effect_named, is_action};
pub use explain::{Analysis, Exceeded, Explanation, PromiseFrom, code_of};
pub use mapped::{ContentMapper, ContentMappers, has_other_extension};
pub use narrowed::{Checked, Narrowed, NarrowedFile};
pub use paths::{folder_of, join, relative};
pub use spelling::distance;
pub use tags::{RequiredTag, Tagged, tag_names_in};
pub use together::Worker;
pub use trust::Settings;
pub use widened::{Harm, Widened};
