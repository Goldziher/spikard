//! From the validators of a route to the schemas of its tool.

mod reference;

use super::ToolError;
use super::arguments::{FlattenedBody, InputPlan, ParameterKind, PlannedParameter, ScalarKind};
use crate::parameters::{ParameterSource, ParameterValidator};
use crate::router::Route;
use crate::validation::SchemaValidator;
use reference::{Relocation, Targets, accepts_strings, resolve};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// Headers that are never in a tool schema, by the name that a request has: they carry credentials, or the transport
/// sets them.
const HIDDEN_HEADERS: [&str; 9] = [
    "authorization",
    "connection",
    "content-length",
    "content-type",
    "cookie",
    "host",
    "proxy-authorization",
    "set-cookie",
    "transfer-encoding",
];

/// Keywords that the root of a parameter schema and of a flattened body may have. Any other one applies to all members
/// at once, so it cannot stay beside other members.
const PLAIN_ROOT_KEYWORDS: [&str; 8] = [
    "$defs",
    "$schema",
    "additionalProperties",
    "description",
    "properties",
    "required",
    "title",
    "type",
];

/// Parameters that carry a configured API key.
#[derive(Debug, Clone, Copy)]
pub(super) struct Credentials<'a> {
    /// Header names in lower case, to compare with the lookup key of a parameter
    pub(super) headers: &'a [&'a str],
    /// Query parameter names, spelled as configured
    pub(super) query: &'a [&'a str],
}

/// The schema of the arguments, and the plan that maps them to a request.
#[derive(Debug)]
pub(super) struct ToolInput {
    pub(super) schema: Value,
    pub(super) plan: InputPlan,
}

/// The schema of the result.
#[derive(Debug)]
pub(super) struct ToolOutput {
    pub(super) schema: Value,
    /// Whether the schema of the route is under `result`
    pub(super) is_wrapped: bool,
}

/// The parameters of one part that the tool shows.
struct Part<'a> {
    /// Name of the part in an error
    noun: &'static str,
    /// Name of the part in the nested form
    property: &'static str,
    parameters: Vec<PlannedParameter>,
    members: Map<String, Value>,
    required: Vec<Value>,
    /// The parameter schema of the route, which the references of `members` point into
    root: &'a Value,
}

impl Part<'_> {
    /// Move the references of the members to below `prefix`. Returns the `$defs` that they need.
    fn relocate(&mut self, prefix: &str) -> Result<Option<Value>, String> {
        let relocation = Relocation {
            root: self.root,
            prefix,
            targets: Targets::Definitions,
        };
        let mut has_reference = false;
        for member in self.members.values_mut() {
            has_reference |= relocation.apply(member)?;
        }
        if !has_reference {
            return Ok(None);
        }
        let mut definitions = self.root.get("$defs").cloned().unwrap_or_else(|| json!({}));
        for definition in definitions.as_object_mut().into_iter().flat_map(Map::values_mut) {
            relocation.apply(definition)?;
        }
        Ok(Some(definitions))
    }
}

/// Derive the input schema of `route`, whose method and path are `label`.
///
/// The parts come from `ParameterValidator::part_schema`, which has only the declared members. The keywords beside
/// `properties` that apply to every part, such as `$defs`, are in `ParameterValidator::schema`.
pub(super) fn input(
    route: &Route,
    label: &str,
    flatten: bool,
    credentials: Credentials<'_>,
) -> Result<ToolInput, ToolError> {
    let parts = match &route.parameter_validator {
        Some(validator) => parts(validator, label, credentials)?,
        None => Vec::new(),
    };
    let body = route.request_validator.as_deref().map(SchemaValidator::schema);
    if flatten {
        flattened(parts, body, label)
    } else {
        nested(parts, body, label)
    }
}

/// Derive the output schema of `route`, whose method and path are `label`. `None` without a response schema.
pub(super) fn output(route: &Route, label: &str) -> Result<Option<ToolOutput>, ToolError> {
    let Some(validator) = &route.response_validator else {
        return Ok(None);
    };
    let declared = validator.schema();
    if is_object_schema(declared) {
        return Ok(Some(ToolOutput {
            schema: declared.clone(),
            is_wrapped: false,
        }));
    }
    let mut result = declared.clone();
    Relocation {
        root: declared,
        prefix: "/properties/result",
        targets: Targets::Any,
    }
    .apply(&mut result)
    .map_err(|reason| unsupported(label, "response", reason))?;
    Ok(Some(ToolOutput {
        schema: json!({ "type": "object", "properties": { "result": result }, "required": ["result"] }),
        is_wrapped: true,
    }))
}

