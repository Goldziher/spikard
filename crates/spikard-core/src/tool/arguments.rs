//! From the arguments of a tool call to the parts of a request.

use super::ToolRequest;
use crate::parameters::ParameterSource;
use crate::problem::ProblemFieldError;
use serde_json::{Map, Number, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// First element of the location of an error that belongs to no part of the request
const ARGUMENTS: &str = "arguments";
const BODY: &str = "body";

/// How the arguments of one tool map to a request. [`super::schema::input`] builds it with the schema, so both accept
/// the same names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InputPlan {
    /// One property for each part: `path`, `query`, `headers` and `body`.
    Nested {
        parameters: Vec<PlannedParameter>,
        has_body: bool,
    },
    /// The members of every part in one object.
    Flattened {
        parameters: Vec<PlannedParameter>,
        /// `None` if the route has no request schema. Otherwise the request always has a body, `{}` at least
        body: Option<FlattenedBody>,
    },
}

/// A parameter that the tool shows. A credential or a header of the transport is not in the plan, so an argument with
/// its name is unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlannedParameter {
    /// Path, query or header; never a cookie
    pub(super) source: ParameterSource,
    /// Name of the property in the arguments
    pub(super) name: String,
    /// Name in the request: `x-token` for the header property `x_token`, otherwise the same as `name`
    pub(super) key: String,
    pub(super) kind: ParameterKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParameterKind {
    Scalar(ScalarKind),
    /// A query parameter that is repeated for each item
    Array(ScalarKind),
}

/// The JSON type that the parameter validator reads a string as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScalarKind {
    /// Also every parameter that the tool schema narrows to a string
    String,
    Integer,
    Number,
    Boolean,
}

/// The members of a body whose properties are beside the parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FlattenedBody {
    pub(super) members: BTreeSet<String>,
    /// Whether the tool schema allows a name that no part declares. Such an argument is a member of the body
    pub(super) is_open: bool,
}

/// Map `arguments` to a request. Absent arguments are an empty object.
///
/// Returns every argument that no HTTP request can express. An array without items is absent from the request, because a
/// query string cannot hold it. A missing value, a bound, a format and the content of the body are left to the
/// validators of the route.
pub(super) fn map(plan: &InputPlan, arguments: Option<Value>) -> Result<ToolRequest, Vec<ProblemFieldError>> {
    let mut mapping = Mapping {
        request: ToolRequest {
            path_params: BTreeMap::new(),
            query: Vec::new(),
            headers: Vec::new(),
            body: None,
        },
        errors: Vec::new(),
    };
    match arguments.unwrap_or_else(|| Value::Object(Map::new())) {
        Value::Object(members) => match plan {
            InputPlan::Nested { parameters, has_body } => mapping.nested(parameters, *has_body, members),
            InputPlan::Flattened { parameters, body } => mapping.flattened(parameters, body.as_ref(), members),
        },
        other => mapping
            .errors
            .push(wrong_type(vec![ARGUMENTS.to_string()], "object", other)),
    }
    if mapping.errors.is_empty() {
        Ok(mapping.request)
    } else {
        Err(mapping.errors)
    }
}

/// A request in the making, and what is wrong with the arguments so far.
struct Mapping {
    request: ToolRequest,
    errors: Vec<ProblemFieldError>,
}

impl Mapping {
    fn nested(&mut self, parameters: &[PlannedParameter], has_body: bool, mut parts: Map<String, Value>) {
        for source in [ParameterSource::Path, ParameterSource::Query, ParameterSource::Header] {
            let mut planned = parameters
                .iter()
                .filter(|parameter| parameter.source == source)
                .peekable();
            // Without a parameter to show, the tool schema has no such part: it stays in `parts` as unknown. ~keep
            if planned.peek().is_none() {
                continue;
            }
            let part = part_name(source);
            match parts.remove(part) {
                None => {}
                Some(Value::Object(mut members)) => {
                    self.parameters(planned, &mut members);
                    self.errors
                        .extend(members.into_iter().map(|(name, _)| unknown(part, name)));
                }
                Some(other) => self.errors.push(wrong_type(vec![part.to_string()], "object", other)),
            }
        }
        if has_body {
            self.request.body = parts.remove(BODY);
        }
        self.errors
            .extend(parts.into_iter().map(|(name, _)| unknown(ARGUMENTS, name)));
    }

