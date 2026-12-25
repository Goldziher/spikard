//! Failures of MCP tools: bad arguments are protocol errors, failed operations are tool results, and both
//! carry the document that the CLI prints.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{document, reset, run_cli};
use mcp_stdio::StdioServer;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

const INVALID_PARAMS: i64 = -32602;

/// A project with a schema that does not parse.
fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().canonicalize().expect("canonical path").join("work");
    reset(&work);
    std::fs::write(work.join("broken.json"), "{\n  \"openapi\": [}\n").expect("write broken schema");
    (directory, work)
}

fn call(work: &Path, arguments: &Value) -> Value {
    let mut server = StdioServer::start(work);
    let message = server.try_tool("generate_openapi", arguments);
    server.finish();
    message
}

/// The document of a failed operation, which is a tool result.
fn failed_result(message: &Value) -> Value {
    assert!(message.get("error").is_none(), "a protocol error: {message}");
    let result = &message["result"];
    assert_eq!(result["isError"], json!(true), "{message}");
    let text = result["content"][0]["text"].as_str().expect("text content");
    let text: Value = serde_json::from_str(text).expect("the text is the document as well");
    assert_eq!(text, result["structuredContent"]);
    text
}

/// The document of a call with bad arguments, which is a protocol error.
fn refused_call(message: &Value) -> Value {
    assert_eq!(message["error"]["code"], json!(INVALID_PARAMS), "{message}");
    message["error"]["data"].clone()
}

#[test]
fn different_failures_have_different_codes_causes_and_locations() {
    let (_directory, work) = project();

    let missing = failed_result(&call(&work, &json!({ "schema": "missing.yaml", "language": "python" })));
    let broken = failed_result(&call(&work, &json!({ "schema": "broken.json", "language": "python" })));
    let outside = failed_result(&call(&work, &json!({ "schema": "../api.yaml", "language": "python" })));
    let language = refused_call(&call(&work, &json!({ "schema": "openapi.yaml", "language": "cobol" })));

    assert_eq!(missing["error"]["code"], "input_not_found");
    assert_eq!(broken["error"]["code"], "invalid_input");
    assert_eq!(outside["error"]["code"], "path_outside_root");
    assert_eq!(language["error"]["code"], "usage_error");
    let codes: BTreeSet<String> = [&missing, &broken, &outside, &language]
        .iter()
        .map(|document| document["error"]["code"].to_string())
        .collect();
    assert_eq!(codes.len(), 4);

    let causes = broken["error"]["causes"].as_array().expect("causes");
    assert!(!causes.is_empty(), "{broken}");
    assert_eq!(broken["error"]["location"]["path"], json!(work.join("broken.json")));
    assert_eq!(broken["error"]["location"]["line"], 2);
    assert_eq!(missing["error"]["location"]["path"], json!(work.join("missing.yaml")));
    assert_eq!(outside["error"]["location"]["path"], "../api.yaml");
    let cause = language["error"]["causes"][0].as_str().expect("the cause");
    assert!(cause.contains("cobol"), "{cause}");
    for document in [&missing, &broken, &outside, &language] {
        assert!(document["error"]["hint"].is_string(), "no suggested fix: {document}");
    }
}

#[test]
fn an_unknown_tool_is_a_protocol_error() {
    let (_directory, work) = project();
    let mut server = StdioServer::start(&work);
    let message = server.try_tool("generate_cobol", &json!({}));
    server.finish();
    assert_eq!(message["error"]["code"], json!(INVALID_PARAMS), "{message}");
}

#[test]
fn the_cli_prints_the_document_that_the_tool_returns() {
    let (_directory, work) = project();
    std::fs::create_dir(work.join("mine")).expect("create directory");
    std::fs::write(work.join("mine/openapi_handlers.py"), "mine = True\n").expect("write user file");

    let cases = [
        (vec!["openapi.yaml"], json!({ "schema": "openapi.yaml" })),
        (
            vec!["missing.yaml", "--lang", "python"],
            json!({ "schema": "missing.yaml", "language": "python" }),
        ),
        (
            vec!["broken.json", "--lang", "python"],
            json!({ "schema": "broken.json", "language": "python" }),
        ),
        (
            vec!["../api.yaml", "--lang", "python"],
            json!({ "schema": "../api.yaml", "language": "python" }),
        ),
        (
            vec!["openapi.yaml", "--lang", "python", "--out", "mine"],
            json!({ "schema": "openapi.yaml", "language": "python", "out": "mine" }),
        ),
        (
            vec!["openapi.yaml", "--lang", "python", "--dto", "zod"],
            json!({ "schema": "openapi.yaml", "language": "python", "dto": "zod" }),
        ),
    ];
    for (options, arguments) in cases {
        let mut args = vec!["generate", "openapi", "--format", "json"];
        args.extend(options);
        let printed = document(&run_cli(&work, &args));

        let message = call(&work, &arguments);
        let returned = if message.get("error").is_some() {
            refused_call(&message)
        } else {
            failed_result(&message)
        };
        assert_eq!(printed, returned, "{arguments}");
    }
}
