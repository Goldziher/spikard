//! Error types for code generation

use std::io;

use thiserror::Error;

use crate::frontend::Diagnostic;

/// Result type for codegen operations
pub type Result<T> = std::result::Result<T, CodegenError>;

/// Error types for code generation operations
#[derive(Error, Debug)]
pub enum CodegenError {
    #[error("IO error: {0}")]
    IoError(#[from] io::Error),

    #[error("JSON error: {0}")]
    JsonError(#[from] serde_json::Error),

    #[error("Invalid schema: {0}")]
    InvalidSchema(String),

    /// The source is the error of `serde_json` or `serde_saphyr`, which has the position.
    #[error("Spec is neither valid JSON nor valid YAML")]
    SpecSyntax(#[source] Box<dyn std::error::Error + Send + Sync>),

    #[error("Unsupported spec version: {0}")]
    UnsupportedSpecVersion(String),

    #[error("Invalid spec at #{pointer}: {message}")]
    InvalidSpec {
        /// JSON Pointer to the invalid value.
        pointer: String,
        message: String,
    },

    /// The channel would need a runtime other than Spikard's `WebSocket` and server-sent events.
    #[error("The channel `{channel}` uses the protocol `{protocol}`, {reason}")]
    UnsupportedProtocol {
        /// The channel's key in the document.
        channel: String,
        /// The protocol as the document writes it.
        protocol: String,
        /// Completes the sentence of the message.
        reason: &'static str,
    },

    /// The document is valid, but the generated code would not be faithful to it.
    #[error("The spec uses constructs that are not fully supported:{}", describe(.0))]
    UnsupportedConstructs(Vec<Diagnostic>),

    /// A template of a back end is wrong. No document should be able to cause this.
    #[error("Failed to render the {language} code: {source}")]
    Render {
        language: &'static str,
        #[source]
        source: minijinja::Error,
    },

    #[error("Invalid SQL annotation at line {line}: {message}")]
    InvalidSqlAnnotation { line: usize, message: String },

    #[error("Unsupported SQL command for HTTP: {command} cannot be mapped to an HTTP route")]
    UnsupportedSqlCommand { command: String },
}

fn describe(diagnostics: &[Diagnostic]) -> String {
    diagnostics.iter().fold(String::new(), |mut text, diagnostic| {
        text.push_str("\n- ");
        text.push_str(&diagnostic.to_string());
        text
    })
}
