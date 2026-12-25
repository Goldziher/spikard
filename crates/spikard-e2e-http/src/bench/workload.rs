//! The routes of `testing_data/bench/workloads.json`, as a closed vocabulary.
//!
//! The harness reads the same file for the requests it sends. A field or placeholder that is unknown here is
//! an error, so an app cannot be generated without something the file asks of it.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value};

/// Why the benchmark apps could not be generated.
#[derive(Debug, thiserror::Error)]
pub enum BenchError {
    /// The workload file is not valid JSON, or has a route with an unknown field.
    #[error("invalid benchmark workload file: {0}")]
    Parse(#[from] serde_json::Error),

    /// The format of the workload file is not the one this generator reads.
    #[error("the benchmark workload file has version {found}, this generator reads version {VERSION}")]
    Version {
        /// Version of the file.
        found: u32,
    },

    /// Two routes have the same id, so their handlers would have the same name.
    #[error("two benchmark routes have the id `{0}`")]
    DuplicateRoute(String),

    /// A string has a `${...}` that no handler could fill in.
    #[error("benchmark route `{route}` has the unknown placeholder `{placeholder}`")]
    UnknownPlaceholder {
        /// Route identifier.
        route: String,
        /// The text from `${` on.
        placeholder: String,
    },

    /// A response uses a parameter the route does not have.
    #[error("benchmark route `{route}` answers with the parameter `{parameter}`, which it does not declare")]
    UndeclaredParameter {
        /// Route identifier.
        route: String,
        /// Parameter name.
        parameter: String,
    },

    /// A parameter cannot be written as a typed handler argument.
    #[error("benchmark route `{route}` has a parameter `{parameter}` that no handler can declare: {problem}")]
    Parameter {
        /// Route identifier.
        route: String,
        /// Parameter name.
        parameter: String,
        /// What is wrong with it.
        problem: String,
    },

    /// A setting of `[crates.e2e.harness]` that the apps need is missing.
    #[error("the benchmark app for {language} needs `{setting}` in [crates.e2e.harness]")]
    MissingSetting {
        /// Binding language.
        language: &'static str,
        /// Key in the table.
        setting: &'static str,
    },

    /// A template of this crate cannot be rendered.
    #[error("cannot render the benchmark apps: {0}")]
    Template(#[from] minijinja::Error),
}

const VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkloadFile {
    #[serde(rename = "$schema")]
    _schema: Option<String>,
    version: u32,
    routes: Vec<RouteDefinition>,
    #[serde(rename = "workloads")]
    _workloads: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteDefinition {
    id: String,
    method: Method,
    path: String,
    parameter_schema: Option<Value>,
    request_schema: Option<Value>,
    request_id: Option<RequestId>,
    jwt_auth: Option<JwtAuth>,
    compression: Option<Compression>,
    handler: HandlerDefinition,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandlerDefinition {
    wait_ms: Option<u64>,
    respond: Response<Value>,
}

/// HTTP method of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    /// `GET`.
    Get,
    /// `POST`.
    Post,
}

impl Method {
    /// The name of the method in lower case, which is also the name of the verb methods of an app.
    #[must_use]
    pub const fn verb(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Post => "post",
        }
    }

    /// The name of the enum variant in every binding.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Get => "Get",
            Self::Post => "Post",
        }
    }
}

/// Request id middleware of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestId {
    /// Whether it is on.
    pub enabled: bool,
}

/// JWT middleware of a route.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JwtAuth {
    /// Benchmark-only secret, which the harness signs its tokens with.
    pub secret: String,
    /// Signature algorithm.
    pub algorithm: JwtAlgorithm,
}

/// The signature algorithms the workload file may name.
///
/// The Python and TypeScript apps do not name `HS256`, because it is the default. Another algorithm needs a
/// change to their templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum JwtAlgorithm {
    /// HMAC with SHA-256.
    #[serde(rename = "HS256")]
    Hs256,
}

impl JwtAlgorithm {
    /// The name in a JWT header, which is also the one in a configuration written as JSON.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hs256 => "HS256",
        }
    }

    /// The name of the enum variant in Rust.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Hs256 => "Hs256",
        }
    }
}

