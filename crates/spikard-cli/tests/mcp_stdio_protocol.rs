//! Over-the-wire test of the MCP server: stdout must carry protocol messages and nothing else.
#![cfg(feature = "mcp")]

#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;
#[path = "support/schemas.rs"]
mod schemas;

use mcp_stdio::StdioServer;
use schemas::copy_schema;
use serde_json::{Value, json};
use spikard_cli::operations::{ErrorCode, ExitStatus};
use std::collections::BTreeMap;
use std::path::Path;
use tempfile::tempdir;

/// Arguments for one call of every tool.
fn tool_calls(workdir: &Path) -> BTreeMap<&'static str, Value> {
    let schema = |name: &str| copy_schema(workdir, name).display().to_string();
    let output = |name: &str| workdir.join(name).display().to_string();

    std::fs::write(
        workdir.join("schema.graphql"),
        "type Query {\n  user(id: ID!): User\n}\n\ntype User {\n  id: ID!\n}\n",
    )
    .expect("write GraphQL schema");
    std::fs::write(
        workdir.join("schema.sql"),
        "CREATE TABLE users (id BIGSERIAL PRIMARY KEY, email TEXT NOT NULL);",
    )
    .expect("write SQL schema");
    std::fs::write(
        workdir.join("queries.sql"),
        "-- @name GetUser\n-- @returns :one\n-- @http GET /users/{id}\nSELECT id, email FROM users WHERE id = $1;",
    )
    .expect("write SQL queries");
    std::fs::write(workdir.join("package.json"), "{}").expect("write manifest");

    std::fs::write(
        workdir.join("spikard.toml"),
        "[[generate.openapi]]\nschema = \"todo-api.openapi.yaml\"\nlang = \"python\"\nout = \"configured\"\n",
    )
    .expect("write project file");

    let openapi = schema("todo-api.openapi.yaml");
    let asyncapi = schema("chat-service.asyncapi.yaml");
    BTreeMap::from([
        (
            "init_project",
            json!({ "name": "demo", "language": "python", "directory": output("projects") }),
        ),
        ("generate_project", json!({})),
        (
            "generate_openapi",
            json!({ "schema": openapi.clone(), "language": "python", "out": output("openapi") }),
        ),
        (
            "generate_asyncapi_handlers",
            json!({ "schema": asyncapi, "language": "python", "out": output("asyncapi") }),
        ),
        (
            "generate_jsonrpc",
            json!({ "schema": schema("user-api.openrpc.json"), "language": "python", "out": output("jsonrpc") }),
        ),
        (
            "generate_graphql",
            json!({ "schema": output("schema.graphql"), "language": "python", "out": output("code") }),
        ),
        (
            "generate_protobuf",
            json!({ "schema": schema("user-service.proto"), "language": "python", "out": output("code") }),
        ),
        (
            "generate_sql",
            json!({
                "queries": output("queries.sql"),
                "schema": [output("schema.sql")],
                "language": "python",
                "out": output("sql")
            }),
        ),
        ("validate", json!({ "kind": "asyncapi", "spec": asyncapi })),
        ("doctor", json!({ "directory": workdir })),
        ("export_tools", json!({ "spec": openapi })),
        ("explain_error", json!({ "code": "invalid_input" })),
        ("get_features", json!({})),
    ])
}

#[test]
fn every_tool_writes_only_json_rpc_to_stdout() {
    let workdir = tempdir().expect("temp dir");
    let calls = tool_calls(workdir.path());
    let mut server = StdioServer::start(workdir.path());

    let tools = server.list_tools();
    assert!(!tools.is_empty(), "the server lists no tools");
    for name in &tools {
        let arguments = calls
            .get(name.as_str())
            .unwrap_or_else(|| panic!("add a call for the tool {name} to this test"));
        server.call_tool(name, arguments);
    }
    assert_eq!(
        tools.len(),
        calls.len(),
        "this test has a call for a tool that the server does not list"
    );

    server.finish();
}

/// Every code that the server or the CLI can return has an explanation over the wire.
#[test]
fn explain_error_has_an_entry_for_every_error_code() {
    let workdir = tempdir().expect("temp dir");
    let mut server = StdioServer::start(workdir.path());

    let tools = server.describe_tools();
    let tool = tools
        .iter()
        .find(|tool| tool["name"] == "explain_error")
        .expect("the tool is listed");
    assert_eq!(tool["annotations"]["readOnlyHint"], json!(true));
    let accepted = tool["inputSchema"].to_string();

    for code in ErrorCode::ALL {
        assert!(accepted.contains(&format!("\"{}\"", code.as_str())), "{accepted}");
        let document = server.call_tool("explain_error", &json!({ "code": code }));
        assert_eq!(document["code"], json!(code));
        assert_eq!(document["exit_code"], json!(ExitStatus::from(code).code()));
        for field in ["meaning", "explanation"] {
            assert!(
                document[field].as_str().is_some_and(|text| !text.is_empty()),
                "{document}"
            );
        }
        assert!(
            document["fixes"].as_array().is_some_and(|fixes| !fixes.is_empty()),
            "{document}"
        );
    }

    let error = server.call_tool_error("explain_error", &json!({ "code": "nope" }));
    assert_eq!(error["code"], "usage_error");
    server.finish();
}