fn unsupported(label: &str, part: &'static str, reason: String) -> ToolError {
    ToolError::UnsupportedSchema {
        route: label.to_string(),
        part,
        reason,
    }
}

/// Whether the type of `schema`, or of the schema that its root `$ref` names, is exactly `object`.
fn is_object_schema(schema: &Value) -> bool {
    let mut followed = BTreeSet::new();
    let mut current = schema;
    loop {
        if current.get("type").and_then(Value::as_str) == Some("object") {
            return true;
        }
        let Some(reference) = current.get("$ref").and_then(Value::as_str) else {
            return false;
        };
        let Some(target) = resolve(schema, reference).filter(|_| followed.insert(reference)) else {
            return false;
        };
        current = target;
    }
}

/// The path, query and header parameters that the tool shows. A part without one is left out.
fn parts<'a>(
    validator: &'a ParameterValidator,
    label: &str,
    credentials: Credentials<'_>,
) -> Result<Vec<Part<'a>>, ToolError> {
    let root = validator.schema();
    let mut keywords = root.as_object().into_iter().flat_map(Map::keys);
    if let Some(keyword) = keywords.find(|keyword| !PLAIN_ROOT_KEYWORDS.contains(&keyword.as_str())) {
        let reason = format!("`{keyword}` beside `properties` applies to all parameters at once");
        return Err(unsupported(label, "parameter", reason));
    }

    let mut parts = Vec::new();
    for (source, noun, property) in [
        (ParameterSource::Path, "path", "path"),
        (ParameterSource::Query, "query", "query"),
        (ParameterSource::Header, "header", "headers"),
    ] {
        let mut part = Part {
            noun,
            property,
            parameters: Vec::new(),
            members: Map::new(),
            required: Vec::new(),
            root,
        };
        let required = validator
            .part_schema(source)
            .and_then(|schema| schema.get("required"))
            .and_then(Value::as_array);
        for (name, key, schema) in validator.part_members(source) {
            if is_hidden(source, key, credentials) {
                continue;
            }
            if part.parameters.iter().any(|parameter| parameter.key == key) {
                return Err(unsupported(label, noun, format!("two parameters read `{key}`")));
            }
            let mut member = schema.clone();
            let kind = project_parameter(root, source, &mut member)
                .map_err(|reason| unsupported(label, noun, format!("`{name}`: {reason}")))?;
            part.parameters.push(PlannedParameter {
                source,
                name: name.to_string(),
                key: key.to_string(),
                kind,
            });
            part.members.insert(name.to_string(), member);
            // No URL leaves out a placeholder, whatever the schema says. ~keep
            if source == ParameterSource::Path
                || required.is_some_and(|required| required.iter().any(|entry| entry == name))
            {
                part.required.push(Value::from(name));
            }
        }
        if !part.parameters.is_empty() {
            parts.push(part);
        }
    }
    Ok(parts)
}

/// Whether the tool must not show the parameter that reads `key`.
fn is_hidden(source: ParameterSource, key: &str, credentials: Credentials<'_>) -> bool {
    match source {
        ParameterSource::Path => false,
        ParameterSource::Query => credentials.query.contains(&key),
        ParameterSource::Header => {
            HIDDEN_HEADERS.contains(&key)
                || credentials
                    .headers
                    .iter()
                    .any(|header| header.eq_ignore_ascii_case(key))
        }
        ParameterSource::Cookie => true,
    }
}

/// Limit `schema` to the values that a request can carry in `source`, and say how the validator reads them.
fn project_parameter(root: &Value, source: ParameterSource, schema: &mut Value) -> Result<ParameterKind, String> {
    if schema.get("type").and_then(Value::as_str) == Some("array") {
        return project_array(root, source, schema).map(ParameterKind::Array);
    }
    let kind = project_scalar(root, schema)?;
    if source == ParameterSource::Path
        && kind == ScalarKind::String
        && let Some(keywords) = schema.as_object_mut()
    {
        // A router matches no empty segment. ~keep
        let has_minimum = keywords
            .get("minLength")
            .and_then(Value::as_f64)
            .is_some_and(|minimum| minimum >= 1.0);
        if !has_minimum {
            keywords.insert("minLength".to_string(), json!(1));
        }
    }
    Ok(ParameterKind::Scalar(kind))
}