/// Compression middleware of a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compression {
    /// Offer gzip.
    pub gzip: bool,
    /// Offer brotli.
    pub brotli: bool,
    /// Smallest body to compress, in bytes.
    pub min_size: u64,
    /// Compression level.
    pub quality: u32,
}

/// The body a handler answers with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Response<T> {
    /// Plain text.
    Text(T),
    /// A JSON document.
    Json(T),
}

/// Part of a request that a handler reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reference {
    /// One value of the query string, without validation.
    Query(String),
    /// Every validated parameter.
    Parameters,
    /// One validated parameter.
    Parameter(String),
    /// The parsed body, or the value at a path in it.
    Body(Vec<String>),
    /// The length of the body as it was sent.
    RawBodySize,
}

/// A piece of a string with placeholders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    /// Text as it is.
    Text(String),
    /// A value to insert.
    Reference(Reference),
}

/// What a handler builds its response from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Template {
    /// Null, a boolean, a number or a string without placeholders.
    Literal(Value),
    /// A part of the request with its own type.
    Reference(Reference),
    /// A string with values inserted.
    Text(Vec<Piece>),
    /// An array.
    Array(Vec<Template>),
    /// An object, in the order of the file as far as the parser keeps it.
    Object(Vec<(String, Template)>),
}

/// One endpoint of the benchmark apps.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    /// Identifier in the workload file.
    pub id: String,
    /// HTTP method.
    pub method: Method,
    /// Path pattern.
    pub path: String,
    /// The JSON Schema of the parameters, each with its `source`.
    pub parameter_schema: Option<Value>,
    /// The JSON Schema of the body.
    pub request_schema: Option<Value>,
    /// Whether the route handles request ids.
    pub request_id: bool,
    /// JWT middleware.
    pub jwt_auth: Option<JwtAuth>,
    /// Compression middleware.
    pub compression: Option<Compression>,
    /// How long the handler waits before it answers, without blocking a thread.
    pub wait_ms: Option<u64>,
    /// What it answers with.
    pub respond: Response<Template>,
}

/// Parse the workload file.
///
/// # Errors
/// If it is invalid, or asks for something the generator does not know.
pub fn parse(text: &str) -> Result<Vec<Route>, BenchError> {
    let file: WorkloadFile = serde_json::from_str(text)?;
    if file.version != VERSION {
        return Err(BenchError::Version { found: file.version });
    }
    let mut ids = BTreeSet::new();
    file.routes
        .into_iter()
        .map(|definition| {
            if !ids.insert(definition.id.clone()) {
                return Err(BenchError::DuplicateRoute(definition.id));
            }
            Route::new(definition)
        })
        .collect()
}

impl Route {
    fn new(definition: RouteDefinition) -> Result<Self, BenchError> {
        let id = definition.id;
        let respond = match &definition.handler.respond {
            Response::Text(value) => Response::Text(template(&id, value)?),
            Response::Json(value) => Response::Json(template(&id, value)?),
        };
        let route = Self {
            id,
            method: definition.method,
            path: definition.path,
            parameter_schema: definition.parameter_schema,
            request_schema: definition.request_schema,
            request_id: definition.request_id.is_some_and(|request_id| request_id.enabled),
            jwt_auth: definition.jwt_auth,
            compression: definition.compression,
            wait_ms: definition.handler.wait_ms,
            respond,
        };
        let declared = route.parameters()?;
        for reference in route.references() {
            if let Reference::Parameter(name) = reference
                && !declared.contains_key(name)
            {
                return Err(BenchError::UndeclaredParameter {
                    route: route.id.clone(),
                    parameter: name.clone(),
                });
            }
        }
        Ok(route)
    }

    /// Every part of the request the handler reads, in the order it uses them.
    #[must_use]
    pub fn references(&self) -> Vec<&Reference> {
        let mut found = Vec::new();
        let (Response::Text(template) | Response::Json(template)) = &self.respond;
        collect(template, &mut found);
        found
    }

