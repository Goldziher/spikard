//! The schema of a tool says what the validators of its route enforce.

use serde_json::{Map, Value, json};
use spikard_core::parameters::{ParameterSource, ParameterValidator};
use spikard_core::{Route, RouteMetadata, RouteTool, SchemaRegistry, SchemaValidator, ToolError, ToolInfo};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Parameter groups of a fixture with the `source` of their members.
const GROUPS: [(&str, &str); 4] = [
    ("path", "path"),
    ("query", "query"),
    ("headers", "header"),
    ("cookies", "cookie"),
];

/// Headers of the fixtures that no tool shows.
const HIDDEN_HEADERS: [&str; 4] = ["authorization", "content-length", "content-type", "host"];

fn route(path: &str, parameters: Option<Value>, body: Option<Value>) -> Route {
    let metadata = RouteMetadata {
        method: "POST".to_string(),
        path: path.to_string(),
        parameter_schema: parameters,
        request_schema: body,
        ..RouteMetadata::default()
    };
    Route::from_metadata(metadata, &SchemaRegistry::new()).expect("valid route")
}

fn returning(response: Value) -> Route {
    let metadata = RouteMetadata {
        response_schema: Some(response),
        ..RouteMetadata::default()
    };
    Route::from_metadata(metadata, &SchemaRegistry::new()).expect("valid route")
}

fn parameters(properties: &Value) -> Value {
    json!({ "type": "object", "properties": properties })
}

fn nested(route: &Route) -> Result<RouteTool, ToolError> {
    RouteTool::from_route(route, &ToolInfo::new("a", "A tool."), &[], &[])
}

fn flattened(route: &Route) -> Result<RouteTool, ToolError> {
    let info = ToolInfo::new("a", "A tool.").flatten_input(true);
    RouteTool::from_route(route, &info, &[], &[])
}

/// The input schema of a tool, which must itself be a valid schema.
fn input(tool: Result<RouteTool, ToolError>) -> Value {
    let schema = tool
        .expect("the route has a tool form")
        .definition()
        .input_schema
        .clone();
    SchemaValidator::new(schema.clone()).expect("the tool schema compiles");
    schema
}

fn accepts(schema: &Value, value: &Value) -> bool {
    SchemaValidator::new(schema.clone())
        .expect("the tool schema compiles")
        .validate(value)
        .is_ok()
}

fn error(tool: Result<RouteTool, ToolError>) -> String {
    tool.expect_err("the route has no tool form").to_string()
}

/// The `http.handler` of every fixture whose parameters are all in the path, the query, the headers or the cookies.
/// The others declare their files or form fields as parameters.
fn fixture_handlers() -> Vec<(String, Value)> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut handlers = Vec::new();
    for entry in fs::read_dir(directory).expect("the fixtures directory exists") {
        let path = entry.expect("a readable directory entry").path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let text = fs::read_to_string(&path).expect("a readable fixture file");
        // ~keep `schema.json` is an object, not a list of fixtures.
        let Ok(Value::Array(fixtures)) = serde_json::from_str(&text) else {
            continue;
        };
        for fixture in fixtures {
            let handler = &fixture["http"]["handler"];
            let groups = &handler["parameters"];
            if handler.is_object() && groups.get("files").is_none() && groups.get("body").is_none() {
                handlers.push((fixture["id"].to_string(), handler.clone()));
            }
        }
    }
    handlers
}

