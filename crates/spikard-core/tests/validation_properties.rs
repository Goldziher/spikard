//! Property tests for the request validators.
//!
//! `SchemaValidator` and `ParameterValidator` see whatever a client sends, so they must answer any
//! input with a result, never a panic, and must accept exactly what the schema describes.

use proptest::prelude::*;
use serde_json::{Value, json};
use spikard_core::parameters::ParameterValidator;
use spikard_core::validation::{SchemaValidator, ValidationError};
use std::collections::HashMap;

/// Text with any characters, control characters and line breaks included.
const ANY_TEXT: &str = r"(?s).{0,24}";

const MIN_NAME: usize = 1;
const MAX_NAME: usize = 8;
const MAX_AGE: i32 = 150;

/// JSON of any shape, a few levels deep.
///
/// Floats are quarters, which survive `serde_json`'s default (not round-trip exact) float parser.
fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<i32>().prop_map(|n| Value::from(f64::from(n) / 4.0)),
        ANY_TEXT.prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..8).prop_map(Value::from),
            prop::collection::btree_map(ANY_TEXT, inner, 0..8)
                .prop_map(|entries| Value::Object(entries.into_iter().collect())),
        ]
    })
}

/// Bodies near the boundaries of [`person_schema`], plus arbitrary JSON.
fn person_like_json() -> impl Strategy<Value = Value> {
    let name = prop_oneof![4 => r"(?s).{0,12}".prop_map(Value::from), 1 => any_json()];
    let age = prop_oneof![4 => (-50_i64..250).prop_map(Value::from), 1 => any_json()];
    let extra = prop::collection::btree_map("[a-z]{1,6}", any_json(), 0..2);
    let person = (prop::option::of(name), prop::option::of(age), extra).prop_map(|(name, age, extra)| {
        let mut body: serde_json::Map<String, Value> = extra.into_iter().collect();
        body.extend(name.map(|name| ("name".to_string(), name)));
        body.extend(age.map(|age| ("age".to_string(), age)));
        Value::Object(body)
    });
    prop_oneof![9 => person, 1 => any_json()]
}

fn person_schema() -> Value {
    json!({
        "type": "object",
        "required": ["name"],
        "properties": {
            "name": {"type": "string", "minLength": MIN_NAME, "maxLength": MAX_NAME},
            "age": {"type": "integer", "minimum": 0, "maximum": MAX_AGE}
        },
        "additionalProperties": false
    })
}

/// What [`person_schema`] accepts, written without a JSON Schema library.
///
/// JSON Schema counts characters, not bytes, and treats `2.0` as an integer.
fn is_person(body: &Value) -> bool {
    let Some(fields) = body.as_object() else {
        return false;
    };
    let name_is_valid = fields
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| (MIN_NAME..=MAX_NAME).contains(&name.chars().count()));
    let age_is_valid = fields.get("age").is_none_or(|age| {
        age.as_f64()
            .is_some_and(|age| age.fract() == 0.0 && (0.0..=f64::from(MAX_AGE)).contains(&age))
    });
    name_is_valid && age_is_valid && fields.keys().all(|key| key == "name" || key == "age")
}

/// Validate `text` as the parameter `value`, read from `source`.
///
/// Every other source holds a decoy, so reading from the wrong place changes the result.
fn validate_parameter(mut schema: Value, source: &str, text: &str) -> Result<Value, ValidationError> {
    schema["source"] = json!(source);
    let validator = ParameterValidator::new(json!({
        "type": "object",
        "properties": {"value": schema},
        "required": ["value"]
    }))
    .expect("parameter schema compiles");

    let held_by = |name: &str| {
        let held = if name == source { text } else { "decoy" };
        HashMap::from([("value".to_string(), held.to_string())])
    };
    let raw_query = held_by("query")
        .into_iter()
        .map(|(key, value)| (key, vec![value]))
        .collect();
    validator.validate_and_extract(
        &json!({}),
        &raw_query,
        &held_by("path"),
        &held_by("header"),
        &held_by("cookie"),
    )
}

/// The parameter sources, each with the name it has in an error location.
fn any_source() -> impl Strategy<Value = (&'static str, &'static str)> {
    prop::sample::select(vec![
        ("query", "query"),
        ("path", "path"),
        ("header", "headers"),
        ("cookie", "cookie"),
    ])
}

