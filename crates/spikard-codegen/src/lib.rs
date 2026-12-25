//! Code generation for Spikard.
//!
//! - [`ir`] is the representation shared by front ends and back ends.
//! - [`sql`] turns annotated SQL queries into an `OpenAPI` document.

pub mod error;
pub mod ir;
pub mod sql;

pub use error::{CodegenError, Result};
