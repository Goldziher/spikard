//! Tests for the quality gates in `support/quality.rs`.

#[path = "support/quality.rs"]
mod quality;

use quality::{QualityError, QualityValidator, ValidationReport};
use spikard_cli::codegen::TargetLanguage;

#[test]
fn test_validation_report_is_valid() {
    let mut report = ValidationReport::new();
    assert!(!report.is_valid());

    report.syntax_passed = true;
    report.types_passed = true;
    report.lint_passed = true;
    assert!(report.is_valid());

    report.add_error("test error".to_string());
    assert!(!report.is_valid());
}

#[test]
fn test_validation_report_error_count() {
    let mut report = ValidationReport::new();
    assert_eq!(report.error_count(), 0);

    report.add_error("error 1".to_string());
    report.add_error("error 2".to_string());
    assert_eq!(report.error_count(), 2);
}

#[test]
fn test_quality_validator_creation() {
    let validator = QualityValidator::new(TargetLanguage::Python);
    assert_eq!(validator.language, TargetLanguage::Python);

    let validator = QualityValidator::new(TargetLanguage::TypeScript);
    assert_eq!(validator.language, TargetLanguage::TypeScript);

    let validator = QualityValidator::new(TargetLanguage::Elixir);
    assert_eq!(validator.language, TargetLanguage::Elixir);
}

#[test]
fn test_quality_error_display() {
    let err = QualityError::ToolNotFound("pyrefly".to_string());
    assert_eq!(err.to_string(), "Required validation tool not found: pyrefly");

    let err = QualityError::ValidationFailed("syntax error".to_string());
    assert!(err.to_string().contains("Validation failed"));

    let err = QualityError::IoError("file not found".to_string());
    assert!(err.to_string().contains("I/O error"));
}

#[test]
fn test_validation_report_display() {
    let mut report = ValidationReport::new();
    report.syntax_passed = true;
    report.types_passed = false;
    report.add_error("type mismatch".to_string());

    let display = report.to_string();
    assert!(display.contains("Syntax: PASS"));
    assert!(display.contains("Types:  FAIL"));
    assert!(display.contains("type mismatch"));
}

#[test]
fn test_rust_quality_validator_accepts_valid_code() {
    let validator = QualityValidator::new(TargetLanguage::Rust);
    validator
        .validate_syntax("pub fn add(a: i32, b: i32) -> i32 { a + b }")
        .expect("rust syntax validation should pass");
    validator
        .validate_types("pub fn add(a: i32, b: i32) -> i32 { a + b }")
        .expect("rust type validation should pass");
}

#[test]
fn test_rust_quality_validator_rejects_a_warning() {
    let error = QualityValidator::new(TargetLanguage::Rust)
        .validate_lint("fn unused() {}")
        .expect_err("dead code is a warning");
    assert!(
        matches!(&error, QualityError::ValidationFailed(message) if message.contains("function `unused` is never used")),
        "{error}"
    );
}

#[test]
fn test_rust_quality_validator_reports_a_failed_assertion() {
    let error = QualityValidator::new(TargetLanguage::Rust)
        .run_rust_tests("#[test]\nfn adds() {\n    assert_eq!(1 + 1, 3, \"sum of {}\", 2);\n}\n")
        .expect_err("the assertion fails");
    assert!(
        matches!(&error, QualityError::ValidationFailed(message) if message.contains("sum of 2")),
        "{error}"
    );
}
