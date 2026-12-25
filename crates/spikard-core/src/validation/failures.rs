//! Describes a failure from what the validator says went wrong, without the rejected value.

use super::error_mapper::{ErrorCondition, ErrorMapper};
use super::instance_location;
use super::report::{MAX_NAME_BYTES, TextStart, shortened};
use crate::problem::ProblemFieldError;
use jsonschema::JsonType;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use serde_json::{Value, json};

/// Describe one failure of the validator: one entry, or one for each of the first `limit` properties that are not
/// allowed.
pub(super) fn describe(failure: &jsonschema::ValidationError<'_>, limit: usize) -> Vec<ProblemFieldError> {
    let mut loc = instance_location(failure);
    match failure.kind() {
        ValidationErrorKind::AdditionalProperties { unexpected } => unexpected
            .iter()
            .take(limit)
            .map(|field| {
                let field = shortened(field, MAX_NAME_BYTES).into_owned();
                let mut loc = loc.clone();
                loc.push(field.clone());
                let condition = ErrorCondition::AdditionalProperties { field };
                field_error(loc, &condition, &Value::Null, "")
            })
            .collect(),
        ValidationErrorKind::Required { property } => {
            loc.extend(property.as_str().map(ToString::to_string));
            vec![field_error(loc, &ErrorCondition::Missing, &Value::Null, "")]
        }
        kind => {
            let (condition, rule) = broken_rule(kind);
            vec![field_error(loc, &condition, &rule, &masked_text(failure))]
        }
    }
}

/// `rule` holds the keyword that failed, from which the mapper reads the limit.
fn field_error(loc: Vec<String>, condition: &ErrorCondition, rule: &Value, text: &str) -> ProblemFieldError {
    let (error_type, msg, ctx) = ErrorMapper::map_error(condition, rule, "", text);
    ProblemFieldError {
        error_type,
        loc,
        msg,
        input: None,
        ctx,
    }
}

/// The condition of a failure and the keyword of the schema that failed.
///
/// `ErrorCondition::from_schema_error` is not used: it searches the schema path and the message, which contain
/// property names and the rejected value, for the names of keywords. ~keep
fn broken_rule(kind: &ValidationErrorKind) -> (ErrorCondition, Value) {
    match kind {
        ValidationErrorKind::MinLength { limit } => (
            ErrorCondition::StringTooShort { min_length: None },
            json!({ "minLength": limit }),
        ),
        ValidationErrorKind::MaxLength { limit } => (
            ErrorCondition::StringTooLong { max_length: None },
            json!({ "maxLength": limit }),
        ),
        ValidationErrorKind::ExclusiveMinimum { limit } => (
            ErrorCondition::GreaterThan { value: None },
            json!({ "exclusiveMinimum": limit }),
        ),
        ValidationErrorKind::Minimum { limit } => (
            ErrorCondition::GreaterThanEqual { value: None },
            json!({ "minimum": limit }),
        ),
        ValidationErrorKind::ExclusiveMaximum { limit } => (
            ErrorCondition::LessThan { value: None },
            json!({ "exclusiveMaximum": limit }),
        ),
        ValidationErrorKind::Maximum { limit } => (
            ErrorCondition::LessThanEqual { value: None },
            json!({ "maximum": limit }),
        ),
        ValidationErrorKind::Enum { options } => (ErrorCondition::Enum { values: None }, json!({ "enum": **options })),
        ValidationErrorKind::Pattern { pattern } => (
            ErrorCondition::StringPatternMismatch { pattern: None },
            json!({ "pattern": pattern }),
        ),
        ValidationErrorKind::MinItems { limit } => (
            ErrorCondition::TooFewItems { min_items: None },
            json!({ "minItems": limit }),
        ),
        ValidationErrorKind::MaxItems { limit } => (ErrorCondition::TooManyItems, json!({ "maxItems": limit })),
        ValidationErrorKind::Format { format } => {
            let condition = match format.as_str() {
                "email" | "idn-email" => ErrorCondition::EmailFormat,
                "uuid" => ErrorCondition::UuidFormat,
                "date-time" => ErrorCondition::DatetimeFormat,
                "date" => ErrorCondition::DateFormat,
                _ => ErrorCondition::FormatError,
            };
            (condition, Value::Null)
        }
        ValidationErrorKind::Type { kind } => {
            let expected_type = match kind {
                TypeKind::Single(expected) => expected.to_string(),
                TypeKind::Multiple(expected) => {
                    let names: Vec<&str> = expected.iter().map(JsonType::as_str).collect();
                    names.join(" or ")
                }
            };
            (ErrorCondition::TypeMismatch { expected_type }, Value::Null)
        }
        _ => (ErrorCondition::ValidationError, Value::Null),
    }
}

/// The text of the validator. It has a placeholder for the rejected value if that would make it too long.
pub(super) fn text(failure: &jsonschema::ValidationError<'_>) -> String {
    let text = TextStart::of(failure);
    if text.is_cut {
        masked_text(failure)
    } else {
        text.into_text()
    }
}

/// The text of the validator with a placeholder for the rejected value.
fn masked_text(failure: &jsonschema::ValidationError<'_>) -> String {
    match failure.kind() {
        // The mask of the outer error does not reach the inner one, whose value is a property name. ~keep
        ValidationErrorKind::PropertyNames { error } => TextStart::of(&error.masked()),
        _ => TextStart::of(&failure.masked()),
    }
    .into_text()
}