/// Whether the body of a fixture has an uploaded file.
fn uploads_files(handler: &Value) -> bool {
    handler["body_schema"].to_string().contains(r#""format":"binary""#)
}

fn fixture_parameters(handler: &Value) -> Option<Value> {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (group, source) in GROUPS {
        for (name, declared) in handler["parameters"][group].as_object().into_iter().flatten() {
            let mut schema = declared.clone();
            let keywords = schema.as_object_mut().expect("a parameter is an object");
            keywords.remove("annotation");
            let flag = keywords.remove("required");
            keywords.insert("source".to_string(), json!(source));
            if source == "path" || flag == Some(json!(true)) {
                required.push(json!(name));
            }
            properties.insert(name.clone(), schema);
        }
    }
    (!properties.is_empty()).then(|| json!({ "type": "object", "properties": properties, "required": required }))
}

/// The part as the validator holds it, with the two keywords that a tool adds and without the hidden members.
fn expected_part(validator: Option<&ParameterValidator>, source: ParameterSource) -> Option<Value> {
    let mut part = validator?.part_schema(source)?.clone();
    let is_hidden =
        |name: &str| source == ParameterSource::Header && HIDDEN_HEADERS.contains(&name.to_lowercase().as_str());

    let members = part["properties"].as_object_mut().expect("a part has properties");
    members.retain(|name, _| !is_hidden(name));
    if members.is_empty() {
        return None;
    }
    if source == ParameterSource::Path {
        for member in members.values_mut().filter(|member| member["type"] == "string") {
            let minimum = member["minLength"].as_u64().unwrap_or(0).max(1);
            member["minLength"] = json!(minimum);
        }
    }

    let required: Vec<Value> = part["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|name| !name.as_str().is_some_and(is_hidden))
        .cloned()
        .collect();
    let keywords = part.as_object_mut().expect("a part is an object");
    keywords.remove("required");
    if !required.is_empty() {
        keywords.insert("required".to_string(), Value::Array(required));
    }
    keywords.insert("additionalProperties".to_string(), json!(false));
    Some(part)
}

#[test]
fn each_part_of_every_fixture_route_equals_the_schema_of_its_validator() {
    let handlers = fixture_handlers();
    let registry = SchemaRegistry::new();
    let (mut path, mut query, mut headers, mut body, mut uploads) = (0, 0, 0, 0, 0);
    for (id, handler) in &handlers {
        let metadata = RouteMetadata {
            method: handler["method"].as_str().expect("a method").to_string(),
            path: handler["route"].as_str().expect("a path").to_string(),
            parameter_schema: fixture_parameters(handler),
            request_schema: handler.get("body_schema").cloned(),
            ..RouteMetadata::default()
        };
        let route = Route::from_metadata(metadata, &registry).unwrap_or_else(|error| panic!("{id}: {error}"));
        if uploads_files(handler) {
            let expected = format!(
                "{} {} cannot be a tool: it takes uploaded files",
                route.method, route.path
            );
            assert_eq!(error(nested(&route)), expected, "{id}");
            uploads += 1;
            continue;
        }
        let tool = nested(&route).unwrap_or_else(|error| panic!("{id}: {error}"));
        let schema = &tool.definition().input_schema;
        SchemaValidator::new(schema.clone()).unwrap_or_else(|error| panic!("{id}: {error}"));

        let mut parts = 0;
        for (name, source, count) in [
            ("path", ParameterSource::Path, &mut path),
            ("query", ParameterSource::Query, &mut query),
            ("headers", ParameterSource::Header, &mut headers),
        ] {
            let expected = expected_part(route.parameter_validator.as_ref(), source);
            assert_eq!(schema["properties"].get(name), expected.as_ref(), "{id}: {name}");
            if expected.is_some() {
                *count += 1;
                parts += 1;
            }
        }
        let declared = route.request_validator.as_ref().map(|validator| {
            let mut declared = validator.schema().clone();
            if let Some(keywords) = declared.as_object_mut() {
                keywords.remove("$schema");
            }
            declared
        });
        let restored = schema["properties"].get("body").map(|body| {
            let text = body.to_string().replace("#/properties/body", "#");
            serde_json::from_str::<Value>(&text).expect("valid JSON")
        });
        assert_eq!(restored, declared, "{id}: body");
        if declared.is_some() {
            body += 1;
            parts += 1;
        }
        let shown = schema["properties"].as_object().map_or(0, Map::len);
        assert_eq!(shown, parts, "{id}: only these parts");
        assert_eq!(schema["additionalProperties"], false, "{id}");
    }

    // ~keep The number of fixtures on the day of writing. Fewer means that the loop missed some.
    assert!(handlers.len() >= 596, "{} routes", handlers.len());
    for (name, count, least) in [
        ("path", path, 62),
        ("query", query, 90),
        ("headers", headers, 43),
        ("body", body, 231),
        ("uploaded files", uploads, 14),
    ] {
        assert!(count >= least, "{count} routes with {name}, not {least}");
    }
}

#[test]
fn a_nested_input_requires_the_body_and_each_part_with_a_required_member() {
    let route = route(
        "/users/{id}",
        Some(json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "source": "path" },
                "limit": { "type": "integer", "source": "query" },
                "X-Trace": { "type": "string", "source": "header" },
            },
            "required": ["id", "X-Trace"],
        })),
        Some(json!({ "type": "array", "items": { "type": "string" } })),
    );
    assert_eq!(
        input(nested(&route)),
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "object",
                    "properties": { "id": { "type": "string", "minLength": 1 } },
                    "required": ["id"],
                    "additionalProperties": false,
                },
                "query": {
                    "type": "object",
                    "properties": { "limit": { "type": "integer" } },
                    "additionalProperties": false,
                },
                "headers": {
                    "type": "object",
                    "properties": { "X-Trace": { "type": "string" } },
                    "required": ["X-Trace"],
                    "additionalProperties": false,
                },
                "body": { "type": "array", "items": { "type": "string" } },
            },
            "required": ["path", "headers", "body"],
            "additionalProperties": false,
        })
    );
}

