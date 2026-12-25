//! Local references in a schema that becomes part of another one.
//!
//! `#/$defs/User` in a body schema points into that schema. Under `properties/body` of a tool schema it must become
//! `#/properties/body/$defs/User`. A string that only looks like a reference, for example inside `const` or `default`,
//! stays as it is.

use serde_json::Value;
use std::collections::BTreeMap;

/// Keywords whose value is one schema. In older drafts `items` can be a list.
const SCHEMA_KEYWORDS: [&str; 12] = [
    "additionalItems",
    "additionalProperties",
    "contains",
    "contentSchema",
    "else",
    "if",
    "items",
    "not",
    "propertyNames",
    "then",
    "unevaluatedItems",
    "unevaluatedProperties",
];

/// Keywords whose value is a list or a map of schemas. A list of names in `dependencies` has no schema.
const SCHEMA_GROUP_KEYWORDS: [&str; 10] = [
    "$defs",
    "allOf",
    "anyOf",
    "definitions",
    "dependencies",
    "dependentSchemas",
    "oneOf",
    "patternProperties",
    "prefixItems",
    "properties",
];

/// Keywords that name a schema or change what a reference means, and the header annotation of the Model Context
/// Protocol, which asks the server for checks that it does not do.
const REFUSED_KEYWORDS: [&str; 5] = ["$anchor", "$dynamicAnchor", "$dynamicRef", "$id", "x-mcp-header"];

/// What a reference may point at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Targets {
    /// Any schema in the document
    Any,
    /// Any schema but the document itself
    BelowRoot,
    /// Only a schema in `$defs` of the document
    Definitions,
}

/// Moves a schema, or a part of it, into another document.
#[derive(Debug, Clone, Copy)]
pub(super) struct Relocation<'a> {
    /// The document that the references point into now
    pub(super) root: &'a Value,
    /// JSON Pointer of the place where that document goes, empty for the root
    pub(super) prefix: &'a str,
    pub(super) targets: Targets,
}

impl Relocation<'_> {
    /// Rewrite the references of `schema` and drop its `$schema`. Returns whether it has a reference.
    pub(super) fn apply(&self, schema: &mut Value) -> Result<bool, String> {
        let Some(keywords) = schema.as_object_mut() else {
            return Ok(false);
        };
        if let Some(refused) = REFUSED_KEYWORDS.iter().find(|name| keywords.contains_key(**name)) {
            return Err(format!("`{refused}` is not supported"));
        }
        keywords.remove("$schema");

        let mut has_reference = keywords.contains_key("$ref");
        if let Some(reference) = keywords.get_mut("$ref") {
            *reference = Value::String(self.moved(reference)?);
        }
        for (keyword, value) in keywords {
            for subschema in subschemas_mut(keyword, value) {
                has_reference |= self.apply(subschema)?;
            }
        }
        Ok(has_reference)
    }

    fn moved(&self, reference: &Value) -> Result<String, String> {
        let pointer = reference.as_str().and_then(local_pointer);
        let (Some(text), Some(pointer)) = (reference.as_str(), pointer) else {
            return Err(format!("the reference {reference} is not local"));
        };
        let is_allowed = match self.targets {
            Targets::Any => true,
            Targets::BelowRoot => !pointer.is_empty(),
            Targets::Definitions => pointer.starts_with("/$defs/"),
        };
        if !is_allowed {
            return Err(format!(
                "the reference `{text}` points at a schema that the tool schema does not have"
            ));
        }
        if schema_at(self.root, &pointer).is_none() {
            return Err(format!("the reference `{text}` does not point at a schema"));
        }
        Ok(format!("#{}{}", self.prefix, text.strip_prefix('#').unwrap_or(text)))
    }
}

/// The schema in `root` that a local `reference` names.
pub(super) fn resolve<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    schema_at(root, &local_pointer(reference)?)
}

/// Whether some string can be valid under `schema`, whose references point into `root`.
///
/// Reads the keywords that limit the type of a value. In doubt about any other keyword the answer is yes.
pub(super) fn accepts_strings(root: &Value, schema: &Value) -> bool {
    string_is_possible(root, schema, &mut BTreeMap::new())
}

/// `answers` has the result for each reference, and `false` while that is not known: a cycle adds no value.
fn string_is_possible(root: &Value, schema: &Value, answers: &mut BTreeMap<String, bool>) -> bool {
    let Value::Object(keywords) = schema else {
        return *schema == Value::Bool(true);
    };
    keywords.iter().all(|(keyword, value)| {
        let items = value.as_array().map_or_default(Vec::as_slice);
        match keyword.as_str() {
            "type" => value == "string" || items.iter().any(|name| name == "string"),
            "const" => value.is_string(),
            "enum" => items.iter().any(Value::is_string),
            "allOf" => items.iter().all(|item| string_is_possible(root, item, answers)),
            "anyOf" | "oneOf" => items.iter().any(|item| string_is_possible(root, item, answers)),
            "$ref" => value
                .as_str()
                .is_some_and(|reference| target_is_possible(root, reference, answers)),
            _ => true,
        }
    })
}

