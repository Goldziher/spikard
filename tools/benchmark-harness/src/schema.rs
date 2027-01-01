use serde_json::Value;
use spikard_core::SchemaValidator;

use crate::Error;

/// List how `value` violates `schema`; empty if it does not.
pub fn problems(document: &str, schema: &Value, value: &Value) -> Result<Vec<String>, Error> {
    let validator = SchemaValidator::new(schema.clone()).map_err(|message| Error::Schema {
        document: document.to_string(),
        message: message.to_string(),
    })?;
    // `failures_as_written` never quotes the rejected value. Its path starts with `body`, which is not part of a document. ~keep
    Ok(validator
        .failures_as_written(value)
        .into_iter()
        .map(|failure| {
            let pointer: String = failure
                .loc
                .iter()
                .skip(1)
                .map(|part| String::from("/") + &part.replace('~', "~0").replace('/', "~1"))
                .collect();
            format!("at '{pointer}': {}", failure.msg)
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_file_object_is_not_a_binary_string() {
        let schema = json!({ "type": "string", "format": "binary" });
        let file = json!({ "filename": "a", "size": 1, "content": "x", "content_type": "text/plain" });

        let problems = super::problems("response", &schema, &file).expect("the schema compiles");

        assert_eq!(problems.len(), 1, "{problems:?}");
    }

    #[test]
    fn a_property_name_is_escaped_in_the_path() {
        let schema = json!({ "type": "object", "properties": { "a/b~c": { "type": "string" } } });

        let problems = super::problems("response", &schema, &json!({ "a/b~c": 1 })).expect("the schema compiles");

        assert!(problems[0].starts_with("at '/a~1b~0c': "), "{problems:?}");
    }
}
