use serde_json::Value;

use crate::Error;

/// List how `value` violates `schema`; empty if it does not.
pub fn problems(document: &str, schema: &Value, value: &Value) -> Result<Vec<String>, Error> {
    let validator = jsonschema::validator_for(schema).map_err(|error| Error::Schema {
        document: document.to_string(),
        message: error.to_string(),
    })?;
    Ok(validator
        .iter_errors(value)
        .map(|error| format!("at '{}': {}", error.instance_path(), error.masked()))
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