#[test]
fn a_route_without_input_is_a_tool_without_arguments() {
    let empty = json!({ "type": "object", "additionalProperties": false });
    assert_eq!(input(nested(&Route::default())), empty);
    assert_eq!(input(flattened(&Route::default())), empty);
}

#[test]
fn a_larger_minimum_length_of_a_path_parameter_stays() {
    let route = route(
        "/users/{id}/{name}",
        Some(parameters(&json!({
            "id": { "type": "string", "minLength": 3, "source": "path" },
            "name": { "type": "string", "minLength": 0, "source": "path" },
        }))),
        None,
    );
    let members = &input(nested(&route))["properties"]["path"]["properties"];
    assert_eq!(members["id"]["minLength"], 3);
    assert_eq!(members["name"]["minLength"], 1);
}

#[test]
fn a_name_in_the_path_and_the_body_needs_the_nested_input() {
    let route = route(
        "/users/{id}",
        Some(parameters(&json!({ "id": { "type": "integer", "source": "path" } }))),
        Some(json!({ "type": "object", "properties": { "id": { "type": "string" } } })),
    );
    let schema = input(nested(&route));
    assert_eq!(schema["properties"]["path"]["properties"]["id"]["type"], "integer");
    assert_eq!(schema["properties"]["body"]["properties"]["id"]["type"], "string");

    assert_eq!(
        flattened(&route).expect_err("the name is used twice"),
        ToolError::FlattenCollision {
            route: "POST /users/{id}".to_string(),
            name: "id".to_string(),
            first: "path",
            second: "body",
        }
    );
}

#[test]
fn a_flattened_input_has_the_members_of_every_part() {
    let route = route(
        "/users/{id}",
        Some(json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "source": "path" },
                "tag": { "$ref": "#/$defs/Tag", "source": "query" },
            },
            "required": ["id"],
            "$defs": { "Tag": { "type": "string", "maxLength": 5 } },
        })),
        Some(json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "User",
            "type": "object",
            "properties": { "name": { "$ref": "#/$defs/Name" } },
            "required": ["name"],
            "additionalProperties": false,
            "$defs": { "Name": { "type": "string" } },
        })),
    );
    assert_eq!(
        input(flattened(&route)),
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "string", "minLength": 1 },
                "tag": { "$ref": "#/$defs/Tag", "type": "string" },
                "name": { "$ref": "#/$defs/Name" },
            },
            "required": ["id", "name"],
            "additionalProperties": false,
            "$defs": { "Tag": { "type": "string", "maxLength": 5 }, "Name": { "type": "string" } },
        })
    );
}

#[test]
fn a_body_that_is_not_a_plain_object_cannot_be_flattened() {
    for (body, reason) in [
        (
            json!({ "type": "array" }),
            "its type is not `object`; use the nested input",
        ),
        (
            json!({ "type": "object", "allOf": [{ "minProperties": 1 }] }),
            "it has `allOf` at its root; use the nested input",
        ),
        (
            json!({ "$ref": "#/$defs/A", "$defs": { "A": { "type": "object" } } }),
            "it has `$ref` at its root; use the nested input",
        ),
        (
            json!({ "type": "object", "properties": { "child": { "$ref": "#" } } }),
            "the reference `#` points at a schema that the tool schema does not have",
        ),
    ] {
        let route = route("/", None, Some(body));
        assert_eq!(
            error(flattened(&route)),
            format!("POST /: the body schema cannot be used in a tool: {reason}")
        );
        input(nested(&route));
    }
}

