//! Values that fit a schema, for the requests and the messages of the generated tests.

use std::iter;

use serde_json::{Map, Number, Value, json};

use super::sample_text;
use crate::ir::{
    AdditionalProperties, Api, Constraints, Discriminator, Facets, Field, MediaType, Parameter, Schema, Shape,
    StreamMessage, Type, TypeDef,
};

/// Nesting after which a value is refused. A union can contain itself, so a type has no bound.
const MAX_DEPTH: usize = 64;
/// Items and properties after which no value is derived.
const MAX_ITEMS: usize = 64;

/// Finds a value for a schema: an example, else the default, else one that is derived from the schema.
///
/// An example that does not fit the schema is passed over. A `pattern` is not checked, because the
/// syntax is that of ECMA-262.
pub(super) struct Sampler<'a> {
    api: &'a Api,
}

impl<'a> Sampler<'a> {
    pub(super) const fn new(api: &'a Api) -> Self {
        Self { api }
    }

    /// A value for `parameter` that `is_sendable`.
    pub(super) fn parameter(&self, parameter: &'a Parameter, is_sendable: impl Fn(&Value) -> bool) -> Option<Value> {
        let schema = &parameter.schema;
        self.example(&parameter.docs.examples, schema)
            .filter(&is_sendable)
            .or_else(|| self.derive(schema, &mut Vec::new()).filter(is_sendable))
    }

    pub(super) fn body(&self, media_type: &'a MediaType, schema: &'a Schema) -> Option<Value> {
        self.example(&media_type.docs.examples, schema)
            .or_else(|| self.derive(schema, &mut Vec::new()))
    }

    pub(super) fn message(&self, message: &'a StreamMessage) -> Option<Value> {
        let schema = &message.payload;
        self.example(&message.docs.examples, schema)
            .or_else(|| self.derive(schema, &mut Vec::new()))
    }

    fn example(&self, examples: &[Value], schema: &Schema) -> Option<Value> {
        examples.iter().find(|example| self.accepts(example, schema)).cloned()
    }

    fn derive(&self, schema: &'a Schema, active: &mut Vec<&'a str>) -> Option<Value> {
        self.value(&schema.ty, schema.facets.clone(), active)
    }

    /// `active` holds the types that contain this value.
    fn value(&self, ty: &'a Type, mut facets: Facets, active: &mut Vec<&'a str>) -> Option<Value> {
        let definition = match ty {
            Type::Named { name } => Some(self.api.types.get(name)?),
            _ => None,
        };
        if let Some(definition) = definition {
            // No single value of the keywords states both, so only an example is certain to fit.
            let conflicts = facets.absorb(definition.facets.clone());
            if !conflicts.is_empty() || active.contains(&definition.name.as_str()) {
                return facets.nullable.then_some(Value::Null);
            }
        }
        let known = facets.docs.examples.iter().chain(&facets.default);
        let known = known
            .filter(|value| !value.is_null())
            .find(|value| self.fits(value, ty, &facets, 0))
            .cloned();
        if known.is_some() {
            return known;
        }
        let derived = match definition {
            None => self.of_type(ty, &facets, active),
            Some(definition) => {
                active.push(&definition.name);
                let value = match &definition.shape {
                    Shape::Alias { target } => self.value(target, facets.clone(), active),
                    shape => self.of_shape(shape, &facets.constraints, active),
                };
                active.pop();
                value
            }
        };
        derived
            .filter(|value| self.fits(value, ty, &facets, 0))
            .or_else(|| facets.nullable.then_some(Value::Null))
    }

