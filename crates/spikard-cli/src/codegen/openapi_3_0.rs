//! The `openapiv3` model of a document, for the PHP and Elixir generators.
//!
//! That model has the schemas of `OpenAPI` 3.0 and refuses a document with the spelling of 3.1, so what
//! 3.1 spells differently is rewritten first: `type` arrays, `const`, numeric exclusive bounds and
//! boolean schemas. A document for 3.0 stays as it is.

use anyhow::{Context, Result, anyhow};
use openapiv3::OpenAPI;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, Serializer};
use serde_json::Number;
use std::cmp::Ordering;
use std::fmt;

/// The members of a path item that are operations.
const METHODS: [&str; 8] = ["get", "put", "post", "delete", "options", "head", "patch", "trace"];

/// The members whose keys are names that the document chooses. `parameters` is a list outside the
/// components.
const NAMED: [&str; 9] = [
    "callbacks",
    "content",
    "encoding",
    "headers",
    "parameters",
    "pathItems",
    "paths",
    "requestBodies",
    "responses",
];

/// Parse an `OpenAPI` 3.0 or 3.1 document in JSON or YAML.
pub(super) fn parse(text: &str) -> Result<OpenAPI> {
    // OpenAPI requires YAML 1.2, where `on` and `no` are strings.
    let options = serde_saphyr::options! { strict_booleans: true };
    let mut document: Node = serde_json::from_str(text)
        .or_else(|_| serde_saphyr::from_str_with_options(text, options))
        .context("Failed to parse as JSON or YAML")?;
    if let Node::Object(members) = &mut document {
        convert_document(members);
    }
    let converted = serde_json::to_string(&document).context("Failed to write the document as OpenAPI 3.0")?;
    serde_json::from_str(&converted).map_err(|error| {
        // The position is one in `converted`, which the user does not have.
        let message = error.to_string();
        let cause = message.rsplit_once(" at line ").map_or(&*message, |(cause, _)| cause);
        anyhow!("The generator cannot read the document: {cause}")
    })
}

fn convert_document(document: &mut Object) {
    if document.get("paths").is_none() {
        document.set("paths", Node::Object(Object::default()));
    }
    // `openapiv3` has no such scheme, because it is new in 3.1. The generators read no scheme.
    if let Some(Node::Object(components)) = document.get_mut("components")
        && let Some(Node::Object(schemes)) = components.get_mut("securitySchemes")
    {
        schemes
            .0
            .retain(|(_, scheme)| !matches!(scheme, Node::Object(scheme) if scheme.is("type", "mutualTLS")));
    }
    convert_members(document);
}

/// Convert the schemas below `node`, which is not a schema itself.
fn convert(node: &mut Node) {
    if let Node::Object(members) = node {
        convert_members(members);
    } else {
        node.children().for_each(convert);
    }
}

fn convert_members(members: &mut Object) {
    for (key, member) in &mut members.0 {
        match key.as_str() {
            "schema" => convert_schema(member),
            "schemas" => member.children().for_each(convert_schema),
            // Their values can look like anything.
            "example" | "examples" | "links" | "securitySchemes" => {}
            key if key.starts_with("x-") => {}
            key if NAMED.contains(&key) => member.children().for_each(convert),
            key => {
                if METHODS.contains(&key)
                    && let Node::Object(operation) = member
                    && operation.get("responses").is_none()
                {
                    operation.set("responses", Node::Object(Object::default()));
                }
                convert(member);
            }
        }
    }
}

fn convert_schema(schema: &mut Node) {
    match schema {
        Node::Bool(accepts) => {
            let mut keywords = Object::default();
            if !*accepts {
                keywords.set("not", Node::Object(Object::default()));
            }
            *schema = Node::Object(keywords);
        }
        Node::Object(keywords) => convert_keywords(keywords),
        _ => {}
    }
}

fn convert_keywords(keywords: &mut Object) {
    // With `prefixItems`, `items` describes only the rest of the list.
    if keywords.get("prefixItems").is_some() {
        keywords.remove("items");
    }
    for (keyword, member) in &mut keywords.0 {
        match (keyword.as_str(), member) {
            ("items" | "not", member) => convert_schema(member),
            // `true` and `false` are values of this keyword in 3.0 as well.
            ("additionalProperties", member) if matches!(member, Node::Object(_)) => convert_schema(member),
            ("properties" | "allOf" | "anyOf" | "oneOf", member) => member.children().for_each(convert_schema),
            _ => {}
        }
    }
    if let Some(value) = keywords.remove("const") {
        keywords.set("enum", Node::Array(vec![value]));
    }
    convert_bound(keywords, "exclusiveMinimum", "minimum", Ordering::Greater);
    convert_bound(keywords, "exclusiveMaximum", "maximum", Ordering::Less);
    convert_types(keywords);
}