#[test]
fn different_definitions_of_one_name_cannot_be_flattened() {
    let route = |name: Value| {
        route(
            "/",
            Some(json!({
                "type": "object",
                "properties": { "a": { "$ref": "#/$defs/Name", "source": "query" } },
                "$defs": { "Name": { "type": "string" } },
            })),
            Some(json!({
                "type": "object",
                "properties": { "b": { "$ref": "#/$defs/Name" } },
                "$defs": { "Name": name },
            })),
        )
    };
    assert_eq!(
        input(flattened(&route(json!({ "type": "string" }))))["$defs"],
        json!({ "Name": { "type": "string" } })
    );
    assert_eq!(
        error(flattened(&route(json!({ "type": "integer" })))),
        "POST /: the body schema cannot be used in a tool: its definition `Name` differs from that of the parameters; \
         use the nested input"
    );
}

#[test]
fn references_of_a_body_point_into_the_body_of_the_tool() {
    let body = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "owner": { "$ref": "#/$defs/User" },
            "children": { "type": "array", "items": { "$ref": "#" } },
            "$ref": { "type": "integer" },
        },
        "$defs": {
            "User": { "type": "object", "properties": { "friend": { "$ref": "#/$defs/User" } }, "required": ["friend"] },
        },
    });
    let schema = input(nested(&route("/", None, Some(body))));
    assert_eq!(
        schema["properties"]["body"],
        json!({
            "type": "object",
            "properties": {
                "owner": { "$ref": "#/properties/body/$defs/User" },
                "children": { "type": "array", "items": { "$ref": "#/properties/body" } },
                "$ref": { "type": "integer" },
            },
            "$defs": {
                "User": {
                    "type": "object",
                    "properties": { "friend": { "$ref": "#/properties/body/$defs/User" } },
                    "required": ["friend"],
                },
            },
        })
    );
    for (body, is_valid) in [
        (json!({ "children": [{ "children": [] }] }), true),
        (json!({ "children": [{ "children": [1] }] }), false),
        (json!({ "owner": {} }), false),
        (json!({ "$ref": 1 }), true),
        (json!({ "$ref": "a" }), false),
    ] {
        assert_eq!(accepts(&schema, &json!({ "body": body })), is_valid, "{body}");
    }
}

#[test]
fn a_reference_inside_data_is_not_rewritten() {
    let data = json!({ "$ref": "#/$defs/User" });
    let body = json!({
        "type": "object",
        "properties": {
            "a": { "const": data },
            "b": { "enum": [data] },
            "c": { "default": data, "examples": [data] },
        },
    });
    let schema = input(nested(&route("/", None, Some(body.clone()))));
    assert_eq!(schema["properties"]["body"], body);
}

#[test]
fn a_part_has_the_definitions_that_it_refers_to() {
    let route = route(
        "/{id}",
        Some(json!({
            "type": "object",
            "properties": {
                "id": { "type": "integer", "source": "path" },
                "tag": { "type": "string", "allOf": [{ "$ref": "#/$defs/Tag" }], "source": "query" },
            },
            "$defs": { "Tag": { "$ref": "#/$defs/Short" }, "Short": { "maxLength": 3 } },
        })),
        None,
    );
    let schema = input(nested(&route));
    assert_eq!(schema["properties"]["path"].get("$defs"), None);
    assert_eq!(
        schema["properties"]["query"],
        json!({
            "type": "object",
            "properties": { "tag": { "type": "string", "allOf": [{ "$ref": "#/properties/query/$defs/Tag" }] } },
            "additionalProperties": false,
            "$defs": {
                "Tag": { "$ref": "#/properties/query/$defs/Short" },
                "Short": { "maxLength": 3 },
            },
        })
    );
    assert!(accepts(
        &schema,
        &json!({ "path": { "id": 1 }, "query": { "tag": "abc" } })
    ));
    assert!(!accepts(
        &schema,
        &json!({ "path": { "id": 1 }, "query": { "tag": "abcd" } })
    ));
}

#[test]
fn a_keyword_that_a_tool_schema_cannot_have_is_refused() {
    for (body, reason) in [
        (json!({ "$id": "https://example.com/a" }), "`$id` is not supported"),
        (
            json!({ "properties": { "a": { "$anchor": "a" } } }),
            "`$anchor` is not supported",
        ),
        (
            json!({ "items": { "$dynamicAnchor": "a" } }),
            "`$dynamicAnchor` is not supported",
        ),
        (
            json!({ "properties": { "a": { "type": "string", "x-mcp-header": "A" } } }),
            "`x-mcp-header` is not supported",
        ),
        (
            json!({ "$ref": "https://json-schema.org/draft/2020-12/schema" }),
            "the reference \"https://json-schema.org/draft/2020-12/schema\" is not local",
        ),
    ] {
        assert_eq!(
            error(nested(&route("/", None, Some(body)))),
            format!("POST /: the body schema cannot be used in a tool: {reason}")
        );
    }

    let mut schema = parameters(&json!({ "a": { "type": "string", "source": "query" } }));
    schema["allOf"] = json!([{ "required": ["a"] }]);
    assert_eq!(
        error(nested(&route("/", Some(schema), None))),
        "POST /: the parameter schema cannot be used in a tool: `allOf` beside `properties` applies to all parameters \
         at once"
    );
}