    fn flattened(
        &mut self,
        parameters: &[PlannedParameter],
        body: Option<&FlattenedBody>,
        mut members: Map<String, Value>,
    ) {
        self.parameters(parameters.iter(), &mut members);
        let mut object = Map::new();
        for (name, value) in members {
            if body.is_some_and(|body| body.is_open || body.members.contains(&name)) {
                object.insert(name, value);
            } else {
                self.errors.push(unknown(ARGUMENTS, name));
            }
        }
        self.request.body = body.map(|_| Value::Object(object));
    }

    /// Take the values of `planned` out of `members`.
    fn parameters<'a>(
        &mut self,
        planned: impl Iterator<Item = &'a PlannedParameter>,
        members: &mut Map<String, Value>,
    ) {
        for parameter in planned {
            if let Some(value) = members.remove(&parameter.name) {
                self.parameter(parameter, value);
            }
        }
    }

    fn parameter(&mut self, parameter: &PlannedParameter, value: Value) {
        let loc = vec![part_name(parameter.source).to_string(), parameter.key.clone()];
        match (parameter.kind, value) {
            (ParameterKind::Scalar(kind), value) => self.scalar(parameter, kind, value, loc),
            (ParameterKind::Array(kind), Value::Array(items)) => {
                for (index, item) in items.into_iter().enumerate() {
                    let mut loc = loc.clone();
                    loc.push(index.to_string());
                    self.scalar(parameter, kind, item, loc);
                }
            }
            (ParameterKind::Array(_), other) => self.errors.push(wrong_type(loc, "array", other)),
        }
    }

    fn scalar(&mut self, parameter: &PlannedParameter, kind: ScalarKind, value: Value, loc: Vec<String>) {
        let text = match scalar_text(kind, value) {
            Ok(text) => text,
            Err(value) => {
                self.errors.push(wrong_type(loc, kind.json_type(), value));
                return;
            }
        };
        let key = parameter.key.clone();
        match parameter.source {
            ParameterSource::Path if text.is_empty() => {
                self.errors.push(refused(
                    loc,
                    "A path parameter cannot be empty".to_string(),
                    text.into(),
                ));
            }
            ParameterSource::Path => {
                self.request.path_params.insert(key, text);
            }
            ParameterSource::Query => self.request.query.push((key, text)),
            ParameterSource::Header if !is_header_text(&text) => {
                let msg = "A header value can have only printable ASCII characters, spaces and tabs".to_string();
                self.errors.push(refused(loc, msg, text.into()));
            }
            ParameterSource::Header => self.request.headers.push((key, text)),
            ParameterSource::Cookie => self.errors.push(unknown(part_name(parameter.source), key)),
        }
    }
}

impl ScalarKind {
    const fn json_type(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
        }
    }
}

/// Name of a part, both as a property of the nested arguments and in the location of an error.
const fn part_name(source: ParameterSource) -> &'static str {
    match source {
        ParameterSource::Path => "path",
        ParameterSource::Query => "query",
        ParameterSource::Header => "headers",
        ParameterSource::Cookie => "cookie",
    }
}

