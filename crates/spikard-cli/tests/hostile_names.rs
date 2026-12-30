//! Names and text of a specification that would break the generated code if they were copied as they
//! are. The escaping itself is tested in `spikard-codegen`; these tests show that every front end
//! uses it. `OpenAPI` and `AsyncAPI` are covered by the back end tests of that crate.

use spikard_cli::codegen::{
    CodegenEngine, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage, generate_project_from_openrpc,
};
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
        (TargetLanguage::Ruby, &["def class_(end_: nil)"]),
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
            &["export interface Record_ {", "option?: Option | null;"],
        ),
        (
            TargetLanguage::Rust,
            &[
                "pub struct Option_ {",
                "pub r#type: String",
                "pub option: Option<Option_>,",
            ],
        ),
        (TargetLanguage::Ruby, &["class Option", "end_"]),
        (
            TargetLanguage::Php,
            &[r"class List_ extends \Google\Protobuf\Internal\Message"],
        ),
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
        let dir = tempdir().expect("temp dir");
        let schema_path = dir.path().join("openrpc.json");
        std::fs::write(&schema_path, OPENRPC).expect("write schema");
        let project = generate_project_from_openrpc(&schema_path, language).expect("generation should succeed");
        let mut literals = 0;
        let mut title_lines = 0;
        for file in &project.files {
            literals += usize::from(file.code.contains(r#"say\"hi""#));
            if matches!(language, TargetLanguage::TypeScript | TargetLanguage::Php) {
                // `*/` ends a block comment, but it is only text in a line comment.
                for line in file.code.lines().filter(|line| line.contains("Echo */")) {
                    title_lines += 1;
                    assert!(
                        line.starts_with("// "),
                        "{language:?} ends the header early:\n{}",
                        file.code
                    );
                }
            }
        }
        if matches!(language, TargetLanguage::TypeScript | TargetLanguage::Php) {
            assert!(title_lines > 0, "{language:?} has no title line: {:#?}", project.files);
        }
        // The dispatcher and the handlers name the method.
        assert_eq!(literals, 2, "{language:?}: {:#?}", project.files);
    }
}