    fn of_type(&self, ty: &'a Type, facets: &Facets, active: &mut Vec<&'a str>) -> Option<Value> {
        let constraints = &facets.constraints;
        match ty {
            Type::Any => Some(json!("string")),
            Type::Null => Some(Value::Null),
            Type::Boolean => Some(json!(true)),
            Type::Integer { .. } | Type::Number { .. } => {
                numbers(constraints).find(|value| self.fits(value, ty, facets, 0))
            }
            Type::String { format } => sample_text::text(format.as_deref(), constraints).map(Value::String),
            Type::Literal { value } => Some(value.clone()),
            Type::Array { items } => {
                let count = usize::try_from(constraints.min_items.unwrap_or(0)).ok()?.max(1);
                match self.derive(items, active) {
                    Some(item) if count <= MAX_ITEMS && constraints.max_items != Some(0) => {
                        Some(Value::Array(vec![item; count]))
                    }
                    _ => Some(json!([])),
                }
            }
            Type::Map { values } => {
                let count = constraints.min_properties.unwrap_or(0).min(MAX_ITEMS as u64);
                let value = self.derive(values, active);
                (1..=count)
                    .map(|index| Some((format!("key{index}"), value.clone()?)))
                    .collect::<Option<Map<_, _>>>()
                    .map(Value::Object)
            }
            Type::Named { .. } => None,
        }
    }

    fn of_shape(&self, shape: &'a Shape, constraints: &Constraints, active: &mut Vec<&'a str>) -> Option<Value> {
        match shape {
            Shape::Struct { fields, .. } => self.object(fields, constraints, active),
            Shape::Enum { values, .. } => values.iter().find(|value| within(value, constraints)).cloned(),
            Shape::Union {
                variants,
                discriminator,
                ..
            } => variants.iter().find_map(|variant| {
                let value = self.derive(variant, active)?;
                let tagged = tag(&value, variant, discriminator.as_ref());
                Some(tagged.filter(|tagged| self.accepts(tagged, variant)).unwrap_or(value))
            }),
            Shape::Alias { .. } => None,
        }
    }

    /// The required fields, and as many others as the constraints ask for.
    fn object(&self, fields: &'a [Field], constraints: &Constraints, active: &mut Vec<&'a str>) -> Option<Value> {
        let mut members = Map::new();
        for field in fields.iter().filter(|field| field.required) {
            members.insert(field.name.clone(), self.derive(&field.schema, active)?);
        }
        let count = usize::try_from(constraints.min_properties.unwrap_or(0)).ok()?;
        for field in fields.iter().filter(|field| !field.required) {
            if members.len() >= count {
                break;
            }
            members.extend(
                self.derive(&field.schema, active)
                    .map(|value| (field.name.clone(), value)),
            );
        }
        Some(Value::Object(members))
    }

    fn accepts(&self, value: &Value, schema: &Schema) -> bool {
        self.fits(value, &schema.ty, &schema.facets, 0)
    }

    fn fits(&self, value: &Value, ty: &Type, facets: &Facets, depth: usize) -> bool {
        if value.is_null() && facets.nullable {
            return true;
        }
        if depth > MAX_DEPTH || !within(value, &facets.constraints) {
            return false;
        }
        let fits = |value: &Value, schema: &Schema| self.fits(value, &schema.ty, &schema.facets, depth + 1);
        match ty {
            Type::Any => true,
            Type::Null => value.is_null(),
            Type::Boolean => value.is_boolean(),
            Type::Integer { format } => match format.as_deref() {
                Some("int32") => value.as_i64().is_some_and(|number| i32::try_from(number).is_ok()),
                _ => value.is_i64(),
            },
            Type::Number { .. } => value.is_number(),
            Type::String { format } => value
                .as_str()
                .is_some_and(|text| sample_text::is_well_formed(text, format.as_deref())),
            Type::Literal { value: expected } => value == expected,
            Type::Array { items } => value
                .as_array()
                .is_some_and(|values| values.iter().all(|value| fits(value, items))),
            Type::Map { values } => value
                .as_object()
                .is_some_and(|members| members.values().all(|value| fits(value, values))),
            Type::Named { name } => self
                .api
                .types
                .get(name)
                .is_some_and(|definition| self.fits_definition(value, definition, depth + 1)),
        }
    }

