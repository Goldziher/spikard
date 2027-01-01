//! The tool list of an application, read from an `OpenAPI` document with tool extensions.
//!
//! This module turns each operation that has [`TOOL_EXTENSION`] into the route that the runtime would have, and
//! [`route_tool_definitions`] derives the definitions, as for a running application.

use super::error::OperationError;
use super::locate::SpecLocation;
use super::plan::input;
use super::spec;
use crate::workspace::{ProjectPath, Workspace};
use anyhow::{Context, anyhow, bail};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use spikard_core::{Route, RouteMetadata, SchemaRegistry, ToolDefinition, ToolInfo, route_tool_definitions};
use std::collections::BTreeMap;

/// Extension of an operation that makes it a tool. Its value has the fields of [`ToolInfo`].
const TOOL_EXTENSION: &str = "x-spikard-tool";
const SCHEMA_REFERENCE: &str = "#/components/schemas/";
const METHODS: [&str; 8] = ["get", "put", "post", "delete", "options", "head", "patch", "trace"];
/// Longest chain of references that is followed.
const MAX_REFERENCES: usize = 32;
/// Keywords that describe a value without restricting it, so one beside a reference replaces that of the target.
const ANNOTATIONS: [&str; 6] = ["default", "deprecated", "description", "example", "examples", "title"];

/// Read the tool list of an `OpenAPI` document.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ExportToolsRequest {
    /// Path to an `OpenAPI` 3.1 document, in JSON or YAML, whose operations with `x-spikard-tool` are the tools
    #[cfg_attr(feature = "mcp", schemars(example = &"api/openapi.yaml"))]
    pub spec: ProjectPath,
}

/// The tools of an application, as the Model Context Protocol lists them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ToolExport {
    /// The tool definitions, sorted by name
    #[cfg_attr(feature = "mcp", schemars(with = "Vec<ToolEntry>"))]
    pub tools: Vec<ToolDefinition>,
}

/// The JSON schema of a [`ToolDefinition`], which the core does not derive.
#[cfg(feature = "mcp")]
#[derive(rmcp::schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars", rename = "ToolDefinition")]
#[serde(rename_all = "camelCase")]
#[allow(dead_code, reason = "only the schema is used")]
struct ToolEntry {
    /// Name that a call uses
    name: String,
    /// Name to show to a person
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// What the tool does
    description: String,
    /// JSON Schema of the arguments, always of an object
    input_schema: Value,
    /// JSON Schema of the result. Absent if the operation has no JSON response schema
    #[serde(skip_serializing_if = "Option::is_none")]
    output_schema: Option<Value>,
    /// Hints about the effect of a call
    annotations: ToolHints,
}

/// The JSON schema of the annotations of a tool.
#[cfg(feature = "mcp")]
#[derive(rmcp::schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars", rename = "ToolAnnotations")]
#[serde(rename_all = "camelCase")]
#[allow(dead_code, reason = "only the schema is used")]
#[allow(clippy::struct_field_names, reason = "the names are those of the MCP annotations")]
struct ToolHints {
    /// A call changes nothing
    read_only_hint: bool,
    /// A call can delete or overwrite data
    destructive_hint: bool,
    /// A repeated call has no further effect
    idempotent_hint: bool,
}

/// Read the tool list of an `OpenAPI` 3.1 document. Nothing is written.
///
/// # Errors
///
/// Returns an error if the document cannot be read, is not an `OpenAPI` 3.1 document, or has an operation that
/// cannot be the tool that its extension describes.
pub fn export_tools(workspace: &Workspace, request: &ExportToolsRequest) -> Result<ToolExport, OperationError> {
    let path = input(workspace, &request.spec)?;
    let text = spec::read(&path)?;
    let tools = definitions(&text).map_err(|failure| OperationError::InvalidInput {
        location: SpecLocation::at_pointer(&path, failure.pointer),
        error: failure.error,
    })?;
    if tools.is_empty() {
        tracing::warn!("no operation has {TOOL_EXTENSION}, so the tool list is empty");
    }
    Ok(ToolExport { tools })
}

