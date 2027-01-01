//! Routes as tools that an agent can call.
//!
//! A route opts in with a [`ToolInfo`]. [`RouteTool`] derives the tool's definition from the validators that the
//! route already has, and maps the arguments of a call back to the parts of a request.

mod arguments;
mod schema;

use crate::http::Method;
use crate::parameters::ParameterSource;
use crate::problem::ProblemFieldError;
use crate::router::Route;
use crate::security::ApiKeyConfig;
use crate::type_hints::path_placeholders;
use arguments::InputPlan;
use schema::Credentials;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_NAME_LENGTH: usize = 128;

/// Exposes a route as a tool.
///
/// The annotations are hints for the caller. A route with the method `GET` or `HEAD` is read-only, not destructive
/// and idempotent unless this type says otherwise; a route with another method is the opposite of all three.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolInfo {
    /// Name of the tool: 1 to 128 ASCII letters, digits, `_`, `.` or `-`, unique in the application
    pub name: String,
    /// What the tool does, for the model that chooses it
    pub description: String,
    /// Name to show to a person
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Whether a call changes nothing. Unset: true for `GET` and `HEAD`, false for other methods
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// Whether a call can delete or overwrite data. Unset: false for `GET` and `HEAD`, true for other methods
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
    /// Whether a repeated call has no further effect. Unset: true for `GET` and `HEAD`, false for other methods
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent: Option<bool>,
    /// Whether the arguments are one object with the path, query, header and body properties side by side. Unset or
    /// false: one property for each part, `path`, `query`, `headers` and `body`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flatten_input: Option<bool>,
}

impl ToolInfo {
    /// Describe a tool by its name and its description.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            title: None,
            read_only: None,
            destructive: None,
            idempotent: None,
            flatten_input: None,
        }
    }

    /// Set the name to show to a person.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Say whether a call changes nothing.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn read_only(mut self, value: bool) -> Self {
        self.read_only = Some(value);
        self
    }

    /// Say whether a call can delete or overwrite data.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn destructive(mut self, value: bool) -> Self {
        self.destructive = Some(value);
        self
    }

    /// Say whether a repeated call has no further effect.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn idempotent(mut self, value: bool) -> Self {
        self.idempotent = Some(value);
        self
    }

    /// Say whether the arguments are one object with the properties of every part side by side.
    #[cfg_attr(alef, alef(skip))]
    #[must_use]
    pub const fn flatten_input(mut self, value: bool) -> Self {
        self.flatten_input = Some(value);
        self
    }

    fn validate(&self, route: &str) -> Result<(), ToolError> {
        let invalid = |field: &'static str, reason: String| {
            Err(ToolError::InvalidField {
                route: route.to_string(),
                field,
                reason,
            })
        };
        let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-');
        if !self.name.bytes().all(is_allowed) {
            return invalid(
                "name",
                format!(
                    "{:?} has a character other than an ASCII letter, a digit, `_`, `.` or `-`",
                    self.name
                ),
            );
        }
        if self.name.is_empty() || self.name.len() > MAX_NAME_LENGTH {
            return invalid(
                "name",
                format!("it has {} characters, not 1 to {MAX_NAME_LENGTH}", self.name.len()),
            );
        }
        if self.description.trim().is_empty() {
            return invalid("description", "it is empty".to_string());
        }
        if self.title.as_ref().is_some_and(|title| title.trim().is_empty()) {
            return invalid("title", "it is empty".to_string());
        }
        Ok(())
    }

    fn annotations(&self, method: &Method) -> ToolAnnotations {
        let is_safe = matches!(method, Method::Get | Method::Head);
        ToolAnnotations {
            read_only_hint: self.read_only.unwrap_or(is_safe),
            destructive_hint: self.destructive.unwrap_or(!is_safe),
            idempotent_hint: self.idempotent.unwrap_or(is_safe),
        }
    }
}

/// A tool as the Model Context Protocol lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ToolDefinition {
    /// Name that a call uses
    pub name: String,
    /// Name to show to a person
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What the tool does
    pub description: String,
    /// JSON Schema of the arguments, always of an object
    pub input_schema: Value,
    /// JSON Schema of the result, always of an object. `None` if the route has no response schema
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Hints about the effect of a call
    pub annotations: ToolAnnotations,
}

