//! The [`Schema`] trait, which gives the typed methods of [`RouteBuilder`](crate::RouteBuilder) the JSON Schema of
//! a type.

use std::collections::{BTreeMap, HashMap};
use std::hash::BuildHasher;

use serde_json::{Map, Value, json};

/// A type with a JSON Schema, which `RouteBuilder::request_body`, `response_body` and `params` take.
///
/// This crate implements it for `bool`, the integers, the floats, `String`, `()` and [`serde_json::Value`], and for
/// `Box`, `Option`, `Vec`, `HashMap<String, _>` and `BTreeMap<String, _>` of a type that implements it. For your own
/// types, derive `schemars::JsonSchema` and call [`impl_schema!`](crate::impl_schema), or implement the trait by hand.
///
/// A container writes the schema of its item in place. It moves the definitions of that schema, `$defs` or
/// `definitions`, to its own root, and gives an item that refers to its own root a definition.
///
/// # Examples
///
/// ```
/// use spikard::Schema;
///
/// struct Sku;
///
/// impl Schema for Sku {
///     fn json_schema() -> serde_json::Result<serde_json::Value> {
///         Ok(serde_json::json!({ "type": "string", "minLength": 8 }))
///     }
/// }
///
/// let schema = <Vec<Sku> as Schema>::json_schema()?;
/// assert_eq!(schema["items"]["minLength"], 8);
/// # Ok::<(), serde_json::Error>(())
/// ```
#[cfg_attr(alef, alef(skip))]
pub trait Schema {
    /// The JSON Schema of the type, as a document of its own.
    ///
    /// # Errors
    ///
    /// Fails when the schema cannot be written as JSON.
    fn json_schema() -> serde_json::Result<Value>;
}

/// Implement [`Schema`] for types that implement `schemars::JsonSchema`.
///
/// The macro calls `::schemars::schema_for!`, so `schemars` must be a dependency of your crate. Only `schemars` 1 is
/// tested. `schemars` 0.8 writes a tuple field as a draft-07 `items` array, which JSON Schema 2020-12 does not allow,
/// so registering a route with such a model fails. The macro takes concrete types, separated by commas.
///
/// # Examples
///
/// ```
/// use spikard::{RouteBuilder, post};
///
/// #[derive(schemars::JsonSchema)]
/// struct Order {
///     item: String,
/// }
///
/// #[derive(schemars::JsonSchema)]
/// struct Receipt {
///     total: u32,
/// }
///
/// spikard::impl_schema!(Order, Receipt);
///
/// let route: RouteBuilder = post("/orders").request_body::<Order>().response_body::<Vec<Receipt>>();
/// ```
#[macro_export]
macro_rules! impl_schema {
    ($($type:ty),+ $(,)?) => {
        $(
            impl $crate::Schema for $type {
                fn json_schema() -> $crate::__private::serde_json::Result<$crate::__private::serde_json::Value> {
                    $crate::__private::schema_value(::schemars::schema_for!($type))
                }
            }
        )+
    };
}

/// Serialize a root schema, and take the schema out of a document that wraps it.
///
/// # Errors
///
/// Returns the error of a schema that cannot be serialized to JSON.
pub fn schema_value(root: impl serde::Serialize) -> serde_json::Result<Value> {
    let value = serde_json::to_value(root)?;
    Ok(value.get("schema").cloned().unwrap_or(value))
}

/// The dialect that `schemars` 1 names.
const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";

/// The keywords that hold definitions: of JSON Schema 2020-12, and of draft 7.
const DEFINITIONS: [&str; 2] = ["$defs", "definitions"];

/// A root document with `keywords`.
fn document(title: impl Into<String>, mut keywords: Map<String, Value>) -> Value {
    keywords.insert("$schema".to_owned(), DIALECT.into());
    keywords.insert("title".to_owned(), Value::String(title.into()));
    Value::Object(keywords)
}

/// The keywords of a schema that is an object literal.
fn keywords(schema: Value) -> Map<String, Value> {
    match schema {
        Value::Object(keywords) => keywords,
        _ => Map::new(),
    }
}

/// The schema of `T`, ready to be written inside another document.
struct Embedded {
    title: String,
    schema: Value,
    /// `$defs` and `definitions`, which belong at the root of the outer document.
    definitions: Map<String, Value>,
}

