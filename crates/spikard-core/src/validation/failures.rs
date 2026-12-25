//! Describes a failure from what the validator says went wrong, without the rejected value.

use super::error_mapper::{ErrorCondition, ErrorMapper};
use super::instance_location;
use crate::problem::ProblemFieldError;
use jsonschema::JsonType;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use serde_json::{Value, json};

/// Most failures that one check describes.
const MAX_FAILURES: usize = 100;

/// Bytes of locations and messages after which a check describes no further failure. A location repeats the names of
/// the properties around the value.
const MAX_TEXT_BYTES: usize = 64 * 1024;

/// The first failures, up to [`MAX_FAILURES`] and [`MAX_TEXT_BYTES`]. `text_bytes` measures one of them.
pub(super) fn first_failures<T>(failures: impl Iterator<Item = T>, text_bytes: impl Fn(&T) -> usize) -> Vec<T> {
    let mut room = MAX_TEXT_BYTES;
    let mut described = Vec::new();
    for failure in failures.take(MAX_FAILURES) {
        let size = text_bytes(&failure);
        described.push(failure);
        if size >= room {
            break;
        }
        room -= size;
    }
    described
}

/// The size of a failure for [`first_failures`].
pub(super) fn text_bytes(loc: &[String], msg: &str) -> usize {
    loc.iter().map(String::len).sum::<usize>() + msg.len()
}

/// Describe the first of `failures`.
pub(super) fn describe_first<'a>(
    failures: impl Iterator<Item = jsonschema::ValidationError<'a>>,
) -> Vec<ProblemFieldError> {
    first_failures(failures.flat_map(|failure| describe(&failure)), entry_bytes)
}

fn entry_bytes(entry: &ProblemFieldError) -> usize {
    text_bytes(&entry.loc, &entry.msg)
}

/// Describe one failure of the validator: one entry, or one for each property that is not allowed.
fn describe(failure: &jsonschema::ValidationError<'_>) -> Vec<ProblemFieldError> {
    let mut loc = instance_location(failure);
    match failure.kind() {
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            let entries = unexpected.iter().map(|field| {
                let mut loc = loc.clone();
                loc.push(field.clone());
                let condition = ErrorCondition::AdditionalProperties { field: field.clone() };
                field_error(loc, &condition, &Value::Null, "")
            });
            first_failures(entries, entry_bytes)
        }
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

/// The text of the validator with a placeholder for the rejected value.
fn masked_text(failure: &jsonschema::ValidationError<'_>) -> String {
    match failure.kind() {
        // The mask of the outer error does not reach the inner one, whose value is a property name. ~keep
        ValidationErrorKind::PropertyNames { error } => error.masked().to_string(),
        _ => failure.masked().to_string(),
    }
}
