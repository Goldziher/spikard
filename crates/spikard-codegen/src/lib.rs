//! Code generation for Spikard.
//!
//! - [`frontend`] parses a spec document into the shared representation.
//! - [`ir`] is that representation: types, operations, parameters, security and streams.
//! - [`backend`] renders that representation as source code, with one template per target language.
//! - [`escape`] writes spec text into source code, with one module per target language.
//! - [`paths`] turns spec text into the names of output files.
//! - [`render`] sets up the templates of a language back end so that they cannot skip [`escape`].
//! - [`sql`] turns annotated SQL queries into an `OpenAPI` document.

pub mod backend;
pub mod error;
pub mod escape;
pub mod frontend;
pub mod ir;
pub mod paths;
pub mod render;
pub mod sql;

pub use error::{CodegenError, Result};
