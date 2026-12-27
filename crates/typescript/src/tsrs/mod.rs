//! tsrs, a port of TypeScript 7.1 to Rust, which is part of this program. It is asked directly,
//! without another process, and all threads share the project that it has read.

mod answers;
pub(crate) mod host;
mod mapper_files;
#[cfg(all(target_os = "wasi", not(target_feature = "atomics")))]
mod page;
mod project;
mod resolutions;

pub(crate) use answers::{Direct, in_order, literal, sort, text_of};
pub(crate) use host::files_over;
pub use project::SharedProject;
pub(crate) use project::Tree;
