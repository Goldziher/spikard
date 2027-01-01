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
