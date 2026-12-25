//! Code generation for Spikard.
//!
//! - [`frontend`] parses a spec document into the shared representation.
//! - [`ir`] is that representation: types, operations, parameters, security and streams.
//! - [`escape`] writes spec text into source code, with one module per target language.
//! - [`sql`] turns annotated SQL queries into an `OpenAPI` document.

pub mod error;
pub mod escape;
pub mod frontend;
pub mod ir;
pub mod sql;

pub use error::{CodegenError, Result};
