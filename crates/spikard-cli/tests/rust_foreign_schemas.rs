//! Generated Rust takes the schema of a type from another crate from `schemars`.

#[path = "support/quality.rs"]
mod quality;

use std::fs;

use anyhow::Result;
use quality::QualityValidator;
use spikard_cli::codegen::{DtoConfig, TargetLanguage, generate_from_openapi};
use tempfile::tempdir;

#[test]
fn rust_openapi_bodies_of_other_crates_take_their_schema_from_schemars() -> Result<()> {
    let dir = tempdir()?;
    let schema_path = dir.path().join("ids.yaml");
    fs::write(
        &schema_path,
        r##"
openapi: 3.1.0
info: { title: Ids, version: 1.0.0 }
paths:
  /ids:
    post:
      operationId: replaceIds
      requestBody:
        required: true
        content:
          application/json:
            schema: { $ref: "#/components/schemas/Ids" }
      responses:
        "200":
          description: ok
          content:
            application/json:
              schema: { $ref: "#/components/schemas/Count" }
components:
  schemas:
    Ids: { type: array, items: { type: string, format: uuid } }
    Count:
      type: object
      required: [count]
      properties: { count: { type: integer } }
"##,
    )?;

    let code = generate_from_openapi(&schema_path, TargetLanguage::Rust, &DtoConfig::default())?.code;

    assert!(
        code.contains(".request_schema_json(schemars::schema_for!(Ids).to_value())"),
        "an alias of a type of another crate cannot implement `spikard::Schema`"
    );
    assert!(code.contains(".response_body::<Count>()"));
    assert!(code.contains("spikard::impl_schema!(Count);"));
    assert!(!code.contains("impl_schema!(Ids)"));
    let report = QualityValidator::new(TargetLanguage::Rust).validate_all(&code);
    assert!(report.is_valid(), "{report}");

    Ok(())
}
