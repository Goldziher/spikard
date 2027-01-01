//! Path parameter type hint parsing
//!
//! Supports FastAPI-style type syntax in route paths:
//! - `/items/{id:uuid}` → auto-generates UUID validation
//! - `/users/{user_id:int}` → auto-generates integer type
//! - `/files/{path:path}` → wildcard path capture
//!
//! A placeholder without a type, such as `{id}` or `{*rest}`, is a string.
//! Explicit parameter schemas override auto-generated ones.

use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Regex for matching type hints in path parameters
static TYPE_HINT_REGEX: OnceLock<Regex> = OnceLock::new();

/// Regex for matching wildcard path parameters
static PATH_TYPE_REGEX: OnceLock<Regex> = OnceLock::new();

/// Get the type hint regex (compiled once)
fn type_hint_regex() -> &'static Regex {
    TYPE_HINT_REGEX.get_or_init(|| Regex::new(r"\{([^:}]+):([^}]+)\}").unwrap())
}

/// Get the path type regex (compiled once)
fn path_type_regex() -> &'static Regex {
    PATH_TYPE_REGEX.get_or_init(|| Regex::new(r"\{([^:}]+):path\}").unwrap())
}

/// Parse type hints from a route path
///
/// # Examples
///
/// ```
/// use spikard_core::type_hints::parse_type_hints;
///
/// let hints = parse_type_hints("/items/{id:uuid}/tags/{tag_id:int}");
/// assert_eq!(hints.get("id"), Some(&"uuid".to_string()));
/// assert_eq!(hints.get("tag_id"), Some(&"int".to_string()));
/// ```
///
/// # Panics
/// Panics if regex capture groups don't contain expected indices.
#[must_use]
pub fn parse_type_hints(route_path: &str) -> HashMap<String, String> {
    let mut hints = HashMap::new();
    let re = type_hint_regex();

    for cap in re.captures_iter(route_path) {
        let param_name = cap.get(1).unwrap().as_str().to_string();
        let type_hint = cap.get(2).unwrap().as_str().to_string();
        hints.insert(param_name, type_hint);
    }

    hints
}

/// Strip type hints from path for Axum compatibility
///
/// Converts FastAPI-style syntax to Axum syntax:
/// - `/items/{id:uuid}` → `/items/{id}`
/// - `/files/{path:path}` → `/files/{*path}` (wildcard for Axum v0.7)
///
/// # Examples
///
/// ```
/// use spikard_core::type_hints::strip_type_hints;
///
/// assert_eq!(strip_type_hints("/items/{id:uuid}"), "/items/{id}");
/// assert_eq!(strip_type_hints("/files/{path:path}"), "/files/{*path}");
/// ```
#[must_use]
pub fn strip_type_hints(route_path: &str) -> String {
    let path_re = path_type_regex();
    let route_path = path_re.replace_all(route_path, "{*$1}");

    let re = type_hint_regex();
    re.replace_all(&route_path, "{$1}").to_string()
}

/// The names of the placeholders in a route path, in order, without type hints and the `*` of a catch-all.
///
/// `{{` is an escaped brace, not a placeholder.
pub(crate) fn path_placeholders(route_path: &str) -> impl Iterator<Item = &str> {
    let mut rest = route_path;
    std::iter::from_fn(move || {
        loop {
            rest = rest.split_once('{')?.1;
            if let Some(after_escape) = rest.strip_prefix('{') {
                rest = after_escape;
                continue;
            }
            let (placeholder, tail) = rest.split_once('}')?;
            rest = tail;
            let name = placeholder.split_once(':').map_or(placeholder, |(name, _)| name);
            return Some(name.strip_prefix('*').unwrap_or(name));
        }
    })
}

