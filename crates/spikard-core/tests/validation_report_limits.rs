//! The report of a validation failure is at most 64 KiB, however large the rejected value is.

use serde_json::{Map, Value, json};
use spikard_core::SchemaValidator;

const MAX_FAILURES: usize = 100;
const MAX_REPORT_BYTES: usize = 64 * 1_024;

fn validator(schema: Value) -> SchemaValidator {
    SchemaValidator::new(schema).expect("valid schema")
}

/// The size of each kind of report about `data`, all of which must have an entry.
fn report_sizes(schema: Value, data: &Value) -> [usize; 3] {
    let validator = validator(schema);
    let errors = validator.validate(data).expect_err("the data is wrong").errors;
    let failures = validator.failures(data);
    let violations = validator.violations(data);
    assert!(!errors.is_empty() && !failures.is_empty() && !violations.is_empty());
    [json!(errors), json!(failures), json!(violations)].map(|report| report.to_string().len())
}

fn numbers(count: usize) -> Value {
    (0..count).collect()
}

#[test]
fn a_value_with_many_failures_gets_the_first_hundred() {
    let validator = validator(json!({"type": "array", "items": {"type": "string"}}));
    let data = numbers(1_000);

    let errors = validator.validate(&data).expect_err("every item is a number").errors;
    assert_eq!(errors.len(), MAX_FAILURES);
    assert_eq!(errors[0].loc, ["body", "0"]);
    assert_eq!(errors[MAX_FAILURES - 1].loc, ["body", "99"]);

    assert_eq!(validator.failures(&data).len(), MAX_FAILURES);
    assert_eq!(validator.violations(&data).len(), MAX_FAILURES);
}

#[test]
fn the_fixture_with_many_failures_gets_the_first_hundred() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/validation_errors.json");
    let text = std::fs::read_to_string(path).expect("the fixtures");
    let fixtures: Vec<Value> = serde_json::from_str(&text).expect("a list of fixtures");
    let fixture = fixtures
        .iter()
        .find(|fixture| fixture["id"] == "more_than_one_hundred_validation_errors")
        .map(|fixture| &fixture["http"])
        .expect("the fixture");

    let errors = validator(fixture["handler"]["body_schema"].clone())
        .validate(&fixture["request"]["body"])
        .expect_err("every tag is a number")
        .errors;
    assert_eq!(json!(errors), fixture["expected_response"]["body"]["errors"]);
    assert_eq!(errors.len(), MAX_FAILURES);
}

#[test]
fn a_value_with_few_failures_gets_all_of_them() {
    let validator = validator(json!({"type": "array", "items": {"type": "string"}}));
    let data = numbers(MAX_FAILURES);

    let errors = validator.validate(&data).expect_err("every item is a number").errors;
    assert_eq!(errors.len(), MAX_FAILURES);
    let last = errors.last().map(|error| &error.input);
    assert_eq!(last, Some(&json!(99)));
}

#[test]
fn many_unexpected_properties_of_one_object_count_one_by_one() {
    let validator = validator(json!({"type": "object", "additionalProperties": false}));
    let data: Map<String, Value> = (0..1_000).map(|index| (format!("p{index}"), json!(1))).collect();

    assert_eq!(validator.failures(&Value::Object(data)).len(), MAX_FAILURES);
}

#[test]
fn the_rejected_values_of_one_report_are_bounded_together() {
    let required: Vec<String> = (0..50).map(|index| format!("missing{index}")).collect();
    let validator = validator(json!({"type": "object", "required": required}));
    let data = json!({"text": "x".repeat(20_000)});

    let errors = validator.validate(&data).expect_err("properties are missing").errors;
    assert_eq!(errors.len(), 50);
    let copies = errors.iter().filter(|error| error.input == data).count();
    assert_eq!(copies, MAX_REPORT_BYTES / data.to_string().len());
    assert!(errors.iter().all(|error| error.input == data || error.input.is_null()));
}

#[test]
fn a_rejected_value_over_the_limit_is_null() {
    let validator = validator(json!({
        "type": "object",
        "properties": {"text": {"type": "string", "maxLength": 3}, "size": {"type": "string"}}
    }));
    let data = json!({"text": "x".repeat(MAX_REPORT_BYTES), "size": 7});

    let errors = validator.validate(&data).expect_err("two properties are wrong").errors;
    let input_of = |name: &str| {
        errors
            .iter()
            .find(|error| error.loc == ["body", name])
            .map(|error| &error.input)
    };
    assert_eq!(input_of("text"), Some(&Value::Null));
    assert_eq!(input_of("size"), Some(&json!(7)));
}

/// The location is empty while the schema path names `additionalProperties`, which is a property name here.
#[test]
fn a_property_with_the_name_of_a_keyword_does_not_break_the_report() {
    let validator = validator(json!({
        "dependentSchemas": {"additionalProperties": {"minProperties": 5}}
    }));
    let data = json!({"additionalProperties": "(no quote"});

    let errors = validator.validate(&data).expect_err("properties are missing").errors;
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].loc, ["body"]);
}