/// The text that the parameter validator reads as `value`, or `value` itself if its JSON type is not `kind`.
///
/// A number that is not an integer passes for [`ScalarKind::Integer`]: the validator refuses its text.
fn scalar_text(kind: ScalarKind, value: Value) -> Result<String, Value> {
    match (kind, value) {
        (ScalarKind::String, Value::String(text)) => Ok(text),
        (ScalarKind::Integer, Value::Number(number)) => Ok(integer_text(&number)),
        (ScalarKind::Number, Value::Number(number)) => Ok(number.to_string()),
        (ScalarKind::Boolean, Value::Bool(flag)) => Ok(flag.to_string()),
        (_, value) => Err(value),
    }
}

/// `5.0` is an integer for JSON Schema, but the validator reads only `5`.
fn integer_text(number: &Number) -> String {
    match number.as_f64() {
        // The precision selects the exact digits; without it a large value is rounded. ~keep
        Some(value) if number.is_f64() && value.fract() == 0.0 => format!("{value:.0}"),
        _ => number.to_string(),
    }
}

/// Whether the server can read `text` back from a header. It ignores a header with any other character.
fn is_header_text(text: &str) -> bool {
    text.bytes().all(|byte| matches!(byte, b'\t' | b' '..=b'~'))
}

fn refused(loc: Vec<String>, msg: String, input: Value) -> ProblemFieldError {
    ProblemFieldError {
        error_type: "validation_error".to_string(),
        loc,
        msg,
        input: Some(input),
        ctx: None,
    }
}

fn wrong_type(loc: Vec<String>, expected: &str, value: Value) -> ProblemFieldError {
    let actual = match &value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    refused(
        loc,
        format!("Input should be of the JSON type {expected}, not {actual}"),
        value,
    )
}

