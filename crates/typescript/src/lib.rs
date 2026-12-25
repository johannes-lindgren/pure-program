//! Asks TypeScript 7 about the types and the syntax of a program. TypeScript runs
//! in a process of its own, and answers over its API.
//!
//! Everything that comes from a program is a small value that is cheap to copy,
//! such as [`Node`], [`Symbol`] and [`Type`]. They live as long as a [`Store`].

mod ast;
mod batches;
mod channel;
mod comments;
mod generated;
mod javascript;
mod program;
mod session;
mod short_numbers;
mod stack;
mod symbols;
mod system;
mod text;
mod types;
mod wire;
mod written;

pub use ast::{File, List, Node, Visit, Walk};
pub use channel::{Files, find_executable, find_tsrs};
pub use comments::Comment;
pub use generated::{
    Part, SyntaxKind, VERSION, element_flags, modifier_flags, node_flags, object_flags,
    symbol_flags, type_flags,
};
pub use program::{
    Diagnostic, FileMetadata, Memory, PackageId, Program, Resolution, ResolutionResult,
    ResolvedModule, Store,
};
pub use session::{Resolver, Session, import_mode};
pub use stack::spawn_deep;
pub use symbols::{Symbol, SymbolTable};
pub use system::System;
pub use text::Text;
pub use types::{IndexInfo, Literal, Signature, SignatureKind, Type};
pub use written::Written;
