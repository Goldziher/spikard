//! Code generation for Spikard.
//!
//! - [`sql`] turns annotated SQL queries into an `OpenAPI` document.

pub mod error;
pub mod sql;

pub use error::{CodegenError, Result};
