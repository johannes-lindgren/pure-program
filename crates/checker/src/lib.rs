//! Checks all files of a TypeScript project with rules.
//!
//! Each rule is a file in `rules`, and knows nothing about the others or about who asked.
//! [`run`] is the command `pure-program check`, and [`generate()`] is `pure-program generate`.

mod ahead;
mod cache;
mod check;
mod command;
mod config;
mod declarations;
mod effect_folder;
mod effect_names;
mod generate;
mod glob;
mod ignores;
mod installed;
mod names;
mod options;
mod pretty;
mod project;
mod purity;
mod results;
mod rule;
mod rules;
mod sarif;

pub use command::{Terminal, run};
pub use generate::generate;

/// Makes JavaScript of the code of one file, for the config. See [`Session::transpile`](pure_typescript::Session::transpile).
pub fn transpile(question: &str) -> Result<String, String> {
    pure_typescript::Session::start(&pure_typescript::Engine::Tsrs, "/")?.transpile(question)
}