fn project_array(root: &Value, source: ParameterSource, schema: &mut Value) -> Result<ScalarKind, String> {
    if source != ParameterSource::Query {
        return Err("an array is supported only in the query string".to_string());
    }
    let Some(keywords) = schema.as_object_mut() else {
        return Err("it is not an object schema".to_string());
    };
    if keywords.contains_key("prefixItems") {
        return Err("`prefixItems` is not supported, because every item is read as the same type".to_string());
    }
    let items = keywords.entry("items").or_insert(Value::Bool(true));
    if *items == Value::Bool(true) {
        *items = json!({});
    }
    project_scalar(root, items).map_err(|reason| format!("its items cannot be used: {reason}"))
}

/// The parameter validator reads a string by the single `type` of its schema, and as a string without one.
fn project_scalar(root: &Value, schema: &mut Value) -> Result<ScalarKind, String> {
    match schema.get("type").and_then(Value::as_str) {
        Some("string") => return Ok(ScalarKind::String),
        Some("integer") => return Ok(ScalarKind::Integer),
        Some("number") => return Ok(ScalarKind::Number),
        Some("boolean") => return Ok(ScalarKind::Boolean),
        Some(other) => {
            return Err(format!(
                "the type `{other}` has no form in a path, query string or header"
            ));
        }
        None => {}
    }
    if !accepts_strings(root, schema) {
        return Err("without a single type it is read as a string, and it accepts no string".to_string());
    }
    if let Some(keywords) = schema.as_object_mut() {
        keywords.insert("type".to_string(), json!("string"));
    }
    Ok(ScalarKind::String)
}

/// An object schema without `additionalProperties`. Empty members are left out.
fn object_schema(properties: Map<String, Value>, required: Vec<Value>, definitions: Map<String, Value>) -> Value {
    let mut schema = Map::new();
    schema.insert("type".to_string(), json!("object"));
    if !properties.is_empty() {
        schema.insert("properties".to_string(), Value::Object(properties));
    }
    if !required.is_empty() {
        schema.insert("required".to_string(), Value::Array(required));
    }
    if !definitions.is_empty() {
        schema.insert("$defs".to_string(), Value::Object(definitions));
    }
    Value::Object(schema)
}

fn into_object(value: Option<Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(members)) => members,
        _ => Map::new(),
    }
}

/// One property for each part.
fn nested(parts: Vec<Part<'_>>, body: Option<&Value>, label: &str) -> Result<ToolInput, ToolError> {
    let mut parameters = Vec::new();
    let mut properties = Map::new();
    let mut required = Vec::new();
    for mut part in parts {
        let definitions = part
            .relocate(&format!("/properties/{}", part.property))
            .map_err(|reason| unsupported(label, part.noun, reason))?;
        if !part.required.is_empty() {
            required.push(Value::from(part.property));
        }
        let mut schema = object_schema(part.members, part.required, into_object(definitions));
        schema["additionalProperties"] = json!(false);
        properties.insert(part.property.to_string(), schema);
        parameters.extend(part.parameters);
    }
    if let Some(body) = body {
        let mut schema = body.clone();
        Relocation {
            root: body,
            prefix: "/properties/body",
            targets: Targets::Any,
        }
        .apply(&mut schema)
        .map_err(|reason| unsupported(label, "body", reason))?;
        properties.insert("body".to_string(), schema);
        required.push(json!("body"));
    }

    let mut schema = object_schema(properties, required, Map::new());
    schema["additionalProperties"] = json!(false);
    Ok(ToolInput {
        schema,
        plan: InputPlan::Nested {
            parameters,
            has_body: body.is_some(),
        },
    })
}

