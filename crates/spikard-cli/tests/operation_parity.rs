//! The CLI and the MCP server run the same operations: the same request writes the same files and
//! returns the same document.
//!
//! The schemas are deliberately small. Several generators walk hash maps, so the order of their
//! output differs between two processes as soon as a map has two entries, whichever front end runs.

#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use mcp_stdio::StdioServer;
use serde_json::{Value, json};
use spikard_cli::operations::OPERATIONS;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::tempdir;

const OPENAPI: &str = r##"
openapi: 3.1.0
info: { title: Notes, version: 1.0.0 }
paths:
  /notes:
    get:
      operationId: getNote
      responses:
        "200":
          description: A note
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Note" }
components:
  schemas:
    Note:
      type: object
      required: [text]
      properties:
        text: { type: string }
"##;

const ASYNCAPI: &str = r##"
asyncapi: 3.0.0
info: { title: Pings, version: 1.0.0 }
servers:
  local: { host: "localhost:8000", protocol: ws }
channels:
  pings:
    address: /pings
    messages:
      ping: { $ref: "#/components/messages/ping" }
components:
  messages:
    ping:
      payload:
        type: object
        required: [text]
        properties:
          text: { type: string }
"##;

const OPENRPC: &str = r#"{
  "openrpc": "1.3.2",
  "info": { "title": "Echo", "version": "1.0.0" },
  "methods": [
    {
      "name": "echo",
      "params": [{ "name": "text", "required": true, "schema": { "type": "string" } }],
      "result": { "name": "text", "schema": { "type": "string" } }
    }
  ]
}"#;

const PROTO: &str = r#"syntax = "proto3";

package demo;

import "messages.proto";

service Echo {
  rpc Send(EchoMessage) returns (EchoMessage);
}
"#;

const PROTO_MESSAGES: &str = r#"syntax = "proto3";

package demo;

message EchoMessage {
  string text = 1;
}
"#;

const QUERIES: &str = "-- @name GetUser\n-- @returns :one\n-- @http GET /users/{id}\n\
                       SELECT id, email FROM users WHERE id = $1;\n";

/// One request in the spelling of both front ends.
struct Case {
    tool: &'static str,
    command: &'static str,
    options: &'static [&'static str],
    arguments: Value,
    /// Files the operation has to create, relative to the working directory
    creates: &'static [&'static str],
}