    fn fits_definition(&self, value: &Value, definition: &TypeDef, depth: usize) -> bool {
        let facets = &definition.facets;
        if value.is_null() && facets.nullable {
            return true;
        }
        if !within(value, &facets.constraints) {
            return false;
        }
        let fits = |value: &Value, schema: &Schema| self.fits(value, &schema.ty, &schema.facets, depth);
        match &definition.shape {
            Shape::Alias { target } => self.fits(value, target, facets, depth),
            Shape::Enum { values, .. } => values.contains(value),
            Shape::Union { variants, .. } => variants.iter().any(|variant| fits(value, variant)),
            Shape::Struct {
                fields,
                additional_properties,
                ..
            } => value.as_object().is_some_and(|members| {
                let declared = fields.iter().all(|field| {
                    members
                        .get(&field.name)
                        .map_or(!field.required, |value| fits(value, &field.schema))
                });
                let mut others = members
                    .iter()
                    .filter(|(name, _)| fields.iter().all(|field| field.name != **name));
                declared
                    && match additional_properties {
                        AdditionalProperties::Forbidden => others.next().is_none(),
                        AdditionalProperties::Typed { values } => others.all(|(_, value)| fits(value, values)),
                        AdditionalProperties::Unspecified | AdditionalProperties::Allowed => true,
                    }
            }),
        }
    }
}

/// `value` with the tag that selects `variant`.
fn tag(value: &Value, variant: &Schema, discriminator: Option<&Discriminator>) -> Option<Value> {
    let discriminator = discriminator?;
    let mapping = discriminator
        .mapping
        .iter()
        .find(|mapping| Some(mapping.type_name.as_str()) == variant.type_name())?;
    let mut members = value.as_object()?.clone();
    members.insert(discriminator.property.clone(), json!(mapping.value));
    Some(Value::Object(members))
}

/// Whether `value` keeps the limits for its JSON type. A `pattern` is not checked.
fn within(value: &Value, constraints: &Constraints) -> bool {
    let counts = |count: usize, least: Option<u64>, most: Option<u64>| {
        u64::try_from(count)
            .is_ok_and(|count| least.is_none_or(|least| count >= least) && most.is_none_or(|most| count <= most))
    };
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(number) => number.as_f64().is_none_or(|number| is_in_range(number, constraints)),
        Value::String(text) => counts(text.chars().count(), constraints.min_length, constraints.max_length),
        Value::Array(items) => {
            let is_unique = || (1..items.len()).all(|index| !items[..index].contains(&items[index]));
            counts(items.len(), constraints.min_items, constraints.max_items)
                && (!constraints.unique_items || is_unique())
        }
        Value::Object(members) => counts(members.len(), constraints.min_properties, constraints.max_properties),
    }
}

fn is_in_range(number: f64, constraints: &Constraints) -> bool {
    let holds = |limit: Option<&Number>, compare: fn(&f64, &f64) -> bool| {
        limit
            .and_then(Number::as_f64)
            .is_none_or(|limit| compare(&number, &limit))
    };
    holds(constraints.minimum.as_ref(), f64::ge)
        && holds(constraints.maximum.as_ref(), f64::le)
        && holds(constraints.exclusive_minimum.as_ref(), f64::gt)
        && holds(constraints.exclusive_maximum.as_ref(), f64::lt)
        && holds(constraints.multiple_of.as_ref(), |number, step| {
            let quotient = number / step;
            (quotient - quotient.round()).abs() < 1e-9
        })
}