/// The same entry as for a property that a closed schema does not declare, but without the value.
fn unknown(part: &str, name: String) -> ProblemFieldError {
    ProblemFieldError {
        error_type: "validation_error".to_string(),
        msg: "Additional properties are not allowed".to_string(),
        input: None,
        ctx: Some(json!({ "additional_properties": false, "unexpected_field": name })),
        loc: vec![part.to_string(), name],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(source: ParameterSource, name: &str, kind: ParameterKind) -> PlannedParameter {
        PlannedParameter {
            source,
            name: name.to_string(),
            key: if source == ParameterSource::Header {
                name.replace('_', "-")
            } else {
                name.to_string()
            },
            kind,
        }
    }

    fn parameters() -> Vec<PlannedParameter> {
        use ParameterKind::{Array, Scalar};
        vec![
            planned(ParameterSource::Path, "id", Scalar(ScalarKind::String)),
            planned(ParameterSource::Query, "limit", Scalar(ScalarKind::Integer)),
            planned(ParameterSource::Query, "ratio", Scalar(ScalarKind::Number)),
            planned(ParameterSource::Query, "is_new", Scalar(ScalarKind::Boolean)),
            planned(ParameterSource::Query, "tags", Array(ScalarKind::String)),
            planned(ParameterSource::Header, "x_token", Scalar(ScalarKind::String)),
        ]
    }

    fn nested() -> InputPlan {
        InputPlan::Nested {
            parameters: parameters(),
            has_body: true,
        }
    }

    fn flattened(is_open: bool) -> InputPlan {
        InputPlan::Flattened {
            parameters: parameters(),
            body: Some(FlattenedBody {
                members: BTreeSet::from(["name".to_string()]),
                is_open,
            }),
        }
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// Location and message of each error.
    fn errors(plan: &InputPlan, arguments: Value) -> Vec<(String, String)> {
        map(plan, Some(arguments))
            .expect_err("the arguments have no request")
            .into_iter()
            .map(|error| {
                assert_eq!(error.error_type, "validation_error");
                (error.loc.join("/"), error.msg)
            })
            .collect()
    }

    fn query_text(name: &str, value: Value) -> String {
        let mut query = Map::new();
        query.insert(name.to_string(), value);
        let mut request = map(&nested(), Some(json!({ "query": query }))).expect("the value has a text");
        assert_eq!(request.query.len(), 1);
        request.query.remove(0).1
    }

    #[test]
    fn nested_arguments_become_the_parts_of_a_request() {
        let arguments = json!({
            "headers": { "x_token": "secret" },
            "query": { "tags": ["a", "b"], "is_new": true, "limit": 5, "ratio": 0.5 },
            "path": { "id": "7" },
            "body": { "name": "Ada" },
        });
        assert_eq!(
            map(&nested(), Some(arguments)),
            Ok(ToolRequest {
                path_params: BTreeMap::from([("id".to_string(), "7".to_string())]),
                query: pairs(&[
                    ("limit", "5"),
                    ("ratio", "0.5"),
                    ("is_new", "true"),
                    ("tags", "a"),
                    ("tags", "b"),
                ]),
                headers: pairs(&[("x-token", "secret")]),
                body: Some(json!({ "name": "Ada" })),
            })
        );
    }

    #[test]
    fn flattened_arguments_become_the_same_request() {
        let arguments = json!({ "id": "7", "limit": 5, "tags": ["a"], "x_token": "secret", "name": "Ada" });
        assert_eq!(
            map(&flattened(false), Some(arguments)),
            Ok(ToolRequest {
                path_params: BTreeMap::from([("id".to_string(), "7".to_string())]),
                query: pairs(&[("limit", "5"), ("tags", "a")]),
                headers: pairs(&[("x-token", "secret")]),
                body: Some(json!({ "name": "Ada" })),
            })
        );
    }

    #[test]
    fn absent_arguments_are_an_empty_object() {
        for (plan, body) in [(nested(), None), (flattened(false), Some(json!({})))] {
            let request = map(&plan, None).expect("a missing value is left to the validators");
            assert_eq!(map(&plan, Some(json!({}))), Ok(request.clone()));
            assert_eq!(
                request,
                ToolRequest {
                    path_params: BTreeMap::new(),
                    query: Vec::new(),
                    headers: Vec::new(),
                    body,
                }
            );
        }
    }

    #[test]
    fn arguments_and_parts_must_be_objects() {
        for (arguments, loc, actual) in [
            (json!(null), "arguments", "null"),
            (json!([]), "arguments", "array"),
            (json!({ "query": null }), "query", "null"),
            (json!({ "headers": "x" }), "headers", "string"),
        ] {
            assert_eq!(
                errors(&nested(), arguments),
                [(
                    loc.to_string(),
                    format!("Input should be of the JSON type object, not {actual}")
                )]
            );
        }
    }

    #[test]
    fn an_unknown_part_or_parameter_is_refused_without_its_value() {
        let arguments = json!({ "path": { "ID": "7" }, "cookies": { "session": "a" } });
        let entry = |part: &str, name: &str| ProblemFieldError {
            error_type: "validation_error".to_string(),
            loc: vec![part.to_string(), name.to_string()],
            msg: "Additional properties are not allowed".to_string(),
            input: None,
            ctx: Some(json!({ "additional_properties": false, "unexpected_field": name })),
        };
        assert_eq!(
            map(&nested(), Some(arguments)),
            Err(vec![entry("path", "ID"), entry("arguments", "cookies")])
        );
    }

    #[test]
    fn a_part_that_the_tool_does_not_show_is_unknown() {
        let plan = InputPlan::Nested {
            parameters: Vec::new(),
            has_body: false,
        };
        let locations: Vec<String> = errors(&plan, json!({ "query": {}, "body": {} }))
            .into_iter()
            .map(|(loc, _)| loc)
            .collect();
        assert_eq!(locations.len(), 2);
        assert!(locations.contains(&"arguments/query".to_string()));
        assert!(locations.contains(&"arguments/body".to_string()));
    }

    #[test]
    fn an_undeclared_flattened_argument_is_a_body_member_only_if_the_body_is_open() {
        let arguments = json!({ "name": "Ada", "age": 36 });
        let request = map(&flattened(true), Some(arguments.clone())).expect("the body is open");
        assert_eq!(request.body, Some(arguments.clone()));

        let message = "Additional properties are not allowed".to_string();
        assert_eq!(
            errors(&flattened(false), arguments),
            [("arguments/age".to_string(), message.clone())]
        );
        let without_body = InputPlan::Flattened {
            parameters: parameters(),
            body: None,
        };
        assert_eq!(
            errors(&without_body, json!({ "name": "Ada" })),
            [("arguments/name".to_string(), message)]
        );
        assert_eq!(map(&without_body, None).expect("no arguments").body, None);
    }

    #[test]
    fn a_value_of_another_json_type_is_refused() {
        for (name, value, expected, actual) in [
            ("limit", json!("5"), "integer", "string"),
            ("limit", json!(true), "integer", "boolean"),
            ("limit", json!(null), "integer", "null"),
            ("ratio", json!("0.5"), "number", "string"),
            ("is_new", json!("true"), "boolean", "string"),
            ("is_new", json!(1), "boolean", "number"),
            ("tags", json!("a"), "array", "string"),
        ] {
            let mut query = Map::new();
            query.insert(name.to_string(), value);
            assert_eq!(
                errors(&nested(), json!({ "query": query })),
                [(
                    format!("query/{name}"),
                    format!("Input should be of the JSON type {expected}, not {actual}")
                )]
            );
        }
        assert_eq!(
            errors(&nested(), json!({ "path": { "id": 7 }, "query": { "tags": ["a", 2] } })),
            [
                (
                    "path/id".to_string(),
                    "Input should be of the JSON type string, not number".to_string()
                ),
                (
                    "query/tags/1".to_string(),
                    "Input should be of the JSON type string, not number".to_string()
                ),
            ]
        );
    }

    #[test]
    fn an_integral_number_is_written_as_an_integer_with_its_exact_digits() {
        for (value, text) in [
            (json!(5.0), "5"),
            (json!(-3.0), "-3"),
            (json!(i64::MIN), "-9223372036854775808"),
            (json!(4_611_686_018_427_387_904.0), "4611686018427387904"),
            (json!(1e19), "10000000000000000000"),
            (json!(5.5), "5.5"),
        ] {
            assert_eq!(query_text("limit", value), text);
        }
    }

    #[test]
    fn an_empty_array_is_absent() {
        let request = map(&nested(), Some(json!({ "query": { "tags": [] } }))).expect("the array is valid");
        assert!(request.query.is_empty());
    }

    #[test]
    fn text_is_not_encoded() {
        for text in ["a/b", "%2F", "\u{43a}\u{43b}\u{44e}\u{447}", "a b&c=d"] {
            let arguments = json!({ "path": { "id": text }, "query": { "tags": [text] } });
            let request = map(&nested(), Some(arguments)).expect("any text fits a path and a query");
            assert_eq!(request.path_params["id"], text);
            assert_eq!(request.query, pairs(&[("tags", text)]));
        }
    }

    #[test]
    fn an_empty_path_parameter_is_refused() {
        assert_eq!(
            errors(&nested(), json!({ "path": { "id": "" } })),
            [("path/id".to_string(), "A path parameter cannot be empty".to_string())]
        );
    }

    #[test]
    fn a_header_value_that_the_server_cannot_read_is_refused() {
        let message = "A header value can have only printable ASCII characters, spaces and tabs";
        for text in ["a\nb", "a\r\nx-role: admin", "a\0", "a\u{7f}", "caf\u{e9}"] {
            assert_eq!(
                errors(&nested(), json!({ "headers": { "x_token": text } })),
                [("headers/x-token".to_string(), message.to_string())],
                "{text:?}"
            );
        }
        let request = map(&nested(), Some(json!({ "headers": { "x_token": "a\t ~" } }))).expect("printable");
        assert_eq!(request.headers, pairs(&[("x-token", "a\t ~")]));
    }
}
