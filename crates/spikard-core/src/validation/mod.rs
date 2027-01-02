//! Request/response validation using JSON Schema

mod compile;
pub mod error_mapper;
mod failures;
pub(crate) mod report;

use jsonschema::Validator;
use jsonschema::error::ValidationErrorKind;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::sync::Arc;

use self::error_mapper::{ErrorCondition, ErrorMapper};
use self::report::{CUT_MARK, MAX_FAILURES, MAX_NAME_BYTES, MAX_PATH_BYTES, Rejected, ReportBudget, shortened};
use crate::problem::ProblemFieldError;

/// The parts of a schema that lead to a `{"type": "string", "format": "binary"}` field.
///
/// Files uploaded via multipart are objects like
/// `{"filename": "...", "size": N, "content": "...", "content_type": "..."}`, which such a field would
/// reject, so its content is validated in place of the object.
#[derive(Clone)]
enum BinaryFields {
    File,
    Items(Box<Self>),
    Properties(Vec<(String, Self)>),
}

impl BinaryFields {
    /// Returns `None` if the schema has no binary field below its `properties` and `items`.
    fn find(schema: &Value) -> Option<Self> {
        match schema.get("type")?.as_str()? {
            "string" => (schema.get("format")?.as_str()? == "binary").then_some(Self::File),
            "array" => Some(Self::Items(Box::new(Self::find(schema.get("items")?)?))),
            "object" => {
                let fields: Vec<_> = schema
                    .get("properties")?
                    .as_object()?
                    .iter()
                    .filter_map(|(name, property)| Some((name.clone(), Self::find(property)?)))
                    .collect();
                (!fields.is_empty()).then_some(Self::Properties(fields))
            }
            _ => None,
        }
    }

    /// Returns `data` with each file object replaced by its content, or `None` if it holds no file object.
    fn replace_files(&self, data: &Value) -> Option<Value> {
        match self {
            Self::File => {
                let file = data.as_object()?;
                let content = file.get("content")?;
                ["filename", "size", "content_type"]
                    .iter()
                    .all(|key| file.contains_key(*key))
                    .then(|| content.clone())
            }
            Self::Items(items) => {
                let data = data.as_array()?;
                let replaced: Vec<Option<Value>> = data.iter().map(|item| items.replace_files(item)).collect();
                replaced.iter().any(Option::is_some).then(|| {
                    data.iter()
                        .zip(replaced)
                        .map(|(item, new)| new.unwrap_or_else(|| item.clone()))
                        .collect()
                })
            }
            Self::Properties(fields) => {
                let data = data.as_object()?;
                let mut replaced: Map<String, Value> = fields
                    .iter()
                    .filter_map(|(name, field)| Some((name.clone(), field.replace_files(data.get(name)?)?)))
                    .collect();
                if replaced.is_empty() {
                    return None;
                }
                let object = data
                    .iter()
                    .map(|(key, value)| (key.clone(), replaced.remove(key).unwrap_or_else(|| value.clone())))
                    .collect();
                Some(Value::Object(object))
            }
        }
    }
}

/// The text for data whose failures the validator does not list, see [`report::can_be_described`].
const UNDESCRIBED: &str = "The data does not match the schema and is too large to describe each failure";

/// Schema validator that compiles and validates JSON Schema
#[derive(Clone)]
#[non_exhaustive]
pub struct SchemaValidator {
    compiled: Arc<Validator>,
    schema: Value,
    binary_fields: Option<BinaryFields>,
}

impl std::fmt::Debug for SchemaValidator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchemaValidator")
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

impl SchemaValidator {
    /// The largest schema accepted, in bytes of compact JSON.
    pub const MAX_SCHEMA_BYTES: usize = 1_024 * 1_024;

