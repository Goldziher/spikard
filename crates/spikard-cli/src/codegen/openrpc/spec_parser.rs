//! `OpenRPC` 1.3.2 specification parsing and extraction.
//!
//! This module handles parsing `OpenRPC` 1.3.2 specs and extracting structured data
//! for code generation, including methods, parameters, results, and errors.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spikard_codegen::escape::{IdentifierKind, Language};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

/// Complete `OpenRPC` 1.3.2 specification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcSpec {
    /// `OpenRPC` version (should be "1.3.2")
    pub openrpc: String,
    /// API metadata
    pub info: OpenRpcInfo,
    /// JSON-RPC methods
    pub methods: Vec<OpenRpcMethod>,
    /// Server information (optional)
    #[serde(default)]
    pub servers: Vec<OpenRpcServer>,
    /// Reusable components (optional)
    #[serde(default)]
    pub components: OpenRpcComponents,
}

/// API metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcInfo {
    pub title: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub contact: Option<OpenRpcContact>,
    #[serde(default)]
    pub license: Option<OpenRpcLicense>,
}

/// Contact information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcContact {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

/// License information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcLicense {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// Server information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcServer {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// JSON-RPC method definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcMethod {
    /// Method name (e.g., "user.getById")
    pub name: String,
    /// Short description
    #[serde(default)]
    pub summary: Option<String>,
    /// Longer description
    #[serde(default)]
    pub description: Option<String>,
    /// Method parameters
    #[serde(default)]
    pub params: Vec<OpenRpcParam>,
    /// Method result definition
    pub result: OpenRpcResult,
    /// Method errors
    #[serde(default)]
    pub errors: Vec<OpenRpcError>,
    /// Example calls
    #[serde(default)]
    pub examples: Vec<OpenRpcExample>,
    /// Tags for organization (optional)
    #[serde(default)]
    pub tags: Vec<OpenRpcTag>,
}

/// Tag for organizing methods
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcTag {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// Method parameter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcParam {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Whether parameter is required
    #[serde(default)]
    pub required: bool,
    /// JSON Schema for parameter
    pub schema: Value,
}

/// Method result definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcResult {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// JSON Schema for result
    pub schema: Value,
}

/// Error definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcError {
    /// Error code
    pub code: i32,
    /// Error message
    pub message: String,
    /// Error data schema (optional)
    #[serde(default)]
    pub data: Option<Value>,
}

/// Example call
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcExample {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Example parameters
    pub params: Vec<OpenRpcExampleParam>,
    /// Example result
    pub result: OpenRpcExampleResult,
}

/// Example parameter value
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcExampleParam {
    pub name: String,
    pub value: Value,
}

/// Example result value
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRpcExampleResult {
    pub name: String,
    pub value: Value,
}

/// Reusable components
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OpenRpcComponents {
    /// Reusable schemas
    #[serde(default)]
    pub schemas: BTreeMap<String, Value>,
}

/// Parse an `OpenRPC` 1.3.2 specification file
///
/// Supports both JSON and YAML formats
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_openrpc_schema(path: &Path) -> Result<OpenRpcSpec> {
    let content =
        fs::read_to_string(path).with_context(|| format!("Failed to read OpenRPC file: {}", path.display()))?;

    let spec: OpenRpcSpec = if path.extension().and_then(OsStr::to_str) == Some("json") {
        serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse OpenRPC JSON from {}", path.display()))?
    } else {
        serde_saphyr::from_str(&content)
            .with_context(|| format!("Failed to parse OpenRPC YAML from {}", path.display()))?
    };

    if !spec.openrpc.starts_with("1.3") {
        anyhow::bail!("Unsupported OpenRPC version: {}. Expected 1.3.x", spec.openrpc);
    }

    Ok(spec)
}

/// Extract the component schema name from a `$ref`, if present.
#[must_use]
pub fn schema_ref_name(schema: &Value) -> Option<&str> {
    schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.split('/').next_back())
}