/// The members of every part side by side.
#[derive(Default)]
struct Members {
    properties: Map<String, Value>,
    required: Vec<Value>,
    definitions: Map<String, Value>,
    parameters: Vec<PlannedParameter>,
    /// Name of each parameter, with the part that it is in
    owners: Vec<(String, &'static str)>,
}

impl Members {
    fn add_part(&mut self, mut part: Part<'_>, label: &str) -> Result<(), ToolError> {
        // The definitions of every part are those of the same parameter schema. ~keep
        let definitions = part
            .relocate("")
            .map_err(|reason| unsupported(label, part.noun, reason))?;
        self.definitions.extend(into_object(definitions));
        self.owners
            .extend(part.members.keys().map(|name| (name.clone(), part.noun)));
        self.properties.extend(part.members);
        self.required.extend(part.required);
        self.parameters.extend(part.parameters);
        Ok(())
    }

    /// Add the members of `body`. Returns its `additionalProperties` and its part of the plan.
    fn add_body(&mut self, body: &Value, label: &str) -> Result<(Option<Value>, FlattenedBody), ToolError> {
        let mut keywords = flattened_body(body).map_err(|reason| unsupported(label, "body", reason))?;
        let properties = into_object(keywords.remove("properties"));
        let required = match keywords.remove("required") {
            Some(Value::Array(names)) => names,
            _ => Vec::new(),
        };
        let members: BTreeSet<String> = properties
            .keys()
            .map(String::as_str)
            .chain(required.iter().filter_map(Value::as_str))
            .map(str::to_string)
            .collect();
        let shared = self.owners.iter().find(|(name, _)| members.contains(name));
        if let Some((name, first)) = shared.cloned() {
            return Err(ToolError::FlattenCollision {
                route: label.to_string(),
                name,
                first,
                second: "body",
            });
        }
        for (name, definition) in into_object(keywords.remove("$defs")) {
            if self.definitions.get(&name).is_some_and(|other| *other != definition) {
                let reason =
                    format!("its definition `{name}` differs from that of the parameters; use the nested input");
                return Err(unsupported(label, "body", reason));
            }
            self.definitions.insert(name, definition);
        }
        self.properties.extend(properties);
        self.required.extend(required);
        let additional = keywords.remove("additionalProperties");
        let is_open = additional != Some(Value::Bool(false));
        Ok((additional, FlattenedBody { members, is_open }))
    }
}

fn flattened(parts: Vec<Part<'_>>, body: Option<&Value>, label: &str) -> Result<ToolInput, ToolError> {
    let mut members = Members::default();
    for part in parts {
        members.add_part(part, label)?;
    }
    let (additional, body) = match body {
        Some(body) => {
            let (additional, plan) = members.add_body(body, label)?;
            (additional, Some(plan))
        }
        // Without a body no other argument has a place in the request. ~keep
        None => (Some(json!(false)), None),
    };

    let mut schema = object_schema(members.properties, members.required, members.definitions);
    if let Some(additional) = additional {
        schema["additionalProperties"] = additional;
    }
    Ok(ToolInput {
        schema,
        plan: InputPlan::Flattened {
            parameters: members.parameters,
            body,
        },
    })
}

/// The keywords of a body whose members can be beside the parameters.
fn flattened_body(body: &Value) -> Result<Map<String, Value>, String> {
    let keywords = body.as_object();
    let other = keywords
        .into_iter()
        .flat_map(Map::keys)
        .find(|keyword| !PLAIN_ROOT_KEYWORDS.contains(&keyword.as_str()));
    if let Some(keyword) = other {
        return Err(format!("it has `{keyword}` at its root; use the nested input"));
    }
    if body.get("type").and_then(Value::as_str) != Some("object") {
        return Err("its type is not `object`; use the nested input".to_string());
    }
    let mut schema = body.clone();
    Relocation {
        root: body,
        prefix: "",
        targets: Targets::BelowRoot,
    }
    .apply(&mut schema)?;
    Ok(into_object(Some(schema)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    const NO_CREDENTIALS: Credentials<'static> = Credentials {
        headers: &[],
        query: &[],
    };

    fn route(parameters: Value, body: Option<Value>) -> Route {
        Route {
            parameter_validator: Some(ParameterValidator::new(parameters).expect("valid parameter schema")),
            request_validator: body.map(|schema| Arc::new(SchemaValidator::new(schema).expect("valid body schema"))),
            ..Route::default()
        }
    }

    fn planned(source: ParameterSource, name: &str, key: &str, kind: ParameterKind) -> PlannedParameter {
        PlannedParameter {
            source,
            name: name.to_string(),
            key: key.to_string(),
            kind,
        }
    }

    fn plan(route: &Route, flatten: bool, credentials: Credentials<'_>) -> InputPlan {
        input(route, "GET /", flatten, credentials)
            .expect("the route has a tool schema")
            .plan
    }

    #[test]
    fn the_plan_says_how_each_parameter_is_read() {
        let route = route(
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "integer", "source": "path" },
                    "a": { "type": "boolean", "source": "query" },
                    "b": { "type": ["string", "null"], "source": "query" },
                    "c": { "type": "array", "items": { "type": "number" }, "source": "query" },
                    "d": { "type": "array", "source": "query" },
                    "X_Token": { "type": "string", "source": "header" },
                    "session": { "type": "string", "source": "cookie" },
                },
            }),
            None,
        );
        assert_eq!(
            plan(&route, false, NO_CREDENTIALS),
            InputPlan::Nested {
                parameters: vec![
                    planned(
                        ParameterSource::Path,
                        "id",
                        "id",
                        ParameterKind::Scalar(ScalarKind::Integer)
                    ),
                    planned(
                        ParameterSource::Query,
                        "a",
                        "a",
                        ParameterKind::Scalar(ScalarKind::Boolean)
                    ),
                    planned(
                        ParameterSource::Query,
                        "b",
                        "b",
                        ParameterKind::Scalar(ScalarKind::String)
                    ),
                    planned(
                        ParameterSource::Query,
                        "c",
                        "c",
                        ParameterKind::Array(ScalarKind::Number)
                    ),
                    planned(
                        ParameterSource::Query,
                        "d",
                        "d",
                        ParameterKind::Array(ScalarKind::String)
                    ),
                    planned(
                        ParameterSource::Header,
                        "X_Token",
                        "x-token",
                        ParameterKind::Scalar(ScalarKind::String)
                    ),
                ],
                has_body: false,
            }
        );
    }

    #[test]
    fn a_hidden_parameter_is_not_in_the_plan() {
        let route = route(
            json!({
                "type": "object",
                "properties": {
                    "authorization": { "type": "string", "source": "header" },
                    "x_api_key": { "type": "string", "source": "header" },
                    "api_key": { "type": "string", "source": "query" },
                },
            }),
            Some(json!({ "type": "object" })),
        );
        let credentials = Credentials {
            headers: &["x-api-key"],
            query: &["api_key"],
        };
        assert_eq!(
            plan(&route, false, credentials),
            InputPlan::Nested {
                parameters: Vec::new(),
                has_body: true,
            }
        );
    }

    #[test]
    fn a_flattened_body_is_open_as_its_schema_says() {
        let parameters = json!({
            "type": "object",
            "properties": { "id": { "type": "integer", "source": "query" } },
        });
        for (additional, is_open) in [
            (None, true),
            (Some(json!(true)), true),
            (Some(json!({ "type": "string" })), true),
            (Some(json!(false)), false),
        ] {
            let mut body = json!({
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name", "extra"],
            });
            if let Some(additional) = &additional {
                body["additionalProperties"] = additional.clone();
            }
            let input = input(&route(parameters.clone(), Some(body)), "POST /", true, NO_CREDENTIALS)
                .expect("the names are unique");
            assert_eq!(input.schema.get("additionalProperties"), additional.as_ref());
            assert_eq!(
                input.plan,
                InputPlan::Flattened {
                    parameters: vec![planned(
                        ParameterSource::Query,
                        "id",
                        "id",
                        ParameterKind::Scalar(ScalarKind::Integer)
                    )],
                    body: Some(FlattenedBody {
                        members: BTreeSet::from(["extra".to_string(), "name".to_string()]),
                        is_open,
                    }),
                }
            );
        }
    }

    #[test]
    fn a_flattened_input_without_a_body_is_closed() {
        let input = input(&Route::default(), "GET /", true, NO_CREDENTIALS).expect("a tool without input");
        assert_eq!(input.schema, json!({ "type": "object", "additionalProperties": false }));
        assert_eq!(
            input.plan,
            InputPlan::Flattened {
                parameters: Vec::new(),
                body: None,
            }
        );
    }
}