    /// Create a new validator from a JSON Schema
    ///
    /// A schema can come from outside the application, so each one gets the same limits:
    ///
    /// - `pattern` and `patternProperties` run on an engine that takes linear time. It has no
    ///   lookaround and no backreferences, so a pattern that uses them is refused.
    /// - `$ref` resolves inside the document only; nothing is read from the network or the file system.
    /// - The schema is at most [`Self::MAX_SCHEMA_BYTES`] long.
    ///
    /// The schema is read as JSON Schema 2020-12, whatever its `$schema` says, and `format` is checked.
    ///
    /// # Errors
    /// Returns [`crate::Error::SchemaTooLarge`] for a schema over [`Self::MAX_SCHEMA_BYTES`], and
    /// [`crate::Error::InvalidSchema`] for one that cannot be compiled.
    pub fn new(schema: Value) -> Result<Self, crate::Error> {
        let compiled = compile::compile(&schema, Self::MAX_SCHEMA_BYTES)?;

        Ok(Self {
            compiled: Arc::new(compiled),
            binary_fields: BinaryFields::find(&schema),
            schema,
        })
    }

    /// Whether the schema has a field for an uploaded file.
    pub(crate) const fn has_binary_fields(&self) -> bool {
        self.binary_fields.is_some()
    }

    /// Get the underlying JSON Schema
    #[must_use]
    pub const fn schema(&self) -> &Value {
        &self.schema
    }

