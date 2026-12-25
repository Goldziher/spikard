//! Front ends: each parses one spec format into the [`Api`](crate::ir::Api) representation.
//!
//! A front end fails with a [`CodegenError`](crate::CodegenError) when the document is malformed. It
//! succeeds with [`Diagnostic`]s when the document is valid but uses something the representation
//! cannot carry, so that nothing is dropped silently. Specification extensions (`x-` keys) are
//! ignored without a diagnostic, as the formats allow.

mod diagnostic;
mod document;
mod json_schema;
mod naming;
pub mod openapi;

pub use diagnostic::{Diagnostic, DiagnosticKind};

use serde::Serialize;

use crate::ir::Api;

/// The result of a front end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Parsed {
    pub api: Api,
    /// What the document contains and [`Parsed::api`] does not, in the order it was found.
    pub diagnostics: Vec<Diagnostic>,
}
