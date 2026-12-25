//! Names and text of a specification that would break the generated code if they were copied as they
//! are. The escaping itself is tested in `spikard-codegen`; these tests show that every front end
//! uses it. OpenAPI is covered by the back end tests of that crate.

use spikard_cli::codegen::{CodegenEngine, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage};
use std::path::PathBuf;
use tempfile::tempdir;

const LANGUAGES: [TargetLanguage; 6] = [
    TargetLanguage::Python,
    TargetLanguage::TypeScript,
    TargetLanguage::Rust,
    TargetLanguage::Ruby,
    TargetLanguage::Php,
    TargetLanguage::Elixir,
];

const GRAPHQL: &str = r#"
type Query {
  class(end: String): Enum
  error: Error
}

"""Ends */ here"""
type Enum {
  self: String
  type: String
}

type Error {
  message: String
}
"#;

const PROTO: &str = r#"syntax = "proto3";

package demo;

message Option {
  string type = 1;
  string end = 2;
}

message List {
  Option option = 1;
}

message Record {
  string name = 1;
}
"#;

const OPENRPC: &str = r#"{
  "openrpc": "1.3.2",
  "info": { "title": "Echo */ \"\"\"", "version": "1.0.0" },
  "methods": [
    {
      "name": "say\"hi",
      "params": [{ "name": "class", "required": true, "schema": { "type": "string" } }],
      "result": { "name": "text", "schema": { "type": "string" } }
    }
  ]
}"#;

const ASYNCAPI: &str = r##"
asyncapi: 3.0.0
info: { title: Pings, version: 1.0.0 }
servers:
  local: { host: "localhost:8000", protocol: ws }
channels:
  pings:
    address: '/say"hi'
    messages:
      ping: { $ref: "#/components/messages/ping" }
components:
  messages:
    ping:
      payload:
        type: object
        required: [class]
        properties:
          class: { type: string }
"##;

fn generate(kind: SchemaKind, file: &str, source: &str, target: impl FnOnce(PathBuf) -> CodegenTargetKind) -> String {
    let dir = tempdir().expect("temp dir");
    let schema_path = dir.path().join(file);
    std::fs::write(&schema_path, source).expect("write schema");
    let output = dir.path().join("generated.out");
    CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: kind,
        target: target(output.clone()),
        dto: None,
    })
    .expect("generation should succeed");
    std::fs::read_to_string(&output).expect("generated file")
}

fn assert_contains(language: TargetLanguage, code: &str, expected: &[&str]) {
    for text in expected {
        assert!(code.contains(text), "{language:?} lacks {text:?}:\n{code}");
    }
}

fn graphql(language: TargetLanguage) -> String {
    generate(SchemaKind::GraphQL, "schema.graphql", GRAPHQL, |output| {
        CodegenTargetKind::GraphQL {
            language,
            output,
            target: "all".to_string(),
        }
    })
}

#[test]
fn graphql_names_that_are_reserved_words_are_valid_identifiers() {
    let cases: [(TargetLanguage, &[&str]); 6] = [
        (
            TargetLanguage::Python,
            &[
                "class Enum_(Struct",
                "    self_: str | None",
                "async def resolve_class(",
                ") -> Enum_ | None:",
            ],
        ),
        (
            TargetLanguage::TypeScript,
            &["export interface Error_ {", "error: Error_ | null;"],
        ),
        (
            TargetLanguage::Rust,
            &["pub self_: Option<String>", "pub r#type: Option<String>"],
        ),
        (TargetLanguage::Ruby, &["def class_(end_:)"]),
        (TargetLanguage::Php, &["public function class_("]),
        (TargetLanguage::Elixir, &["def class(args"]),
    ];
    for (language, expected) in cases {
        assert_contains(language, &graphql(language), expected);
    }
}

#[test]
fn graphql_descriptions_do_not_end_a_comment_or_a_literal() {
    assert!(!graphql(TargetLanguage::TypeScript).contains("/** Ends */ here"));
    for language in [TargetLanguage::Python, TargetLanguage::Elixir] {
        let code = graphql(language);
        assert_contains(language, &code, &[r#"\"\"\"Ends */ here\"\"\""#]);
    }
}

#[test]
fn protobuf_names_that_are_reserved_words_are_valid_identifiers() {
    let cases: [(TargetLanguage, &[&str]); 6] = [
        (TargetLanguage::Python, &["class Option(_message.Message):"]),
        (
            TargetLanguage::TypeScript,
            &["export interface Record_ {", "option: Option"],
        ),
        (
            TargetLanguage::Rust,
            &["pub struct Option_ {", "pub r#type: String", "Option_"],
        ),
        (TargetLanguage::Ruby, &["class Option", "end_"]),
        (TargetLanguage::Php, &["class List_ extends Message"]),
        (TargetLanguage::Elixir, &["end_:"]),
    ];
    for (language, expected) in cases {
        let code = generate(SchemaKind::Protobuf, "demo.proto", PROTO, |output| {
            CodegenTargetKind::Protobuf {
                language,
                output,
                target: "all".to_string(),
                include_paths: Vec::new(),
            }
        });
        assert_contains(language, &code, expected);
    }
}

#[test]
fn openrpc_names_are_escaped_in_literals_and_comments() {
    for language in LANGUAGES {
        let code = generate(SchemaKind::OpenRpc, "openrpc.json", OPENRPC, |output| {
            CodegenTargetKind::JsonRpcHandlers { language, output }
        });
        assert_contains(language, &code, &[r#"say\"hi""#]);
        if matches!(language, TargetLanguage::TypeScript | TargetLanguage::Php) {
            assert!(!code.contains("Echo */"), "{language:?} ends the header early:\n{code}");
        }
    }
}

#[test]
fn asyncapi_addresses_are_escaped_in_literals() {
    for language in [
        TargetLanguage::Python,
        TargetLanguage::Ruby,
        TargetLanguage::Php,
        TargetLanguage::Elixir,
    ] {
        let code = generate(SchemaKind::AsyncApi, "asyncapi.yaml", ASYNCAPI, |output| {
            CodegenTargetKind::AsyncHandlers { language, output }
        });
        assert_contains(language, &code, &[r#""/say\"hi""#]);
    }
}
