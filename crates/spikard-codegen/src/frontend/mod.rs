//! Front ends: each parses one spec format into the [`Api`](crate::ir::Api) representation.
//!
//! A front end fails with a [`CodegenError`](crate::CodegenError) when the document is malformed. It
//! succeeds with [`Diagnostic`]s when the document is valid but uses something the representation
//! cannot carry, so that nothing is dropped silently. Specification extensions (`x-` keys) are
//! ignored without a diagnostic, as the formats allow.
//!
//! [`Parsed::supported_by`] adds what the chosen back end cannot generate, and [`Parsed::strict`]
//! turns the diagnostics into an error.

pub mod asyncapi;
mod diagnostic;
mod document;
mod json_schema;
mod naming;
pub mod openapi;
pub mod openrpc;
mod support;

pub use diagnostic::{Diagnostic, DiagnosticKind};
pub use support::Support;

use serde::Serialize;

pub(crate) use self::diagnostic::Diagnostics;
use crate::error::{CodegenError, Result};
use crate::ir::Api;

/// The result of a front end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Parsed {
    pub api: Api,
    /// What the document contains and the generated code will not, in the order it was found.
    pub diagnostics: Vec<Diagnostic>,
}

impl Parsed {
    /// Add a diagnostic for everything in [`Parsed::api`] that a back end with `support` leaves out.
    #[must_use]
    pub fn supported_by(self, support: &Support) -> Self {
        let mut diagnostics = Diagnostics::from(self.diagnostics);
        support.check(&self.api, &mut diagnostics);
        Self {
            api: self.api,
            diagnostics: diagnostics.into_vec(),
        }
    }

    /// Treat every diagnostic as an error, as `--strict` asks for.
    ///
    /// # Errors
    ///
    /// [`CodegenError::UnsupportedConstructs`] with all of them when there is at least one.
    pub fn strict(self) -> Result<Self> {
        if self.diagnostics.is_empty() {
            Ok(self)
        } else {
            Err(CodegenError::UnsupportedConstructs(self.diagnostics))
        }
    }
}
