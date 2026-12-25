//! Checks all files of a TypeScript project with rules.
//!
//! Each rule is a file in `rules`, and knows nothing about the others or about who asked.
//! [`run`] is the command `pure-program check`.

mod check;
mod command;
mod config;
mod glob;
mod ignores;
mod names;
mod options;
mod project;
mod purity;
mod rule;
mod rules;
mod sarif;

pub use command::run;

/// Makes JavaScript of the code of one file, for the config. See [`Session::transpile`](pure_typescript::Session::transpile).
pub fn transpile(question: &str) -> Result<String, String> {
    pure_typescript::Session::start(&pure_typescript::Engine::Tsrs, "/")?.transpile(question)
}
