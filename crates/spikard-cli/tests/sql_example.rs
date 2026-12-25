//! The query that the README shows must generate the route the README describes.

use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

#[test]
fn the_readme_query_generates_its_route() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sql/get-user");
    let workdir = tempdir().expect("temp dir");
    for name in ["get_user.sql", "schema.sql"] {
        std::fs::copy(example.join(name), workdir.path().join(name)).expect("copy the example");
    }

    let result = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(workdir.path())
        .args(["generate", "sql", "get_user.sql", "--schema", "schema.sql"])
        .args(["--output", "out", "--lang", "python"])
        .output()
        .expect("spikard should start");

    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let spec = std::fs::read_to_string(workdir.path().join("out/openapi.json")).expect("OpenAPI document");
    let spec: Value = serde_json::from_str(&spec).expect("JSON");
    let operation = &spec["paths"]["/users/{id}"]["get"];
    assert_eq!(operation["operationId"], "GetUser");
    assert_eq!(operation["security"], json!([{ "bearerJWT": [] }]));
    let handlers = std::fs::read_to_string(workdir.path().join("out/handlers.json")).expect("route list");
    let handlers: Value = serde_json::from_str(&handlers).expect("JSON");
    assert_eq!(handlers.as_array().map(Vec::len), Some(1));
    assert_eq!(handlers[0]["path"], "/users/{id}");
}
