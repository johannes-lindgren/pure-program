//! Asks TypeScript 7 about the types and the syntax of a program. That is either tsrs, a port to Rust that is
//! part of this program, or the official TypeScript, which runs in a process of its own and answers over its API.
//!
//! Everything that comes from a program is a small value that is cheap to copy,
//! such as [`Node`], [`Symbol`] and [`Type`]. They live as long as a [`Store`].

mod ast;
mod batches;
mod by_node;
mod channel;
mod comments;
mod generated;
mod javascript;
mod memory;
mod program;
mod record;
#[cfg(target_os = "wasi")]
mod sandbox;
mod session;
mod short_numbers;
mod stack;
mod symbols;
mod system;
mod table;
mod text;
mod tsrs;
mod types;
mod wire;
mod written;

pub use ast::{File, List, Node, Visit, Walk};
pub use channel::{Files, find_executable};
pub use comments::Comment;
pub use generated::{
    Part, SyntaxKind, VERSION, element_flags, modifier_flags, node_flags, object_flags,
    symbol_flags, type_flags,
};
pub use memory::{Memory, Once, apart, current_part, is_asking, leave_out};
pub use program::{
    Diagnostic, FileMetadata, PackageId, Program, Resolution, ResolutionResult, ResolvedModule,
    Store,
};
pub use record::{Answers, Recording, forget, give_up, hash_of, is_recording};
#[cfg(target_os = "wasi")]
pub use sandbox::generate_apart;
pub use session::{Engine, IMPORT, ResolvedModules, Resolver, Session, import_mode};
#[cfg(all(target_os = "wasi", not(target_feature = "atomics")))]
pub use stack::run_deep;
pub use stack::spawn_deep;
pub use symbols::{Symbol, SymbolTable};
pub use system::System;
pub use text::Text;
pub use tsrs::SharedProject;
pub use types::{IndexInfo, Literal, Signature, SignatureKind, Type};
pub use written::Written;
