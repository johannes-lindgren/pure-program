//! Finds out which functions an expression can stand for.
//!
//! That includes functions that are returned by other functions. In
//! `const isTexts = arrayOf(isText)`, the variable holds a function that was
//! written in `arrayOf`, and that function keeps `isText`. So calling `isTexts`
//! can run both.

mod described;
mod passed;
mod restricted;
mod values;

pub use described::*;
pub use passed::*;
pub use restricted::*;
pub use values::*;
