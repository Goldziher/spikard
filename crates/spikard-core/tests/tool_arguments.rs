//! The arguments of a tool call must pass exactly when the same HTTP request does.

use proptest::prelude::*;
use proptest::sample::select;
use proptest::test_runner::TestRunner;
use serde_json::{Map, Value, json};
use spikard_core::{
    Method, ParameterValidator, ProblemFieldError, Route, RouteTool, SchemaValidator, ToolInfo, ToolRequest,
    ValidationError,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

/// What the validators of a route read.
#[derive(Default)]
struct HttpParts {
    path: HashMap<String, String>,
    query: HashMap<String, Vec<String>>,
    headers: HashMap<String, String>,
    body: Option<Value>,
}

impl HttpParts {
    fn new(path: &[(&str, &str)], query: &[(&str, &str)], headers: &[(&str, &str)], body: Value) -> Self {
        let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect()
        };
        Self {
            path: owned(path).into_iter().collect(),
            query: by_name(owned(query)),
            headers: owned(headers).into_iter().collect(),
            body: Some(body),
        }
    }
}

impl From<ToolRequest> for HttpParts {
    fn from(request: ToolRequest) -> Self {
        Self {
            path: request.path_params.into_iter().collect(),
            query: by_name(request.query),
            headers: request.headers.into_iter().collect(),
            body: request.body,
        }
    }
}

fn by_name(pairs: Vec<(String, String)>) -> HashMap<String, Vec<String>> {
    let mut values: HashMap<String, Vec<String>> = HashMap::new();
    for (name, value) in pairs {
        values.entry(name).or_default().push(value);
    }
    values
}

/// Run the validators of `route` like the server does: the body first, an absent one as `null`.
fn validate(route: &Route, parts: &HttpParts) -> Result<(), Vec<ProblemFieldError>> {
    let entries = |error: ValidationError| -> Vec<ProblemFieldError> {
        error.errors.into_iter().map(ProblemFieldError::from).collect()
    };
    if let Some(validator) = &route.request_validator {
        validator
            .validate(parts.body.as_ref().unwrap_or(&Value::Null))
            .map_err(entries)?;
    }
    if let Some(validator) = &route.parameter_validator {
        validator
            .validate_and_extract(&json!({}), &parts.query, &parts.path, &parts.headers, &HashMap::new())
            .map_err(entries)?;
    }
    Ok(())
}

fn route(path: &str, parameters: Value, body: Option<Value>) -> Route {
    Route {
        method: Method::Post,
        path: path.to_string(),
        parameter_validator: Some(ParameterValidator::new(parameters).expect("valid parameter schema")),
        request_validator: body.map(|schema| Arc::new(SchemaValidator::new(schema).expect("valid body schema"))),
        ..Route::default()
    }
}

fn tool(route: &Route, is_flat: bool) -> RouteTool {
    let info = ToolInfo::new("a", "A tool.").flatten_input(is_flat);
    RouteTool::from_route(route, &info, &[], &[]).expect("the route has a tool form")
}

fn call(route: &Route, tool: &RouteTool, arguments: Value) -> Result<(), Vec<ProblemFieldError>> {
    let request = tool.map_arguments(Some(arguments))?;
    validate(route, &request.into())
}

/// Whether `arguments` match the schema that the tool shows.
fn matches_schema(tool: &RouteTool, arguments: &Value) -> bool {
    SchemaValidator::new(tool.definition().input_schema.clone())
        .expect("the input schema compiles")
        .is_valid(arguments)
}

/// A declared parameter or body member, and the argument that a call gives for it.
#[derive(Debug, Clone)]
struct Member {
    schema: Value,
    is_required: bool,
    value: Option<Value>,
}