#[test]
fn a_parameter_that_is_read_as_a_string_is_a_string_in_the_tool() {
    let route = route(
        "/",
        Some(parameters(&json!({
            "union": { "type": ["string", "null"], "maxLength": 3, "source": "query" },
            "any": { "anyOf": [{ "type": "integer" }, { "type": "string" }], "source": "query" },
            "untyped": { "source": "header" },
            "list": { "type": "array", "items": { "type": ["string", "integer"] }, "source": "query" },
            "open_list": { "type": "array", "source": "query" },
        }))),
        None,
    );
    let schema = input(nested(&route));
    assert_eq!(
        schema["properties"]["query"]["properties"],
        json!({
            "union": { "type": "string", "maxLength": 3 },
            "any": { "type": "string", "anyOf": [{ "type": "integer" }, { "type": "string" }] },
            "list": { "type": "array", "items": { "type": "string" } },
            "open_list": { "type": "array", "items": { "type": "string" } },
        })
    );
    assert_eq!(
        schema["properties"]["headers"]["properties"],
        json!({ "untyped": { "type": "string" } })
    );
}

#[test]
fn a_parameter_without_a_string_form_is_refused() {
    let no_string = "without a single type it is read as a string, and it accepts no string";
    for (source, schema, reason) in [
        ("query", json!({ "type": ["integer", "null"] }), no_string.to_string()),
        ("query", json!({ "enum": [1, 2] }), no_string.to_string()),
        (
            "header",
            json!({ "type": "array", "items": { "type": "string" } }),
            "an array is supported only in the query string".to_string(),
        ),
        (
            "query",
            json!({ "type": "object" }),
            "the type `object` has no form in a path, query string or header".to_string(),
        ),
        (
            "query",
            json!({ "type": "array", "items": { "type": ["integer", "null"] } }),
            format!("its items cannot be used: {no_string}"),
        ),
        (
            "query",
            json!({ "type": "array", "prefixItems": [{ "type": "integer" }] }),
            "`prefixItems` is not supported, because every item is read as the same type".to_string(),
        ),
    ] {
        let mut member = schema;
        member["source"] = json!(source);
        assert_eq!(
            error(nested(&route("/", Some(parameters(&json!({ "a": member }))), None))),
            format!("POST /: the {source} schema cannot be used in a tool: `a`: {reason}")
        );
    }
}

#[test]
fn two_names_of_one_header_are_refused() {
    let route = route(
        "/",
        Some(parameters(&json!({
            "x-token": { "type": "string", "source": "header" },
            "x_token": { "type": "string", "source": "header" },
        }))),
        None,
    );
    assert_eq!(
        error(nested(&route)),
        "POST /: the header schema cannot be used in a tool: two parameters read `x-token`"
    );
}

#[test]
fn credentials_and_transport_headers_are_not_in_a_tool_schema() {
    let route = route(
        "/",
        Some(json!({
            "type": "object",
            "properties": {
                "Authorization": { "type": "string", "source": "header" },
                "proxy_authorization": { "type": "string", "source": "header" },
                "Content-Type": { "type": "string", "source": "header" },
                "Host": { "type": "string", "source": "header" },
                "x_api_key": { "type": "string", "source": "header" },
                "X-Trace": { "type": "string", "source": "header" },
                "api_key": { "type": "string", "source": "query" },
                "API_KEY": { "type": "string", "source": "query" },
                "session": { "type": "string", "source": "cookie" },
            },
            "required": ["Authorization", "x_api_key", "api_key", "session"],
        })),
        None,
    );
    let headers = json!({ "X-Trace": { "type": "string" } });
    let query = json!({ "API_KEY": { "type": "string" } });

    let info = ToolInfo::new("a", "A tool.");
    let from_route = |info: &ToolInfo| RouteTool::from_route(&route, info, &["x-api-key"], &["api_key"]);
    assert_eq!(
        input(from_route(&info)),
        json!({
            "type": "object",
            "properties": {
                "headers": { "type": "object", "properties": headers, "additionalProperties": false },
                "query": { "type": "object", "properties": query, "additionalProperties": false },
            },
            "additionalProperties": false,
        })
    );
    assert_eq!(
        input(from_route(&info.flatten_input(true))),
        json!({
            "type": "object",
            "properties": { "X-Trace": { "type": "string" }, "API_KEY": { "type": "string" } },
            "additionalProperties": false,
        })
    );
}