/// Generate JSON Schema from a type hint
///
/// # Supported Types
///
/// - `uuid` → `{"type": "string", "format": "uuid"}`
/// - `int` / `integer` → `{"type": "integer"}`
/// - `str` / `string` → `{"type": "string"}`
/// - `float` / `number` → `{"type": "number"}`
/// - `bool` / `boolean` → `{"type": "boolean"}`
/// - `date` → `{"type": "string", "format": "date"}`
/// - `datetime` → `{"type": "string", "format": "date-time"}`
/// - `path` → `{"type": "string"}` (wildcard capture)
#[must_use]
pub fn type_hint_to_schema(type_hint: &str) -> Value {
    match type_hint {
        "uuid" => json!({
            "type": "string",
            "format": "uuid"
        }),
        "int" | "integer" => json!({
            "type": "integer"
        }),
        "float" | "number" => json!({
            "type": "number"
        }),
        "bool" | "boolean" => json!({
            "type": "boolean"
        }),
        "date" => json!({
            "type": "string",
            "format": "date"
        }),
        "datetime" | "date-time" => json!({
            "type": "string",
            "format": "date-time"
        }),
        _ => json!({
            "type": "string"
        }),
    }
}

/// Auto-generate parameter schema from the placeholders of a route path
///
/// Creates a JSON Schema with one required path parameter for each placeholder. Its type comes from the type hint; a
/// placeholder without one, such as `{id}` or `{*rest}`, is a string.
/// Returns None if the path has no placeholder.
///
/// # Examples
///
/// ```
/// use spikard_core::type_hints::auto_generate_parameter_schema;
/// use serde_json::json;
///
/// let schema = auto_generate_parameter_schema("/items/{id:uuid}");
/// assert_eq!(schema, Some(json!({
///     "type": "object",
///     "properties": {
///         "id": {
///             "type": "string",
///             "format": "uuid",
///             "source": "path"
///         }
///     },
///     "required": ["id"]
/// })));
///
/// let schema = auto_generate_parameter_schema("/files/{*rest}");
/// assert_eq!(schema, Some(json!({
///     "type": "object",
///     "properties": { "rest": { "type": "string", "source": "path" } },
///     "required": ["rest"]
/// })));
/// ```
#[must_use]
pub fn auto_generate_parameter_schema(route_path: &str) -> Option<Value> {
    let type_hints = parse_type_hints(route_path);
    let mut properties = Map::new();
    let mut required = Vec::new();

    for name in path_placeholders(route_path) {
        let mut param_schema = type_hint_to_schema(type_hints.get(name).map_or("string", String::as_str));
        param_schema["source"] = json!("path");
        if properties.insert(name.to_string(), param_schema).is_none() {
            required.push(json!(name));
        }
    }

    if properties.is_empty() {
        return None;
    }

    Some(json!({
        "type": "object",
        "properties": properties,
        "required": required
    }))
}

/// Merge auto-generated schema with explicit schema
///
/// The result is the explicit schema with every keyword it has, such as `$defs`, `allOf` or `additionalProperties`,
/// plus the auto-generated parameters that it does not declare. A path parameter is required even if the explicit
/// schema does not say so or marks it `optional`. An explicit schema that is not an object is ignored.
///
/// # Examples
///
/// ```
/// use spikard_core::type_hints::merge_parameter_schemas;
/// use serde_json::json;
///
/// let auto_schema = json!({
///     "type": "object",
///     "properties": {
///         "id": {"type": "string", "format": "uuid", "source": "path"},
///         "count": {"type": "integer", "source": "path"}
///     },
///     "required": ["id", "count"]
/// });
///
/// let explicit_schema = json!({
///     "type": "object",
///     "properties": {
///         "count": {"type": "integer", "minimum": 1, "maximum": 100, "source": "path"}
///     },
///     "required": ["count"]
/// });
///
/// let merged = merge_parameter_schemas(&auto_schema, &explicit_schema);
/// // Result: auto-generated id + explicit count with constraints
/// ```
#[must_use]
pub fn merge_parameter_schemas(auto_schema: &Value, explicit_schema: &Value) -> Value {
    let Some(explicit) = explicit_schema.as_object() else {
        return auto_schema.clone();
    };
    let mut properties = properties_of(explicit_schema).cloned().unwrap_or_default();
    let mut required = required_of(explicit_schema).cloned().unwrap_or_default();

    for (name, param_schema) in properties_of(auto_schema).into_iter().flatten() {
        properties.entry(name.clone()).or_insert_with(|| param_schema.clone());
    }
    for name in required_of(auto_schema).into_iter().flatten() {
        // An explicit query, header or cookie parameter can have the name of a placeholder. It stays optional. ~keep
        let Some(path_param) = name
            .as_str()
            .and_then(|name| properties.get_mut(name))
            .and_then(Value::as_object_mut)
            .filter(|param_schema| param_schema.get("source").and_then(Value::as_str) == Some("path"))
        else {
            continue;
        };
        path_param.remove("optional");
        if !required.contains(name) {
            required.push(name.clone());
        }
    }

    let mut merged = explicit.clone();
    merged.entry("type").or_insert_with(|| json!("object"));
    merged.insert("properties".to_string(), Value::Object(properties));
    merged.insert("required".to_string(), Value::Array(required));
    Value::Object(merged)
}

