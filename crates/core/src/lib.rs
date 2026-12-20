//! Hyvel core: input policy, layout geometry, configuration validation and
//! the editing-command contract. Android-independent and unit-tested on the
//! host; the Java adapter applies the resulting effects.

#![forbid(unsafe_code)]

pub mod action;
pub mod config;
pub mod dataset;
pub mod effect;
pub mod emoji;
pub mod layout;
pub mod layouts;
pub mod links;
pub mod offline;
pub mod packs;
pub mod predict;
pub mod session;
pub mod snapshot;
pub mod text;
pub mod toolbar;
pub mod typing;
pub mod voice_api;

#[cfg(test)]
mod tests;