/// What is wrong with the document, and where.
#[derive(Debug)]
struct Failure {
    pointer: String,
    error: anyhow::Error,
}

impl Failure {
    fn at(pointer: &str) -> impl FnOnce(anyhow::Error) -> Self + '_ {
        move |error| Self {
            pointer: pointer.to_string(),
            error,
        }
    }
}

fn definitions(text: &str) -> Result<Vec<ToolDefinition>, Failure> {
    let document = spec::document(text)
        .ok_or_else(|| anyhow!("the document is neither JSON nor YAML"))
        .map_err(Failure::at(""))?;
    let version = document.get("openapi").and_then(Value::as_str).unwrap_or_default();
    if !version.starts_with("3.1") {
        return Err(Failure::at("")(anyhow!(
            "tools need the JSON Schemas of an OpenAPI 3.1 document, and `openapi` is `{version}`"
        )));
    }

    let registry = SchemaRegistry::new();
    let credentials = credentials(&document).map_err(Failure::at("/components/securitySchemes"))?;
    let mut routes: Vec<Route> = Vec::new();
    // By tool name: the arguments that an optional request body must not make required.
    let mut optional: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let paths = document.get("paths").and_then(Value::as_object);
    for (path, item) in paths.into_iter().flatten().filter(|(path, _)| path.starts_with('/')) {
        let pointer = format!("/paths/{}", escaped(path));
        let item = follow(&document, item).map_err(Failure::at(&pointer))?;
        for method in METHODS {
            let Some(operation) = item
                .get(method)
                .filter(|operation| operation.get(TOOL_EXTENSION).is_some())
            else {
                continue;
            };
            let pointer = format!("{pointer}/{method}");
            let route = route(&document, &registry, &credentials, path, method, item, operation)
                .and_then(|route| {
                    // Alone first, so that an error has the place of its operation.
                    let alone = route_tool_definitions([&route], None)?;
                    let names = optional_arguments(&document, operation)?;
                    optional.extend(alone.into_iter().map(|tool| (tool.name, names.clone())));
                    Ok(route)
                })
                .map_err(Failure::at(&pointer))?;
            routes.push(route);
        }
    }
    let mut tools = route_tool_definitions(&routes, None)
        .map_err(anyhow::Error::from)
        .map_err(Failure::at("/paths"))?;
    for tool in &mut tools {
        if let Some(names) = optional.get(&tool.name) {
            not_required(&mut tool.input_schema, names);
        }
    }
    Ok(tools)
}

/// The arguments that come from the request body of `operation`, if the body is optional, as it is by default. The
/// core has no optional body, so it lists them as required.
fn optional_arguments(document: &Value, operation: &Value) -> anyhow::Result<Vec<Value>> {
    let Some(body) = operation.get("requestBody") else {
        return Ok(Vec::new());
    };
    if follow(document, body)?["required"] == true {
        return Ok(Vec::new());
    }
    if operation[TOOL_EXTENSION]["flatten_input"] != true {
        return Ok(vec![json!("body")]);
    }
    // Flattened, the members that the body requires are the arguments.
    let schema = request_schema(document, operation)?;
    Ok(schema
        .as_ref()
        .and_then(|schema| schema["required"].as_array())
        .cloned()
        .unwrap_or_default())
}

/// Take `names` out of the `required` of `schema`.
fn not_required(schema: &mut Value, names: &[Value]) {
    let Some(keywords) = schema.as_object_mut() else {
        return;
    };
    if let Some(required) = keywords.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|name| !names.contains(name));
        if required.is_empty() {
            keywords.remove("required");
        }
    }
}

/// The route of one operation.
fn route(
    document: &Value,
    registry: &SchemaRegistry,
    credentials: &[(String, String)],
    path: &str,
    method: &str,
    item: &Value,
    operation: &Value,
) -> anyhow::Result<Route> {
    let info: ToolInfo = serde_json::from_value(operation[TOOL_EXTENSION].clone())
        .with_context(|| format!("`{TOOL_EXTENSION}` is not tool metadata"))?;
    let metadata: RouteMetadata = serde_json::from_value(json!({
        "method": method.to_ascii_uppercase(),
        "path": path,
        "handler_name": operation.get("operationId").and_then(Value::as_str).unwrap_or_default(),
        "is_async": true,
        "parameter_schema": parameter_schema(document, credentials, item, operation)?,
        "request_schema": request_schema(document, operation)?,
        "response_schema": response_schema(document, operation)?,
        "tool": info,
    }))?;
    Route::from_metadata(metadata, registry).context("the route of the operation cannot be built")
}

