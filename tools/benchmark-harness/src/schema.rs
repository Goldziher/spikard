use serde_json::Value;
use spikard_core::SchemaValidator;

use crate::Error;

/// List how `value` violates `schema`; empty if it does not.
pub fn problems(document: &str, schema: &Value, value: &Value) -> Result<Vec<String>, Error> {
    let validator = SchemaValidator::new(schema.clone()).map_err(|message| Error::Schema {
        document: document.to_string(),
        message,
    })?;
    // `failures` never quotes the rejected value. Its path starts with `body`, which is not part of a document. ~keep
    Ok(validator
        .failures(value)
        .into_iter()
        .map(|mut failure| {
            if let Some(root) = failure.loc.first_mut() {
                root.clear();
            }
            format!("at '{}': {}", failure.loc.join("/"), failure.msg)
        })
        .collect())
}

/// Check `value` against the text of a schema this crate ships.
pub fn validate(document: &str, schema: &str, value: &Value) -> Result<(), Error> {
    let problems = problems(document, &serde_json::from_str(schema)?, value)?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::InvalidDocument {
            document: document.to_string(),
            problems,
        })
    }
}