/// Resolve a component schema reference to its concrete schema definition.
///
/// Unknown or invalid references are returned unchanged so generators can
/// degrade gracefully instead of failing mid-generation.
#[must_use]
pub fn resolve_schema<'a>(spec: &'a OpenRpcSpec, schema: &'a Value) -> &'a Value {
    let mut current = schema;
    let mut depth = 0usize;

    while let Some(reference) = current.get("$ref").and_then(Value::as_str) {
        let Some(name) = reference.split('/').next_back() else {
            break;
        };
        let Some(next) = spec.components.schemas.get(name) else {
            break;
        };

        current = next;
        depth += 1;

        if depth >= 32 {
            break;
        }
    }

    current
}

/// Extract all methods from spec
#[must_use]
pub fn extract_methods(spec: &OpenRpcSpec) -> Vec<&OpenRpcMethod> {
    spec.methods.iter().collect()
}

/// Get params class name from method name
#[must_use]
pub fn get_method_params_class_name(method_name: &str) -> String {
    class_name(&format!("{method_name} params"))
}

/// Get result class name from method name
#[must_use]
pub fn get_result_class_name(method_name: &str) -> String {
    class_name(&format!("{method_name} result"))
}

/// The suffix of `text` keeps the name apart from the reserved words of every language.
fn class_name(text: &str) -> String {
    Language::Rust.identifier(text, IdentifierKind::Type).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_get_method_params_class_name() {
        assert_eq!(get_method_params_class_name("user.getById"), "UserGetByIdParams");
        assert_eq!(get_method_params_class_name("complex_method"), "ComplexMethodParams");
        assert_eq!(get_method_params_class_name("user-create"), "UserCreateParams");
    }

    #[test]
    fn test_get_result_class_name() {
        assert_eq!(get_result_class_name("user.getById"), "UserGetByIdResult");
        assert_eq!(get_result_class_name("complex_method"), "ComplexMethodResult");
        assert_eq!(get_result_class_name("user-create"), "UserCreateResult");
    }

    #[test]
    fn test_parse_openrpc_schema_rejects_unsupported_version() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("api.yaml");
        std::fs::write(
            &path,
            r#"
openrpc: "2.0.0"
info:
  title: Demo
  version: "1.0.0"
methods: []
"#,
        )
        .unwrap();

        let err = parse_openrpc_schema(&path).unwrap_err();
        assert!(err.to_string().contains("Unsupported OpenRPC version"), "{err}");
    }

    #[test]
    fn test_parse_openrpc_schema_supports_yaml() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("api.yaml");
        std::fs::write(
            &path,
            r#"
openrpc: "1.3.2"
info:
  title: Demo
  version: "1.0.0"
methods:
  - name: demo.ping
    params:
      - name: value
        required: true
        schema:
          type: string
    result:
      name: result
      schema:
        type: string
"#,
        )
        .unwrap();

        let spec = parse_openrpc_schema(&path).unwrap();
        assert_eq!(spec.openrpc, "1.3.2");
        assert_eq!(spec.methods.len(), 1);
        assert_eq!(spec.methods[0].name, "demo.ping");
    }

    #[test]
    fn test_extract_methods_returns_all_methods() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("api.yaml");
        std::fs::write(
            &path,
            r#"
openrpc: "1.3.2"
info:
  title: Demo
  version: "1.0.0"
methods:
  - name: demo.a
    result:
      name: result
      schema:
        type: string
  - name: demo.b
    result:
      name: result
      schema:
        type: string
"#,
        )
        .unwrap();

        let spec = parse_openrpc_schema(&path).unwrap();
        let methods = extract_methods(&spec);
        assert_eq!(methods.len(), 2);
        assert_eq!(methods[0].name, "demo.a");
        assert_eq!(methods[1].name, "demo.b");
    }
}
