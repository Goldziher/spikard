//! Writes the response of a handler as an expression in each language.

use alef::e2e::escape::{
    escape_js, escape_js_template, escape_python, escape_ruby, escape_rust, ruby_string_literal, rust_raw_string,
};
use serde_json::{Map, Value};

use super::workload::{BenchError, Piece, Reference, Route, Template};

/// The spelling of literals, strings and collections in a language, and of the parts of a request.
pub(super) trait Syntax {
    fn literal(&self, value: &Value) -> String;
    fn reference(&self, reference: &Reference) -> String;
    /// A string with values inserted.
    fn interpolate(&self, pieces: &[Piece]) -> String;
    /// A name and its value in an object.
    fn field(&self, name: &str, value: &str) -> String;
}

/// The expression for a template.
pub(super) fn expression(syntax: &dyn Syntax, template: &Template) -> String {
    match template {
        Template::Literal(value) => syntax.literal(value),
        Template::Reference(reference) => syntax.reference(reference),
        Template::Text(pieces) => syntax.interpolate(pieces),
        Template::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| expression(syntax, item)).collect();
            format!("[{}]", items.join(", "))
        }
        Template::Object(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| syntax.field(name, &expression(syntax, value)))
                .collect();
            format!("{{{}}}", fields.join(", "))
        }
    }
}

/// A JSON document as a literal of the language.
pub(super) fn document(syntax: &dyn Syntax, value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(|item| document(syntax, item)).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| syntax.field(name, &document(syntax, value)))
                .collect();
            format!("{{{}}}", fields.join(", "))
        }
        scalar => syntax.literal(scalar),
    }
}

/// Rust, inside `json!`. The handler has `ctx`, a `RequestContext`, or `data`, a `RequestData`.
pub(super) struct Rust {
    pub(super) whole_request: bool,
}

/// Python. The handler takes each parameter and the body as an argument.
pub(super) struct Python {
    /// The names of the validated parameters.
    pub(super) parameters: Vec<String>,
}

/// JavaScript. The handler has `request`.
pub(super) struct JavaScript {
    /// Whether the route was registered with a `RouteBuilder`, whose requests keep the names of the core.
    pub(super) core_request: bool,
}

/// Ruby. The handler has `request`, a hash.
pub(super) struct Ruby;

impl Syntax for Rust {
    fn literal(&self, value: &Value) -> String {
        match value {
            Value::String(text) => format!("\"{}\"", escape_rust(text)),
            other => other.to_string(),
        }
    }

    fn reference(&self, reference: &Reference) -> String {
        let (query, body) = if self.whole_request {
            ("data.query_params", "data.body")
        } else {
            ("ctx.query_value()", "ctx.body_value()")
        };
        match reference {
            Reference::Query(name) => format!("{query}[\"{name}\"]"),
            Reference::Parameters => "params(&data)".to_owned(),
            Reference::Parameter(name) => format!("params(&data)[\"{name}\"]"),
            Reference::Body(path) => format!("{body}{}", indices(path)),
            Reference::RawBodySize => "data.raw_body.as_ref().map_or(0, |body| body.len())".to_owned(),
        }
    }

    fn interpolate(&self, pieces: &[Piece]) -> String {
        let mut format_string = String::new();
        let mut arguments = String::new();
        for piece in pieces {
            match piece {
                Piece::Text(text) => {
                    format_string.push_str(&escape_rust(text).replace('{', "{{").replace('}', "}}"));
                }
                Piece::Reference(Reference::RawBodySize) => {
                    format_string.push_str("{}");
                    arguments.push_str(&format!(", {}", self.reference(&Reference::RawBodySize)));
                }
                Piece::Reference(reference) => {
                    format_string.push_str("{}");
                    let value = self.reference(reference);
                    // `ctx.body_value()` and `params(&data)` are references already. ~keep
                    let borrow = if value.ends_with(')') { "" } else { "&" };
                    arguments.push_str(&format!(", plain({borrow}{value})"));
                }
            }
        }
        format!("format!(\"{format_string}\"{arguments})")
    }