/// Numbers that can keep the limits, the plainest first.
fn numbers(constraints: &Constraints) -> impl Iterator<Item = Value> {
    let limits: Vec<&Number> = [
        &constraints.minimum,
        &constraints.exclusive_minimum,
        &constraints.maximum,
        &constraints.exclusive_maximum,
        &constraints.multiple_of,
    ]
    .into_iter()
    .flatten()
    .collect();
    let whole: Vec<i64> = limits.iter().filter_map(|limit| limit.as_i64()).collect();
    let least = constraints.minimum.as_ref().or(constraints.exclusive_minimum.as_ref());
    let most = constraints.maximum.as_ref().or(constraints.exclusive_maximum.as_ref());
    let step = constraints.multiple_of.as_ref();
    let multiple = least
        .and_then(Number::as_i64)
        .zip(step.and_then(Number::as_i64))
        .and_then(|(least, step)| least.checked_div(step)?.checked_add(1)?.checked_mul(step));
    let middle = least
        .and_then(Number::as_f64)
        .zip(most.and_then(Number::as_f64))
        .map(|(least, most)| f64::midpoint(least, most));
    let near: Vec<i64> = whole
        .iter()
        .flat_map(|limit| [Some(*limit), limit.checked_add(1), limit.checked_sub(1)])
        .flatten()
        .collect();
    let exact: Vec<Value> = limits.into_iter().cloned().map(Value::Number).collect();
    iter::once(1)
        .chain(near)
        .chain(multiple)
        .chain(0..=100)
        .map(Value::from)
        .chain(middle.and_then(Number::from_f64).map(Value::Number))
        .chain(exact)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::Sampler;
    use crate::frontend::openapi;
    use crate::ir::Api;

    /// The value for a body with this schema, next to the components.
    fn sample(schema: &Value, schemas: &Value) -> Option<Value> {
        let api = api(schema, schemas);
        let media_type = &api.operations[0].request_body.as_ref().expect("a body").content[0];
        Sampler::new(&api).body(media_type, media_type.schema.as_ref().expect("a schema"))
    }

    fn api(schema: &Value, schemas: &Value) -> Api {
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Test", "version": "1" },
            "paths": { "/": { "post": {
                "requestBody": { "content": { "application/json": { "schema": schema } } },
                "responses": { "204": { "description": "Done" } }
            } } },
            "components": { "schemas": schemas }
        });
        openapi::parse(&document.to_string()).expect("a valid document").api
    }

    #[test]
    fn a_value_keeps_the_limits_of_its_type() {
        for (schema, expected) in [
            (json!({ "type": "boolean" }), json!(true)),
            (json!({ "type": "integer" }), json!(1)),
            (json!({ "type": "integer", "minimum": 10 }), json!(10)),
            (json!({ "type": "integer", "exclusiveMaximum": 0 }), json!(-1)),
            (
                json!({ "type": "integer", "minimum": 1000, "multipleOf": 7 }),
                json!(1001),
            ),
            (
                json!({ "type": "number", "exclusiveMinimum": 0, "exclusiveMaximum": 1 }),
                json!(0.5),
            ),
            (
                json!({ "type": "number", "exclusiveMinimum": 0, "maximum": 0.5 }),
                json!(0.25),
            ),
            (json!({ "type": "string" }), json!("string")),
            (json!({ "type": "string", "maxLength": 3 }), json!("str")),
            (json!({ "type": "string", "minLength": 8 }), json!("stringst")),
            (json!({ "type": "string", "pattern": "^[A-Z]{2}-\\d+$" }), json!("AA-0")),
            (
                json!({ "type": "string", "pattern": "^a+$", "minLength": 3 }),
                json!("aaa"),
            ),
            (json!({ "type": "string", "format": "date" }), json!("2026-01-01")),
            (
                json!({ "type": "array", "items": { "type": "integer" }, "minItems": 2 }),
                json!([1, 1]),
            ),
            (json!({ "const": "fixed" }), json!("fixed")),
            (json!({ "enum": ["first", "second"] }), json!("first")),
            (json!({ "type": "integer", "examples": [5], "default": 6 }), json!(5)),
            (json!({ "type": "integer", "default": 6 }), json!(6)),
            (
                json!({ "type": "string", "pattern": "^(?!b).b$", "examples": ["ab"] }),
                json!("ab"),
            ),
        ] {
            assert_eq!(sample(&schema, &json!({})), Some(expected), "{schema}");
        }
    }

    #[test]
    fn an_example_that_does_not_fit_is_passed_over() {
        for (schema, expected) in [
            (json!({ "type": "integer", "examples": ["5"] }), json!(1)),
            (json!({ "type": "integer", "examples": [50], "maximum": 9 }), json!(1)),
            (
                json!({ "type": "string", "format": "uuid", "examples": ["abc"] }),
                json!("00000000-0000-4000-8000-000000000001"),
            ),
        ] {
            assert_eq!(sample(&schema, &json!({})), Some(expected), "{schema}");
        }
    }

    #[test]
    fn an_object_has_its_required_fields() {
        let schemas = json!({
            "Address": { "type": "object", "required": ["city"], "properties": {
                "city": { "type": "string" }, "street": { "type": "string" }
            } },
            "Person": { "type": "object", "required": ["address"], "minProperties": 2, "properties": {
                "address": { "$ref": "#/components/schemas/Address" }, "age": { "type": "integer" }
            } }
        });
        assert_eq!(
            sample(&json!({ "$ref": "#/components/schemas/Person" }), &schemas),
            Some(json!({ "address": { "city": "string" }, "age": 1 }))
        );
    }

    #[test]
    fn an_optional_field_without_a_value_is_left_out() {
        let schemas = json!({
            "Node": { "type": "object", "required": ["id"], "minProperties": 2, "properties": {
                "id": { "type": "integer" },
                "code": { "type": "string", "pattern": "^(?!a).*$" },
                "next": { "$ref": "#/components/schemas/Node" },
                "tags": { "type": "array", "items": { "type": "string" }, "minItems": 2 }
            } }
        });
        assert_eq!(
            sample(&json!({ "$ref": "#/components/schemas/Node" }), &schemas),
            Some(json!({ "id": 1, "tags": ["string", "string"] }))
        );
    }

    #[test]
    fn a_variant_has_the_tag_that_selects_it() {
        let variant = json!({ "type": "object", "required": ["kind"], "properties": { "kind": { "type": "string" } } });
        let schemas = json!({ "Cat": variant, "Pet": {
            "oneOf": [{ "$ref": "#/components/schemas/Cat" }, { "type": "integer" }],
            "discriminator": { "propertyName": "kind", "mapping": { "cat": "#/components/schemas/Cat" } }
        } });
        assert_eq!(
            sample(&json!({ "$ref": "#/components/schemas/Pet" }), &schemas),
            Some(json!({ "kind": "cat" }))
        );
    }

    #[test]
    fn a_type_that_contains_itself_ends_or_has_no_value() {
        let node = |child: Value| json!({ "Node": { "type": "object", "required": ["child"], "properties": { "child": child } } });
        let schema = json!({ "$ref": "#/components/schemas/Node" });
        let list = json!({ "type": "array", "items": schema });
        assert_eq!(sample(&schema, &node(list)), Some(json!({ "child": [] })));
        assert_eq!(sample(&schema, &node(schema.clone())), None);
    }

    #[test]
    fn a_schema_without_a_derivable_value_has_none() {
        for schema in [
            json!({ "type": "integer", "minimum": 2, "maximum": 1 }),
            json!({ "type": "integer", "minimum": 5, "maximum": 7, "multipleOf": 4 }),
            json!({ "type": "string", "pattern": "^(?!a).*$" }),
            json!({ "type": "string", "format": "date", "maxLength": 3 }),
            json!({ "type": "array", "uniqueItems": true, "minItems": 2, "items": { "type": "string" } }),
        ] {
            assert_eq!(sample(&schema, &json!({})), None, "{schema}");
        }
    }
}