    /// The value to validate in place of `data`: a copy only if `data` holds an uploaded file.
    fn preprocess_binary_fields<'data>(&self, data: &'data Value) -> Cow<'data, Value> {
        self.binary_fields
            .as_ref()
            .and_then(|fields| fields.replace_files(data))
            .map_or(Cow::Borrowed(data), Cow::Owned)
    }

    /// Validate JSON data against the schema
    ///
    /// # Errors
    /// Returns a `ValidationError` if the data does not conform to the schema.
    ///
    /// It describes the first 100 failures, or fewer if their JSON is over 64 KiB; only text of the schema can make the
    /// first one longer. An `input` that does not fit in the rest of the 64 KiB is `null`. A long property name in
    /// `loc` and `ctx` is cut and ends with `...`, and a `msg` that would quote a long value has the word `value` in its
    /// place. Data with very many values or very long paths gets one entry for the whole of it.
    pub fn validate(&self, data: &Value) -> Result<(), ValidationError> {
        let processed_data = self.preprocess_binary_fields(data);

        if self.compiled.is_valid(&processed_data) {
            return Ok(());
        }

        let errors = self.collect_errors(data, &processed_data);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(ValidationError { errors })
        }
    }

    /// Describe the violations in `processed_data`; `data` is the value before preprocessing.
    fn collect_errors(&self, data: &Value, processed_data: &Value) -> Vec<ValidationErrorDetail> {
        if !report::can_be_described(processed_data) {
            return vec![ValidationErrorDetail {
                error_type: ErrorCondition::ValidationError.error_type().to_string(),
                loc: vec!["body".to_string()],
                msg: UNDESCRIBED.to_string(),
                input: Value::Null,
                ctx: None,
            }];
        }
        let failures = self.compiled.iter_errors(processed_data);
        let entries = failures.map(|error| {
            // A missing property of the whole body is reported with the data as it was before preprocessing. ~keep
            let whole = (error.schema_path().as_str() == "/required").then_some(data);
            (self.describe(&error), (whole, error))
        });
        report::bounded(entries, |(whole, error)| {
            Rejected::Json(whole.unwrap_or_else(|| error.instance()))
        })
    }

    /// Describe one violation, without its `input`.
    ///
    /// # Too Many Lines
    /// This function is complex due to error mapping logic.
    #[allow(clippy::option_if_let_else, clippy::uninlined_format_args, clippy::too_many_lines)]
    fn describe(&self, err: &jsonschema::ValidationError<'_>) -> ValidationErrorDetail {
        let instance_path = shortened(err.instance_path().as_str(), MAX_PATH_BYTES).into_owned();
        let schema_path_str = err.schema_path().as_str();
        let error_msg = failures::text(err);
        let base_path = instance_path
            .strip_prefix('/')
            .filter(|path| !path.is_empty())
            .unwrap_or("body");

        let param_name = if schema_path_str.ends_with("/required") {
            let field_name = if let Some(start) = error_msg.find('"') {
                if let Some(end) = error_msg[start + 1..].find('"') {
                    error_msg[start + 1..start + 1 + end].to_string()
                } else {
                    String::new()
                }
            } else {
                String::new()
            };

            if instance_path.starts_with('/') && instance_path.len() > 1 {
                let base_path = &instance_path[1..];
                if field_name.is_empty() {
                    base_path.to_string()
                } else {
                    format!("{base_path}/{field_name}")
                }
            } else if field_name.is_empty() {
                "body".to_string()
            } else {
                field_name
            }
        } else if schema_path_str.contains("/additionalProperties") {
            if let Some(start) = error_msg.find('(') {
                if let Some(quote_start) = error_msg[start..].find('\'') {
                    let abs_start = start + quote_start + 1;
                    error_msg[abs_start..].find('\'').map_or_else(
                        || base_path.to_string(),
                        |quote_end| {
                            let property_name = error_msg[abs_start..abs_start + quote_end].to_string();
                            if instance_path.starts_with('/') && instance_path.len() > 1 {
                                format!("{}/{property_name}", &instance_path[1..])
                            } else {
                                property_name
                            }
                        },
                    )
                } else {
                    base_path.to_string()
                }
            } else if instance_path.starts_with('/') && instance_path.len() > 1 {
                instance_path[1..].to_string()
            } else {
                "body".to_string()
            }
        } else if instance_path.starts_with('/') && instance_path.len() > 1 {
            instance_path[1..].to_string()
        } else if instance_path.is_empty() {
            "body".to_string()
        } else {
            instance_path
        };

        let schema_prop_path = if param_name.contains('/') {
            format!("/properties/{}", param_name.replace('/', "/properties/"))
        } else {
            format!("/properties/{param_name}")
        };

        let mut error_condition = ErrorCondition::from_schema_error(schema_path_str, &error_msg);

        error_condition = match error_condition {
            ErrorCondition::TypeMismatch { .. } => {
                let expected_type = self
                    .schema
                    .pointer(&format!("{schema_prop_path}/type"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                ErrorCondition::TypeMismatch { expected_type }
            }
            ErrorCondition::AdditionalProperties { .. } => {
                let unexpected = match err.kind() {
                    ValidationErrorKind::AdditionalProperties { unexpected } => unexpected.first().cloned(),
                    _ => None,
                };
                let field = unexpected.unwrap_or_else(|| param_name.rsplit('/').next().unwrap_or_default().to_string());
                ErrorCondition::AdditionalProperties {
                    field: shortened(&field, MAX_NAME_BYTES).into_owned(),
                }
            }
            other => other,
        };

        let (error_type, msg, ctx) =
            ErrorMapper::map_error(&error_condition, &self.schema, &schema_prop_path, &error_msg);

        ValidationErrorDetail {
            error_type,
            loc: location(err),
            msg,
            input: Value::Null,
            ctx,
        }
    }

    /// Validate and parse JSON bytes
    ///
    /// # Errors
    /// Returns a validation error if the JSON is invalid or fails validation against the schema.
    pub fn validate_json(&self, json_bytes: &[u8]) -> Result<Value, ValidationError> {
        let value: Value = serde_json::from_slice(json_bytes).map_err(|e| ValidationError {
            errors: vec![ValidationErrorDetail {
                error_type: "json_parse_error".to_string(),
                loc: vec!["body".to_string()],
                msg: format!("Invalid JSON: {e}"),
                input: Value::Null,
                ctx: None,
            }],
        })?;

        self.validate(&value)?;

        Ok(value)
    }

    /// Whether JSON data matches the schema, without describing what does not
    #[must_use]
    pub fn is_valid(&self, data: &Value) -> bool {
        self.compiled.is_valid(&self.preprocess_binary_fields(data))
    }

    /// Describe each violation as one sentence, or return an empty list if the data matches the schema
    ///
    /// The list has the limits of [`Self::validate`]. A sentence quotes the data unless it is long. Use
    /// [`Self::validate`] for errors with a type and a location.
    #[must_use]
    pub fn violations(&self, data: &Value) -> Vec<String> {
        let data = self.preprocess_binary_fields(data);
        if self.compiled.is_valid(&data) {
            return Vec::new();
        }
        if !report::can_be_described(&data) {
            return vec![UNDESCRIBED.to_string()];
        }
        let mut budget = ReportBudget::new();
        self.compiled
            .iter_errors(&data)
            .map(|error| failures::text(&error))
            .take(MAX_FAILURES)
            .take_while(|sentence| budget.admits(sentence))
            .collect()
    }

    /// Describe each violation without the rejected value, or return an empty list if the data matches the schema
    ///
    /// The entries read like those of [`Self::validate`] and have the same limits, but none has an `input` or quotes a
    /// rejected value, and each unexpected property gets an entry of its own. An entry can name the properties it is
    /// about.
    #[must_use]
    pub fn failures(&self, data: &Value) -> Vec<ProblemFieldError> {
        self.failures_as_written(&self.preprocess_binary_fields(data))
    }

    /// [`Self::failures`] for a document that is not a request
    ///
    /// A file object in `data` stays an object, even where the schema asks for a binary string.
    #[must_use]
    pub fn failures_as_written(&self, data: &Value) -> Vec<ProblemFieldError> {
        if self.compiled.is_valid(data) {
            return Vec::new();
        }
        if !report::can_be_described(data) {
            return vec![ProblemFieldError {
                error_type: ErrorCondition::ValidationError.error_type().to_string(),
                loc: vec!["body".to_string()],
                msg: UNDESCRIBED.to_string(),
                input: None,
                ctx: None,
            }];
        }
        let mut budget = ReportBudget::new();
        self.compiled
            .iter_errors(data)
            .flat_map(|error| failures::describe(&error, MAX_FAILURES))
            .take(MAX_FAILURES)
            .take_while(|entry| budget.admits(entry))
            .collect()
    }
}

/// The path to what `error` is about, starting with `body`: a missing or unexpected property, or the rejected value.
fn location(error: &jsonschema::ValidationError<'_>) -> Vec<String> {
    let property = match error.kind() {
        // `dependentRequired` reports this kind too, but its failure belongs to the object. ~keep
        ValidationErrorKind::Required { property } if error.schema_path().as_str().ends_with("/required") => {
            property.as_str().map(ToString::to_string)
        }
        ValidationErrorKind::AdditionalProperties { unexpected } => unexpected.first().cloned(),
        _ => None,
    };

    let mut loc = instance_location(error);
    loc.extend(property.map(|name| shortened(&name, MAX_NAME_BYTES).into_owned()));
    loc
}

/// The path to the value that `error` rejects, starting with `body`. Long names and a long path are cut.
fn instance_location(error: &jsonschema::ValidationError<'_>) -> Vec<String> {
    let mut remaining = MAX_PATH_BYTES;
    // Room for a path of three names, so that the first push does not reallocate. ~keep
    let mut loc = Vec::with_capacity(4);
    loc.push("body".to_string());
    for segment in error.instance_path().as_str().split('/').skip(1) {
        let name = shortened(segment, MAX_NAME_BYTES).replace("~1", "/").replace("~0", "~");
        let Some(rest) = remaining.checked_sub(name.len()) else {
            loc.push(CUT_MARK.to_string());
            break;
        };
        remaining = rest;
        loc.push(name);
    }
    loc
}

/// Validation error containing one or more validation failures
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ValidationError {
    /// The reported failures. `SchemaValidator::validate` limits their number and size, so a value with many errors
    /// is not listed in full
    pub errors: Vec<ValidationErrorDetail>,
}

/// Individual validation error detail (FastAPI-compatible format)
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ValidationErrorDetail {
    /// What kind of failure this is, such as `missing`
    #[serde(rename = "type")]
    pub error_type: String,
    /// Where the value is, such as `["body", "name"]`
    pub loc: Vec<String>,
    /// A message for a person
    pub msg: String,
    /// The value that was rejected
    pub input: Value,
    /// Details of the constraint, such as its limit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ctx: Option<Value>,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Validation failed: {} errors", self.errors.len())
    }
}