#[derive(Debug, Clone)]
struct Case {
    path: Vec<Member>,
    query: Vec<Member>,
    headers: Vec<Member>,
    /// The members, and whether others are allowed
    body: Option<(Vec<Member>, bool)>,
    is_flat: bool,
    /// Where to add an argument that nothing declares: `root` or the name of a part
    unknown: Option<&'static str>,
}

type NamedMembers = Vec<(String, Member)>;

fn named(prefix: &str, members: &[Member]) -> NamedMembers {
    members
        .iter()
        .enumerate()
        .map(|(index, member)| (format!("{prefix}{index}"), member.clone()))
        .collect()
}

fn values(members: NamedMembers) -> Map<String, Value> {
    members
        .into_iter()
        .filter_map(|(name, member)| Some((name, member.value?)))
        .collect()
}

impl Case {
    /// `source` keyword, name of the part, and members of each parameter part.
    fn parts(&self) -> [(&'static str, &'static str, NamedMembers); 3] {
        [
            ("path", "path", named("p", &self.path)),
            ("query", "query", named("q", &self.query)),
            ("header", "headers", named("x_h", &self.headers)),
        ]
    }

    fn route(&self) -> Route {
        let mut path = "/items".to_string();
        let mut properties = Map::new();
        let mut required = Vec::new();
        for (source, _, members) in self.parts() {
            for (name, member) in members {
                let is_path = source == "path";
                if is_path {
                    path.extend(["/{", name.as_str(), "}"]);
                }
                if is_path || member.is_required {
                    required.push(name.clone());
                }
                let mut schema = member.schema;
                schema["source"] = json!(source);
                properties.insert(name, schema);
            }
        }
        let parameters = json!({ "type": "object", "properties": properties, "required": required });
        route(&path, parameters, self.body_schema())
    }

    fn body_schema(&self) -> Option<Value> {
        let (members, is_open) = self.body.as_ref()?;
        let members = named("b", members);
        let required: Vec<&String> = members
            .iter()
            .filter(|(_, member)| member.is_required)
            .map(|(name, _)| name)
            .collect();
        let properties: Map<String, Value> = members
            .iter()
            .map(|(name, member)| (name.clone(), member.schema.clone()))
            .collect();
        let mut schema = json!({ "type": "object", "properties": properties, "required": required });
        if !is_open {
            schema["additionalProperties"] = json!(false);
        }
        Some(schema)
    }

    fn arguments(&self) -> Value {
        let mut root = Map::new();
        for (_, part, members) in self.parts() {
            let values = values(members);
            if self.is_flat {
                root.extend(values);
            } else if !values.is_empty() {
                root.insert(part.to_string(), Value::Object(values));
            }
        }
        if let Some((members, _)) = &self.body {
            let values = values(named("b", members));
            if self.is_flat {
                root.extend(values);
            } else {
                root.insert("body".to_string(), Value::Object(values));
            }
        }
        match self.unknown {
            Some("root") => {
                root.insert("unknown".to_string(), json!(true));
            }
            Some(part) => {
                if let Some(Value::Object(members)) = root.get_mut(part) {
                    members.insert("unknown".to_string(), json!(true));
                }
            }
            None => {}
        }
        Value::Object(root)
    }
}

fn scalar_schemas() -> Vec<Value> {
    vec![
        json!({ "type": "string" }),
        json!({ "type": "string", "minLength": 2, "maxLength": 5 }),
        json!({ "type": "string", "enum": ["red", "a/b"] }),
        json!({ "type": "string", "pattern": "^[a-z]+$" }),
        json!({ "type": "integer" }),
        json!({ "type": "integer", "minimum": -3, "maximum": 8 }),
        json!({ "type": "number" }),
        json!({ "type": "number", "exclusiveMinimum": 0, "maximum": 2.5 }),
        json!({ "type": "boolean" }),
    ]
}

/// Schemas without one single type, which a parameter reads as a string.
fn untyped_schemas() -> Vec<Value> {
    vec![
        json!({}),
        json!({ "type": ["string", "null"], "maxLength": 4 }),
        json!({ "anyOf": [{ "type": "string", "maxLength": 3 }, { "type": "integer" }] }),
    ]
}

