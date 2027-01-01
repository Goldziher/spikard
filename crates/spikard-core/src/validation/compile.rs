//! The one place in this crate that compiles a JSON Schema.
//!
//! A schema can come from outside the application, so every caller gets the same limits: patterns run
//! in linear time, references never leave the document, and the document has a maximum size.

use jsonschema::{Draft, PatternOptions, Validator};
use serde::Serialize;
use serde_json::Value;
use std::io;

/// Why a JSON Schema was refused.
#[derive(Debug, thiserror::Error)]
pub(super) enum SchemaCompileError {
    #[error("Schema compilation failed: the schema is larger than {limit} bytes")]
    TooLarge { limit: usize },
    #[error("Schema compilation failed: {0}")]
    Invalid(#[source] Box<jsonschema::ValidationError<'static>>),
}

impl From<SchemaCompileError> for crate::Error {
    fn from(error: SchemaCompileError) -> Self {
        match error {
            SchemaCompileError::TooLarge { limit } => Self::SchemaTooLarge { limit },
            SchemaCompileError::Invalid(error) => Self::InvalidSchema {
                reason: error.to_string(),
            },
        }
    }
}

pub(super) fn compile(schema: &Value, max_bytes: usize) -> Result<Validator, SchemaCompileError> {
    if json_len_within(schema, max_bytes).is_none() {
        return Err(SchemaCompileError::TooLarge { limit: max_bytes });
    }
    jsonschema::options()
        .with_draft(Draft::Draft202012)
        .should_validate_formats(true)
        // The default engine backtracks. A size limit here would turn off the fast paths of `jsonschema`;
        // without one, the `regex` crate still caps each compiled pattern at 10 MiB. ~keep
        .with_pattern_options(PatternOptions::regex())
        // Another crate in the build can enable the HTTP and file resolvers of `jsonschema`. ~keep
        .offline()
        .build(schema)
        .map_err(|error| SchemaCompileError::Invalid(Box::new(error)))
}

/// The length of `value` as compact JSON, or `None` if it is over `max_bytes`. Stops at the limit.
pub(super) fn json_len_within<T: Serialize + ?Sized>(value: &T, max_bytes: usize) -> Option<usize> {
    let mut budget = ByteBudget { remaining: max_bytes };
    serde_json::to_writer(&mut budget, value).ok()?;
    Some(max_bytes - budget.remaining)
}

/// Discards what is written to it and fails once that exceeds the budget.
struct ByteBudget {
    remaining: usize,
}

impl io::Write for ByteBudget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or_else(|| io::Error::from(io::ErrorKind::FileTooLarge))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_schema_may_take_exactly_the_limit() {
        let schema = json!({ "type": "string", "title": "caf\u{e9} \"quoted\"" });
        let size = schema.to_string().len();

        assert!(compile(&schema, size).is_ok());
        assert!(matches!(
            compile(&schema, size - 1),
            Err(SchemaCompileError::TooLarge { limit }) if limit == size - 1
        ));
    }
}