fn generation_cases() -> Vec<Case> {
    vec![
        Case {
            tool: "init_project",
            command: "init",
            options: &["demo", "--lang", "ruby", "--dir", "projects"],
            arguments: json!({ "name": "demo", "language": "ruby", "directory": "projects" }),
            creates: &["projects/demo/Gemfile"],
        },
        Case {
            tool: "generate_openapi",
            command: "generate openapi",
            options: &["openapi.yaml", "--dto", "dataclass", "--output", "api.py"],
            arguments: json!({ "schema": "openapi.yaml", "dto": "dataclass", "output": "api.py" }),
            creates: &["api.py"],
        },
        Case {
            tool: "generate_asyncapi_handlers",
            command: "generate asyncapi",
            options: &[
                "asyncapi.yaml",
                "--lang",
                "typescript",
                "--dto",
                "zod",
                "--output",
                "ws.ts",
            ],
            arguments: json!({
                "schema": "asyncapi.yaml", "language": "typescript", "dto": "zod", "output": "ws.ts"
            }),
            creates: &["ws.ts"],
        },
        Case {
            tool: "generate_jsonrpc",
            command: "generate jsonrpc",
            options: &["openrpc.json", "--lang", "elixir"],
            arguments: json!({ "schema": "openrpc.json", "language": "elixir" }),
            creates: &["handlers.ex"],
        },
        Case {
            tool: "generate_graphql",
            command: "generate graphql",
            options: &["schema.graphql", "--lang", "ruby", "--target", "rbs"],
            arguments: json!({ "schema": "schema.graphql", "language": "ruby", "target": "rbs" }),
            creates: &["generated.rb"],
        },
        Case {
            tool: "generate_protobuf",
            command: "generate protobuf",
            options: &[
                "echo.proto",
                "--lang",
                "rust",
                "--target",
                "all",
                "--include",
                "proto",
                "--output",
                "echo.rs",
            ],
            arguments: json!({
                "schema": "echo.proto",
                "language": "rust",
                "target": "all",
                "include": ["proto"],
                "output": "echo.rs"
            }),
            creates: &["echo.rs"],
        },
        Case {
            tool: "generate_php_dto",
            command: "generate php-dto",
            options: &[],
            arguments: json!({}),
            creates: &["src/Generated/Request.php", "src/Generated/Response.php"],
        },
        Case {
            tool: "generate_sql",
            command: "generate sql",
            options: &[
                "queries.sql",
                "--schema",
                "tables.sql",
                "--lang",
                "python",
                "--dialect",
                "postgresql",
                "--decimal-mode",
                "number",
                "--strict",
                "--api-title",
                "Users",
                "--api-version",
                "2.0.0",
            ],
            arguments: json!({
                "queries": "queries.sql",
                "schema": ["tables.sql"],
                "lang": ["python"],
                "dialect": "postgresql",
                "decimal_mode": "number",
                "strict": true,
                "api_title": "Users",
                "api_version": "2.0.0"
            }),
            creates: &["generated"],
        },
        Case {
            tool: "generate_asyncapi_fixtures",
            command: "testing asyncapi fixtures",
            options: &["asyncapi.yaml"],
            arguments: json!({ "schema": "asyncapi.yaml" }),
            creates: &["testing_data/websockets/ping.json"],
        },
        Case {
            tool: "generate_asyncapi_test_app",
            command: "testing asyncapi test-app",
            options: &["asyncapi.yaml", "--lang", "python", "--output", "app.py"],
            arguments: json!({ "schema": "asyncapi.yaml", "language": "python", "output": "app.py" }),
            creates: &["app.py"],
        },
        Case {
            tool: "generate_asyncapi_bundle",
            command: "testing asyncapi all",
            options: &["asyncapi.yaml", "--output", "bundle"],
            arguments: json!({ "schema": "asyncapi.yaml", "output": "bundle" }),
            creates: &["bundle"],
        },
    ]
}

fn report_cases() -> Vec<Case> {
    vec![
        Case {
            tool: "validate_asyncapi",
            command: "validate-asyncapi",
            options: &["asyncapi.yaml"],
            arguments: json!({ "schema": "asyncapi.yaml" }),
            creates: &[],
        },
        Case {
            tool: "doctor",
            command: "doctor",
            options: &["--lang", "typescript"],
            arguments: json!({ "languages": ["typescript"] }),
            creates: &[],
        },
        Case {
            tool: "get_features",
            command: "features",
            options: &[],
            arguments: json!({}),
            creates: &[],
        },
    ]
}

/// Create `workdir` with the inputs of every case and nothing else.
fn reset(workdir: &Path) {
    if workdir.exists() {
        std::fs::remove_dir_all(workdir).expect("remove working directory");
    }
    std::fs::create_dir_all(workdir.join("proto")).expect("create working directory");
    for (name, content) in [
        ("openapi.yaml", OPENAPI),
        ("asyncapi.yaml", ASYNCAPI),
        ("openrpc.json", OPENRPC),
        ("schema.graphql", "type Query {\n  hello: String!\n}\n"),
        ("echo.proto", PROTO),
        ("proto/messages.proto", PROTO_MESSAGES),
        (
            "tables.sql",
            "CREATE TABLE users (id BIGSERIAL PRIMARY KEY, email TEXT NOT NULL);\n",
        ),
        ("queries.sql", QUERIES),
    ] {
        std::fs::write(workdir.join(name), content).expect("write input");
    }
}

/// Every file below `root` with its content.
fn read_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("read directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let content = std::fs::read(&path).expect("read file");
                let relative = path.strip_prefix(root).expect("path is below the root");
                files.insert(relative.to_path_buf(), content);
            }
        }
    }
    files
}

fn run_cli(workdir: &Path, case: &Case) -> Output {
    Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(workdir)
        .env("PATH", "")
        .args(case.command.split(' '))
        .args(case.options)
        .args(["--format", "json"])
        .output()
        .expect("spikard should start")
}