fn array_schemas() -> Vec<Value> {
    let mut schemas = Vec::new();
    for items in scalar_schemas() {
        schemas.push(json!({ "type": "array", "items": items }));
        schemas.push(json!({ "type": "array", "items": items, "minItems": 2, "maxItems": 2 }));
    }
    schemas
}

fn parameter_schemas() -> Vec<Value> {
    [scalar_schemas(), untyped_schemas()].concat()
}

/// Values that are usually, not always, valid for `schema`. `text` is a pattern for free text.
///
/// An array always has an item: `an_empty_array_is_an_absent_parameter` covers the other case.
fn value_for(schema: &Value, text: &'static str) -> BoxedStrategy<Value> {
    let matching = match schema["type"].as_str() {
        Some("integer") => prop_oneof![
            (-5_i64..12).prop_map(Value::from),
            (-5_i32..12).prop_map(|number| Value::from(f64::from(number))),
            any::<i64>().prop_map(Value::from),
        ]
        .boxed(),
        Some("number") => prop_oneof![
            (-1_i64..4).prop_map(Value::from),
            (-0.5_f64..3.0).prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
        ]
        .boxed(),
        Some("boolean") => any::<bool>().prop_map(Value::from).boxed(),
        Some("array") => prop::collection::vec(value_for(&schema["items"], text), 1..4)
            .prop_map(Value::from)
            .boxed(),
        _ => prop_oneof![
            3 => select(vec!["red", "a/b", "ab", "%2F"]).prop_map(Value::from),
            1 => select(vec!["", "5", "true", " "]).prop_map(Value::from),
            2 => text.prop_map(Value::from),
        ]
        .boxed(),
    };
    let other = select(vec![
        json!(null),
        json!("5"),
        json!(7),
        json!(1.5),
        json!(true),
        json!(["a"]),
        json!([1, 2]),
        json!({ "a": 1 }),
    ]);
    prop_oneof![9 => matching, 1 => other].boxed()
}

fn members(schemas: Vec<Value>, text: &'static str) -> BoxedStrategy<Vec<Member>> {
    let member = (select(schemas), any::<bool>()).prop_flat_map(move |(schema, is_required)| {
        prop::option::weighted(0.85, value_for(&schema, text)).prop_map(move |value| Member {
            schema: schema.clone(),
            is_required,
            value,
        })
    });
    prop::collection::vec(member, 0..3).boxed()
}

fn cases() -> impl Strategy<Value = Case> {
    const ANY_TEXT: &str = "\\PC{0,6}";
    const HEADER_TEXT: &str = "[ -~]{0,6}";

    let query = [parameter_schemas(), array_schemas()].concat();
    let object = json!({ "type": "object", "properties": { "a": { "type": "integer" } }, "required": ["a"] });
    let body = [parameter_schemas(), array_schemas(), vec![object]].concat();
    (
        members(parameter_schemas(), ANY_TEXT),
        members(query, ANY_TEXT),
        members(parameter_schemas(), HEADER_TEXT),
        prop::option::of((members(body, ANY_TEXT), any::<bool>())),
        any::<bool>(),
        prop::option::weighted(0.1, select(vec!["root", "path", "query", "headers", "body"])),
    )
        .prop_map(|(path, query, headers, body, is_flat, unknown)| Case {
            path,
            query,
            headers,
            body,
            is_flat,
            unknown,
        })
}

