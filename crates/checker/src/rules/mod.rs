//! One file for each rule. To add one, write it here, and list it in `config.rs`.

pub mod allowed_effects;
pub mod correctness;
mod declared;
pub mod forbidden_effects;
pub mod narrowed;
pub mod pure_modules;
pub mod require_pure;
mod shipped;
mod widened;