/// Replace the number of `exclusive` with a flag for `bound`, which 3.0 has instead.
///
/// `tighter` is how the inclusive bound compares with the exclusive one if only the former matters.
fn convert_bound(keywords: &mut Object, exclusive: &str, bound: &str, tighter: Ordering) {
    let Some(Node::Number(limit)) = keywords.get(exclusive) else {
        return;
    };
    let limit = limit.clone();
    let inclusive = match keywords.get(bound) {
        Some(Node::Number(inclusive)) => inclusive.as_f64(),
        _ => None,
    };
    let is_inclusive = inclusive
        .zip(limit.as_f64())
        .is_some_and(|(inclusive, limit)| inclusive.partial_cmp(&limit) == Some(tighter));
    if is_inclusive {
        keywords.remove(exclusive);
    } else {
        keywords.set(bound, Node::Number(limit));
        keywords.set(exclusive, Node::Bool(true));
    }
}

/// Replace a `type` array: `null` becomes `nullable`, and several other types become an `anyOf`.
fn convert_types(keywords: &mut Object) {
    if !matches!(keywords.get("type"), Some(Node::Array(_))) {
        return;
    }
    let Some(Node::Array(mut types)) = keywords.remove("type") else {
        return;
    };
    let is_null = |name: &Node| matches!(name, Node::String(name) if name == "null");
    let accepts_null = types.iter().any(is_null);
    if types.len() > 1 && accepts_null && types.iter().filter(|name| !is_null(name)).count() == 1 {
        types.retain(|name| !is_null(name));
        // An `enum` without null refuses it, whatever the type says.
        let enum_refuses_null = matches!(keywords.get("enum"), Some(Node::Array(values))
            if !values.iter().any(|value| matches!(value, Node::Null)));
        if !enum_refuses_null {
            keywords.set("nullable", Node::Bool(true));
        }
    }
    if types.len() < 2 {
        if let Some(only) = types.pop() {
            keywords.set("type", only);
        }
        return;
    }
    let variants = types.into_iter().map(|name| Node::member("type", name)).collect();
    if keywords.get("anyOf").is_none() {
        keywords.set("anyOf", Node::Array(variants));
        return;
    }
    let types = Node::member("anyOf", Node::Array(variants));
    if let Some(Node::Array(members)) = keywords.get_mut("allOf") {
        members.push(types);
    } else {
        keywords.set("allOf", Node::Array(vec![types]));
    }
}

/// A JSON or YAML value. Unlike `serde_json::Value` it keeps the order of the document, which the
/// generated code follows.
enum Node {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Self>),
    Object(Object),
}

#[derive(Default)]
struct Object(Vec<(String, Node)>);

impl Node {
    /// An object with one member.
    fn member(key: &str, value: Self) -> Self {
        Self::Object(Object(vec![(key.to_owned(), value)]))
    }

    /// The items of an array or the values of an object.
    fn children(&mut self) -> impl Iterator<Item = &mut Self> {
        let (items, members): (&mut [Self], &mut [(String, Self)]) = match self {
            Self::Array(items) => (items, &mut []),
            Self::Object(Object(members)) => (&mut [], members),
            _ => (&mut [], &mut []),
        };
        items.iter_mut().chain(members.iter_mut().map(|(_, value)| value))
    }
}

impl Object {
    fn get(&self, key: &str) -> Option<&Node> {
        self.0.iter().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Node> {
        self.0.iter_mut().find(|(name, _)| name == key).map(|(_, value)| value)
    }

    fn is(&self, key: &str, text: &str) -> bool {
        matches!(self.get(key), Some(Node::String(value)) if value == text)
    }

    /// Replace the member `key`, or add it at the end.
    fn set(&mut self, key: &str, value: Node) {
        if let Some(member) = self.get_mut(key) {
            *member = value;
        } else {
            self.0.push((key.to_owned(), value));
        }
    }

    fn remove(&mut self, key: &str) -> Option<Node> {
        let index = self.0.iter().position(|(name, _)| name == key)?;
        Some(self.0.remove(index).1)
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Number(value) => value.serialize(serializer),
            Self::String(value) => serializer.serialize_str(value),
            Self::Array(items) => serializer.collect_seq(items),
            Self::Object(Object(members)) => serializer.collect_map(members.iter().map(|(key, value)| (key, value))),
        }
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NodeVisitor)
    }
}

struct NodeVisitor;

