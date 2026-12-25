//! JSON Schema from the representation.

use heck::ToLowerCamelCase;
use serde_json::{Map, Value, json};

use super::{union, url};
use crate::ir::{AdditionalProperties, Api, Constraints, EnumBase, Schema, Shape, Type, TypeDef};

/// The keywords that `constraints` were written as.
pub(super) fn limits(constraints: &Constraints) -> Map<String, Value> {
    let mut constraints = constraints.clone();
    // Both can apply, but some languages take only one of them. Keep the stricter one.
    if let (Some(inclusive), Some(exclusive)) = (&constraints.minimum, &constraints.exclusive_minimum) {
        if inclusive.as_f64() > exclusive.as_f64() {
            constraints.exclusive_minimum = None;
        } else {
            constraints.minimum = None;
        }
    }
    if let (Some(inclusive), Some(exclusive)) = (&constraints.maximum, &constraints.exclusive_maximum) {
        if inclusive.as_f64() < exclusive.as_f64() {
            constraints.exclusive_maximum = None;
        } else {
            constraints.maximum = None;
        }
    }
    match serde_json::to_value(constraints) {
        Ok(Value::Object(members)) => members
            .into_iter()
            .map(|(name, value)| (name.to_lower_camel_case(), value))
            .collect(),
        _ => Map::new(),
    }
}

/// How many references one schema replaces. Types that refer to each other several times would
/// otherwise make the schema grow exponentially with their number.
const MAX_REFERENCES: usize = 2_000;

/// A schema without references.
pub(super) struct Inlined {
    pub(super) schema: Map<String, Value>,
    /// Whether [`MAX_REFERENCES`] was enough. The references beyond it accept any value.
    pub(super) complete: bool,
}

/// The schema of a parameter, with every reference replaced by its target. A reference back to a type
/// that contains it accepts any value.
///
/// It never mentions null: a parameter arrives as text, which has no null, and the runtime converts
/// the text to the one `type` that the schema names.
pub(super) fn inline(api: &Api, schema: &Schema) -> Inlined {
    let mut inliner = Inliner::new(api, false);
    let schema = inliner.schema(schema);
    inliner.finish(schema)
}

/// The schema of the JSON values of `definition`, with every reference replaced as in [`inline`].
pub(super) fn component(api: &Api, definition: &TypeDef) -> Inlined {
    let mut inliner = Inliner::new(api, true);
    let schema = inliner.named(&definition.name);
    inliner.finish(schema)
}

/// `members`, or null.
fn or_null(members: Map<String, Value>) -> Map<String, Value> {
    let nothing = json!({ "type": "null" });
    let accepts_null = members.is_empty()
        || members
            .get("anyOf")
            .and_then(Value::as_array)
            .is_some_and(|variants| variants.contains(&nothing));
    if accepts_null {
        return members;
    }
    Map::from_iter([("anyOf".to_owned(), json!([members, nothing]))])
}

/// The JSON Schema of a value that fits one of `schemas`. It declares each type once, so a recursive
/// type keeps its schema.
pub(super) fn any_of<'a>(api: &'a Api, schemas: impl IntoIterator<Item = &'a Schema>) -> Value {
    let mut inliner = Inliner {
        definitions: Some(Map::new()),
        ..Inliner::new(api, true)
    };
    let variants: Vec<Value> = schemas
        .into_iter()
        .map(|schema| Value::Object(inliner.schema(schema)))
        .collect();
    let mut members = Map::from_iter([("anyOf".to_owned(), Value::Array(variants))]);
    members.extend(
        inliner
            .definitions
            .filter(|definitions| !definitions.is_empty())
            .map(|definitions| ("$defs".to_owned(), Value::Object(definitions))),
    );
    Value::Object(members)
}

struct Inliner<'a> {
    api: &'a Api,
    /// Whether a nullable schema accepts null.
    nulls: bool,
    /// The types that are being replaced.
    active: Vec<&'a str>,
    /// How many references can still be replaced.
    left: usize,
    complete: bool,
    /// The types under `$defs`, when references are kept.
    definitions: Option<Map<String, Value>>,
}

impl<'a> Inliner<'a> {
    const fn new(api: &'a Api, nulls: bool) -> Self {
        Self {
            api,
            nulls,
            active: Vec::new(),
            left: MAX_REFERENCES,
            complete: true,
            definitions: None,
        }
    }