#[test]
fn arguments_match_the_tool_schema_exactly_when_the_route_accepts_them() {
    let mut runner = TestRunner::new(ProptestConfig {
        cases: 512,
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    let accepted = Cell::new(0_u32);
    let refused = Cell::new(0_u32);

    let outcome = runner.run(&cases(), |case| {
        let route = case.route();
        let tool = tool(&route, case.is_flat);
        let arguments = case.arguments();
        let is_valid = matches_schema(&tool, &arguments);
        let result = call(&route, &tool, arguments.clone());
        prop_assert_eq!(
            is_valid,
            result.is_ok(),
            "arguments {}, tool schema {}, route answers {:?}",
            arguments,
            tool.definition().input_schema,
            result
        );
        let counter = if is_valid { &accepted } else { &refused };
        counter.set(counter.get() + 1);
        Ok(())
    });

    if let Err(error) = outcome {
        panic!("{error}");
    }
    // One outcome alone would prove nothing. ~keep
    assert!(accepted.get() >= 50, "only {} accepted calls", accepted.get());
    assert!(refused.get() >= 50, "only {} refused calls", refused.get());
}

fn items_route() -> Route {
    route(
        "/items/{id}",
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "integer", "minimum": 1, "source": "path" },
                "limit": { "type": "integer", "maximum": 10, "source": "query" },
                "tags": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "source": "query" },
                "x_token": { "type": "string", "minLength": 3, "source": "header" },
            },
            "required": ["id"],
        }),
        Some(json!({
            "type": "object",
            "properties": { "name": { "type": "string" } },
            "required": ["name"],
        })),
    )
}

#[test]
fn entries_equal_those_of_the_http_request() {
    let route = items_route();
    let tool = tool(&route, false);
    let name = json!({ "name": "Ada" });
    let id: &[(&str, &str)] = &[("id", "1")];

    for (arguments, http, error_type, loc) in [
        (
            json!({ "body": name }),
            HttpParts::new(&[], &[], &[], name.clone()),
            "missing",
            ["path", "id"],
        ),
        (
            json!({ "path": { "id": 0 }, "body": name }),
            HttpParts::new(&[("id", "0")], &[], &[], name.clone()),
            "greater_than_equal",
            ["path", "id"],
        ),
        (
            json!({ "path": { "id": 5.5 }, "body": name }),
            HttpParts::new(&[("id", "5.5")], &[], &[], name.clone()),
            "int_parsing",
            ["path", "id"],
        ),
        (
            json!({ "path": { "id": 9_223_372_036_854_775_808_u64 }, "body": name }),
            HttpParts::new(&[("id", "9223372036854775808")], &[], &[], name.clone()),
            "int_parsing",
            ["path", "id"],
        ),
        (
            json!({ "path": { "id": 1 }, "query": { "limit": 11 }, "body": name }),
            HttpParts::new(id, &[("limit", "11")], &[], name.clone()),
            "less_than_equal",
            ["query", "limit"],
        ),
        (
            json!({ "path": { "id": 1 }, "query": { "tags": [4] }, "body": name }),
            HttpParts::new(id, &[("tags", "4")], &[], name.clone()),
            "too_short",
            ["query", "tags"],
        ),
        (
            json!({ "path": { "id": 1 }, "headers": { "x_token": "ab" }, "body": name }),
            HttpParts::new(id, &[], &[("x-token", "ab")], name.clone()),
            "string_too_short",
            ["headers", "x-token"],
        ),
        (
            json!({ "path": { "id": 1 }, "body": {} }),
            HttpParts::new(id, &[], &[], json!({})),
            "missing",
            ["body", "name"],
        ),
    ] {
        let entries = call(&route, &tool, arguments).expect_err("one value is not valid");
        assert_eq!(
            entries,
            validate(&route, &http).expect_err("the same value is not valid")
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].error_type, error_type);
        assert_eq!(entries[0].loc, loc);
    }
}

#[test]
fn a_missing_body_is_refused_like_an_empty_http_body() {
    let route = items_route();
    let entries = call(&route, &tool(&route, false), json!({ "path": { "id": 1 } })).expect_err("the body is required");
    let http = HttpParts {
        path: HashMap::from([("id".to_string(), "1".to_string())]),
        ..HttpParts::default()
    };
    assert_eq!(entries, validate(&route, &http).expect_err("the body is required"));
}