impl<'de> Visitor<'de> for NodeVisitor {
    type Value = Node;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON or YAML value")
    }

    fn visit_unit<E>(self) -> Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_none<E>(self) -> Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Node, D::Error> {
        Node::deserialize(deserializer)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Node, E> {
        Ok(Node::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Node, E> {
        Ok(Node::Number(value.into()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Node, E> {
        Ok(Node::Number(value.into()))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Node, E> {
        Number::from_f64(value)
            .map(Node::Number)
            .ok_or_else(|| E::custom("a number must be finite"))
    }

    fn visit_str<E>(self, value: &str) -> Result<Node, E> {
        Ok(Node::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Node, E> {
        Ok(Node::String(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> Result<Node, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = access.next_element()? {
            items.push(item);
        }
        Ok(Node::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Node, A::Error> {
        let mut members = Vec::new();
        while let Some(member) = access.next_entry::<String, Node>()? {
            members.push(member);
        }
        Ok(Node::Object(Object(members)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document with `schemas` as its components.
    fn document(schemas: &str) -> OpenAPI {
        let text =
            format!("{{ openapi: 3.1.0, info: {{ title: T, version: '1' }}, components: {{ schemas: {schemas} }} }}");
        parse(&text).expect("the document is read")
    }

    #[test]
    fn the_spelling_of_3_1_means_what_that_of_3_0_does() {
        for (new, old) in [
            ("{ type: [string, 'null'] }", "{ type: string, nullable: true }"),
            ("{ type: [string] }", "{ type: string }"),
            ("{ type: ['null'] }", "{ type: 'null' }"),
            (
                "{ type: [string, 'null'], enum: [a, null] }",
                "{ type: string, enum: [a, null], nullable: true }",
            ),
            ("{ type: [string, 'null'], enum: [a] }", "{ type: string, enum: [a] }"),
            (
                "{ type: [string, integer, 'null'] }",
                "{ anyOf: [{ type: string }, { type: integer }, { type: 'null' }] }",
            ),
            (
                "{ type: [string, integer], anyOf: [{ enum: [a, 1] }] }",
                "{ anyOf: [{ enum: [a, 1] }], allOf: [{ anyOf: [{ type: string }, { type: integer }] }] }",
            ),
            ("{ type: string, const: a }", "{ type: string, enum: [a] }"),
            (
                "{ type: number, exclusiveMinimum: 0, exclusiveMaximum: 9 }",
                "{ type: number, minimum: 0, exclusiveMinimum: true, maximum: 9, exclusiveMaximum: true }",
            ),
            (
                "{ type: integer, minimum: 5, exclusiveMinimum: 0 }",
                "{ type: integer, minimum: 5 }",
            ),
            (
                "{ type: integer, maximum: 5, exclusiveMaximum: 5 }",
                "{ type: integer, maximum: 5, exclusiveMaximum: true }",
            ),
            ("{ type: array, items: true }", "{ type: array, items: {} }"),
            ("{ type: array, items: false }", "{ type: array, items: { not: {} } }"),
            (
                "{ type: array, prefixItems: [{ type: string }], items: false }",
                "{ type: array }",
            ),
            (
                "{ properties: { const: { type: [boolean, 'null'] } }, additionalProperties: { const: 1 } }",
                "{ properties: { const: { type: boolean, nullable: true } }, additionalProperties: { enum: [1] } }",
            ),
        ] {
            let (new, old) = (format!("{{ A: {new} }}"), format!("{{ A: {old} }}"));
            assert_eq!(document(&new), document(&old), "{new}");
        }
    }

    #[test]
    fn schemas_outside_the_components_are_converted_and_examples_are_not() {
        let spec = parse(
            r#"
openapi: 3.1.0
info: { title: Notes, version: 1.0.0 }
paths:
  /notes:
    parameters:
      - { name: page, in: query, schema: { type: integer, exclusiveMinimum: 0 } }
    get:
      operationId: getNote
    post:
      operationId: addNote
      requestBody:
        content:
          application/json:
            schema: { type: [string, "null"] }
            example: { schema: { const: 1 } }
      responses:
        200:
          description: Added
          headers:
            schema: { schema: { type: [string, "null"] } }
"#,
        )
        .expect("the document is read");
        let written = serde_json::to_value(&spec).expect("the model is JSON");
        let nullable = serde_json::json!({ "type": "string", "nullable": true });
        let item = &written["paths"]["/notes"];
        assert_eq!(item["parameters"][0]["schema"]["exclusiveMinimum"], true);
        let media = &item["post"]["requestBody"]["content"]["application/json"];
        assert_eq!(media["schema"], nullable);
        assert_eq!(media["example"], serde_json::json!({ "schema": { "const": 1 } }));
        assert_eq!(
            item["post"]["responses"]["200"]["headers"]["schema"]["schema"],
            nullable
        );
    }

    #[test]
    fn the_order_of_the_document_is_kept() {
        let spec = document("{ Zebra: { type: string }, Ant: { type: string }, Mole: { type: string } }");
        let components = spec.components.expect("components");
        let names: Vec<&str> = components.schemas.keys().map(String::as_str).collect();
        assert_eq!(names, ["Zebra", "Ant", "Mole"]);
    }

    #[test]
    fn a_document_without_paths_or_with_mutual_tls_is_read() {
        let spec = parse(
            "{ openapi: 3.1.0, info: { title: T, version: '1' }, components: { securitySchemes: \
             { cert: { type: mutualTLS }, basic: { type: http, scheme: basic } } } }",
        )
        .expect("the document is read");
        assert!(spec.paths.paths.is_empty());
        let schemes = spec.components.expect("components").security_schemes;
        assert_eq!(schemes.keys().collect::<Vec<_>>(), ["basic"]);
    }

    #[test]
    fn an_error_names_no_position_of_the_converted_document() {
        let error = parse("{ openapi: 3.1.0, info: { title: T }, paths: {} }").expect_err("the version is missing");
        let message = error.to_string();
        assert!(message.contains("missing field `version`"), "{message}");
        assert!(!message.contains("line"), "{message}");
    }
}
