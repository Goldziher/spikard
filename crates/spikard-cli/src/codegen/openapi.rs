//! `OpenAPI` schema parsing

use anyhow::{Context, Result};
use openapiv3::OpenAPI;
use std::path::Path;

/// Parse an `OpenAPI` schema from a file (JSON or YAML)
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_openapi_schema(path: &Path) -> Result<OpenAPI> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read OpenAPI schema from {}", path.display()))?;

    let spec: OpenAPI = serde_json::from_str(&content)
        .or_else(|_| serde_saphyr::from_str(&content).context("Failed to parse as JSON or YAML"))
        .with_context(|| format!("Failed to parse OpenAPI schema from {}", path.display()))?;

    Ok(spec)
}