/// Location and name of every parameter that carries an API key.
fn credentials(document: &Value) -> anyhow::Result<Vec<(String, String)>> {
    let schemes = document
        .pointer("/components/securitySchemes")
        .and_then(Value::as_object);
    let mut credentials = Vec::new();
    for scheme in schemes.into_iter().flat_map(Map::values) {
        let scheme = follow(document, scheme)?;
        if scheme["type"] == "apiKey"
            && let (Some(location), Some(name)) = (scheme["in"].as_str(), scheme["name"].as_str())
        {
            credentials.push((location.to_string(), name.to_string()));
        }
    }
    Ok(credentials)
}

/// The parameters of an operation as one schema, in which every property says its `source`.
fn parameter_schema(
    document: &Value,
    credentials: &[(String, String)],
    item: &Value,
    operation: &Value,
) -> anyhow::Result<Option<Value>> {
    let mut parameters: Vec<&Value> = Vec::new();
    for owner in [item, operation] {
        for parameter in owner["parameters"].as_array().into_iter().flatten() {
            let parameter = follow(document, parameter)?;
            // A parameter of the operation replaces that of the path.
            parameters.retain(|other| other["name"] != parameter["name"] || other["in"] != parameter["in"]);
            parameters.push(parameter);
        }
    }

    let mut bundle = Bundle::new(document);
    let mut properties = Map::new();
    let mut required = Vec::new();
    for parameter in parameters {
        let (Some(name), Some(location)) = (parameter["name"].as_str(), parameter["in"].as_str()) else {
            bail!("a parameter needs a `name` and an `in`");
        };
        let is_credential = credentials.iter().any(|(other_location, other)| {
            other_location == location
                && if location == "header" {
                    other.eq_ignore_ascii_case(name)
                } else {
                    other == name
                }
        });
        // OpenAPI ignores these three as header parameters.
        let is_ignored = location == "header"
            && ["accept", "authorization", "content-type"]
                .iter()
                .any(|header| header.eq_ignore_ascii_case(name));
        if is_credential || is_ignored {
            continue;
        }
        if parameter.get("content").is_some() {
            bail!("the parameter `{name}` has `content`; a tool needs its `schema`");
        }
        let mut schema = parameter.get("schema").cloned().unwrap_or_else(|| json!({}));
        // The value of a parameter is read by its `type`, so the parameter and its items need theirs inline.
        inline_reference(document, &mut schema)?;
        if let Some(items) = schema.get_mut("items") {
            inline_reference(document, items)?;
        }
        let mut schema = bundle.schema(schema)?;
        let Some(keywords) = schema.as_object_mut() else {
            bail!("the schema of the parameter `{name}` is not an object");
        };
        if let Some(description) = parameter.get("description") {
            keywords.entry("description").or_insert_with(|| description.clone());
        }
        keywords.insert("source".to_string(), json!(location));
        if location == "path" || parameter["required"] == true {
            required.push(json!(name));
        }
        if properties.insert(name.to_string(), schema).is_some() {
            bail!("two parameters have the name `{name}`; a route cannot tell them apart");
        }
    }
    if properties.is_empty() {
        return Ok(None);
    }
    let mut schema = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        schema["required"] = Value::Array(required);
    }
    Ok(Some(bundle.with_definitions(schema)))
}

/// Replace a reference to a component at the root of `schema` with its target. Keywords beside the reference apply in
/// addition to the target, in their own schema: some act together, such as `if` and `then`, so the two are not merged.
fn inline_reference(document: &Value, schema: &mut Value) -> anyhow::Result<()> {
    inline_followed(document, schema, 0)
}