/// Hints about the effect of a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ToolAnnotations {
    /// A call changes nothing
    pub read_only_hint: bool,
    /// A call can delete or overwrite data
    pub destructive_hint: bool,
    /// A repeated call has no further effect
    pub idempotent_hint: bool,
}

/// The tool of one route: its definition and the way back from arguments to a request.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RouteTool {
    route: String,
    definition: ToolDefinition,
    plan: InputPlan,
    wraps_output: bool,
}

impl RouteTool {
    /// Derive the tool of `route` from its validators and `info`.
    ///
    /// `credential_headers` are the API key headers of the server and of this route, in lower case, and
    /// `credential_query` their API key query parameters, spelled as configured. The tool does not show them, and it
    /// never shows cookies or the `Authorization` header.
    ///
    /// # Errors
    ///
    /// Returns an error if a field of `info` is not valid, if the route cannot be a tool, or if one of its schemas
    /// cannot be used in the form that `info` asks for.
    pub fn from_route(
        route: &Route,
        info: &ToolInfo,
        credential_headers: &[&str],
        credential_query: &[&str],
    ) -> Result<Self, ToolError> {
        let label = format!("{} {}", route.method, route.path);
        info.validate(&label)?;
        check_route(route, &label)?;

        let credentials = Credentials {
            headers: credential_headers,
            query: credential_query,
        };
        let input = schema::input(route, &label, info.flatten_input.unwrap_or(false), credentials)?;
        let output = schema::output(route, &label)?;
        let wraps_output = output.as_ref().is_some_and(|output| output.is_wrapped);

        Ok(Self {
            route: label,
            definition: ToolDefinition {
                name: info.name.clone(),
                title: info.title.clone(),
                description: info.description.clone(),
                input_schema: input.schema,
                output_schema: output.map(|output| output.schema),
                annotations: info.annotations(&route.method),
            },
            plan: input.plan,
            wraps_output,
        })
    }

    /// The tool as a listing shows it.
    #[must_use]
    pub const fn definition(&self) -> &ToolDefinition {
        &self.definition
    }

    /// Map the arguments of a call to the parts of a request.
    ///
    /// # Errors
    ///
    /// Returns one entry for each argument that no HTTP request can express: arguments that are not an object, an
    /// unknown part or parameter, a value of the wrong JSON type, an empty path parameter, or a header value with a
    /// character other than printable ASCII, a space or a tab. The validators of the route check everything else.
    pub fn map_arguments(&self, arguments: Option<Value>) -> Result<ToolRequest, Vec<ProblemFieldError>> {
        arguments::map(&self.plan, arguments)
    }

    /// Put a response body in the shape of the output schema: under `result` if the schema of the route is not that of
    /// an object, unchanged otherwise.
    #[must_use]
    pub fn wrap_output(&self, body: Value) -> Value {
        if self.wraps_output {
            json!({ "result": body })
        } else {
            body
        }
    }
}

/// Refuse a route that has no tool form.
fn check_route(route: &Route, label: &str) -> Result<(), ToolError> {
    let unsupported = |reason: String| {
        Err(ToolError::UnsupportedRoute {
            route: label.to_string(),
            reason,
        })
    };
    let has_file_in_body = route
        .request_validator
        .as_ref()
        .is_some_and(|validator| validator.has_binary_fields());
    if route.file_params.is_some() || has_file_in_body {
        return unsupported("it takes uploaded files".to_string());
    }
    if matches!(route.method, Method::Connect | Method::Trace) {
        return unsupported(format!("a tool call cannot stand for a {} request", route.method));
    }
    let Some(validator) = &route.parameter_validator else {
        return Ok(());
    };
    for (source, kind) in [
        (ParameterSource::Query, "query"),
        (ParameterSource::Header, "header"),
        (ParameterSource::Cookie, "cookie"),
    ] {
        let shared = path_placeholders(&route.path)
            .find(|placeholder| validator.part_members(source).any(|(name, _, _)| name == *placeholder));
        if let Some(name) = shared {
            return unsupported(format!(
                "`{name}` is both a path placeholder and a {kind} parameter; rename one of them"
            ));
        }
    }
    let unmatched = validator
        .part_members(ParameterSource::Path)
        .find(|(name, _, _)| !path_placeholders(&route.path).any(|placeholder| placeholder == *name));
    if let Some((name, _, _)) = unmatched {
        return unsupported(format!("the path has no placeholder for the path parameter `{name}`"));
    }
    Ok(())
}

