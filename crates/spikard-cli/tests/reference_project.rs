//! The tests that are generated with a project fail with its stubs and pass with real handlers.
//!
//! This checks the generated client against the generated server of a Rust project. The tests of the
//! Python, Ruby and Node packages do the same with the projects in
//! `crates/spikard-codegen/tests/fixtures/matrix`. The handlers are in `crates/spikard-codegen/tests/reference`.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{CodegenEngine, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

/// The operations of `user_crud.yaml`. Each of them has one test.
const OPERATIONS: usize = 9;

#[test]
fn the_tests_of_a_rust_project_pass_once_its_handlers_are_written() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("api");
    CodegenEngine::execute(CodegenRequest {
        schema_path: package.join("../../testing_data/openapi_schemas/user_crud.yaml"),
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language: TargetLanguage::Rust,
            output: Some(output.clone()),
        },
        dto: None,
    })
    .expect("generation should succeed");
    let results = || {
        QualityValidator::new(TargetLanguage::Rust)
            .run_rust_scaffold(&output)
            .unwrap_or_else(|error| panic!("{error}"))
    };
    assert_eq!(results(), (0, OPERATIONS), "(passed, failed) with the stubs");

    fs::copy(
        package.join("../spikard-codegen/tests/reference/handlers.rs"),
        output.join("handlers.rs"),
    )
    .expect("replace the stubs");
    assert_eq!(results(), (OPERATIONS, 0), "(passed, failed) with real handlers");
}