proptest! {
    #[test]
    fn permissive_schema_returns_the_json_it_was_given(body in any_json()) {
        let validator = SchemaValidator::new(json!({})).expect("schema compiles");
        let bytes = serde_json::to_vec(&body).expect("body serializes");
        let parsed = validator.validate_json(&bytes);
        prop_assert_eq!(parsed.map_err(|error| error.errors.len()), Ok(body));
    }

    #[test]
    fn arbitrary_bytes_are_accepted_only_when_they_are_json(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let validator = SchemaValidator::new(json!({})).expect("schema compiles");
        let is_json = serde_json::from_slice::<Value>(&bytes).is_ok();
        prop_assert_eq!(validator.validate_json(&bytes).is_ok(), is_json);
    }

    #[test]
    fn schema_accepts_exactly_what_it_describes(body in person_like_json()) {
        let validator = SchemaValidator::new(person_schema()).expect("schema compiles");
        match validator.validate(&body) {
            Ok(()) => prop_assert!(is_person(&body), "accepted an invalid body"),
            Err(error) => {
                prop_assert!(!is_person(&body), "rejected a valid body: {:?}", error.errors);
                prop_assert!(!error.errors.is_empty());
                for detail in &error.errors {
                    prop_assert_eq!(detail.loc.first().map(String::as_str), Some("body"));
                }
            }
        }
    }

    #[test]
    fn integer_parameter_accepts_exactly_the_integers(
        (source, location) in any_source(),
        text in prop_oneof![any::<i64>().prop_map(|n| n.to_string()), ANY_TEXT],
    ) {
        match (validate_parameter(json!({"type": "integer"}), source, &text), text.parse::<i64>()) {
            (Ok(params), Ok(number)) => prop_assert_eq!(params, json!({"value": number})),
            (Err(error), Err(_)) => {
                prop_assert_eq!(error.errors.len(), 1);
                prop_assert_eq!(&error.errors[0].loc, &[location, "value"]);
                prop_assert_eq!(&error.errors[0].input, &json!(text));
            }
            (result, _) => prop_assert!(false, "wrong verdict for {:?}: {:?}", text, result),
        }
    }

    #[test]
    fn number_parameter_accepts_exactly_the_finite_numbers(
        (source, location) in any_source(),
        text in prop_oneof![
            any::<f64>().prop_map(|n| n.to_string()),
            prop::sample::select(vec!["nan", "-NaN", "inf", "-inf", "infinity", "1e999", "-1e999"])
                .prop_map(str::to_string),
            ANY_TEXT,
        ],
    ) {
        let number = text.parse::<f64>().ok().filter(|number| number.is_finite());
        match (validate_parameter(json!({"type": "number"}), source, &text), number) {
            (Ok(params), Some(number)) => prop_assert_eq!(params, json!({"value": number})),
            (Err(error), None) => {
                prop_assert_eq!(error.errors.len(), 1);
                prop_assert_eq!(&error.errors[0].error_type, "float_parsing");
                prop_assert_eq!(&error.errors[0].loc, &[location, "value"]);
                prop_assert_eq!(&error.errors[0].input, &json!(text));
            }
            (result, _) => prop_assert!(false, "wrong verdict for {:?}: {:?}", text, result),
        }
    }

    #[test]
    fn string_parameter_keeps_its_text((source, _) in any_source(), text in ANY_TEXT) {
        let params = validate_parameter(json!({"type": "string"}), source, &text);
        prop_assert_eq!(params.map_err(|error| error.errors.len()), Ok(json!({"value": text})));
    }

    #[test]
    fn formatted_parameter_is_kept_or_rejected(
        format in prop::sample::select(vec!["date", "time", "date-time", "duration", "uuid"]),
        text in prop_oneof![ANY_TEXT, r"[0-9:.+\-PTZé]{0,32}", r"[0-9a-f\-]{30,38}"],
    ) {
        if let Ok(params) = validate_parameter(json!({"type": "string", "format": format}), "query", &text) {
            prop_assert_eq!(params, json!({"value": text}));
        }
    }
}