/// The definitions of `tools`, sorted by name.
///
/// # Errors
///
/// Returns [`ToolError::DuplicateName`] if two tools have the same name.
pub fn tool_definitions<'a>(
    tools: impl IntoIterator<Item = &'a RouteTool>,
) -> Result<Vec<&'a ToolDefinition>, ToolError> {
    let mut by_name: BTreeMap<&str, &RouteTool> = BTreeMap::new();
    for tool in tools {
        if let Some(first) = by_name.insert(&tool.definition.name, tool) {
            return Err(ToolError::DuplicateName {
                name: tool.definition.name.clone(),
                first: first.route.clone(),
                second: tool.route.clone(),
            });
        }
    }
    Ok(by_name.into_values().map(RouteTool::definition).collect())
}

/// The tool list of an application: the definition of every route of `routes` that has a [`ToolInfo`], sorted by name.
///
/// `server_api_key` is the API key setting of the server. Neither its header and query parameter nor those of a route
/// are arguments of a tool. `spikard tools export` writes what this function returns.
///
/// # Errors
///
/// Returns the error of [`RouteTool::from_route`] for the first route that cannot be its tool, and
/// [`ToolError::DuplicateName`] if two tools have the same name.
#[cfg_attr(alef, alef(skip))]
pub fn route_tool_definitions<'a>(
    routes: impl IntoIterator<Item = &'a Route>,
    server_api_key: Option<&ApiKeyConfig>,
) -> Result<Vec<ToolDefinition>, ToolError> {
    let tools = routes
        .into_iter()
        .filter_map(|route| {
            let info = route.tool.as_ref()?;
            let api_keys: Vec<&ApiKeyConfig> = server_api_key.into_iter().chain(route.api_key_auth.as_ref()).collect();
            let headers: Vec<String> = api_keys
                .iter()
                .map(|config| config.effective_header_name().to_ascii_lowercase())
                .collect();
            let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
            let query: Vec<&str> = api_keys
                .iter()
                .filter_map(|config| config.query_parameter.as_deref())
                .collect();
            Some(RouteTool::from_route(route, info, &headers, &query))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(tool_definitions(&tools)?.into_iter().cloned().collect())
}

/// The parts of a request that stand for the arguments of a tool call.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ToolRequest {
    /// Path parameters by name, not percent-encoded
    pub path_params: BTreeMap<String, String>,
    /// Query parameters in the order of the query string; an array repeats its name
    pub query: Vec<(String, String)>,
    /// Headers, with the names in lower case
    pub headers: Vec<(String, String)>,
    /// JSON body. `None` if the call has none
    pub body: Option<Value>,
}

/// A route that cannot be the tool that its metadata describes. Found at startup, never during a request.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ToolError {
    /// A field of [`ToolInfo`] is not valid.
    #[error("tool `{field}` of {route}: {reason}")]
    InvalidField {
        /// Method and path of the route
        route: String,
        /// Name of the field
        field: &'static str,
        /// Why the value is rejected
        reason: String,
    },
    /// Two routes have the same tool name.
    #[error("tool name `{name}` is used by {first} and {second}")]
    DuplicateName {
        /// The name
        name: String,
        /// Method and path of one route
        first: String,
        /// Method and path of the other route
        second: String,
    },
    /// Two parts of a flattened input have a member of the same name.
    #[error("{route}: `{name}` is both a {first} and a {second} member; use the nested input")]
    FlattenCollision {
        /// Method and path of the route
        route: String,
        /// Name of the member
        name: String,
        /// One part
        first: &'static str,
        /// The other part
        second: &'static str,
    },
    /// The route has no tool form.
    #[error("{route} cannot be a tool: {reason}")]
    UnsupportedRoute {
        /// Method and path of the route
        route: String,
        /// Why the route is rejected
        reason: String,
    },
    /// A schema of the route cannot be part of a tool schema.
    #[error("{route}: the {part} schema cannot be used in a tool: {reason}")]
    UnsupportedSchema {
        /// Method and path of the route
        route: String,
        /// Part of the request or the response
        part: &'static str,
        /// Why the schema is rejected
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parameters::ParameterValidator;
    use crate::validation::SchemaValidator;
    use std::sync::Arc;

    fn field_error(info: &ToolInfo) -> Option<(&'static str, String)> {
        match info.validate("GET /users") {
            Ok(()) => None,
            Err(ToolError::InvalidField { route, field, reason }) => {
                assert_eq!(route, "GET /users");
                Some((field, reason))
            }
            Err(error) => panic!("not a field error: {error}"),
        }
    }

    fn tool(name: &str, route: &str, wraps_output: bool) -> RouteTool {
        let info = ToolInfo::new(name, "A tool.");
        RouteTool {
            route: route.to_string(),
            definition: ToolDefinition {
                annotations: info.annotations(&Method::Get),
                name: info.name,
                title: None,
                description: info.description,
                input_schema: json!({ "type": "object", "additionalProperties": false }),
                output_schema: None,
            },
            plan: InputPlan::Nested {
                parameters: Vec::new(),
                has_body: false,
            },
            wraps_output,
        }
    }

    #[test]
    fn a_name_with_the_allowed_characters_and_length_is_valid() {
        for name in ["a", "Get_user.v2-beta", "x".repeat(128).as_str()] {
            assert_eq!(field_error(&ToolInfo::new(name, "Text.")), None, "{name}");
        }
    }

    #[test]
    fn a_name_outside_the_allowed_characters_or_length_is_an_error_of_the_name() {
        for (name, reason) in [
            ("", "it has 0 characters, not 1 to 128"),
            ("x".repeat(129).as_str(), "it has 129 characters, not 1 to 128"),
            (
                "get user",
                "\"get user\" has a character other than an ASCII letter, a digit, `_`, `.` or `-`",
            ),
            (
                "caf\u{e9}",
                "\"caf\u{e9}\" has a character other than an ASCII letter, a digit, `_`, `.` or `-`",
            ),
        ] {
            assert_eq!(
                field_error(&ToolInfo::new(name, "Text.")),
                Some(("name", reason.to_string()))
            );
        }
    }

    #[test]
    fn a_blank_description_or_title_is_an_error_of_its_field() {
        let empty = "it is empty".to_string();
        assert_eq!(
            field_error(&ToolInfo::new("a", " \n")),
            Some(("description", empty.clone()))
        );
        assert_eq!(
            field_error(&ToolInfo::new("a", "Text.").title("\t")),
            Some(("title", empty))
        );
        assert_eq!(field_error(&ToolInfo::new("a", "Text.").title("A")), None);
    }

    #[test]
    fn unset_annotations_follow_the_method() {
        let info = ToolInfo::new("a", "Text.");
        for (method, read_only_hint, destructive_hint, idempotent_hint) in [
            (Method::Get, true, false, true),
            (Method::Head, true, false, true),
            (Method::Post, false, true, false),
            (Method::Put, false, true, false),
            (Method::Patch, false, true, false),
            (Method::Delete, false, true, false),
            (Method::Options, false, true, false),
        ] {
            assert_eq!(
                info.annotations(&method),
                ToolAnnotations {
                    read_only_hint,
                    destructive_hint,
                    idempotent_hint,
                },
                "{method}"
            );
        }
    }

    #[test]
    fn a_set_annotation_replaces_only_its_own_default() {
        let annotations = |info: ToolInfo| {
            let hints = info.annotations(&Method::Put);
            (hints.read_only_hint, hints.destructive_hint, hints.idempotent_hint)
        };
        let info = ToolInfo::new("a", "Text.");
        assert_eq!(annotations(info.clone().read_only(true)), (true, true, false));
        assert_eq!(annotations(info.clone().destructive(false)), (false, false, false));
        assert_eq!(annotations(info.idempotent(true)), (false, true, true));
    }

    #[test]
    fn tool_info_reads_the_short_form_and_refuses_an_unknown_field() {
        let info: ToolInfo = serde_json::from_value(json!({ "name": "a", "description": "Text." })).expect("valid");
        assert_eq!(info, ToolInfo::new("a", "Text."));
        assert_eq!(
            serde_json::to_value(&info).expect("serializes"),
            json!({ "name": "a", "description": "Text." })
        );

        let unknown = json!({ "name": "a", "description": "Text.", "readonly": true });
        assert!(serde_json::from_value::<ToolInfo>(unknown).is_err());
    }

    #[test]
    fn a_definition_has_the_member_names_of_the_protocol() {
        let mut definition = tool("a", "GET /a", false).definition;
        assert_eq!(
            serde_json::to_value(&definition).expect("serializes"),
            json!({
                "name": "a",
                "description": "A tool.",
                "inputSchema": { "type": "object", "additionalProperties": false },
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
            })
        );

        definition.title = Some("A".to_string());
        definition.output_schema = Some(json!({ "type": "object" }));
        let value = serde_json::to_value(&definition).expect("serializes");
        assert_eq!(value["title"], "A");
        assert_eq!(value["outputSchema"], json!({ "type": "object" }));
    }

    #[test]
    fn definitions_are_sorted_by_name() {
        let tools = [
            tool("b", "GET /b", false),
            tool("a", "GET /a", false),
            tool("B", "GET /c", false),
        ];
        let names: Vec<&str> = tool_definitions(&tools)
            .expect("the names differ")
            .into_iter()
            .map(|definition| definition.name.as_str())
            .collect();
        assert_eq!(names, ["B", "a", "b"]);
    }

    #[test]
    fn a_duplicate_name_names_both_routes() {
        let tools = [
            tool("a", "GET /a", false),
            tool("b", "GET /b", false),
            tool("a", "POST /a", false),
        ];
        let error = tool_definitions(&tools).expect_err("the name `a` is used twice");
        assert_eq!(error.to_string(), "tool name `a` is used by GET /a and POST /a");
    }

    #[test]
    fn the_tool_list_has_the_routes_with_tool_metadata_sorted_by_name() {
        let route = |path: &str, name: Option<&str>| Route {
            path: path.to_string(),
            tool: name.map(|name| Arc::new(ToolInfo::new(name, "A tool."))),
            ..Route::default()
        };
        let routes = [route("/b", Some("b")), route("/none", None), route("/a", Some("a"))];
        let names: Vec<String> = route_tool_definitions(&routes, None)
            .expect("the routes can be tools")
            .into_iter()
            .map(|definition| definition.name)
            .collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn output_is_wrapped_only_for_a_wrapped_schema() {
        assert_eq!(
            tool("a", "GET /a", true).wrap_output(json!([1])),
            json!({ "result": [1] })
        );
        assert_eq!(
            tool("a", "GET /a", false).wrap_output(json!({ "id": 1 })),
            json!({ "id": 1 })
        );
    }

    #[test]
    fn a_route_without_a_tool_form_is_refused() {
        let files = Route {
            file_params: Some(json!({ "avatar": { "required": true } })),
            ..Route::default()
        };
        let upload = |schema: Value| Route {
            request_validator: Some(Arc::new(SchemaValidator::new(schema).expect("valid schema"))),
            ..Route::default()
        };
        let file = json!({ "type": "string", "format": "binary" });
        let one_file = upload(json!({ "type": "object", "properties": { "avatar": file } }));
        let many_files = upload(json!({
            "type": "object",
            "properties": { "photos": { "type": "array", "items": file } },
        }));
        let trace = Route {
            method: Method::Trace,
            ..Route::default()
        };
        for (route, reason) in [
            (files, "GET / cannot be a tool: it takes uploaded files"),
            (one_file, "GET / cannot be a tool: it takes uploaded files"),
            (many_files, "GET / cannot be a tool: it takes uploaded files"),
            (
                trace,
                "TRACE / cannot be a tool: a tool call cannot stand for a TRACE request",
            ),
        ] {
            let label = format!("{} {}", route.method, route.path);
            let error = check_route(&route, &label).expect_err("the route has no tool form");
            assert_eq!(error.to_string(), reason);
        }
    }

    #[test]
    fn a_placeholder_that_shares_its_name_with_another_parameter_is_refused() {
        let route = |source: &str| Route {
            path: "/users/{id}".to_string(),
            parameter_validator: Some(
                ParameterValidator::new(json!({
                    "type": "object",
                    "properties": { "id": { "type": "string", "source": source } },
                }))
                .expect("valid schema"),
            ),
            ..Route::default()
        };
        for source in ["query", "header", "cookie"] {
            let error = check_route(&route(source), "GET /users/{id}").expect_err("the name is shared");
            assert_eq!(
                error.to_string(),
                format!(
                    "GET /users/{{id}} cannot be a tool: `id` is both a path placeholder and a {source} parameter; \
                     rename one of them"
                )
            );
        }
        assert_eq!(check_route(&route("path"), "GET /users/{id}"), Ok(()));
    }
}
