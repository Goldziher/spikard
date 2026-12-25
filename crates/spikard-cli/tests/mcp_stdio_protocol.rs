//! Over-the-wire test of the MCP server: stdout must carry protocol messages and nothing else.
//!
//! The test reads the raw lines instead of using an MCP client, because a client may skip a line
//! that is not JSON-RPC.

use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use tempfile::tempdir;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

/// A `spikard mcp` process whose stdout is read line by line.
struct StdioServer {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl StdioServer {
    fn start(workdir: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spikard"))
            .arg("mcp")
            .current_dir(workdir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spikard mcp should start");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let line = line.expect("stdout should be UTF-8");
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            lines,
            next_id: 1,
        }
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{message}").expect("write message");
        stdin.flush().expect("flush message");
    }

    /// Send a request and return its result. Every line read on the way must be JSON-RPC.
    fn request(&mut self, method: &str, params: &Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .lines
                .recv_timeout(RESPONSE_TIMEOUT)
                .unwrap_or_else(|error| panic!("no response to {method} {params}: {error}"));
            let message = parse_json_rpc(&line);
            if message.get("id") == Some(&json!(id)) {
                assert!(message.get("error").is_none(), "{method} {params} failed: {message}");
                return message["result"].clone();
            }
        }
    }

    /// Close stdin, let the server exit, and check the lines it still wrote.
    fn finish(mut self) {
        drop(self.stdin.take());
        while let Ok(line) = self.lines.recv_timeout(RESPONSE_TIMEOUT) {
            parse_json_rpc(&line);
        }
        self.child.wait().expect("server should exit");
    }
}

impl Drop for StdioServer {
    fn drop(&mut self) {
        // Reached with a running process only when an assertion failed.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse_json_rpc(line: &str) -> Value {
    let message: Value =
        serde_json::from_str(line).unwrap_or_else(|error| panic!("stdout line is not JSON ({error}): {line:?}"));
    assert_eq!(message["jsonrpc"], "2.0", "stdout line is not JSON-RPC: {line:?}");
    message
}

/// Arguments for one call of every tool.
fn tool_calls(workdir: &Path) -> BTreeMap<&'static str, Value> {
    let schemas = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/schemas");
    let schema = |name: &str| schemas.join(name).display().to_string();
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
        ("get_features", json!({})),
    ])
}

#[test]
fn every_tool_writes_only_json_rpc_to_stdout() {
    let workdir = tempdir().expect("temp dir");
    let calls = tool_calls(workdir.path());
    let mut server = StdioServer::start(workdir.path());

    server.request(
        "initialize",
        &json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "stdio-protocol-test", "version": "0.0.0" }
        }),
    );
    server.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let listed = server.request("tools/list", &json!({}));
    assert!(
        listed.get("nextCursor").is_none_or(Value::is_null),
        "tools/list is paged"
    );
    let tools: BTreeSet<String> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|tool| tool["name"].as_str().expect("tool name").to_string())
        .collect();

    let mut called = 0;
    for name in &tools {
        let arguments = calls
            .get(name.as_str())
            .unwrap_or_else(|| panic!("add a call for the tool {name} to this test"));
        let result = server.request("tools/call", &json!({ "name": name, "arguments": arguments }));
        assert_ne!(result["isError"], json!(true), "{name} failed: {result}");
        called += 1;
    }
    assert_eq!(called, listed["tools"].as_array().map_or(0, Vec::len));
    assert_eq!(
        called,
        calls.len(),
        "this test calls a tool that the server does not list"
    );

    server.finish();
}