    /// The schema of each validated parameter: those of `parameter_schema`, and the typed ones of the path.
    ///
    /// # Errors
    /// [`BenchError::Parameter`] if one has an unknown type or is not a required part of the query string.
    pub fn parameters(&self) -> Result<BTreeMap<String, Map<String, Value>>, BenchError> {
        let error = |parameter: &str, problem: &str| BenchError::Parameter {
            route: self.id.clone(),
            parameter: parameter.to_owned(),
            problem: problem.to_owned(),
        };
        let mut parameters = BTreeMap::new();
        for segment in self.path.split('/') {
            let Some(parameter) = segment.strip_prefix('{').and_then(|rest| rest.strip_suffix('}')) else {
                continue;
            };
            let (name, kind) = parameter.split_once(':').unwrap_or((parameter, "string"));
            let schema = match kind {
                "int" => serde_json::json!({ "type": "integer", "source": "path" }),
                "uuid" => serde_json::json!({ "type": "string", "format": "uuid", "source": "path" }),
                _ => return Err(error(name, "its type in the path is neither `int` nor `uuid`")),
            };
            parameters.insert(name.to_owned(), schema.as_object().cloned().unwrap_or_default());
        }
        let Some(schema) = &self.parameter_schema else {
            return Ok(parameters);
        };
        let required: Vec<&str> = schema["required"]
            .as_array()
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for (name, property) in schema["properties"].as_object().into_iter().flatten() {
            if !required.contains(&name.as_str()) {
                return Err(error(name, "it is not required"));
            }
            let property = property
                .as_object()
                .ok_or_else(|| error(name, "its schema is no object"))?;
            if property.get("source").and_then(Value::as_str) != Some("query") {
                return Err(error(name, "its source is not `query`"));
            }
            parameters.insert(name.clone(), property.clone());
        }
        Ok(parameters)
    }
}

fn collect<'route>(template: &'route Template, found: &mut Vec<&'route Reference>) {
    match template {
        Template::Literal(_) => {}
        Template::Reference(reference) => found.push(reference),
        Template::Text(pieces) => found.extend(pieces.iter().filter_map(|piece| match piece {
            Piece::Text(_) => None,
            Piece::Reference(reference) => Some(reference),
        })),
        Template::Array(items) => items.iter().for_each(|item| collect(item, found)),
        Template::Object(fields) => fields.iter().for_each(|(_, value)| collect(value, found)),
    }
}

fn template(route: &str, value: &Value) -> Result<Template, BenchError> {
    Ok(match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => Template::Literal(value.clone()),
        Value::String(text) => {
            let pieces = pieces(route, text)?;
            if let [Piece::Reference(reference)] = pieces.as_slice() {
                Template::Reference(reference.clone())
            } else if pieces.iter().any(|piece| matches!(piece, Piece::Reference(_))) {
                Template::Text(pieces)
            } else {
                Template::Literal(value.clone())
            }
        }
        Value::Array(items) => Template::Array(
            items
                .iter()
                .map(|item| template(route, item))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(fields) => Template::Object(
            fields
                .iter()
                .map(|(name, value)| Ok((name.clone(), template(route, value)?)))
                .collect::<Result<_, BenchError>>()?,
        ),
    })
}

fn pieces(route: &str, text: &str) -> Result<Vec<Piece>, BenchError> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let (before, placeholder) = rest.split_at(start);
        if !before.is_empty() {
            pieces.push(Piece::Text(before.to_owned()));
        }
        let unknown = || BenchError::UnknownPlaceholder {
            route: route.to_owned(),
            placeholder: placeholder.to_owned(),
        };
        let (name, after) = placeholder[2..].split_once('}').ok_or_else(unknown)?;
        pieces.push(Piece::Reference(reference(name).ok_or_else(unknown)?));
        rest = after;
    }
    if !rest.is_empty() {
        pieces.push(Piece::Text(rest.to_owned()));
    }
    Ok(pieces)
}

fn reference(placeholder: &str) -> Option<Reference> {
    let mut names = placeholder.split('.');
    let root = names.next()?;
    let path: Vec<String> = names.map(str::to_owned).collect();
    // The names become identifiers in the handlers. ~keep
    if !path.iter().all(|name| is_identifier(name)) {
        return None;
    }
    match (root, path.as_slice()) {
        ("query", [name]) => Some(Reference::Query(name.clone())),
        ("params", []) => Some(Reference::Parameters),
        ("params", [name]) => Some(Reference::Parameter(name.clone())),
        ("body", _) => Some(Reference::Body(path)),
        ("raw_body", [name]) if name == "size" => Some(Reference::RawBodySize),
        _ => None,
    }
}

fn is_identifier(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_')
}