    fn field(&self, name: &str, value: &str) -> String {
        format!("\"{}\": {value}", escape_rust(name))
    }
}

/// The argument of the `json` function in the Rust app, which takes a `&Value`.
pub(super) fn rust_json_argument(syntax: &Rust, template: &Template) -> String {
    match template {
        Template::Reference(Reference::RawBodySize) => format!("&json!({})", expression(syntax, template)),
        Template::Reference(reference) => {
            let value = syntax.reference(reference);
            let borrow = if value.ends_with(')') { "" } else { "&" };
            format!("{borrow}{value}")
        }
        other => format!("&json!({})", expression(syntax, other)),
    }
}

/// A JSON document as Rust source that evaluates to a `Value`.
pub(super) fn rust_schema(value: &Value) -> String {
    format!("serde_json::from_str({})?", rust_raw_string(&pretty(value)))
}

impl Syntax for Python {
    fn literal(&self, value: &Value) -> String {
        match value {
            Value::Null => "None".to_owned(),
            Value::Bool(true) => "True".to_owned(),
            Value::Bool(false) => "False".to_owned(),
            Value::String(text) => format!("\"{}\"", escape_python(text)),
            other => other.to_string(),
        }
    }

    fn reference(&self, reference: &Reference) -> String {
        match reference {
            Reference::Query(name) | Reference::Parameter(name) => name.clone(),
            Reference::Parameters => {
                let fields: Vec<String> = self.parameters.iter().map(|name| self.field(name, name)).collect();
                format!("{{{}}}", fields.join(", "))
            }
            Reference::Body(path) => format!("body{}", indices(path)),
            Reference::RawBodySize => "len(body)".to_owned(),
        }
    }

    fn interpolate(&self, pieces: &[Piece]) -> String {
        let text: String = pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => escape_python(text).replace('{', "{{").replace('}', "}}"),
                Piece::Reference(reference) => format!("{{{}}}", self.reference(reference)),
            })
            .collect();
        format!("f\"{text}\"")
    }

    fn field(&self, name: &str, value: &str) -> String {
        format!("\"{}\": {value}", escape_python(name))
    }
}

impl Syntax for JavaScript {
    fn literal(&self, value: &Value) -> String {
        match value {
            Value::String(text) => format!("\"{}\"", escape_js(text)),
            other => other.to_string(),
        }
    }

    fn reference(&self, reference: &Reference) -> String {
        let query = if self.core_request { "query_params" } else { "query" };
        match reference {
            Reference::Query(name) => format!("request.{query}.{name}"),
            Reference::Parameters => "request.validated_params".to_owned(),
            Reference::Parameter(name) => format!("request.validated_params.{name}"),
            Reference::Body(path) if path.is_empty() => "request.body".to_owned(),
            Reference::Body(path) => format!("request.body.{}", path.join(".")),
            Reference::RawBodySize => "request.raw_body.length".to_owned(),
        }
    }

    fn interpolate(&self, pieces: &[Piece]) -> String {
        let text: String = pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => escape_js_template(text),
                Piece::Reference(reference) => format!("${{{}}}", self.reference(reference)),
            })
            .collect();
        format!("`{text}`")
    }

    fn field(&self, name: &str, value: &str) -> String {
        format!("\"{}\": {value}", escape_js(name))
    }
}

impl Syntax for Ruby {
    fn literal(&self, value: &Value) -> String {
        match value {
            Value::Null => "nil".to_owned(),
            Value::String(text) => ruby_string_literal(text),
            other => other.to_string(),
        }
    }

    fn reference(&self, reference: &Reference) -> String {
        match reference {
            Reference::Query(name) => format!("request[\"query_params\"][\"{name}\"]"),
            Reference::Parameters => "request[\"validated_params\"]".to_owned(),
            Reference::Parameter(name) => format!("request[\"validated_params\"][\"{name}\"]"),
            Reference::Body(path) => format!("request[\"body\"]{}", indices(path)),
            Reference::RawBodySize => "request[\"raw_body\"].length".to_owned(),
        }
    }