#[test]
fn a_message_does_not_quote_a_large_value() {
    let large = json!(["x".repeat(1_000_000), 1, 1]);
    let rules = json!({
        "uniqueItems": true,
        "minItems": 4,
        "not": {"type": "array"},
        "contains": {"type": "null"},
        "anyOf": [{"type": "string"}, {"type": "number"}],
        "oneOf": [{"type": "string"}, {"type": "number"}]
    });
    for size in report_sizes(rules, &large) {
        assert!(size <= MAX_REPORT_BYTES, "{size} bytes");
    }

    let validator = validator(json!({"uniqueItems": true}));
    let errors = validator.validate(&large).expect_err("two items are equal").errors;
    assert_eq!(errors[0].msg, "value has non-unique elements");
    let errors = validator
        .validate(&json!([1, 1]))
        .expect_err("two items are equal")
        .errors;
    assert_eq!(errors[0].msg, "[1,1] has non-unique elements");
}

#[test]
fn a_large_value_keeps_the_error_of_its_format() {
    let validator = validator(json!({"type": "string", "format": "email"}));
    let errors = validator
        .validate(&json!("x".repeat(100_000)))
        .expect_err("the text is no address")
        .errors;
    assert_eq!(errors[0].error_type, "string_pattern_mismatch");
}

#[test]
fn a_long_property_name_is_cut_in_every_entry() {
    let schema = json!({"additionalProperties": {"type": "array", "items": {"type": "string"}}});
    let data = json!({"n".repeat(100_000): numbers(100)});
    for size in report_sizes(schema.clone(), &data) {
        assert!(size <= MAX_REPORT_BYTES, "{size} bytes");
    }

    let errors = validator(schema)
        .validate(&data)
        .expect_err("the items are numbers")
        .errors;
    assert_eq!(errors.len(), MAX_FAILURES);
    let name = format!("{}...", "n".repeat(256));
    assert_eq!(errors[0].loc, ["body", name.as_str(), "0"]);
}

#[test]
fn long_unexpected_names_are_cut() {
    let names: Map<String, Value> = (0..1_000)
        .map(|index| (format!("{index}{}", "\u{0}".repeat(1_000)), json!(1)))
        .collect();
    let data = Value::Object(names);
    for schema in [
        json!({"additionalProperties": false}),
        json!({"unevaluatedProperties": false}),
        json!({"propertyNames": {"maxLength": 3}}),
    ] {
        for size in report_sizes(schema.clone(), &data) {
            assert!(size <= MAX_REPORT_BYTES, "{size} bytes for {schema}");
        }
    }
}

#[test]
fn a_deep_path_is_cut() {
    let mut data = json!(1);
    for _ in 0..100 {
        data = json!({"\u{0}".repeat(200): data});
    }
    let schema = json!({"type": "object", "additionalProperties": {"$ref": "#"}});
    for size in report_sizes(schema, &data) {
        assert!(size <= MAX_REPORT_BYTES, "{size} bytes");
    }
}

#[test]
fn data_that_is_too_large_to_describe_gets_one_entry() {
    let validator = validator(json!({"additionalProperties": {"items": {"type": "string"}}}));
    let data = json!({"n".repeat(1_000_000): numbers(1_000)});

    let errors = validator.validate(&data).expect_err("the items are numbers").errors;
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].error_type, "validation_error");
    assert_eq!(errors[0].loc, ["body"]);
    assert_eq!(errors[0].input, Value::Null);
    assert_eq!(validator.failures(&data).len(), 1);
    assert_eq!(validator.violations(&data).len(), 1);
}

mod parameters {
    use super::{MAX_FAILURES, MAX_REPORT_BYTES};
    use serde_json::{Value, json};
    use spikard_core::{ParameterValidator, ValidationErrorDetail};
    use std::collections::HashMap;

    fn errors_of(items: &Value, values: Vec<String>) -> Vec<ValidationErrorDetail> {
        let validator = ParameterValidator::new(json!({
            "type": "object",
            "properties": {"ids": {"type": "array", "items": items, "source": "query"}}
        }))
        .expect("valid schema");
        validator
            .validate_and_extract(
                &json!({}),
                &HashMap::from([("ids".to_string(), values)]),
                &HashMap::new(),
                &HashMap::new(),
                &HashMap::new(),
            )
            .expect_err("the values are wrong")
            .errors
    }

    #[test]
    fn a_repeated_parameter_gets_the_first_hundred_failures() {
        let errors = errors_of(&json!({"type": "integer"}), vec!["x".to_string(); 5_000]);
        assert_eq!(errors.len(), MAX_FAILURES);
        assert!(errors.iter().all(|error| error.input == "x"));
    }

    #[test]
    fn long_values_that_cannot_be_read_are_bounded_together() {
        for items in [
            json!({"type": "integer"}),
            json!({"type": "string", "format": "date"}),
            json!({"type": "string", "format": "date-time"}),
        ] {
            let errors = errors_of(&items, vec!["x".repeat(5_000); 100]);
            assert!(errors.len() > 1);
            assert!(json!(errors).to_string().len() <= MAX_REPORT_BYTES);
        }
    }

    #[test]
    fn the_first_value_is_not_copied_into_every_failure() {
        let mut values = vec!["y".repeat(20_000)];
        values.extend(vec!["xx".to_string(); 100]);
        let errors = errors_of(&json!({"type": "string", "pattern": "^y"}), values);

        assert_eq!(errors.len(), MAX_FAILURES);
        assert_eq!(errors[0].loc[..2], ["query", "ids"]);
        assert!(json!(errors).to_string().len() <= MAX_REPORT_BYTES);
        let copies = errors.iter().filter(|error| !error.input.is_null()).count();
        assert!((1..=3).contains(&copies), "{copies} copies");
    }
}
