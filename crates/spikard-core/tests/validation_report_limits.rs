//! The report of a validation failure stays small, however large the rejected value is.

use serde_json::{Map, Value, json};
use spikard_core::SchemaValidator;

const MAX_FAILURES: usize = 100;
const MAX_INPUT_BYTES: usize = 64 * 1_024;

fn validator(schema: Value) -> SchemaValidator {
    SchemaValidator::new(schema).expect("valid schema")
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
    assert_eq!(copies, MAX_INPUT_BYTES / data.to_string().len());
    assert!(errors.iter().all(|error| error.input == data || error.input.is_null()));
}

#[test]
fn a_rejected_value_over_the_limit_is_null() {
    let validator = validator(json!({
        "type": "object",
        "properties": {"text": {"type": "string", "maxLength": 3}, "size": {"type": "string"}}
    }));
    let data = json!({"text": "x".repeat(MAX_INPUT_BYTES), "size": 7});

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
