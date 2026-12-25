//! Runs the language toolchains of this repository over generated code.
//!
//! `spikard generate` writes its output without starting a process, so these checks live here and
//! run in CI. Each test names one front end and one language.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{
    CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage,
};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

const GRAPHQL_SCHEMA: &str = r"
type Query {
  user(id: ID!): User
}

type User {
  id: ID!
  name: String!
}
";

fn repository_schema(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testing_data/schemas")
        .join(name)
}

fn assert_generated_code_passes(
    language: TargetLanguage,
    schema_kind: SchemaKind,
    schema_path: PathBuf,
    target: impl FnOnce(PathBuf) -> CodegenTargetKind,
) {
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("generated.out");
    let outcome = CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind,
        target: target(output.clone()),
        dto: None,
    })
    .expect("generation should succeed");
    assert!(matches!(outcome, CodegenOutcome::Files(_)), "expected file output");

    let code = std::fs::read_to_string(&output).expect("generated file");
    let report = QualityValidator::new(language)
        .validate_all(&code)
        .expect("quality validation should run");
    assert!(
        report.is_valid(),
        "generated {language:?} code should validate cleanly: {report}"
    );
}

fn assert_openapi_passes(language: TargetLanguage) {
    assert_generated_code_passes(
        language,
        SchemaKind::OpenApi,
        repository_schema("todo-api.openapi.yaml"),
        |output| CodegenTargetKind::Server {
            language,
            output: Some(output),
        },
    );
}

fn assert_asyncapi_test_app_passes(language: TargetLanguage) {
    assert_generated_code_passes(
        language,
        SchemaKind::AsyncApi,
        repository_schema("chat-service.asyncapi.yaml"),
        |output| CodegenTargetKind::AsyncTestApp { language, output },
    );
}

#[test]
fn openapi_python_passes_quality_gates() {
    assert_openapi_passes(TargetLanguage::Python);
}

#[test]
fn openapi_typescript_passes_quality_gates() {
    assert_openapi_passes(TargetLanguage::TypeScript);
}

#[test]
fn openapi_ruby_passes_quality_gates() {
    assert_openapi_passes(TargetLanguage::Ruby);
}

#[test]
fn openapi_php_passes_quality_gates() {
    assert_openapi_passes(TargetLanguage::Php);
}

#[test]
fn asyncapi_handlers_python_pass_quality_gates() {
    let language = TargetLanguage::Python;
    assert_generated_code_passes(
        language,
        SchemaKind::AsyncApi,
        repository_schema("chat-service.asyncapi.yaml"),
        |output| CodegenTargetKind::AsyncHandlers { language, output },
    );
}

#[test]
fn asyncapi_test_app_rust_passes_quality_gates() {
    assert_asyncapi_test_app_passes(TargetLanguage::Rust);
}

#[test]
fn asyncapi_test_app_elixir_passes_quality_gates() {
    assert_asyncapi_test_app_passes(TargetLanguage::Elixir);
}

#[test]
fn openrpc_python_passes_quality_gates() {
    let language = TargetLanguage::Python;
    assert_generated_code_passes(
        language,
        SchemaKind::OpenRpc,
        repository_schema("user-api.openrpc.json"),
        |output| CodegenTargetKind::JsonRpcHandlers { language, output },
    );
}

#[test]
fn protobuf_typescript_passes_quality_gates() {
    let language = TargetLanguage::TypeScript;
    assert_generated_code_passes(
        language,
        SchemaKind::Protobuf,
        repository_schema("user-service.proto"),
        |output| CodegenTargetKind::Protobuf {
            language,
            output,
            target: "all".to_string(),
            include_paths: Vec::new(),
        },
    );
}

#[test]
fn graphql_python_passes_quality_gates() {
    let language = TargetLanguage::Python;
    let dir = tempdir().expect("temp dir");
    let schema_path = dir.path().join("schema.graphql");
    std::fs::write(&schema_path, GRAPHQL_SCHEMA).expect("write schema");
    assert_generated_code_passes(language, SchemaKind::GraphQL, schema_path, |output| {
        CodegenTargetKind::GraphQL {
            language,
            output,
            target: "all".to_string(),
        }
    });
}
