//! A schema can come from outside the application: compiling and using one must stay bounded.

use serde_json::{Value, json};
use spikard_core::schema_registry::SchemaRegistry;
use spikard_core::{Error, ParameterValidator, SchemaValidator};
use std::collections::HashMap;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Far above what a linear engine needs in a debug build, far below what a backtracking one does.
const TIME_LIMIT: Duration = Duration::from_secs(20);

const CATASTROPHIC_PATTERN: &str = "^(a+)+$";

/// Runs `work` on its own thread, so a hang fails the test instead of blocking it.
fn within_time_limit<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || sender.send(work()));
    receiver
        .recv_timeout(TIME_LIMIT)
        .expect("the work panicked or exceeded the time limit")
}

/// Almost matches [`CATASTROPHIC_PATTERN`]; only the last character does not.
fn adversarial_text() -> String {
    "a".repeat(100_000) + "!"
}

fn refusal(schema: Value) -> String {
    SchemaValidator::new(schema)
        .expect_err("the schema must be refused")
        .to_string()
}

#[test]
fn a_catastrophic_pattern_rejects_an_adversarial_body_in_bounded_time() {
    let errors = within_time_limit(|| {
        let validator = SchemaValidator::new(json!({
            "type": "object",
            "properties": { "code": { "type": "string", "pattern": CATASTROPHIC_PATTERN } }
        }))
        .expect("the pattern needs no backtracking");
        assert!(validator.is_valid(&json!({ "code": "aaaa" })));

        let body = json!({ "code": adversarial_text() });
        assert!(!validator.is_valid(&body));
        validator
            .validate(&body)
            .expect_err("the text does not match the pattern")
            .errors
    });

    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].error_type, "string_pattern_mismatch");
    assert_eq!(errors[0].loc, ["body", "code"]);
}

#[test]
fn a_catastrophic_property_name_pattern_takes_bounded_time() {
    let valid = within_time_limit(|| {
        let validator = SchemaValidator::new(json!({
            "type": "object",
            "patternProperties": { CATASTROPHIC_PATTERN: { "type": "integer" } },
            "additionalProperties": false
        }))
        .expect("the pattern needs no backtracking");
        validator.is_valid(&json!({ adversarial_text(): 1 }))
    });

    assert!(!valid);
}

#[test]
fn a_catastrophic_parameter_pattern_takes_bounded_time() {
    let errors = within_time_limit(|| {
        let validator = ParameterValidator::new(json!({
            "type": "object",
            "properties": { "code": { "type": "string", "pattern": CATASTROPHIC_PATTERN, "source": "path" } },
            "required": ["code"]
        }))
        .expect("the pattern needs no backtracking");
        let path = HashMap::from([("code".to_string(), adversarial_text())]);
        validator
            .validate_and_extract(&json!({}), &HashMap::new(), &path, &HashMap::new(), &HashMap::new())
            .expect_err("the text does not match the pattern")
            .errors
    });

    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].loc, ["path", "code"]);
}

#[test]
fn a_pattern_that_only_a_backtracking_engine_can_run_is_refused() {
    for pattern in [r"^(a+)+\1$", "^(?!b)(a+)+$", "^(?:(?=a)a+)+$"] {
        let message = refusal(json!({ "type": "string", "pattern": pattern }));
        assert!(message.contains("regex"), "{pattern}: {message}");
        refusal(json!({ "type": "object", "patternProperties": { pattern: {} } }));
    }
}

#[test]
fn a_reference_outside_the_document_is_never_fetched() {
    for reference in [
        "http://127.0.0.1:9/schema.json",
        "https://example.com/schema.json",
        "file:///etc/hostname",
    ] {
        let message = refusal(json!({ "$ref": reference }));
        assert!(message.contains("Retrieval is disabled"), "{reference}: {message}");
    }
}

#[test]
fn a_reference_inside_the_document_still_resolves() {
    let validator = SchemaValidator::new(json!({
        "$ref": "#/$defs/name",
        "$defs": { "name": { "type": "string" } }
    }))
    .expect("the reference is local");

    assert!(validator.is_valid(&json!("Ada")));
    assert!(!validator.is_valid(&json!(1)));
}

#[test]
fn an_oversized_schema_is_refused_by_every_way_to_compile_one() {
    let title = "x".repeat(SchemaValidator::MAX_SCHEMA_BYTES);
    let expected = "Schema compilation failed: the schema is larger than 1048576 bytes";

    assert_eq!(refusal(json!({ "title": &title })), expected);
    let error = SchemaValidator::new(json!({ "title": &title })).expect_err("the schema must be refused");
    assert!(matches!(error, Error::SchemaTooLarge { limit: 1_048_576 }), "{error}");

    let registry = SchemaRegistry::new();
    let message = registry
        .get_or_compile(&json!({ "title": &title }))
        .expect_err("the schema must be refused");
    assert_eq!(message.to_string(), expected);
    assert_eq!(registry.schema_count(), 0);

    // The minimum keeps this schema off the shortcut for purely structural parameter schemas. ~keep
    let message = ParameterValidator::new(json!({
        "title": &title,
        "type": "object",
        "properties": { "limit": { "type": "integer", "minimum": 1, "source": "query" } }
    }))
    .expect_err("the schema must be refused");
    assert_eq!(message.to_string(), expected);
}

#[test]
fn a_validator_reports_a_verdict_and_sentences_that_agree() {
    let validator = SchemaValidator::new(json!({
        "type": "object",
        "required": ["file", "title"],
        "properties": { "file": { "type": "string", "format": "binary" }, "title": { "type": "string" } }
    }))
    .expect("the schema is valid");
    let file = json!({ "filename": "a.txt", "size": 5, "content": "hello", "content_type": "text/plain" });

    let upload = json!({ "file": &file, "title": "a" });
    assert!(validator.is_valid(&upload));
    assert!(validator.violations(&upload).is_empty());

    let untitled = json!({ "file": &file });
    assert!(!validator.is_valid(&untitled));
    assert_eq!(validator.violations(&untitled), ["\"title\" is a required property"]);
}

#[test]
fn the_asyncapi_message_fixtures_get_their_expected_verdict() {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/asyncapi.json")).expect("the fixtures are JSON");
    let mut verdicts = Vec::new();

    for fixture in &fixtures {
        let asyncapi = &fixture["asyncapi"];
        let validation = &asyncapi["validation"];
        let (Some(channel), Some(message)) = (validation["channel"].as_str(), validation["message"].as_str()) else {
            continue;
        };
        let schema = asyncapi["spec"]["channels"][channel]["messages"][message]["payload"].clone();
        let payload = validation["payload"].clone();
        let valid = within_time_limit(move || {
            SchemaValidator::new(schema)
                .expect("the message schema is valid")
                .is_valid(&payload)
        });

        assert_eq!(asyncapi["expected"]["valid"], valid, "{}", fixture["id"]);
        verdicts.push(valid);
    }

    assert_eq!(verdicts, [true, false, false]);
}