    fn interpolate(&self, pieces: &[Piece]) -> String {
        let text: String = pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => escape_ruby(text),
                Piece::Reference(reference) => format!("#{{{}}}", self.reference(reference)),
            })
            .collect();
        format!("\"{text}\"")
    }

    fn field(&self, name: &str, value: &str) -> String {
        format!("{} => {value}", ruby_string_literal(name))
    }
}

/// The arguments of a Python handler.
pub(super) fn python_arguments(route: &Route) -> Result<Vec<String>, BenchError> {
    let mut arguments = Vec::new();
    let mut queries: Vec<&str> = Vec::new();
    let mut body = None;
    for reference in route.references() {
        match reference {
            Reference::Query(name) if !queries.contains(&name.as_str()) => queries.push(name),
            Reference::Body(_) => body = Some("Any"),
            Reference::RawBodySize => body = Some("bytes"),
            _ => {}
        }
    }
    arguments.extend(queries.iter().map(|name| format!("{name}: str = Query()")));
    for (name, schema) in route.parameters()? {
        let marker = if schema.get("source").and_then(Value::as_str) == Some("path") {
            "Path"
        } else {
            "Query"
        };
        let annotation = python_annotation(&schema).map_err(|problem| BenchError::Parameter {
            route: route.id.clone(),
            parameter: name.clone(),
            problem,
        })?;
        arguments.push(format!("{name}: {annotation} = {marker}()"));
    }
    if route.request_schema.is_some() {
        body = Some("REQUEST_SCHEMA");
    }
    // The app accepts a JSON Schema document as the type of the body. ~keep
    let annotation = match body {
        Some("REQUEST_SCHEMA") => Some(python_schema_name(&route.id)),
        other => other.map(str::to_owned),
    };
    arguments.extend(annotation.map(|annotation| format!("body: {annotation} = Body()")));
    Ok(arguments)
}

/// The constant a Python app keeps the body schema of a route in.
pub(super) fn python_schema_name(id: &str) -> String {
    format!("{}_SCHEMA", id.replace('-', "_").to_uppercase())
}

/// The type a user would write for a parameter with this schema.
fn python_annotation(schema: &Map<String, Value>) -> Result<String, String> {
    let python = Python { parameters: Vec::new() };
    let mut base = None;
    let mut constraints = Vec::new();
    for (keyword, value) in schema {
        match keyword.as_str() {
            "source" | "type" => {}
            "enum" => {
                let values: Vec<String> = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|value| python.literal(value))
                    .collect();
                base = Some(format!("Literal[{}]", values.join(", ")));
            }
            "format" => {
                base = Some(
                    match value.as_str() {
                        Some("uuid") => "UUID",
                        Some("date") => "date",
                        _ => return Err(format!("unknown format {value}")),
                    }
                    .to_owned(),
                );
            }
            "minimum" => constraints.push(format!("Ge({value})")),
            "maximum" => constraints.push(format!("Le({value})")),
            "minLength" => constraints.push(format!("MinLen({value})")),
            other => return Err(format!("unknown keyword `{other}`")),
        }
    }
    let base = match (base, schema.get("type").and_then(Value::as_str)) {
        (Some(base), _) => base,
        (None, Some("string")) => "str".to_owned(),
        (None, Some("integer")) => "int".to_owned(),
        (None, Some("number")) => "float".to_owned(),
        (None, Some("boolean")) => "bool".to_owned(),
        (None, other) => return Err(format!("unknown type {other:?}")),
    };
    Ok(if constraints.is_empty() {
        base
    } else {
        format!("Annotated[{base}, {}]", constraints.join(", "))
    })
}

/// A JSON document over several lines.
pub(super) fn pretty(value: &Value) -> String {
    format!("{value:#}")
}

fn indices(path: &[String]) -> String {
    path.iter().map(|name| format!("[\"{name}\"]")).collect()
}
