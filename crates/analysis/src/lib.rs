//! Finds out what the functions of a program do besides returning a value.
//!
//! It asks TypeScript about the types, and gives [`pure_core`] the facts about one
//! function at a time. What it cannot follow is unknown, which is never pure.

mod builtins;
mod callees;
mod checker;
mod context;
mod declared;
mod describe;
mod digest;
mod effect_files;
mod effect_list;
mod effect_mistakes;
mod effects;
mod errors;
mod escapes;
mod explain;
mod exported;
mod facts;
mod implicit;
mod imports;
mod inherited;
mod json;
mod library_source;
mod load;
mod mapped;
mod modules;
mod narrowed;
mod ownership;
mod paths;
mod platform;
mod portable;
mod production;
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
pub use declared::{CodePlace, Compared, Import, Mismatch, compare_declarations};
pub use digest::{digest_of, short_digest};
pub use effect_files::{
    EffectFiles, Generator, LeftOut, Missing, NotGenerated, Purpose, fits, is_in_repo,
    package_name_of,
};
pub use effect_list::{EffectList, Requirement, TAGS, Tag, mistake_in};
pub use effect_mistakes::parse_library_effects;
pub use effects::{
    DeclaredEffect, EFFECTS, FORMAT, LibraryEffects, Place, Reviewed, declared_name, effect_name,
    effect_named, is_action, is_allowed,
};
pub use explain::{
    AcceptedImport, Analysis, Exceeded, Explanation, Location, PromiseFrom, code_of, meaning_of,
};
pub use exported::{
    Described, EntryPoint, describe_import, describe_library, describe_source, options_for,
};
pub use library_source::is_script_name;
pub use mapped::{ContentMapper, ContentMappers, has_other_extension};
pub use modules::imports_in;
pub use narrowed::{Checked, Narrowed, NarrowedFile};
pub use paths::{folder_of, installed_at, join, relative};
pub use platform::{Platform, Platforms};
pub use resolve::{ScriptResolver, Target, package_id_of};
pub use spelling::distance;
pub use tags::{RequiredTag, Tagged, tag_names_in};
pub use together::Worker;
pub use trust::{EffectNames, Settings};
pub use widened::{Harm, Widened};
