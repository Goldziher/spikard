//! One request for every operation, in the spelling of both front ends, with its input files.
//!
//! Every map in the schemas has several entries, whose order in the output must not depend on the
//! process.

#![allow(dead_code, reason = "each test binary uses a part of this module")]

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
    post:
      operationId: addNote
      requestBody:
        required: true
        content:
          application/json:
            schema: { $ref: "#/components/schemas/NewNote" }
      responses:
        "201":
          description: The new note
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Note" }
components:
  schemas:
    Note:
      type: object
      required: [text, author]
      properties:
        text: { type: string }
        author: { $ref: "#/components/schemas/Author" }
    NewNote:
      type: object
      required: [text]
      properties:
        text: { type: string }
        draft: { type: boolean }
    Author:
      type: object
      required: [name]
      properties:
        name: { type: string }
        email: { type: string }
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
      pong: { $ref: "#/components/messages/pong" }
components:
  messages:
    ping:
      payload:
        type: object
        required: [text]
        properties:
          text: { type: string }
          count: { type: integer }
    pong:
      payload:
        type: object
        required: [text]
        properties:
          text: { type: string }
          late: { type: boolean }
"##;

const OPENRPC: &str = r#"{
  "openrpc": "1.3.2",
  "info": { "title": "Echo", "version": "1.0.0" },
  "methods": [
    {
      "name": "echo",
      "params": [{ "name": "text", "required": true, "schema": { "type": "string" } }],
      "result": { "name": "text", "schema": { "type": "string" } }
    },
    {
      "name": "repeat",
      "params": [
        { "name": "text", "required": true, "schema": { "type": "string" } },
        { "name": "times", "required": true, "schema": { "type": "integer" } }
      ],
      "result": { "name": "text", "schema": { "type": "string" } }
    }
  ]
}"#;

const GRAPHQL: &str = "type Query {\n  user(id: ID!): User\n  posts: [Post!]!\n}\n\n\
                       type User {\n  id: ID!\n  name: String!\n}\n\n\
                       type Post {\n  id: ID!\n  author: User!\n}\n";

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
  Origin origin = 2;
}

message Origin {
  string host = 1;
  int32 port = 2;
}
"#;

const QUERIES: &str = "-- @name GetUser\n-- @returns :one\n-- @http GET /users/{id}\n\
                       SELECT id, email FROM users WHERE id = $1;\n";

/// One request in the spelling of both front ends.
pub struct Case {
    pub tool: &'static str,
    pub command: &'static str,
    pub options: &'static [&'static str],
    pub arguments: Value,
    /// Files the operation has to create, relative to the working directory
    pub creates: &'static [&'static str],
}

/// One request for every operation that writes files.
pub fn generation_cases() -> Vec<Case> {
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
            options: &["openapi.yaml", "--dto", "dataclass", "--output", "api"],
            arguments: json!({ "schema": "openapi.yaml", "dto": "dataclass", "output": "api" }),
            creates: &["api/handlers.py", "api/models.py", "api/routes.py"],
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

/// One request for every operation that only reports.
pub fn report_cases() -> Vec<Case> {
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
pub fn reset(workdir: &Path) {
    if workdir.exists() {
        std::fs::remove_dir_all(workdir).expect("remove working directory");
    }
    std::fs::create_dir_all(workdir.join("proto")).expect("create working directory");
    for (name, content) in [
        ("openapi.yaml", OPENAPI),
        ("asyncapi.yaml", ASYNCAPI),
        ("openrpc.json", OPENRPC),
        ("schema.graphql", GRAPHQL),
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
pub fn read_tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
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

/// Run a command in `workdir`, without any tool on `PATH`.
pub fn run_cli(workdir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_spikard"))
        .current_dir(workdir)
        .env("PATH", "")
        .env_remove("RUST_LOG")
        .args(args)
        .output()
        .expect("spikard should start")
}

/// Arguments that run `case` and print JSON.
pub fn json_args(case: &Case) -> Vec<&'static str> {
    let mut args: Vec<&'static str> = case.command.split(' ').collect();
    args.extend(case.options);
    args.extend(["--format", "json"]);
    args
}

/// Parse stdout, which has to be exactly one JSON document.
pub fn document(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not one JSON document ({error})\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}