    fn finish(self, schema: Map<String, Value>) -> Inlined {
        Inlined {
            schema,
            complete: self.complete,
        }
    }

    fn schema(&mut self, schema: &'a Schema) -> Map<String, Value> {
        let mut members = self.of_type(&schema.ty);
        // Beside the `anyOf` of a nullable component they apply as well, because null has no limits.
        members.extend(limits(&schema.facets.constraints));
        self.nullable(members, schema.facets.nullable)
    }

    fn nullable(&self, members: Map<String, Value>, nullable: bool) -> Map<String, Value> {
        if nullable && self.nulls {
            or_null(members)
        } else {
            members
        }
    }

    fn of_type(&mut self, ty: &'a Type) -> Map<String, Value> {
        let formatted = |name: &str, format: Option<&String>| {
            let mut members = Map::from_iter([("type".to_owned(), json!(name))]);
            members.extend(format.map(|format| ("format".to_owned(), json!(format))));
            members
        };
        match ty {
            Type::Any => Map::new(),
            Type::Null => formatted("null", None),
            Type::Boolean => formatted("boolean", None),
            Type::Integer { format } => formatted("integer", format.as_ref()),
            Type::Number { format } => formatted("number", format.as_ref()),
            Type::String { format } => formatted("string", format.as_ref()),
            Type::Literal { value } => Map::from_iter([("const".to_owned(), value.clone())]),
            Type::Array { items } => {
                let mut members = formatted("array", None);
                members.insert("items".to_owned(), Value::Object(self.schema(items)));
                members
            }
            Type::Map { values } => {
                let mut members = formatted("object", None);
                members.insert("additionalProperties".to_owned(), Value::Object(self.schema(values)));
                members
            }
            Type::Named { name } => self.named(name),
        }
    }

    fn named(&mut self, name: &'a str) -> Map<String, Value> {
        if self.definitions.is_some() {
            return self.reference(name);
        }
        let api = self.api;
        let Some(definition) = api.types.get(name).filter(|_| !self.active.contains(&name)) else {
            return Map::new();
        };
        let Some(left) = self.left.checked_sub(1) else {
            self.complete = false;
            return Map::new();
        };
        self.left = left;
        self.active.push(name);
        let mut members = self.definition(definition);
        self.active.pop();
        members.extend(limits(&definition.facets.constraints));
        self.nullable(members, definition.facets.nullable)
    }

    /// A `$ref` to the type, which is declared at the first reference.
    fn reference(&mut self, name: &'a str) -> Map<String, Value> {
        let api = self.api;
        let Some(definition) = api.types.get(name) else {
            return Map::new();
        };
        let is_new = self
            .definitions
            .as_mut()
            .is_some_and(|definitions| !definitions.contains_key(name));
        if is_new {
            // The entry ends a recursion. The schema replaces it below.
            self.declare(name, Map::new());
            let mut members = self.definition(definition);
            members.extend(limits(&definition.facets.constraints));
            let members = self.nullable(members, definition.facets.nullable);
            self.declare(name, members);
        }
        let name = url::segment(&name.replace('~', "~0").replace('/', "~1"));
        Map::from_iter([("$ref".to_owned(), json!(format!("#/$defs/{name}")))])
    }

    fn declare(&mut self, name: &str, members: Map<String, Value>) {
        if let Some(definitions) = &mut self.definitions {
            definitions.insert(name.to_owned(), Value::Object(members));
        }
    }

