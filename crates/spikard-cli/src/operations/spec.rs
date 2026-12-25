//! What a schema document says about itself, read without the parser of its kind.

use super::error::OperationError;
use super::options::SpecInput;
use anyhow::Context;
use serde_json::Value;
use std::path::Path;

/// Read the text of a schema.
pub(super) fn read(path: &Path) -> Result<String, OperationError> {
    std::fs::read_to_string(path)
        .context("Failed to read the schema")
        .map_err(|error| OperationError::InvalidInput {
            path: path.to_path_buf(),
            error,
        })
}

/// Parse JSON or YAML text.
pub(super) fn document(text: &str) -> Option<Value> {
    serde_json::from_str(text)
        .ok()
        .or_else(|| serde_saphyr::from_str(text).ok())
}

/// Kind of the schema `text`, from the extension of `path` or the field that names the specification.
pub(super) fn kind_of(path: &Path, text: &str) -> Option<SpecInput> {
    let extension = path.extension().unwrap_or_default().to_ascii_lowercase();
    match extension.to_str()? {
        "graphql" | "gql" => return Some(SpecInput::Graphql),
        "proto" => return Some(SpecInput::Protobuf),
        "sql" => return Some(SpecInput::Sql),
        _ => {}
    }
    let document = document(text)?;
    [SpecInput::Openapi, SpecInput::Asyncapi, SpecInput::Openrpc]
        .into_iter()
        .find(|kind| document.get(kind.id()).is_some())
        .or_else(|| {
            let is_introspection = document.get("__schema").is_some() || document.pointer("/data/__schema").is_some();
            is_introspection.then_some(SpecInput::Graphql)
        })
}

/// Whether a .proto file imports files other than the well-known types, which the compiler brings along.
pub(super) fn imports_files(proto: &str) -> bool {
    proto
        .lines()
        .map(str::trim_start)
        .any(|line| line.starts_with("import ") && !line.contains("\"google/protobuf/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_is_found_from_the_name_or_the_content() {
        for (name, text, kind) in [
            ("api.yaml", "openapi: 3.1.0\n", Some(SpecInput::Openapi)),
            ("api.json", "{\"asyncapi\": \"3.0.0\"}", Some(SpecInput::Asyncapi)),
            ("api", "{\"openrpc\": \"1.3.2\"}", Some(SpecInput::Openrpc)),
            ("api.json", "{\"data\": {\"__schema\": {}}}", Some(SpecInput::Graphql)),
            ("api.GRAPHQL", "", Some(SpecInput::Graphql)),
            ("api.proto", "", Some(SpecInput::Protobuf)),
            ("queries.sql", "", Some(SpecInput::Sql)),
            ("api.yaml", "swagger: '2.0'\n", None),
            ("api.json", "{", None),
        ] {
            assert_eq!(kind_of(Path::new(name), text), kind, "{name}: {text}");
        }
    }

    #[test]
    fn the_well_known_types_are_no_imported_files() {
        assert!(!imports_files("import \"google/protobuf/empty.proto\";\n"));
        assert!(imports_files("syntax = \"proto3\";\n  import public \"a.proto\";\n"));
    }
}
