//! Runs the language toolchains of this repository over generated code.
//!
//! `spikard generate` writes its output without starting a process, so these checks live here and
//! run in CI. Each test names one front end and one language.

#[path = "support/quality.rs"]
mod quality;

use quality::{QualityError, QualityValidator};
use spikard_cli::codegen::{
    CodegenEngine, CodegenOutcome, CodegenRequest, CodegenTargetKind, DtoConfig, SchemaKind, TargetLanguage,
    generate_from_openapi,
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
    assert_code_passes(language, &code);
}

fn assert_code_passes(language: TargetLanguage, code: &str) {
    let report = QualityValidator::new(language)
        .validate_all(code)
        .expect("quality validation should run");
    assert!(
        report.is_valid(),
        "generated {language:?} code should validate cleanly: {report}"
    );
}

/// The single text and the project of files.
fn assert_openapi_passes(language: TargetLanguage) {
    let schema = repository_schema("todo-api.openapi.yaml");
    let code = generate_from_openapi(&schema, language, &DtoConfig::default()).expect("generation should succeed");
    assert_code_passes(language, &code.code);
    assert_project_passes(language);
}

fn write_project(language: TargetLanguage, schema_path: PathBuf, output: &Path) {
    let outcome = CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language,
            output: Some(output.to_path_buf()),
        },
        dto: None,
    })
    .expect("generation should succeed");
    assert!(matches!(outcome, CodegenOutcome::Files(_)), "expected file output");
}

fn assert_project_passes(language: TargetLanguage) {
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("api");
    write_project(language, repository_schema("todo-api.openapi.yaml"), &output);
    QualityValidator::new(language)
        .check_project(&output)
        .unwrap_or_else(|error| panic!("the {language:?} project should fit together: {error}"));
}

/// The user keeps the handlers of the first run, and the specification gets another operation.
fn assert_a_missing_handler_is_found(language: TargetLanguage, handlers: &str, handler: &str) {
    let notes = |methods: &[(&str, &str)]| {
        let operations: serde_json::Map<_, _> = methods
            .iter()
            .map(|(method, id)| {
                let operation = serde_json::json!({
                    "operationId": id,
                    "responses": { "204": { "description": "Done" } }
                });
                ((*method).to_string(), operation)
            })
            .collect();
        serde_json::json!({
            "openapi": "3.1.0",
            "info": { "title": "Notes", "version": "1.0.0" },
            "paths": { "/notes": operations }
        })
        .to_string()
    };
    let dir = tempdir().expect("temp dir");
    let schema = dir.path().join("openapi.json");
    let output = dir.path().join("api");
    let validator = QualityValidator::new(language);

    std::fs::write(&schema, notes(&[("get", "listNotes")])).expect("write schema");
    write_project(language, schema.clone(), &output);
    validator
        .check_project(&output)
        .unwrap_or_else(|error| panic!("{language:?}: {error}"));
    let mine = std::fs::read(output.join(handlers)).expect("the handlers of the user");

    std::fs::write(&schema, notes(&[("get", "listNotes"), ("post", "addNote")])).expect("edit schema");
    write_project(language, schema, &output);
    std::fs::write(output.join(handlers), mine).expect("keep the handlers of the user");
    let error = validator.check_project(&output).expect_err("a handler is missing");
    assert!(
        matches!(&error, QualityError::ValidationFailed(message) if message.contains(handler)),
        "{language:?} does not name `{handler}`: {error}"
    );
}

#[test]
fn python_finds_a_missing_handler() {
    assert_a_missing_handler_is_found(TargetLanguage::Python, "handlers.py", "add_note");
}

#[test]
fn typescript_finds_a_missing_handler() {
    assert_a_missing_handler_is_found(TargetLanguage::TypeScript, "handlers.ts", "addNote");
}

#[test]
fn rust_finds_a_missing_handler() {
    assert_a_missing_handler_is_found(TargetLanguage::Rust, "handlers.rs", "add_note");
}

#[test]
fn ruby_finds_a_missing_handler() {
    assert_a_missing_handler_is_found(TargetLanguage::Ruby, "handlers.rb", "add_note");
}

#[test]
fn php_finds_a_missing_handler() {
    assert_a_missing_handler_is_found(TargetLanguage::Php, "Handlers.php", "addNote");
}

#[test]
fn elixir_finds_a_missing_handler() {
    assert_a_missing_handler_is_found(TargetLanguage::Elixir, "handlers.ex", "add_note");
}

#[test]
fn openapi_rust_project_fits_together() {
    assert_project_passes(TargetLanguage::Rust);
}

#[test]
fn openapi_elixir_project_fits_together() {
    assert_project_passes(TargetLanguage::Elixir);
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

/// The files of an application with WebSocket channels, and of one with server-sent events.
fn assert_asyncapi_projects_pass(language: TargetLanguage) {
    for name in ["chat-service.asyncapi.yaml", "events-stream.asyncapi.yaml"] {
        let dir = tempdir().expect("temp dir");
        let output = dir.path().join("events");
        CodegenEngine::execute(CodegenRequest {
            schema_path: repository_schema(name),
            schema_kind: SchemaKind::AsyncApi,
            target: CodegenTargetKind::AsyncHandlers {
                language,
                output: output.clone(),
            },
            dto: None,
        })
        .expect("generation should succeed");
        QualityValidator::new(language)
            .check_project(&output)
            .unwrap_or_else(|error| panic!("the {language:?} project of {name} should fit together: {error}"));
    }
}

#[test]
fn asyncapi_rust_projects_fit_together() {
    assert_asyncapi_projects_pass(TargetLanguage::Rust);
}

#[test]
fn asyncapi_ruby_projects_fit_together() {
    assert_asyncapi_projects_pass(TargetLanguage::Ruby);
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
fn protobuf_constructs_pass_the_typescript_quality_gates() {
    let language = TargetLanguage::TypeScript;
    for schema in ["map", "nested_messages", "oneof", "streaming", "well_known_types"] {
        assert_generated_code_passes(
            language,
            SchemaKind::Protobuf,
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../testing_data/protobuf/schemas/{schema}.proto")),
            |output| CodegenTargetKind::Protobuf {
                language,
                output,
                target: "all".to_string(),
                include_paths: Vec::new(),
            },
        );
    }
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
