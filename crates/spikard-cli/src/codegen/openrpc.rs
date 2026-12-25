//! JSON-RPC methods from an `OpenRPC` document.
//!
//! The front end and the back ends are in `spikard-codegen`. The PHP and Elixir output is a preview.

use super::TargetLanguage;
use anyhow::{Context, Result};
use spikard_codegen::backend::{Backend, Preview, Project, PythonModels};
use spikard_codegen::frontend::openrpc;
use std::path::Path;

/// Generate the models, the dispatcher and the handlers of an `OpenRPC` document.
///
/// The result has the files and a diagnostic for each construct that the code does not carry.
///
/// # Errors
///
/// Returns an error if the document cannot be read, is not valid, or the generator fails.
pub fn generate_project_from_openrpc(schema_path: &Path, language: TargetLanguage) -> Result<Project> {
    let text = std::fs::read_to_string(schema_path)
        .with_context(|| format!("Failed to read OpenRPC schema from {}", schema_path.display()))?;
    let parsed = openrpc::parse(&text)
        .with_context(|| format!("Failed to parse OpenRPC schema from {}", schema_path.display()))?;
    let backend = match language {
        TargetLanguage::Rust => Backend::Rust,
        // The dispatcher checks the params with the models, and dataclasses check no limits.
        TargetLanguage::Python => Backend::Python(PythonModels::Msgspec),
        TargetLanguage::TypeScript => Backend::TypeScript,
        TargetLanguage::Ruby => Backend::Ruby,
        TargetLanguage::Php => return Ok(Preview::Php.json_rpc(parsed)?),
        TargetLanguage::Elixir => return Ok(Preview::Elixir.json_rpc(parsed)?),
    };
    Ok(backend.project(parsed)?)
}