fn embed<T: Schema>() -> serde_json::Result<Embedded> {
    let mut schema = T::json_schema()?;
    let mut title = "Item".to_owned();
    let mut definitions = Map::new();
    if let Value::Object(object) = &mut schema {
        if let Some(Value::String(found)) = object.remove("title") {
            title = found;
        }
        object.remove("$schema");
        // A schema with an `$id` is a resource of its own: its references resolve inside it, so it stays whole.
        if object.contains_key("$id") {
            return Ok(Embedded {
                title,
                schema,
                definitions,
            });
        }
        for keyword in DEFINITIONS {
            if let Some(found @ Value::Object(_)) = object.remove(keyword) {
                definitions.insert(keyword.to_owned(), found);
            }
        }
    }

    if refers_to_root(&schema) || definitions.values().any(refers_to_root_in_map) {
        schema = define(&title, schema, &mut definitions);
    } else if schema.as_object().is_some_and(Map::is_empty) {
        schema = Value::Bool(true);
    }

    Ok(Embedded {
        title,
        schema,
        definitions,
    })
}

/// Move `schema` into the definitions, point its references there, and return a reference to it.
fn define(title: &str, mut schema: Value, definitions: &mut Map<String, Value>) -> Value {
    let keyword = if definitions.contains_key("definitions") && !definitions.contains_key("$defs") {
        "definitions"
    } else {
        "$defs"
    };
    // Only characters that a reference needs no escape for.
    let base: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let taken = |name: &str| definitions.get(keyword).is_some_and(|found| found.get(name).is_some());
    let mut name = base.clone();
    let mut number = 1_u32;
    while taken(&name) {
        number += 1;
        name = format!("{base}{number}");
    }

    let target = format!("#/{keyword}/{name}");
    point_root_references_at(&mut schema, &target);
    for found in definitions.values_mut() {
        if let Value::Object(found) = found {
            for definition in found.values_mut() {
                point_root_references_at(definition, &target);
            }
        }
    }
    if let Value::Object(found) = definitions.entry(keyword).or_insert_with(|| Value::Object(Map::new())) {
        found.insert(name, schema);
    }
    json!({ "$ref": target })
}

/// What follows `#` in a reference to a part of the root that is not a definition.
fn root_reference(reference: &str) -> Option<&str> {
    let pointer = reference.strip_prefix('#')?;
    let definition = pointer.starts_with("/$defs/") || pointer.starts_with("/definitions/");
    (!definition && (pointer.is_empty() || pointer.starts_with('/'))).then_some(pointer)
}

/// Whether the keys of `keyword` are names of the schema author, not keywords.
fn holds_named_schemas(keyword: &str) -> bool {
    matches!(
        keyword,
        "properties" | "patternProperties" | "dependentSchemas" | "$defs" | "definitions"
    )
}

/// Whether the value of `keyword` is data, in which a `$ref` is not a reference.
fn holds_data(keyword: &str) -> bool {
    matches!(keyword, "const" | "enum" | "default" | "examples")
}

fn refers_to_root(schema: &Value) -> bool {
    match schema {
        Value::Array(schemas) => schemas.iter().any(refers_to_root),
        Value::Object(object) => object.iter().any(|(keyword, value)| match value {
            Value::String(reference) if keyword == "$ref" => root_reference(reference).is_some(),
            Value::Object(_) if holds_named_schemas(keyword) => refers_to_root_in_map(value),
            _ => !holds_data(keyword) && refers_to_root(value),
        }),
        _ => false,
    }
}

fn refers_to_root_in_map(schemas: &Value) -> bool {
    schemas
        .as_object()
        .is_some_and(|schemas| schemas.values().any(refers_to_root))
}