#[test]
fn an_integer_outside_64_bits_matches_the_schema_but_not_the_route() {
    let route = items_route();
    let tool = tool(&route, false);
    let arguments = json!({ "path": { "id": 9_223_372_036_854_775_808_u64 }, "body": { "name": "Ada" } });
    assert!(matches_schema(&tool, &arguments));
    assert!(call(&route, &tool, arguments).is_err());
}

#[test]
fn an_empty_array_is_an_absent_parameter() {
    let array = |is_required: bool| {
        let required = if is_required { json!(["tags"]) } else { json!([]) };
        route(
            "/items",
            json!({
                "type": "object",
                "properties": { "tags": { "type": "array", "items": { "type": "string" }, "source": "query" } },
                "required": required,
            }),
            None,
        )
    };
    let arguments = json!({ "query": { "tags": [] } });

    let optional = array(false);
    assert_eq!(call(&optional, &tool(&optional, false), arguments.clone()), Ok(()));

    let required = array(true);
    let entries = call(&required, &tool(&required, false), arguments).expect_err("the parameter is missing");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].error_type, "missing");
    assert_eq!(entries[0].loc, ["query", "tags"]);
}

#[test]
fn a_format_is_checked_like_in_the_http_request() {
    for (format, text, matches, accepts) in [
        ("uuid", "550e8400-e29b-41d4-a716-446655440000", true, true),
        ("uuid", "550e8400", false, false),
        ("date", "2024-02-29", true, true),
        ("date", "2023-02-29", false, false),
        ("date-time", "2024-01-02T03:04:05Z", true, true),
        ("date-time", "2024-01-02", false, false),
        ("time", "03:04:05Z", true, true),
        ("time", "25:00:00Z", false, false),
        // The HTTP parser reads at most nine digits of a second. ~keep
        ("time", "03:04:05.1234567891Z", true, false),
        ("duration", "PT1H30M", true, true),
        ("duration", "soon", false, false),
    ] {
        let route = route(
            "/items",
            json!({
                "type": "object",
                "properties": { "at": { "type": "string", "format": format, "source": "query" } },
                "required": ["at"],
            }),
            None,
        );
        let tool = tool(&route, false);
        let arguments = json!({ "query": { "at": text } });
        assert_eq!(matches_schema(&tool, &arguments), matches, "schema of {format}: {text}");
        assert_eq!(
            call(&route, &tool, arguments).is_ok(),
            accepts,
            "route with {format}: {text}"
        );
    }
}

#[test]
fn text_reaches_the_request_unchanged_and_a_header_cannot_hold_a_newline() {
    let schema = json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "source": "path" },
            "q": { "type": "string", "source": "query" },
            "x_note": { "type": "string", "source": "header" },
        },
        "required": ["id"],
    });
    let route = route("/items/{id}", schema, None);
    for is_flat in [false, true] {
        let tool = tool(&route, is_flat);
        let arguments = |text: &str, note: &str| {
            if is_flat {
                json!({ "id": text, "q": text, "x_note": note })
            } else {
                json!({ "path": { "id": text }, "query": { "q": text }, "headers": { "x_note": note } })
            }
        };
        for text in ["a/b", "%2F", "\u{43a}\u{43b}\u{44e}\u{447}"] {
            let request = tool
                .map_arguments(Some(arguments(text, "ok")))
                .expect("any text fits a path and a query");
            assert_eq!(request.path_params["id"], text);
            assert_eq!(request.query, [("q".to_string(), text.to_string())]);
            assert_eq!(request.headers, [("x-note".to_string(), "ok".to_string())]);
        }

        let entries = tool
            .map_arguments(Some(arguments("a", "a\nx-role: admin")))
            .expect_err("a header has one line");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].loc, ["headers", "x-note"]);
    }
}
