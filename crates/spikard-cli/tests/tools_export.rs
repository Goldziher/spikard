//! `spikard tools export` writes the MCP tool definitions of an application, byte for byte the same on every run.
//!
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-cli --test tools_export` writes the snapshot.

use serde_json::{Value, json};
use spikard_core::{Route, RouteMetadata, SchemaRegistry, route_tool_definitions};
use std::path::{Path, PathBuf};
use std::process::Command;

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";

fn crate_path(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// Run `tools export` on the fixture application and return stdout.
fn export(format: &str) -> Vec<u8> {
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(crate_path("tests/fixtures"))
        .env_remove("RUST_LOG")
        .args(["tools", "export", "agent_tools.openapi.yaml", "--root", "."])
        .args(["--format", format])
        .output()
        .expect("spikard should start");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    output.stdout
}

#[test]
fn the_export_is_that_of_the_snapshot() {
    let current = String::from_utf8(export("text")).expect("stdout is UTF-8");
    let path = crate_path("tests/snapshots/tools_export.json");
    if std::env::var_os(UPDATE_VARIABLE).is_some() {
        std::fs::write(&path, &current).expect("write snapshot");
    }
    let snapshot = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} ({error}): run this test with {UPDATE_VARIABLE}=1", path.display()));
    assert_eq!(
        current, snapshot,
        "if this is meant, run this test with {UPDATE_VARIABLE}=1"
    );
}

#[test]
fn two_runs_and_both_formats_write_the_same_bytes() {
    let first = export("text");
    assert_eq!(first, export("text"));
    assert_eq!(first, export("json"));
}

/// The export of an operation is what the core derives from the route that an application registers for it.
#[test]
fn an_exported_tool_is_that_of_the_route() {
    let author = json!({ "type": "object", "required": ["name"], "properties": { "name": { "type": "string" } } });
    let metadata: RouteMetadata = serde_json::from_value(json!({
        "method": "POST",
        "path": "/notes",
        "handler_name": "createNote",
        "is_async": true,
        "request_schema": {
            "type": "object",
            "required": ["text"],
            "properties": {
                "text": { "type": "string", "minLength": 1 },
                "tags": { "type": "array", "items": { "type": "string" } }
            }
        },
        "response_schema": {
            "type": "object",
            "required": ["id", "text"],
            "properties": {
                "id": { "type": "integer" },
                "text": { "type": "string" },
                "author": { "$ref": "#/$defs/Author" }
            },
            "$defs": { "Author": author }
        },
        "tool": { "name": "create_note", "description": "Create a note.", "title": "Create note" }
    }))
    .expect("route metadata");
    let route = Route::from_metadata(metadata, &SchemaRegistry::new()).expect("a route");
    let expected = route_tool_definitions([&route], None).expect("a tool");

    let exported: Value = serde_json::from_slice(&export("json")).expect("one JSON document");
    assert_eq!(exported["tools"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        exported["tools"][0],
        serde_json::to_value(&expected[0]).expect("serializes")
    );
}

/// Run `tools export` on a specification of one marked operation and return its tool.
fn tool_of(operation: &Value, components: &Value) -> Value {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let document = json!({
        "openapi": "3.1.0",
        "info": { "title": "t", "version": "1" },
        "paths": { "/items": { "post": operation } },
        "components": { "schemas": components }
    });
    std::fs::write(directory.path().join("spec.json"), document.to_string()).expect("write the specification");
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(directory.path())
        .env_remove("RUST_LOG")
        .args(["tools", "export", "spec.json", "--root", "."])
        .output()
        .expect("spikard should start");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let exported: Value = serde_json::from_slice(&output.stdout).expect("one JSON document");
    exported["tools"][0].clone()
}

#[test]
fn a_keyword_beside_a_reference_does_not_loosen_the_target() {
    let operation = json!({
        "operationId": "getItem",
        "x-spikard-tool": { "name": "get_item", "description": "Get an item." },
        "parameters": [{
            "name": "id",
            "in": "query",
            "required": true,
            "schema": { "$ref": "#/components/schemas/Id", "minimum": 1 }
        }],
        "responses": { "204": { "description": "None" } }
    });
    let tool = tool_of(&operation, &json!({ "Id": { "type": "integer", "minimum": 10 } }));

    let text = tool.to_string();
    assert!(text.contains(r#""minimum":10"#), "{text}");
    assert!(text.contains(r#"{"minimum":1}]"#), "{text}");
}

#[test]
fn keywords_beside_a_reference_stay_together_and_apart_from_the_target() {
    let code = json!({ "type": "string", "if": { "pattern": "^a" }, "then": { "minLength": 2 } });
    let siblings = json!({ "if": { "pattern": "^b" }, "then": { "maxLength": 3 }, "else": { "minLength": 5 } });
    let mut schema = siblings.clone();
    schema["$ref"] = json!("#/components/schemas/Code");
    schema["description"] = json!("A code.");
    let operation = json!({
        "operationId": "getItem",
        "x-spikard-tool": { "name": "get_item", "description": "Get an item." },
        "parameters": [{ "name": "code", "in": "query", "schema": schema }],
        "responses": { "204": { "description": "None" } }
    });
    let tool = tool_of(&operation, &json!({ "Code": code }));

    let parameter = &tool["inputSchema"]["properties"]["query"]["properties"]["code"];
    assert_eq!(
        *parameter,
        json!({ "type": "string", "description": "A code.", "allOf": [code, siblings] })
    );
}

#[test]
fn an_optional_body_is_not_required() {
    let operation = |flatten: bool, required: Option<bool>| {
        let mut body = json!({ "content": { "application/json": { "schema": {
            "type": "object",
            "required": ["text"],
            "properties": { "text": { "type": "string" } }
        } } } });
        if let Some(required) = required {
            body["required"] = json!(required);
        }
        json!({
            "operationId": "createItem",
            "x-spikard-tool": { "name": "create_item", "description": "Create an item.", "flatten_input": flatten },
            "parameters": [{ "name": "id", "in": "query", "required": true, "schema": { "type": "integer" } }],
            "requestBody": body,
            "responses": { "204": { "description": "None" } }
        })
    };
    let input = |flatten, required| tool_of(&operation(flatten, required), &json!({}))["inputSchema"].clone();

    for required in [None, Some(false)] {
        let nested = input(false, required);
        assert_eq!(nested["required"], json!(["query"]), "{nested}");
        assert_eq!(nested["properties"]["body"]["required"], json!(["text"]), "{nested}");

        let flattened = input(true, required);
        assert_eq!(flattened["required"], json!(["id"]), "{flattened}");
        assert!(flattened["properties"].get("text").is_some(), "{flattened}");
    }
    assert_eq!(input(false, Some(true))["required"], json!(["query", "body"]));
    assert_eq!(input(true, Some(true))["required"], json!(["id", "text"]));
}

#[test]
fn a_body_of_any_json_is_an_argument() {
    let operation = |schema: Value| {
        json!({
            "operationId": "createItem",
            "x-spikard-tool": { "name": "create_item", "description": "Create an item." },
            "requestBody": { "required": true, "content": { "application/json": { "schema": schema } } },
            "responses": { "204": { "description": "None" } }
        })
    };
    let empty = tool_of(&operation(json!({})), &json!({}));

    assert!(empty["inputSchema"]["properties"].get("body").is_some(), "{empty}");
    assert_eq!(empty, tool_of(&operation(json!(true)), &json!({})));
}