    fn definition(&mut self, definition: &'a TypeDef) -> Map<String, Value> {
        let mut members = Map::new();
        match &definition.shape {
            Shape::Struct {
                fields,
                additional_properties,
                ..
            } => {
                let properties: Map<String, Value> = fields
                    .iter()
                    .map(|field| (field.name.clone(), Value::Object(self.schema(&field.schema))))
                    .collect();
                let required: Vec<&str> = fields
                    .iter()
                    .filter(|field| field.required)
                    .map(|field| field.name.as_str())
                    .collect();
                members.insert("type".to_owned(), json!("object"));
                members.insert("properties".to_owned(), Value::Object(properties));
                members.insert("required".to_owned(), json!(required));
                match additional_properties {
                    AdditionalProperties::Unspecified | AdditionalProperties::Allowed => {}
                    AdditionalProperties::Forbidden => {
                        members.insert("additionalProperties".to_owned(), json!(false));
                    }
                    AdditionalProperties::Typed { values } => {
                        let values = self.schema(values);
                        members.insert("additionalProperties".to_owned(), Value::Object(values));
                    }
                }
            }
            Shape::Enum { base, values } => {
                let name = match base {
                    EnumBase::String => Some("string"),
                    EnumBase::Integer => Some("integer"),
                    EnumBase::Number => Some("number"),
                    EnumBase::Boolean => Some("boolean"),
                    EnumBase::Mixed => None,
                };
                members.extend(name.map(|name| ("type".to_owned(), json!(name))));
                members.insert("enum".to_owned(), json!(values));
            }
            Shape::Union {
                variants,
                discriminator,
                ..
            } => {
                let property = discriminator.as_ref().map(|discriminator| &discriminator.property);
                // Empty when the discriminator selects nothing.
                let mut tags = discriminator
                    .as_ref()
                    .and_then(|discriminator| union::tags(self.api, variants, discriminator).ok())
                    .unwrap_or_default()
                    .into_iter();
                let variants: Vec<Value> = variants
                    .iter()
                    .map(|variant| {
                        let mut variant = self.schema(variant);
                        if let (Some(property), Some(tags)) = (property, tags.next()) {
                            let tag = json!({ "enum": tags.values });
                            if let Some(Value::Object(properties)) = variant.get_mut("properties") {
                                properties.insert(property.clone(), tag);
                            } else if variant.contains_key("$ref") {
                                // It applies beside the reference.
                                let properties = Map::from_iter([(property.clone(), tag)]);
                                variant.insert("properties".to_owned(), Value::Object(properties));
                            }
                        }
                        Value::Object(variant)
                    })
                    .collect();
                members.insert("anyOf".to_owned(), Value::Array(variants));
            }
            Shape::Alias { target } => return self.of_type(target),
        }
        members
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{any_of, component, inline};
    use crate::frontend::openapi;
    use crate::ir::Shape;

    /// The first parameter of a document whose components are `schemas`.
    fn parameter(schema: &Value, schemas: &Value) -> Value {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Parameters", "version": "1" },
            "paths": { "/": { "get": {
                "parameters": [{ "name": "p", "in": "query", "schema": schema }],
                "responses": { "204": { "description": "Done" } }
            } } },
            "components": { "schemas": schemas }
        });
        let api = openapi::parse(&document.to_string()).expect("a valid document").api;
        Value::Object(inline(&api, &api.operations[0].parameters[0].schema).schema)
    }

    /// The schema of the component `name`, and whether it is complete.
    fn schema_of(name: &str, schemas: &Value) -> (Value, bool) {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Components", "version": "1" },
            "paths": {},
            "components": { "schemas": schemas }
        });
        let api = openapi::parse(&document.to_string()).expect("a valid document").api;
        let inlined = component(&api, &api.types[name]);
        (Value::Object(inlined.schema), inlined.complete)
    }

    #[test]
    fn references_and_limits_are_written_out() {
        assert_eq!(
            parameter(
                &json!({ "type": "array", "maxItems": 3, "items": { "$ref": "#/components/schemas/Slug" } }),
                &json!({ "Slug": { "type": "string", "minLength": 1, "pattern": "^a" } }),
            ),
            json!({
                "type": "array",
                "maxItems": 3,
                "items": { "type": "string", "minLength": 1, "pattern": "^a" }
            })
        );
        assert_eq!(
            parameter(
                &json!({ "$ref": "#/components/schemas/State" }),
                &json!({ "State": { "enum": [1, 2] } }),
            ),
            json!({ "type": "integer", "enum": [1, 2] })
        );
    }

    #[test]
    fn a_reference_back_accepts_any_value() {
        assert_eq!(
            parameter(
                &json!({ "$ref": "#/components/schemas/Tree" }),
                &json!({ "Tree": { "type": "object", "properties": {
                    "next": { "$ref": "#/components/schemas/Tree" }
                } } }),
            ),
            json!({ "type": "object", "properties": { "next": {} }, "required": [] })
        );
    }

    #[test]
    fn a_nullable_field_or_component_accepts_null() {
        let schemas = json!({
            "Holder": { "type": "object", "required": ["note", "slug", "slugs", "state"], "properties": {
                "note": { "type": ["string", "null"], "maxLength": 3 },
                "slug": { "$ref": "#/components/schemas/Slug" },
                "slugs": { "type": "array", "items": { "type": ["integer", "null"] } },
                "state": { "oneOf": [{ "$ref": "#/components/schemas/State" }, { "type": "null" }] }
            } },
            "Slug": { "type": ["object", "null"], "properties": { "text": { "type": "string" } } },
            "State": { "enum": ["on", "off"] }
        });
        let (holder, complete) = schema_of("Holder", &schemas);
        assert!(complete);
        let slug = json!({ "anyOf": [
            { "type": "object", "properties": { "text": { "type": "string" } }, "required": [] },
            { "type": "null" }
        ] });
        assert_eq!(
            holder["properties"],
            json!({
                "note": { "anyOf": [{ "type": "string", "maxLength": 3 }, { "type": "null" }] },
                "slug": slug,
                "slugs": { "type": "array", "items": { "anyOf": [{ "type": "integer" }, { "type": "null" }] } },
                "state": { "anyOf": [{ "type": "string", "enum": ["on", "off"] }, { "type": "null" }] }
            })
        );
        assert_eq!(schema_of("Slug", &schemas).0, slug);
    }

    /// The runtime reads `type` to convert the text of a parameter.
    #[test]
    fn a_nullable_parameter_keeps_its_type() {
        assert_eq!(
            parameter(&json!({ "type": ["integer", "null"], "minimum": 1 }), &json!({})),
            json!({ "type": "integer", "minimum": 1 })
        );
    }

    #[test]
    fn types_that_refer_to_each_other_have_a_schema_of_limited_size() {
        const TYPES: usize = 24;
        let schemas: serde_json::Map<String, Value> = (0..TYPES)
            .map(|own| {
                let properties: serde_json::Map<String, Value> = (0..TYPES)
                    .filter(|other| *other != own)
                    .map(|other| {
                        let reference = json!({ "$ref": format!("#/components/schemas/T{other}") });
                        (format!("t{other}"), reference)
                    })
                    .collect();
                (format!("T{own}"), json!({ "type": "object", "properties": properties }))
            })
            .collect();
        let (_, complete) = schema_of("T0", &Value::Object(schemas));
        assert!(!complete);
    }

    #[test]
    fn a_message_schema_keeps_recursive_and_nullable_types() {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Messages", "version": "1" },
            "paths": {},
            "components": { "schemas": {
                "Tree": { "type": "object", "properties": {
                    "label": { "type": ["string", "null"] },
                    "next": { "$ref": "#/components/schemas/Tree" }
                } }
            } }
        });
        let api = openapi::parse(&document.to_string()).expect("a valid document").api;
        let Shape::Struct { fields, .. } = &api.types["Tree"].shape else {
            panic!("not a struct");
        };
        assert_eq!(
            any_of(&api, [&fields[1].schema]),
            json!({
                "anyOf": [{ "$ref": "#/$defs/Tree" }],
                "$defs": { "Tree": {
                    "type": "object",
                    "properties": {
                        "label": { "anyOf": [{ "type": "string" }, { "type": "null" }] },
                        "next": { "$ref": "#/$defs/Tree" }
                    },
                    "required": []
                } }
            })
        );
    }

    #[test]
    fn a_message_schema_states_the_tag_of_each_variant() {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Messages", "version": "1" },
            "paths": {},
            "components": { "schemas": {
                "Cat": { "type": "object", "required": ["kind"], "properties": { "kind": { "type": "string" } } },
                "Dog": { "type": "object", "required": ["kind"], "properties": { "kind": { "type": "string" } } },
                "Pet": {
                    "oneOf": [{ "$ref": "#/components/schemas/Cat" }, { "$ref": "#/components/schemas/Dog" }],
                    "discriminator": { "propertyName": "kind" }
                },
                "Owner": { "type": "object", "properties": { "pet": { "$ref": "#/components/schemas/Pet" } } }
            } }
        });
        let api = openapi::parse(&document.to_string()).expect("a valid document").api;
        let Shape::Struct { fields, .. } = &api.types["Owner"].shape else {
            panic!("not a struct");
        };
        assert_eq!(
            any_of(&api, [&fields[0].schema])["$defs"]["Pet"],
            json!({ "anyOf": [
                { "$ref": "#/$defs/Cat", "properties": { "kind": { "enum": ["Cat"] } } },
                { "$ref": "#/$defs/Dog", "properties": { "kind": { "enum": ["Dog"] } } }
            ] })
        );
    }
}