fn target_is_possible(root: &Value, reference: &str, answers: &mut BTreeMap<String, bool>) -> bool {
    if let Some(answer) = answers.get(reference) {
        return *answer;
    }
    answers.insert(reference.to_string(), false);
    let answer = resolve(root, reference).is_some_and(|target| string_is_possible(root, target, answers));
    answers.insert(reference.to_string(), answer);
    answer
}

fn subschemas_mut<'a>(keyword: &str, value: &'a mut Value) -> Vec<&'a mut Value> {
    let is_group = SCHEMA_GROUP_KEYWORDS.contains(&keyword);
    if !is_group && !SCHEMA_KEYWORDS.contains(&keyword) {
        return Vec::new();
    }
    if is_group && value.is_object() {
        return value
            .as_object_mut()
            .map(|schemas| schemas.values_mut().collect())
            .unwrap_or_default();
    }
    match value {
        Value::Array(schemas) => schemas.iter_mut().collect(),
        schema => vec![schema],
    }
}

/// The JSON Pointer in a reference to the same document, or `None` for any other reference.
fn local_pointer(reference: &str) -> Option<String> {
    let pointer = percent_decoded(reference.strip_prefix('#')?)?;
    (pointer.is_empty() || pointer.starts_with('/')).then_some(pointer)
}

fn percent_decoded(text: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, tail)) = rest.split_first() {
        let digit = |index: usize| tail.get(index).and_then(|byte| char::from(*byte).to_digit(16));
        if *first == b'%'
            && let Some(high) = digit(0)
            && let Some(low) = digit(1)
        {
            decoded.push(u8::try_from(high * 16 + low).ok()?);
            rest = tail.get(2..).unwrap_or_default();
        } else {
            decoded.push(*first);
            rest = tail;
        }
    }
    String::from_utf8(decoded).ok()
}

/// The value at `pointer`, if every step on the way is a schema.
fn schema_at<'a>(root: &'a Value, pointer: &str) -> Option<&'a Value> {
    let mut schema = root;
    let mut segments = pointer.split('/').skip(1);
    while let Some(keyword) = segments.next() {
        let value = schema.get(keyword)?;
        let is_group = SCHEMA_GROUP_KEYWORDS.contains(&keyword);
        if !is_group && !SCHEMA_KEYWORDS.contains(&keyword) {
            return None;
        }
        schema = match value {
            Value::Array(schemas) => schemas.get(segments.next()?.parse::<usize>().ok()?)?,
            Value::Object(schemas) if is_group => {
                let name = segments.next()?.replace("~1", "/").replace("~0", "~");
                schemas.get(&name)?
            }
            other => other,
        };
    }
    Some(schema)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pointer_resolves_only_through_schemas() {
        let root = json!({
            "$defs": { "a/b~c": { "title": "escaped" }, "List<X>": { "title": "encoded" } },
            "items": { "anyOf": [{ "title": "item" }] },
            "default": { "properties": { "a": { "title": "data" } } },
        });
        for (reference, title) in [
            ("#/$defs/a~1b~0c", Some("escaped")),
            ("#/$defs/List%3CX%3e", Some("encoded")),
            ("#/items/anyOf/0", Some("item")),
            ("#/items/anyOf/1", None),
            ("#/default/properties/a", None),
            ("#/$defs", None),
            ("#item", None),
            ("other.json#/$defs/a", None),
        ] {
            let found = resolve(&root, reference)
                .and_then(|schema| schema.get("title"))
                .and_then(Value::as_str);
            assert_eq!(found, title, "{reference}");
        }
        assert_eq!(resolve(&root, "#"), Some(&root));
    }

    #[test]
    fn a_schema_accepts_strings_if_no_keyword_excludes_them() {
        let root = json!({
            "$defs": {
                "Text": { "type": "string" },
                "Count": { "type": "integer" },
                "Loop": { "anyOf": [{ "$ref": "#/$defs/Loop" }, { "$ref": "#/$defs/Loop" }] },
                "LoopOrText": { "anyOf": [{ "$ref": "#/$defs/LoopOrText" }, { "type": "string" }] },
            },
        });
        for (schema, expected) in [
            (json!(true), true),
            (json!(false), false),
            (json!({}), true),
            (json!({ "maxLength": 3 }), true),
            (json!({ "type": ["string", "null"] }), true),
            (json!({ "type": ["integer", "null"] }), false),
            (json!({ "anyOf": [{ "type": "integer" }, { "type": "string" }] }), true),
            (json!({ "oneOf": [{ "type": "integer" }, { "type": "null" }] }), false),
            (json!({ "allOf": [{ "type": "string" }, { "type": "integer" }] }), false),
            (json!({ "enum": [1, "a"] }), true),
            (json!({ "enum": [1, 2] }), false),
            (json!({ "const": 1 }), false),
            (json!({ "$ref": "#/$defs/Text" }), true),
            (json!({ "$ref": "#/$defs/Count" }), false),
            (json!({ "$ref": "#/$defs/Loop" }), false),
            (json!({ "$ref": "#/$defs/LoopOrText" }), true),
            (json!({ "$ref": "#/$defs/Missing" }), false),
        ] {
            assert_eq!(accepts_strings(&root, &schema), expected, "{schema}");
        }
    }
}
