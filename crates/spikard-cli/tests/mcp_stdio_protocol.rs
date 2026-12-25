//! Over-the-wire test of the MCP server: stdout must carry protocol messages and nothing else.
#![cfg(feature = "mcp")]

#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;
#[path = "support/schemas.rs"]
mod schemas;

use mcp_stdio::StdioServer;
use schemas::copy_schema;
use serde_json::{Value, json};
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

    let asyncapi = schema("chat-service.asyncapi.yaml");
    BTreeMap::from([
        (
            "init_project",
            json!({ "name": "demo", "language": "python", "directory": output("projects") }),
        ),
        (
            "generate_openapi",
            json!({ "schema": schema("todo-api.openapi.yaml"), "output": output("openapi.py") }),
        ),
        (
            "generate_asyncapi_handlers",
            json!({ "schema": asyncapi, "language": "python", "output": output("asyncapi.py") }),
        ),
        (
            "generate_jsonrpc",
            json!({ "schema": schema("user-api.openrpc.json"), "output": output("jsonrpc.py") }),
        ),
        (
            "generate_graphql",
            json!({ "schema": output("schema.graphql"), "output": output("graphql.py") }),
        ),
        (
            "generate_protobuf",
            json!({ "schema": schema("user-service.proto"), "output": output("protobuf.py") }),
        ),
        ("generate_php_dto", json!({ "output": output("php") })),
        (
            "generate_sql",
            json!({
                "queries": output("queries.sql"),
                "schema": [output("schema.sql")],
                "lang": ["python"],
                "output": output("sql")
            }),
        ),
        (
            "generate_asyncapi_fixtures",
            json!({ "schema": asyncapi, "output": output("fixtures") }),
        ),
        (
            "generate_asyncapi_test_app",
            json!({ "schema": asyncapi, "language": "python", "output": output("app.py") }),
        ),
        (
            "generate_asyncapi_bundle",
            json!({ "schema": asyncapi, "output": output("bundle") }),
        ),
        ("validate_asyncapi", json!({ "schema": asyncapi })),
        ("doctor", json!({ "directory": workdir })),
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