#[test]
fn a_path_name_that_a_query_parameter_uses_is_refused() {
    let route = route(
        "/users/{id}",
        Some(parameters(&json!({ "id": { "type": "string", "source": "query" } }))),
        None,
    );
    assert_eq!(
        error(nested(&route)),
        "POST /users/{id} cannot be a tool: `id` is both a path placeholder and a query parameter; rename one of them"
    );
}

#[test]
fn a_placeholder_is_required_even_if_its_schema_says_optional() {
    let route = route(
        "/users/{id}",
        Some(parameters(
            &json!({ "id": { "type": "string", "source": "path", "optional": true } }),
        )),
        None,
    );
    let tool = nested(&route).expect("the route has a tool form");
    assert_eq!(
        tool.definition().input_schema,
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "object",
                    "properties": { "id": { "type": "string", "minLength": 1 } },
                    "required": ["id"],
                    "additionalProperties": false,
                },
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    );
    assert_eq!(input(flattened(&route))["required"], json!(["id"]));

    // The validator of the route refuses a call without the value, as the schema does. ~keep
    let request = tool
        .map_arguments(None)
        .expect("a missing value is left to the validator");
    assert!(request.path_params.is_empty());
    let none = HashMap::new();
    let errors = route
        .parameter_validator
        .as_ref()
        .expect("a placeholder has a validator")
        .validate_and_extract(&json!({}), &HashMap::new(), &none, &none, &none)
        .expect_err("the path value is missing")
        .errors;
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].error_type, "missing");
    assert_eq!(errors[0].loc, ["path", "id"]);
}

#[test]
fn a_path_parameter_that_is_not_in_the_path_is_refused() {
    let route = route(
        "/users/{id}",
        Some(parameters(
            &json!({ "user_id": { "type": "string", "source": "path" } }),
        )),
        None,
    );
    for tool in [nested(&route), flattened(&route)] {
        assert_eq!(
            error(tool),
            "POST /users/{id} cannot be a tool: the path has no placeholder for the path parameter `user_id`"
        );
    }
}

#[test]
fn an_object_response_is_the_output_schema_itself() {
    for response in [
        json!({ "type": "object", "properties": { "id": { "type": "integer" } } }),
        json!({ "$ref": "#/$defs/A", "$defs": { "A": { "$ref": "#/$defs/B" }, "B": { "type": "object" } } }),
    ] {
        let tool = nested(&returning(response.clone())).expect("the route has a tool form");
        assert_eq!(tool.definition().output_schema, Some(response));
        assert_eq!(tool.wrap_output(json!({ "id": 1 })), json!({ "id": 1 }));
    }
}

#[test]
fn any_other_response_is_wrapped_under_result() {
    for (response, result) in [
        (
            json!({ "type": "array", "items": { "type": "integer" } }),
            json!({ "type": "array", "items": { "type": "integer" } }),
        ),
        (json!({ "type": "string" }), json!({ "type": "string" })),
        (
            json!({ "type": ["object", "null"] }),
            json!({ "type": ["object", "null"] }),
        ),
        (
            json!({ "type": "array", "items": { "$ref": "#/$defs/A" }, "$defs": { "A": { "type": "object" } } }),
            json!({
                "type": "array",
                "items": { "$ref": "#/properties/result/$defs/A" },
                "$defs": { "A": { "type": "object" } },
            }),
        ),
    ] {
        let tool = nested(&returning(response)).expect("the route has a tool form");
        let schema = tool.definition().output_schema.clone().expect("an output schema");
        assert_eq!(
            schema,
            json!({ "type": "object", "properties": { "result": result }, "required": ["result"] })
        );
        SchemaValidator::new(schema).expect("the output schema compiles");
        assert_eq!(tool.wrap_output(json!([1])), json!({ "result": [1] }));
    }
}

#[test]
fn a_route_without_a_response_schema_has_no_output_schema() {
    let tool = nested(&Route::default()).expect("the route has a tool form");
    assert_eq!(tool.definition().output_schema, None);
}
