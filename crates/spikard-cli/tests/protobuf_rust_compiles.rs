//! Compiles the Rust code of a Protobuf schema whose names and fields once gave invalid Rust.

#[path = "support/quality.rs"]
mod quality;

use anyhow::Result;
use quality::QualityValidator;
use spikard_cli::codegen::{CodegenEngine, CodegenRequest, CodegenTargetKind, SchemaKind, TargetLanguage};
use tempfile::tempdir;

const PROTO: &str = r#"syntax = "proto3";

package demo;

message Status {
  int32 code = 1;
}

message Request {
  Tree tree = 1;
}

message Response {
  Status status = 1;
}

message Serialize {
  string name = 1;
}

message Tree {
  Tree left = 1;
  Tree right = 2;
  repeated Tree others = 3;
  Leaf leaf = 4;
}

message Leaf {
  Tree tree = 1;
}

service Runner {
  rpc Run (Request) returns (Response);
  rpc Watch (stream Request) returns (stream Status);
}
"#;

fn generate(target: &str) -> Result<String> {
    let dir = tempdir()?;
    let schema_path = dir.path().join("demo.proto");
    std::fs::write(&schema_path, PROTO)?;
    let output = dir.path().join("generated.rs");
    CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::Protobuf,
        target: CodegenTargetKind::Protobuf {
            language: TargetLanguage::Rust,
            output: output.clone(),
            target: target.to_string(),
            include_paths: Vec::new(),
        },
        dto: None,
    })?;
    Ok(std::fs::read_to_string(&output)?)
}

fn assert_valid(code: &str) -> Result<()> {
    let report = QualityValidator::new(TargetLanguage::Rust).validate_all(code)?;
    assert!(report.is_valid(), "the code should validate cleanly: {report}\n{code}");
    Ok(())
}

#[test]
fn the_complete_output_compiles() -> Result<()> {
    assert_valid(&generate("all")?)
}

#[test]
fn the_partial_outputs_compile_as_sibling_modules() -> Result<()> {
    let (messages, services) = (generate("messages")?, generate("services")?);
    assert_valid(&format!(
        "pub mod messages {{\n{messages}}}\npub mod services {{\n{services}}}\n"
    ))
}