fn properties_of(schema: &Value) -> Option<&Map<String, Value>> {
    schema.get("properties").and_then(Value::as_object)
}

fn required_of(schema: &Value) -> Option<&Vec<Value>> {
    schema.get("required").and_then(Value::as_array)
}

#[cfg(test)]
#[allow(clippy::literal_string_with_formatting_args)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_type_hints() {
        let hints = parse_type_hints("/items/{id:uuid}");
        assert_eq!(hints.get("id"), Some(&"uuid".to_string()));

        let hints = parse_type_hints("/users/{user_id:int}/posts/{post_id:int}");
        assert_eq!(hints.get("user_id"), Some(&"int".to_string()));
        assert_eq!(hints.get("post_id"), Some(&"int".to_string()));
    }

    #[test]
    fn test_strip_type_hints() {
        assert_eq!(strip_type_hints("/items/{id:uuid}"), "/items/{id}");
        assert_eq!(strip_type_hints("/files/{path:path}"), "/files/{*path}");
        assert_eq!(
            strip_type_hints("/users/{user_id:int}/posts/{post_id:int}"),
            "/users/{user_id}/posts/{post_id}"
        );
    }

    #[test]
    fn path_placeholders_lists_every_kind_of_placeholder_in_order() {
        let cases: [(&str, &[&str]); 5] = [
            ("/users", &[]),
            ("/users/{id}/posts/{post_id:int}", &["id", "post_id"]),
            ("/files/{*rest}", &["rest"]),
            ("/files/{path:path}", &["path"]),
            ("/{{literal}}/{id}", &["id"]),
        ];
        for (path, expected) in cases {
            assert_eq!(path_placeholders(path).collect::<Vec<_>>(), expected, "{path}");
        }
    }

    #[test]
    fn test_type_hint_to_schema() {
        let schema = type_hint_to_schema("uuid");
        assert_eq!(schema["type"], "string");
        assert_eq!(schema["format"], "uuid");

        let schema = type_hint_to_schema("int");
        assert_eq!(schema["type"], "integer");
    }

    #[test]
    fn test_auto_generate_parameter_schema() {
        let schema = auto_generate_parameter_schema("/items/{id:uuid}").unwrap();
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["id"]["type"], "string");
        assert_eq!(schema["properties"]["id"]["format"], "uuid");
        assert_eq!(schema["required"], json!(["id"]));
    }

    #[test]
    fn a_path_without_placeholders_has_no_schema() {
        assert_eq!(auto_generate_parameter_schema("/items"), None);
        assert_eq!(auto_generate_parameter_schema("/{{literal}}"), None);
    }

    #[test]
    fn a_placeholder_without_a_type_is_a_required_string() {
        assert_eq!(
            auto_generate_parameter_schema("/users/{id}"),
            Some(json!({
                "type": "object",
                "properties": { "id": { "type": "string", "source": "path" } },
                "required": ["id"]
            }))
        );
        assert_eq!(
            auto_generate_parameter_schema("/orgs/{org}/repos/{repo_id:int}/files/{*rest}"),
            Some(json!({
                "type": "object",
                "properties": {
                    "org": { "type": "string", "source": "path" },
                    "repo_id": { "type": "integer", "source": "path" },
                    "rest": { "type": "string", "source": "path" }
                },
                "required": ["org", "repo_id", "rest"]
            }))
        );
    }

    #[test]
    fn a_placeholder_with_a_type_that_has_no_schema_of_its_own_is_a_required_string() {
        for path in ["/posts/{id:slug}", "/files/{id:path}", "/items/{id:regex(^[0-9]+$)}"] {
            assert_eq!(
                auto_generate_parameter_schema(path),
                Some(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string", "source": "path" } },
                    "required": ["id"]
                })),
                "{path}"
            );
        }
    }

    #[test]
    fn test_merge_schemas() {
        let auto_schema = json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "format": "uuid", "source": "path"}
            },
            "required": ["id"]
        });

        let explicit_schema = json!({
            "type": "object",
            "properties": {
                "count": {"type": "integer", "minimum": 1, "source": "path"}
            },
            "required": ["count"]
        });

        let merged = merge_parameter_schemas(&auto_schema, &explicit_schema);
        assert!(merged["properties"]["id"].is_object());
        assert!(merged["properties"]["count"].is_object());
        assert_eq!(merged["properties"]["count"]["minimum"], 1);
    }

    #[test]
    fn merge_keeps_the_root_keywords_of_the_explicit_schema() {
        let auto_schema = auto_generate_parameter_schema("/users/{id}").unwrap();
        let explicit_schema = json!({
            "$defs": { "Slug": { "type": "string", "pattern": "^[a-z]+$" } },
            "properties": { "tag": { "$ref": "#/$defs/Slug", "source": "query" } },
            "allOf": [{ "properties": { "tag": { "maxLength": 3 } } }],
            "additionalProperties": false
        });

        assert_eq!(
            merge_parameter_schemas(&auto_schema, &explicit_schema),
            json!({
                "type": "object",
                "$defs": { "Slug": { "type": "string", "pattern": "^[a-z]+$" } },
                "properties": {
                    "id": { "type": "string", "source": "path" },
                    "tag": { "$ref": "#/$defs/Slug", "source": "query" }
                },
                "required": ["id"],
                "allOf": [{ "properties": { "tag": { "maxLength": 3 } } }],
                "additionalProperties": false
            })
        );
    }

    #[test]
    fn an_explicit_schema_of_a_placeholder_wins() {
        let auto_schema = auto_generate_parameter_schema("/users/{id:uuid}").unwrap();
        let explicit_schema = json!({
            "type": "object",
            "properties": { "id": { "type": "integer", "minimum": 1, "source": "path" } }
        });

        assert_eq!(
            merge_parameter_schemas(&auto_schema, &explicit_schema),
            json!({
                "type": "object",
                "properties": { "id": { "type": "integer", "minimum": 1, "source": "path" } },
                "required": ["id"]
            })
        );
    }

    #[test]
    fn a_placeholder_that_the_explicit_schema_marks_optional_is_required() {
        let auto_schema = auto_generate_parameter_schema("/users/{id}").unwrap();
        for required in [json!([]), json!(["id"])] {
            let explicit_schema = json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "source": "path", "optional": true },
                    "limit": { "type": "integer", "source": "query", "optional": true }
                },
                "required": required
            });

            assert_eq!(
                merge_parameter_schemas(&auto_schema, &explicit_schema),
                json!({
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer", "source": "path" },
                        "limit": { "type": "integer", "source": "query", "optional": true }
                    },
                    "required": ["id"]
                })
            );
        }
    }

    #[test]
    fn a_query_parameter_with_the_name_of_a_placeholder_stays_optional() {
        let auto_schema = auto_generate_parameter_schema("/users/{id}").unwrap();
        let explicit_schema = json!({
            "type": "object",
            "properties": { "id": { "type": "string", "source": "query" } }
        });

        let merged = merge_parameter_schemas(&auto_schema, &explicit_schema);

        assert_eq!(merged["properties"], explicit_schema["properties"]);
        assert_eq!(merged["required"], json!([]));
    }

    #[test]
    fn an_explicit_schema_that_is_not_an_object_is_ignored() {
        let auto_schema = auto_generate_parameter_schema("/users/{id}").unwrap();
        for explicit_schema in [json!(null), json!(true), json!([])] {
            assert_eq!(merge_parameter_schemas(&auto_schema, &explicit_schema), auto_schema);
        }
    }
}
