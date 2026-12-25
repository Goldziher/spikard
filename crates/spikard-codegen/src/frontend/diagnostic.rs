//! Reports about valid spec content that code generation does not carry faithfully.

use std::collections::HashSet;
use std::fmt;

use serde::Serialize;

/// Something in the document that the representation or a back end does not carry faithfully.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    /// JSON Pointer to the construct in the source document.
    pub pointer: String,
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "#{}: {}", self.pointer, self.message)
    }
}

/// The class of a [`Diagnostic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticKind {
    /// The representation or the chosen back end has no place for the construct; it was left out.
    Unsupported,
    /// A `$ref` leaves the document; the target was not read.
    ExternalReference,
    /// The construct belongs to another version of the format; it was applied anyway.
    VersionMismatch,
    /// Two parts of the document disagree; the message says which one was used.
    Conflict,
}

/// Collects diagnostics, once each: a shared component is lowered at every use.
#[derive(Debug, Default)]
pub(crate) struct Diagnostics {
    list: Vec<Diagnostic>,
    seen: HashSet<Diagnostic>,
}

impl From<Vec<Diagnostic>> for Diagnostics {
    fn from(list: Vec<Diagnostic>) -> Self {
        let seen = list.iter().cloned().collect();
        Self { list, seen }
    }
}

impl Diagnostics {
    pub(crate) fn push(&mut self, kind: DiagnosticKind, pointer: impl Into<String>, message: impl Into<String>) {
        let diagnostic = Diagnostic {
            kind,
            pointer: pointer.into(),
            message: message.into(),
        };
        if self.seen.insert(diagnostic.clone()) {
            self.list.push(diagnostic);
        }
    }

    pub(crate) fn into_vec(self) -> Vec<Diagnostic> {
        self.list
    }
}