/// Run a case through both front ends in the same directory and compare files and documents.
fn assert_parity(workdir: &Path, case: &Case) {
    let tool = case.tool;

    reset(workdir);
    let inputs = read_tree(workdir);
    let output = run_cli(workdir, case);
    let cli_document: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{tool}: stdout is not one JSON document ({error})\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    });
    // ~keep No tool is on PATH, so the doctor reports that no check ran and exits with an error.
    assert_eq!(output.status.success(), tool != "doctor", "{tool}: {}", output.status);
    let cli_tree = read_tree(workdir);
    for path in case.creates {
        assert!(workdir.join(path).exists(), "{tool} did not create {path}");
    }
    assert_eq!(cli_tree.len() > inputs.len(), !case.creates.is_empty(), "{tool}");

    reset(workdir);
    let mut server = StdioServer::start(workdir);
    let mcp_document = server.call_tool(tool, &case.arguments);
    server.finish();
    let mcp_tree = read_tree(workdir);

    assert_eq!(cli_document, mcp_document, "{tool}: the documents differ");
    assert_eq!(
        cli_tree.keys().collect::<Vec<_>>(),
        mcp_tree.keys().collect::<Vec<_>>(),
        "{tool}: the file lists differ"
    );
    for (path, content) in &cli_tree {
        assert!(content == &mcp_tree[path], "{tool}: {} differs", path.display());
    }
}

#[test]
fn generation_operations_write_the_same_files_and_documents() {
    let root = tempdir().expect("temp dir");
    for case in generation_cases() {
        assert_parity(&root.path().join("work"), &case);
    }
}

#[test]
fn reporting_operations_return_the_same_documents() {
    let root = tempdir().expect("temp dir");
    for case in report_cases() {
        assert_parity(&root.path().join("work"), &case);
    }
}

#[test]
fn the_server_lists_every_operation_and_every_operation_is_compared() {
    let workdir = tempdir().expect("temp dir");
    let mut server = StdioServer::start(workdir.path());
    let tools = server.list_tools();
    server.finish();

    let operations: BTreeSet<String> = OPERATIONS.iter().map(|operation| operation.tool.to_string()).collect();
    assert_eq!(tools, operations);

    let cases: BTreeSet<(&str, &str)> = generation_cases()
        .iter()
        .chain(&report_cases())
        .map(|case| (case.tool, case.command))
        .collect();
    let expected: BTreeSet<(&str, &str)> = OPERATIONS
        .iter()
        .map(|operation| (operation.tool, operation.command))
        .collect();
    assert_eq!(cases, expected);
}

/// The `--dto` values in the help text are the values the MCP tool accepts.
#[test]
fn mcp_accepts_every_dto_value_of_the_cli_help() {
    let workdir = tempdir().expect("temp dir");
    let work = workdir.path().join("work");
    reset(&work);

    let help = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args(["generate", "openapi", "--help"])
        .output()
        .expect("spikard should start");
    let help = String::from_utf8(help.stdout).expect("help is UTF-8");
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    let (_, dto_help) = help.split_once("--dto").expect("help lists --dto");
    let (_, values) = dto_help
        .split_once("[possible values: ")
        .expect("--dto has possible values");
    let (values, _) = values.split_once(']').expect("the list of values ends");

    let mut server = StdioServer::start(&work);
    let mut accepted = 0;
    for dto in values.split(", ") {
        let language = match dto {
            "dataclass" | "msgspec" => "python",
            "zod" => "typescript",
            "dry-schema" => "ruby",
            "serde" => "rust",
            "readonly-class" => "php",
            other => panic!("add the language of the DTO style {other} to this test"),
        };
        let document = server.call_tool(
            "generate_openapi",
            &json!({ "schema": "openapi.yaml", "language": language, "dto": dto }),
        );
        let code = document["InMemory"].as_str().expect("the code is returned");
        assert!(!code.trim().is_empty(), "{dto} generated nothing");
        accepted += 1;
    }
    server.finish();
    assert_eq!(accepted, 6, "help lists: {values}");
}
