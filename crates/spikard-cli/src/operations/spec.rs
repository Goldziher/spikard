//! What a schema document says about itself, read without the parser of its kind.

use super::error::OperationError;
use super::locate::SpecLocation;
use super::options::SpecInput;
use anyhow::Context;
use serde_json::Value;
use std::path::Path;

/// Read the text of a schema.
pub(super) fn read(path: &Path) -> Result<String, OperationError> {
    std::fs::read_to_string(path)
        .context("Failed to read the schema")
        .map_err(|error| OperationError::InvalidInput {
            location: SpecLocation::of_file(path),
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

/// Version of the specification that a document names, in the field that its kind has for it.
pub(super) fn version(kind: SpecInput, text: &str) -> Option<String> {
    match kind {
        SpecInput::Openapi | SpecInput::Asyncapi | SpecInput::Openrpc => {
            let document = document(text)?;
            let version = document.get(kind.id())?;
            // YAML reads an unquoted `3.1` as a number.
            version
                .as_str()
                .map(ToString::to_string)
                .or_else(|| version.is_number().then(|| version.to_string()))
        }
        SpecInput::Protobuf => {
            let declaration = text.lines().find_map(|line| line.trim_start().strip_prefix("syntax"))?;
            let version = declaration.split(['"', '\'']).nth(1)?;
            Some(version.to_string())
        }
        SpecInput::Graphql | SpecInput::Sql => None,
    }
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
    fn the_version_is_that_of_the_document() {
        for (kind, text, expected) in [
            (SpecInput::Openapi, "openapi: 3.0.3\n", Some("3.0.3")),
            (SpecInput::Openapi, "openapi: 3.1\n", Some("3.1")),
            (SpecInput::Openapi, "info: {}\n", None),
            (SpecInput::Asyncapi, "{\"asyncapi\": \"2.6.0\"}", Some("2.6.0")),
            (SpecInput::Openrpc, "{\"openrpc\": \"1.3.2\"}", Some("1.3.2")),
            (SpecInput::Protobuf, "// a file\nsyntax = \"proto2\";\n", Some("proto2")),
            (SpecInput::Protobuf, "message A {}\n", None),
            (SpecInput::Graphql, "type Query { a: Int }", None),
        ] {
            assert_eq!(version(kind, text).as_deref(), expected, "{text}");
        }
    }

    #[test]
    fn the_well_known_types_are_no_imported_files() {
        assert!(!imports_files("import \"google/protobuf/empty.proto\";\n"));
        assert!(imports_files("syntax = \"proto3\";\n  import public \"a.proto\";\n"));
    }
}