impl std::error::Error for ValidationError {}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_validator_creation() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "age": {"type": "integer"}
            },
            "required": ["name"]
        });

        let validator = SchemaValidator::new(schema).unwrap();
        assert!(validator.compiled.is_valid(&json!({"name": "Alice", "age": 30})));
    }

    #[test]
    fn test_validation_success() {
        let schema = json!({
            "type": "object",
            "properties": {
                "email": {"type": "string", "format": "email"}
            }
        });

        let validator = SchemaValidator::new(schema).unwrap();
        let data = json!({"email": "test@example.com"});

        assert!(validator.validate(&data).is_ok());
    }

    #[test]
    fn test_validation_failure() {
        let schema = json!({
            "type": "object",
            "properties": {
                "age": {"type": "integer", "minimum": 0}
            },
            "required": ["age"]
        });

        let validator = SchemaValidator::new(schema).unwrap();
        let data = json!({"age": -5});

        assert!(validator.validate(&data).is_err());
    }

    #[test]
    fn test_validation_error_serialization() {
        let schema = json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "maxLength": 10
                }
            },
            "required": ["name"]
        });

        let validator = SchemaValidator::new(schema).unwrap();
        let data = json!({"name": "this_is_way_too_long"});

        let result = validator.validate(&data);
        assert!(result.is_err());

        let err = result.unwrap_err();
        assert_eq!(err.errors.len(), 1);

        let error_detail = &err.errors[0];
        assert_eq!(error_detail.error_type, "string_too_long");
        assert_eq!(error_detail.loc, vec!["body", "name"]);
        assert_eq!(error_detail.msg, "String should have at most 10 characters");
        assert_eq!(error_detail.input, Value::String("this_is_way_too_long".to_string()));
        assert_eq!(error_detail.ctx, Some(json!({"max_length": 10})));

        let json_output = serde_json::to_value(&err.errors).unwrap();

        let serialized_error = &json_output[0];
        assert!(serialized_error.get("type").is_some());
        assert!(serialized_error.get("loc").is_some());
        assert!(serialized_error.get("msg").is_some());
        assert!(
            serialized_error.get("input").is_some(),
            "Missing 'input' field in serialized JSON!"
        );
        assert!(
            serialized_error.get("ctx").is_some(),
            "Missing 'ctx' field in serialized JSON!"
        );

        assert_eq!(
            serialized_error["input"],
            Value::String("this_is_way_too_long".to_string())
        );
        assert_eq!(serialized_error["ctx"], json!({"max_length": 10}));
    }

    #[test]
    fn test_exclusive_minimum() {
        let schema = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "type": "object",
            "required": ["id", "name", "price"],
            "properties": {
                "id": {
                    "type": "integer"
                },
                "name": {
                    "type": "string",
                    "minLength": 3
                },
                "price": {
                    "type": "number",
                    "exclusiveMinimum": 0
                }
            }
        });

        let validator = SchemaValidator::new(schema).unwrap();

        let data = json!({
            "id": 1,
            "name": "X",
            "price": -10
        });

        let result = validator.validate(&data);

        assert!(result.is_err(), "Should have validation errors");
        let err = result.unwrap_err();
        assert_eq!(err.errors.len(), 2, "Should have 2 errors: {:?}", err.errors);
    }

    /// How file objects were replaced before `BinaryFields`: by rebuilding the whole instance.
    fn rebuild_with_file_contents(data: &Value, schema: &Value) -> Value {
        match (schema["type"].as_str(), data) {
            (Some("string"), Value::Object(file))
                if schema["format"] == "binary"
                    && ["filename", "content", "size", "content_type"]
                        .iter()
                        .all(|key| file.contains_key(*key)) =>
            {
                file["content"].clone()
            }
            (Some("array"), Value::Array(items)) if schema.get("items").is_some() => items
                .iter()
                .map(|item| rebuild_with_file_contents(item, &schema["items"]))
                .collect(),
            (Some("object"), Value::Object(object)) if schema["properties"].is_object() => Value::Object(
                object
                    .iter()
                    .map(|(key, value)| {
                        let value = schema["properties"]
                            .get(key)
                            .map_or_else(|| value.clone(), |property| rebuild_with_file_contents(value, property));
                        (key.clone(), value)
                    })
                    .collect(),
            ),
            _ => data.clone(),
        }
    }

    /// Asserts that `validate` reports what collecting every error of the rebuilt instance does, byte for
    /// byte, and returns the number of errors.
    fn assert_same_errors(schema: &Value, data: &Value) -> usize {
        let validator = SchemaValidator::new(schema.clone()).unwrap();
        let expected = validator.collect_errors(data, &rebuild_with_file_contents(data, schema));
        let actual = validator.validate(data).map_or_else(|error| error.errors, |()| vec![]);

        assert_eq!(
            serde_json::to_string(&actual).unwrap(),
            serde_json::to_string(&expected).unwrap(),
            "schema {schema}, instance {data}"
        );
        actual.len()
    }

    fn upload_schema() -> Value {
        json!({
            "type": "object",
            "required": ["file", "title"],
            "additionalProperties": false,
            "properties": {
                "title": { "type": "string" },
                "file": { "type": "string", "format": "binary", "maxLength": 5 },
                "files": {
                    "type": "array",
                    "maxItems": 2,
                    "items": { "type": "string", "format": "binary" }
                },
                "nested": {
                    "type": "object",
                    "properties": { "inner": { "type": "string", "format": "binary" } }
                }
            }
        })
    }

    fn upload(content: &str) -> Value {
        json!({
            "filename": "a.txt",
            "size": content.len(),
            "content": content,
            "content_type": "text/plain"
        })
    }

    #[test]
    fn errors_of_schemas_with_binary_fields_are_unchanged() {
        let schema = upload_schema();
        let valid = json!({
            "title": "a",
            "file": upload("hello"),
            "files": ["plain", upload("b")],
            "nested": { "inner": upload("c"), "other": upload("d") }
        });
        assert_eq!(assert_same_errors(&schema, &valid), 0);

        for invalid in [
            json!({ "title": "a", "file": upload("too long") }),
            json!({ "file": upload("hello") }),
            json!({ "title": 1, "zeta": upload("x"), "file": upload("too long"), "alpha": 1 }),
            json!({ "title": "a", "file": { "filename": "a.txt", "content": "no size" } }),
            json!({ "title": "a", "file": upload("hello"), "files": [upload("a"), 2, upload("c")] }),
            json!({ "title": "a", "file": upload("hello"), "nested": { "inner": 1 } }),
            json!({ "title": "a", "file": upload("hello"), "nested": [upload("a")] }),
            json!([upload("hello")]),
        ] {
            assert_ne!(assert_same_errors(&schema, &invalid), 0, "accepted {invalid}");
        }
    }

    #[test]
    fn errors_of_the_validation_fixtures_are_unchanged() {
        const REJECTED_BODIES: [&str; 11] = [
            "body_field_type_error_string_for_float",
            "missing_required_body_field",
            "09_multiple_validation_errors",
            "10_nested_error_path",
            "invalid_datetime_format",
            "multiple_validation_errors_2",
            "nested_object_validation_error",
            "array_min_items_constraint_violation",
            "array_max_items_constraint_violation",
            "array_item_validation_error",
            "more_than_one_hundred_validation_errors",
        ];
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/validation_errors.json");
        let text = std::fs::read_to_string(path).unwrap();
        let fixtures: Vec<Value> = serde_json::from_str(&text).unwrap();
        for id in REJECTED_BODIES {
            let fixture = fixtures.iter().find(|fixture| fixture["id"] == id);
            let http = &fixture.unwrap_or_else(|| panic!("no fixture {id}"))["http"];
            let schema = &http["handler"]["body_schema"];
            let body = &http["request"]["body"];
            assert!(schema.is_object() && body.is_object(), "{id} has no body to validate");
            assert_ne!(assert_same_errors(schema, body), 0, "accepted {id}");
        }
    }

    #[test]
    fn an_instance_without_uploaded_files_is_borrowed() {
        let without_binary = SchemaValidator::new(json!({
            "type": "object",
            "properties": { "file": { "type": "string" }, "tags": { "type": "array", "items": { "type": "string" } } }
        }))
        .unwrap();
        assert!(without_binary.binary_fields.is_none());

        let data = json!({ "file": upload("hello"), "tags": ["a"] });
        assert!(matches!(
            without_binary.preprocess_binary_fields(&data),
            Cow::Borrowed(_)
        ));

        let with_binary = SchemaValidator::new(upload_schema()).unwrap();
        let data = json!({ "title": "a", "file": "hello", "files": ["b"], "nested": { "inner": "c" } });
        assert!(matches!(with_binary.preprocess_binary_fields(&data), Cow::Borrowed(_)));
    }
}