/// [`inline_reference`], after `followed` references.
fn inline_followed(document: &Value, schema: &mut Value, followed: usize) -> anyhow::Result<()> {
    let Some(reference) = schema
        .get("$ref")
        .and_then(Value::as_str)
        .filter(|reference| reference.starts_with(SCHEMA_REFERENCE))
    else {
        return Ok(());
    };
    if followed == MAX_REFERENCES {
        bail!("the references form a cycle");
    }
    let mut inlined = target(document, reference)?.clone();
    inline_followed(document, &mut inlined, followed + 1)?;
    let mut siblings = schema.as_object().cloned().unwrap_or_default();
    siblings.remove("$ref");
    let annotations = take(&mut siblings, &ANNOTATIONS);
    if !siblings.is_empty() {
        inlined = beside(document, inlined, siblings, followed)?;
    }
    if let Some(keywords) = inlined.as_object_mut() {
        keywords.extend(annotations);
    }
    *schema = inlined;
    Ok(())
}

/// Remove the `names` that `keywords` has, and return them.
fn take(keywords: &mut Map<String, Value>, names: &[&str]) -> Map<String, Value> {
    names.iter().filter_map(|name| keywords.remove_entry(*name)).collect()
}

/// A schema that requires both `target` and `siblings`. Its root also has the annotations of the target, and a copy of
/// what the conversion of a parameter reads.
fn beside(
    document: &Value,
    mut target: Value,
    mut siblings: Map<String, Value>,
    followed: usize,
) -> anyhow::Result<Value> {
    let mut root = target
        .as_object_mut()
        .map_or_else(Map::new, |keywords| take(keywords, &ANNOTATIONS));
    // These see what every subschema evaluated only from outside the `allOf`.
    root.extend(take(&mut siblings, &["unevaluatedItems", "unevaluatedProperties"]));

    let of_both = |keyword: &str| {
        [target.get(keyword), siblings.get(keyword)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
    };
    let types = of_both("type");
    if let Some(kind) = types.iter().find(|kind| kind.is_string()).or_else(|| types.first()) {
        root.insert("type".to_string(), (*kind).clone());
    }
    if let Some(format) = of_both("format").first() {
        root.insert("format".to_string(), (*format).clone());
    }
    if root.get("type").is_some_and(|kind| kind == "array") {
        // With `prefixItems`, `items` is about the later items only, so it is not copied alone.
        if let Some(prefix) = of_both("prefixItems").first() {
            root.insert("prefixItems".to_string(), (*prefix).clone());
        } else {
            let mut items: Vec<Value> = of_both("items").into_iter().cloned().collect();
            for schema in &mut items {
                inline_followed(document, schema, followed + 1)?;
            }
            let position = items.iter().position(|schema| schema.get("type").is_some());
            if let Some(schema) = items.into_iter().nth(position.unwrap_or_default()) {
                root.insert("items".to_string(), schema);
            }
        }
    }
    root.insert("allOf".to_string(), Value::Array(vec![target, Value::Object(siblings)]));
    Ok(Value::Object(root))
}

/// The schema of the JSON body of `message`, a request body or a response. `None` without `content`.
fn json_schema_of(message: &Value) -> anyhow::Result<Option<&Value>> {
    let Some(content) = message["content"].as_object().filter(|content| !content.is_empty()) else {
        return Ok(None);
    };
    let media = content.iter().find(|(name, _)| {
        let name = name.split(';').next().unwrap_or_default().trim();
        name == "application/json" || name.ends_with("+json")
    });
    match media {
        Some((_, media)) => Ok(media.get("schema")),
        None => bail!("it has no JSON content, and a tool call carries JSON only"),
    }
}

fn request_schema(document: &Value, operation: &Value) -> anyhow::Result<Option<Value>> {
    let Some(body) = operation.get("requestBody") else {
        return Ok(None);
    };
    let schema = json_schema_of(follow(document, body)?).context("the request body cannot be an argument")?;
    let schema = schema.map(|schema| bundled(document, schema)).transpose()?;
    // A route reads `{}` as "no schema" and would give the tool no `body`; `true` accepts the same values.
    Ok(schema.map(|schema| {
        if schema.as_object().is_some_and(Map::is_empty) {
            Value::Bool(true)
        } else {
            schema
        }
    }))
}

/// The schema of the first success response with JSON content.
fn response_schema(document: &Value, operation: &Value) -> anyhow::Result<Option<Value>> {
    let mut statuses: Vec<(&String, &Value)> = operation["responses"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(status, _)| status.starts_with('2'))
        .collect();
    statuses.sort_by_key(|(status, _)| *status);
    for (_, response) in statuses {
        // A response with other content, such as a file, has no output schema.
        if let Ok(Some(schema)) = json_schema_of(follow(document, response)?) {
            return bundled(document, schema).map(Some);
        }
    }
    Ok(None)
}

/// `schema` with the component schemas that it refers to.
fn bundled(document: &Value, schema: &Value) -> anyhow::Result<Value> {
    let mut bundle = Bundle::new(document);
    let schema = bundle.schema(schema.clone())?;
    Ok(bundle.with_definitions(schema))
}

/// The object that `value` is, or refers to.
fn follow<'a>(document: &'a Value, mut value: &'a Value) -> anyhow::Result<&'a Value> {
    for _ in 0..MAX_REFERENCES {
        let Some(reference) = value.get("$ref").and_then(Value::as_str) else {
            return Ok(value);
        };
        value = target(document, reference)?;
    }
    bail!("the references form a cycle")
}

/// What a reference into this document names. Other files and URLs are not read.
fn target<'a>(document: &'a Value, reference: &str) -> anyhow::Result<&'a Value> {
    let Some(pointer) = reference.strip_prefix('#') else {
        bail!("the reference `{reference}` leaves the document");
    };
    document
        .pointer(pointer)
        .with_context(|| format!("the reference `{reference}` points at nothing"))
}