fn point_root_references_at(schema: &mut Value, target: &str) {
    match schema {
        Value::Array(schemas) => {
            for schema in schemas {
                point_root_references_at(schema, target);
            }
        }
        Value::Object(object) => {
            for (keyword, value) in object {
                match value {
                    Value::String(reference) if keyword == "$ref" => {
                        if let Some(pointer) = root_reference(reference) {
                            *reference = format!("{target}{pointer}");
                        }
                    }
                    Value::Object(schemas) if holds_named_schemas(keyword) => {
                        for schema in schemas.values_mut() {
                            point_root_references_at(schema, target);
                        }
                    }
                    value if !holds_data(keyword) => point_root_references_at(value, target),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// `schema`, widened to also accept `null`, written the way `schemars` writes an `Option`.
fn nullable(schema: Value) -> Map<String, Value> {
    let mut object = match schema {
        Value::Object(object) => object,
        Value::Bool(false) => return keywords(json!({ "type": "null" })),
        _ => return Map::new(),
    };

    let accepts_null = |schema: &Value| schema.get("type").is_some_and(|ty| ty == "null");
    if object.len() == 1
        && object
            .get("anyOf")
            .and_then(Value::as_array)
            .is_some_and(|any| any.iter().any(accepts_null))
    {
        return object;
    }

    if ["if", "not", "allOf", "anyOf", "oneOf", "$ref"]
        .iter()
        .any(|keyword| object.contains_key(*keyword))
    {
        return keywords(json!({ "anyOf": [object, { "type": "null" }] }));
    }

    match object.get_mut("type") {
        Some(Value::Array(types)) => {
            if !types.iter().any(|ty| ty == "null") {
                types.push("null".into());
            }
        }
        Some(ty) if ty.is_string() && ty != "null" => *ty = json!([ty.take(), "null"]),
        _ => {}
    }
    if let Some(constant) = object.remove("const") {
        if constant.is_null() {
            object.insert("const".to_owned(), constant);
        } else {
            object.insert("enum".to_owned(), json!([constant, null]));
        }
    } else if let Some(Value::Array(values)) = object.get_mut("enum")
        && !values.contains(&Value::Null)
    {
        values.push(Value::Null);
    }
    object
}

/// The document of a container of `T`. `write` gets the schema of `T` and returns the keywords of the container.
fn container<T: Schema>(prefix: &str, write: impl FnOnce(Value) -> Map<String, Value>) -> serde_json::Result<Value> {
    let Embedded {
        title,
        schema,
        definitions,
    } = embed::<T>()?;
    let mut keywords = write(schema);
    keywords.extend(definitions);
    Ok(document(format!("{prefix}_{title}"), keywords))
}

macro_rules! primitive {
    ($($type:ty => $title:literal, $schema:tt;)+) => {
        $(
            impl Schema for $type {
                fn json_schema() -> serde_json::Result<Value> {
                    Ok(document($title, keywords(json!($schema))))
                }
            }
        )+
    };
}

primitive! {
    bool => "boolean", { "type": "boolean" };
    String => "string", { "type": "string" };
    () => "null", { "type": "null" };
    Value => "AnyValue", {};
    f32 => "float", { "type": "number", "format": "float" };
    f64 => "double", { "type": "number", "format": "double" };
    i8 => "int8", { "type": "integer", "format": "int8", "minimum": i8::MIN, "maximum": i8::MAX };
    i16 => "int16", { "type": "integer", "format": "int16", "minimum": i16::MIN, "maximum": i16::MAX };
    i32 => "int32", { "type": "integer", "format": "int32" };
    i64 => "int64", { "type": "integer", "format": "int64" };
    i128 => "int128", { "type": "integer", "format": "int128" };
    isize => "int", { "type": "integer", "format": "int" };
    u8 => "uint8", { "type": "integer", "format": "uint8", "minimum": u8::MIN, "maximum": u8::MAX };
    u16 => "uint16", { "type": "integer", "format": "uint16", "minimum": u16::MIN, "maximum": u16::MAX };
    u32 => "uint32", { "type": "integer", "format": "uint32", "minimum": 0 };
    u64 => "uint64", { "type": "integer", "format": "uint64", "minimum": 0 };
    u128 => "uint128", { "type": "integer", "format": "uint128", "minimum": 0 };
    usize => "uint", { "type": "integer", "format": "uint", "minimum": 0 };
}

impl<T: Schema> Schema for Box<T> {
    fn json_schema() -> serde_json::Result<Value> {
        T::json_schema()
    }
}

impl<T: Schema> Schema for Option<T> {
    fn json_schema() -> serde_json::Result<Value> {
        container::<T>("Nullable", nullable)
    }
}

impl<T: Schema> Schema for Vec<T> {
    fn json_schema() -> serde_json::Result<Value> {
        container::<T>("Array_of", |items| keywords(json!({ "type": "array", "items": items })))
    }
}

impl<T: Schema> Schema for BTreeMap<String, T> {
    fn json_schema() -> serde_json::Result<Value> {
        container::<T>("Map_of", |values| {
            keywords(json!({ "type": "object", "additionalProperties": values }))
        })
    }
}

impl<T: Schema, S: BuildHasher> Schema for HashMap<String, T, S> {
    fn json_schema() -> serde_json::Result<Value> {
        <BTreeMap<String, T> as Schema>::json_schema()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of<T: Schema>() -> Value {
        T::json_schema().expect("the schema serializes")
    }

    macro_rules! same_as_schemars {
        ($($type:ty),+ $(,)?) => {
            $(assert_eq!(of::<$type>(), schemars::schema_for!($type).to_value(), "{}", stringify!($type));)+
        };
    }

    #[test]
    fn the_std_types_have_the_schema_that_schemars_writes() {
        same_as_schemars!(
            bool,
            String,
            (),
            Value,
            f32,
            f64,
            i8,
            i16,
            i32,
            i64,
            i128,
            isize,
            u8,
            u16,
            u32,
            u64,
            u128,
            usize,
        );
    }

    #[test]
    fn the_containers_of_std_types_have_the_schema_that_schemars_writes() {
        same_as_schemars!(
            Box<u8>,
            Option<u8>,
            Option<String>,
            Option<Value>,
            Option<()>,
            Option<Option<u8>>,
            Option<Vec<u8>>,
            Vec<String>,
            Vec<Value>,
            Vec<Vec<u32>>,
            Vec<Option<bool>>,
            BTreeMap<String, u8>,
            BTreeMap<String, Value>,
            HashMap<String, Vec<f32>>,
        );
    }

    #[derive(schemars::JsonSchema)]
    #[allow(dead_code, reason = "only the schema is used")]
    struct Tag {
        name: String,
    }

    #[derive(schemars::JsonSchema)]
    #[allow(dead_code, reason = "only the schema is used")]
    struct Node {
        tag: Tag,
        children: Vec<Self>,
    }

    crate::impl_schema!(Tag, Node);

    #[test]
    fn the_macro_writes_the_schema_of_schemars() {
        assert_eq!(of::<Node>(), schemars::schema_for!(Node).to_value());
    }

    #[test]
    fn a_container_moves_the_definitions_to_its_root() {
        let schema = of::<Vec<Vec<Node>>>();

        assert!(schema["items"]["items"].get("$defs").is_none(), "{schema}");
        assert!(schema["$defs"]["Tag"].is_object(), "{schema}");
    }

    #[test]
    fn an_item_that_refers_to_its_root_gets_a_definition() {
        let schema = of::<Vec<Node>>();

        assert_eq!(schema["items"], json!({ "$ref": "#/$defs/Node" }));
        assert_eq!(
            schema["$defs"]["Node"]["properties"]["children"]["items"],
            json!({ "$ref": "#/$defs/Node" })
        );
    }

    #[test]
    fn an_optional_recursive_item_accepts_null() {
        let schema = of::<Option<Node>>();

        assert_eq!(schema["anyOf"], json!([{ "$ref": "#/$defs/Node" }, { "type": "null" }]));
    }

    struct Draft7;

    impl Schema for Draft7 {
        fn json_schema() -> serde_json::Result<Value> {
            Ok(json!({
                "title": "Draft 7",
                "type": "object",
                "properties": { "next": { "$ref": "#" }, "default": { "$ref": "#/definitions/Leaf" } },
                "definitions": {
                    "Draft_7": { "type": "string" },
                    "Leaf": { "$ref": "#/properties/next" }
                }
            }))
        }
    }

    struct Resource;

    impl Schema for Resource {
        fn json_schema() -> serde_json::Result<Value> {
            Ok(json!({
                "$id": "https://example.invalid/model",
                "type": "object",
                "properties": { "name": { "$ref": "#/$defs/Name" } },
                "$defs": { "Name": { "type": "string" } }
            }))
        }
    }

    #[test]
    fn a_schema_with_an_id_keeps_its_definitions() {
        let schema = of::<Vec<Resource>>();

        assert_eq!(schema["items"]["$defs"]["Name"], json!({ "type": "string" }));
        assert!(schema.get("$defs").is_none());

        let validator = spikard_core::SchemaValidator::new(schema).expect("the schema compiles");
        assert!(validator.validate(&json!([{ "name": "ok" }])).is_ok());
        assert!(validator.validate(&json!([{ "name": 1 }])).is_err());
    }

    #[test]
    fn an_option_keeps_a_null_constant_and_widens_a_not() {
        assert_eq!(
            Value::Object(nullable(json!({ "const": null }))),
            json!({ "const": null })
        );
        assert_eq!(
            Value::Object(nullable(json!({ "not": { "type": "null" } }))),
            json!({ "anyOf": [{ "not": { "type": "null" } }, { "type": "null" }] })
        );
    }

    #[test]
    #[allow(clippy::zero_sized_map_values, reason = "only the schema of the map is used")]
    fn a_name_that_is_taken_gets_a_number() {
        let schema = of::<BTreeMap<String, Draft7>>();

        assert_eq!(
            schema["additionalProperties"],
            json!({ "$ref": "#/definitions/Draft_72" })
        );
        assert_eq!(
            schema["definitions"]["Draft_72"]["properties"]["next"],
            json!({ "$ref": "#/definitions/Draft_72" })
        );
        assert_eq!(
            schema["definitions"]["Leaf"],
            json!({ "$ref": "#/definitions/Draft_72/properties/next" })
        );
    }

    #[test]
    fn a_wrapped_schema_is_taken_out() {
        let wrapped = json!({ "schema": { "type": "string" } });

        assert_eq!(
            schema_value(wrapped).expect("the value serializes"),
            json!({ "type": "string" })
        );
    }
}
