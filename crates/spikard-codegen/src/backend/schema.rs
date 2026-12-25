//! JSON Schema from the representation.

use heck::ToLowerCamelCase;
use serde_json::{Map, Value, json};

use super::union;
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

/// `schema` with every reference replaced by its target. A reference back to a type that contains it
/// accepts any value.
pub(super) fn inline(api: &Api, schema: &Schema) -> Map<String, Value> {
    Inliner {
        api,
        active: Vec::new(),
    }
    .schema(schema)
}

/// The schema of `definition`, with every reference replaced as in [`inline`].
pub(super) fn component(api: &Api, definition: &TypeDef) -> Map<String, Value> {
    Inliner {
        api,
        active: Vec::new(),
    }
    .named(&definition.name)
}

struct Inliner<'a> {
    api: &'a Api,
    /// The types that are being replaced.
    active: Vec<&'a str>,
}

impl<'a> Inliner<'a> {
    fn schema(&mut self, schema: &'a Schema) -> Map<String, Value> {
        let mut members = self.of_type(&schema.ty);
        members.extend(limits(&schema.facets.constraints));
        members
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
        let api = self.api;
        let Some(definition) = api.types.get(name).filter(|_| !self.active.contains(&name)) else {
            return Map::new();
        };
        self.active.push(name);
        let mut members = self.definition(definition);
        self.active.pop();
        members.extend(limits(&definition.facets.constraints));
        members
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
                        if let (Some(property), Some(tags)) = (property, tags.next())
                            && let Some(Value::Object(properties)) = variant.get_mut("properties")
                        {
                            properties.insert(property.clone(), json!({ "enum": tags.values }));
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

    use super::inline;
    use crate::frontend::openapi;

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
        Value::Object(inline(&api, &api.operations[0].parameters[0].schema))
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
}