/// Moves component schemas into the `$defs` of one schema.
struct Bundle<'a> {
    document: &'a Value,
    definitions: Map<String, Value>,
}

impl<'a> Bundle<'a> {
    fn new(document: &'a Value) -> Self {
        Self {
            document,
            definitions: Map::new(),
        }
    }

    /// `schema` with its references moved below `$defs`. A root that is only a reference becomes its target, so that
    /// the root has its `type`.
    fn schema(&mut self, mut schema: Value) -> anyhow::Result<Value> {
        for _ in 0..MAX_REFERENCES {
            let reference = schema
                .as_object()
                .filter(|keywords| keywords.len() == 1)
                .and_then(|keywords| keywords.get("$ref"))
                .and_then(Value::as_str)
                .filter(|reference| reference.starts_with(SCHEMA_REFERENCE));
            let Some(reference) = reference else {
                break;
            };
            schema = target(self.document, reference)?.clone();
        }
        self.rewrite(&mut schema)?;
        Ok(schema)
    }

    fn with_definitions(self, mut schema: Value) -> Value {
        if !self.definitions.is_empty() {
            schema["$defs"] = Value::Object(self.definitions);
        }
        schema
    }

    fn rewrite(&mut self, schema: &mut Value) -> anyhow::Result<()> {
        match schema {
            Value::Array(items) => items.iter_mut().try_for_each(|item| self.rewrite(item)),
            Value::Object(keywords) => {
                for (keyword, value) in keywords {
                    match keyword.as_str() {
                        "$ref" | "$dynamicRef" => self.move_reference(value)?,
                        // Values, in which a `$ref` is data.
                        "const" | "default" | "enum" | "example" | "examples" => {}
                        // The keys of these are names, not keywords.
                        "$defs" | "dependentSchemas" | "patternProperties" | "properties" => {
                            for member in value.as_object_mut().into_iter().flat_map(Map::values_mut) {
                                self.rewrite(member)?;
                            }
                        }
                        _ => self.rewrite(value)?,
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn move_reference(&mut self, reference: &mut Value) -> anyhow::Result<()> {
        let Some(below) = reference.as_str().and_then(|text| text.strip_prefix(SCHEMA_REFERENCE)) else {
            bail!("the reference {reference} does not name a schema in `components.schemas`");
        };
        let token = below.split('/').next().unwrap_or_default();
        let name = token.replace("~1", "/").replace("~0", "~");
        let moved = format!("#/$defs/{below}");
        if !self.definitions.contains_key(&name) {
            let mut definition = target(self.document, &format!("{SCHEMA_REFERENCE}{token}"))?.clone();
            // The entry ends the recursion of a schema that refers to itself.
            self.definitions.insert(name.clone(), Value::Null);
            self.rewrite(&mut definition)?;
            self.definitions.insert(name, definition);
        }
        *reference = Value::String(moved);
        Ok(())
    }
}

fn escaped(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(operation: &Value) -> String {
        json!({
            "openapi": "3.1.0",
            "info": { "title": "T", "version": "1" },
            "paths": { "/items": { "post": operation } },
            "components": {
                "securitySchemes": { "key": { "type": "apiKey", "in": "header", "name": "X-Tenant-Key" } },
                "schemas": {
                    "Id": { "type": "integer" },
                    "Node": {
                        "type": "object",
                        "properties": { "next": { "$ref": "#/components/schemas/Node" } }
                    }
                }
            }
        })
        .to_string()
    }

    fn tool(extra: &Value) -> Value {
        let mut operation = json!({
            "x-spikard-tool": { "name": "add", "description": "Add." },
            "responses": {}
        });
        for (key, value) in extra.as_object().expect("an object") {
            operation[key] = value.clone();
        }
        operation
    }

    fn body(schema: &Value) -> Value {
        json!({ "requestBody": { "content": { "application/json": { "schema": schema } } } })
    }

    fn failure(operation: &Value) -> (String, String) {
        let failure = definitions(&document(operation)).expect_err("not a tool");
        (failure.pointer, format!("{:#}", failure.error))
    }

    #[test]
    fn a_recursive_component_is_moved_into_the_definitions() {
        let operation = tool(&body(&json!({ "$ref": "#/components/schemas/Node" })));
        let tools = definitions(&document(&operation)).expect("a tool");
        let body = &tools[0].input_schema["properties"]["body"];
        assert_eq!(body["type"], "object");
        assert_eq!(body["properties"]["next"]["$ref"], "#/properties/body/$defs/Node");
    }

    #[test]
    fn an_api_key_parameter_is_not_an_argument() {
        let operation = tool(&json!({ "parameters": [
            { "name": "x-tenant-key", "in": "header", "schema": { "type": "string" } }
        ] }));
        let tools = definitions(&document(&operation)).expect("a tool");
        assert_eq!(
            tools[0].input_schema,
            json!({ "type": "object", "additionalProperties": false })
        );
    }

    #[test]
    fn a_referenced_parameter_type_is_inlined() {
        let operation = tool(&json!({ "parameters": [
            { "name": "ids", "in": "query", "schema": {
                "type": "array", "items": { "$ref": "#/components/schemas/Id" }
            } },
            { "name": "after", "in": "query", "schema": { "$ref": "#/components/schemas/Id", "minimum": 1 } }
        ] }));
        let tools = definitions(&document(&operation)).expect("a tool");
        let query = &tools[0].input_schema["properties"]["query"]["properties"];
        assert_eq!(query["ids"]["items"]["type"], "integer");
        assert_eq!(query["after"]["type"], "integer");
        assert_eq!(query["after"]["allOf"][1]["minimum"], 1);
    }

    #[test]
    fn a_reference_that_leaves_the_document_is_refused() {
        let (pointer, message) = failure(&tool(&body(&json!({ "$ref": "../secret.json" }))));
        assert_eq!(pointer, "/paths/~1items/post");
        assert!(message.contains("does not name a schema"), "{message}");
    }

    #[test]
    fn an_unknown_field_of_the_extension_is_refused() {
        let (_, message) = failure(&json!({
            "x-spikard-tool": { "name": "add", "description": "Add.", "readonly": true }
        }));
        assert!(message.contains("readonly"), "{message}");
    }

    #[test]
    fn an_openapi_3_0_document_is_refused() {
        let failure = definitions(r#"{"openapi": "3.0.3"}"#).expect_err("no JSON Schema");
        assert!(failure.error.to_string().contains("3.0.3"), "{}", failure.error);
    }
}
