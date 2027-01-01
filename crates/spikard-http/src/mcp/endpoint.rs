//! The streamable HTTP side of the MCP endpoint, for [`PROTOCOL_REVISION`] only.
//!
//! Every request is self-contained: there is no handshake and no session. An answer is one JSON-RPC message, with the
//! status that the revision gives it.
//!
//! | Status | When |
//! | --- | --- |
//! | 200 | There is a result, or an error of the method, such as an unknown tool |
//! | 202 | The message is a notification |
//! | 400 | The body is not one request, the headers do not match it, or the revision is not supported |
//! | 403 | The `Origin` header names another origin than the server |
//! | 404 | The method is unknown |
//! | 405 | The HTTP method is not `POST` |

use super::call::{self, ToolRoute};
use super::{McpConfig, PROTOCOL_REVISION};
use crate::error::{BuildError, Error};
use crate::middleware::read_within_limit;
use crate::server::layers::{LayerState, StepProbe};
use crate::server::origin::OriginPolicy;
use crate::server::route_table::{Endpoint, RouteTable};
use crate::server::stack::call_stack;
use crate::{ApiKeyConfig, SchemaValidator};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, post};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use spikard_core::{RouteTool, tool_definitions};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The tools of one page of `tools/list`.
const PAGE_SIZE: usize = 50;

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const HEADER_MISMATCH: i32 = -32020;
const UNSUPPORTED_PROTOCOL_VERSION: i32 = -32022;

const VERSION_HEADER: &str = "mcp-protocol-version";
const METHOD_HEADER: &str = "mcp-method";
const NAME_HEADER: &str = "mcp-name";
const VERSION_META: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_META: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO_META: &str = "io.modelcontextprotocol/serverInfo";

/// The endpoint of an application, before the state of the pipeline steps exists.
pub struct McpServer {
    info: Value,
    /// The tools by name, so in the order of the list
    tools: BTreeMap<String, ToolRoute>,
    /// The largest body of a request to the endpoint
    body_limit: Option<usize>,
}

/// A JSON-RPC error and the status of its response.
struct Refusal {
    status: StatusCode,
    code: i32,
    message: String,
    data: Option<Value>,
}

impl Refusal {
    fn new(status: StatusCode, code: i32, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            data: None,
        }
    }

    fn bad_request(code: i32, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    fn unsupported_version(requested: &str) -> Self {
        Self {
            data: Some(json!({ "supported": [PROTOCOL_REVISION], "requested": requested })),
            ..Self::bad_request(UNSUPPORTED_PROTOCOL_VERSION, "Unsupported protocol version")
        }
    }

    fn into_response(self, id: &Value) -> Response {
        let mut error = json!({ "code": self.code, "message": self.message });
        if let Some(data) = self.data {
            error["data"] = data;
        }
        message(self.status, &json!({ "jsonrpc": "2.0", "id": id, "error": error }))
    }
}

impl McpServer {
    /// Take the tools from the handler routes of `table`, which has to have every one of them.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::Tool`] for a route that cannot be its tool, and for two tools of one name, and
    /// [`BuildError::InvalidSchema`] for an output schema that cannot be compiled.
    pub(crate) fn from_table(
        table: &RouteTable,
        config: &McpConfig,
        server_api_key: Option<&ApiKeyConfig>,
        body_limit: Option<usize>,
    ) -> Result<Self, BuildError> {
        let mut found = Vec::new();
        for entry in table.iter() {
            let Endpoint::Handler(runtime) = &entry.endpoint else {
                continue;
            };
            if let Some(tool) = RouteTool::for_route(&runtime.route, server_api_key)? {
                found.push((tool, Arc::clone(runtime)));
            }
        }
        tool_definitions(found.iter().map(|(tool, _)| tool))?;

        let mut tools = BTreeMap::new();
        for (tool, runtime) in found {
            let credential_query = server_api_key
                .into_iter()
                .chain(runtime.route.api_key_auth.as_ref())
                .filter_map(|config| config.query_parameter.clone())
                .collect();
            let output = tool
                .definition()
                .output_schema
                .clone()
                .map(SchemaValidator::new)
                .transpose()
                .map_err(|error| BuildError::InvalidSchema {
                    route: format!("{} {}", runtime.route.method, runtime.route.path),
                    reason: error.to_string(),
                })?;
            let name = tool.definition().name.clone();
            tools.insert(
                name,
                ToolRoute {
                    tool,
                    runtime,
                    output,
                    credential_query,
                },
            );
        }
        Ok(Self {
            info: json!({ "name": config.server_name, "version": config.server_version }),
            tools,
            body_limit,
        })
    }

    /// The service of the endpoint. `state` is that of the pipeline, through which each call runs.
    pub(crate) fn into_service(self, state: &LayerState, probe: StepProbe) -> MethodRouter {
        let calls = self
            .tools
            .iter()
            .map(|(name, route)| (name.clone(), call_stack(Arc::clone(&route.runtime), state)))
            .collect();
        post(handle).with_state(Arc::new(Service {
            server: self,
            calls,
            probe,
        }))
    }
}

/// The state of the endpoint.
struct Service {
    server: McpServer,
    /// The pipeline of each tool, by its name
    calls: BTreeMap<String, axum::Router>,
    probe: StepProbe,
}

/// Answer one message.
async fn handle(State(service): State<Arc<Service>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    // ~keep A page of another origin must not reach the tools with the network access of its visitor.
    if let Err(error) = OriginPolicy::SameOrigin.check(&parts.uri, &parts.headers, None) {
        return error.into_axum();
    }
    if !is_json(&parts.headers) {
        let content_type = header(&parts.headers, CONTENT_TYPE.as_str()).map(str::to_owned);
        return Error::UnsupportedMediaType { content_type }.into_axum();
    }
    match service.answer(parts, body).await {
        Ok(response) => response,
        Err(error) => error.into_axum(),
    }
}

impl Service {
    async fn answer(&self, parts: Parts, body: Body) -> Result<Response, Error> {
        let body = read_within_limit(&parts.headers, body, self.server.body_limit, |_| Error::BadRequest {
            detail: "The request body could not be read".to_string(),
        })
        .await?;

        let mut id = Value::Null;
        let outcome = match parse(&body) {
            Ok(mut message) => match message.remove("id") {
                // ~keep A notification gets no answer, and this server has nothing to do for one.
                None if is_notification(&message) => return Ok(StatusCode::ACCEPTED.into_response()),
                None => Err(Refusal::bad_request(
                    INVALID_REQUEST,
                    "The body is not a request or a notification",
                )),
                Some(value) if value.is_string() || value.is_i64() || value.is_u64() => {
                    id = value;
                    self.dispatch(&parts, message).await
                }
                Some(_) => Err(Refusal::bad_request(
                    INVALID_REQUEST,
                    "The id must be a string or an integer",
                )),
            },
            Err(refusal) => Err(refusal),
        };
        Ok(match outcome {
            Ok(result) => message(StatusCode::OK, &json!({ "jsonrpc": "2.0", "id": id, "result": result })),
            Err(refusal) => refusal.into_response(&id),
        })
    }

    /// The result of a request whose `id` has been taken out.
    async fn dispatch(&self, parts: &Parts, mut request: Map<String, Value>) -> Result<Value, Refusal> {
        let Some(Value::String(method)) = request.remove("method") else {
            return Err(Refusal::bad_request(INVALID_REQUEST, "The request has no method"));
        };
        let mut params = match request.remove("params") {
            Some(Value::Object(params)) => params,
            None => Map::new(),
            Some(_) => return Err(Refusal::bad_request(INVALID_REQUEST, "`params` must be an object")),
        };
        check_metadata(&parts.headers, &method, &params)?;

        let result = match method.as_str() {
            "server/discover" => json!({
                "supportedVersions": [PROTOCOL_REVISION],
                "capabilities": { "tools": {} },
                "ttlMs": 0,
                "cacheScope": "private",
            }),
            "tools/list" => self.list(params.get("cursor"))?,
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str);
                let Some(name) = name else {
                    return Err(Refusal::new(StatusCode::OK, INVALID_PARAMS, "`name` must be a string"));
                };
                let (Some(route), Some(pipeline)) = (self.server.tools.get(name), self.calls.get(name)) else {
                    let message = format!("Unknown tool: {name}");
                    return Err(Refusal::new(StatusCode::OK, INVALID_PARAMS, message));
                };
                let arguments = params.remove("arguments");
                call::call(route, pipeline, &self.probe, parts, arguments).await
            }
            _ => {
                return Err(Refusal::new(
                    StatusCode::NOT_FOUND,
                    METHOD_NOT_FOUND,
                    "Method not found",
                ));
            }
        };
        Ok(self.complete(result))
    }

    /// One page of the tools. The cursor is the position of the first tool of the page.
    fn list(&self, cursor: Option<&Value>) -> Result<Value, Refusal> {
        let count = self.server.tools.len();
        let start = match cursor {
            None => 0,
            Some(cursor) => cursor
                .as_str()
                .and_then(|cursor| cursor.parse::<usize>().ok())
                .filter(|start| *start < count)
                .ok_or_else(|| Refusal::new(StatusCode::OK, INVALID_PARAMS, "Invalid cursor"))?,
        };
        let tools: Vec<_> = self
            .server
            .tools
            .values()
            .skip(start)
            .take(PAGE_SIZE)
            .map(|route| route.tool.definition())
            .collect();
        let end = start + tools.len();
        let mut result = json!({ "tools": tools, "ttlMs": 0, "cacheScope": "private" });
        if end < count {
            result["nextCursor"] = Value::String(end.to_string());
        }
        Ok(result)
    }

    /// Add what every result has.
    fn complete(&self, mut result: Value) -> Value {
        result["resultType"] = Value::from("complete");
        result["_meta"] = json!({ SERVER_INFO_META: self.server.info });
        result
    }
}

/// The body as one JSON-RPC message. MCP has no batches.
fn parse(body: &[u8]) -> Result<Map<String, Value>, Refusal> {
    match serde_json::from_slice(body) {
        Ok(Value::Object(message)) if message.get("jsonrpc").and_then(Value::as_str) == Some("2.0") => Ok(message),
        Ok(Value::Array(_)) => Err(Refusal::bad_request(
            INVALID_REQUEST,
            "Batch requests are not supported",
        )),
        Ok(_) => Err(Refusal::bad_request(
            INVALID_REQUEST,
            "The body is not a JSON-RPC 2.0 message",
        )),
        Err(_) => Err(Refusal::bad_request(PARSE_ERROR, "Parse error")),
    }
}

/// Whether a message without an `id` is a notification: it has a method, and its `params` are an object if it has them.
fn is_notification(message: &Map<String, Value>) -> bool {
    message.get("method").is_some_and(Value::is_string) && message.get("params").is_none_or(Value::is_object)
}

/// Check the revision that a request names, and that its headers repeat what its body says.
fn check_metadata(headers: &HeaderMap, method: &str, params: &Map<String, Value>) -> Result<(), Refusal> {
    let mismatch = |message: &str| Refusal::bad_request(HEADER_MISMATCH, message);
    let meta = params.get("_meta");
    let declared = meta.and_then(|meta| meta.get(VERSION_META)).and_then(Value::as_str);
    let sent = header(headers, VERSION_HEADER);

    // ~keep The handshake of an earlier revision names its revision in its parameters only.
    if method == "initialize" {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        return Err(Refusal::unsupported_version(requested.unwrap_or_default()));
    }
    if let (Some(declared), Some(sent)) = (declared, sent)
        && declared != sent
    {
        return Err(mismatch("The MCP-Protocol-Version header does not match `_meta`"));
    }
    if let Some(requested) = declared.or(sent)
        && requested != PROTOCOL_REVISION
    {
        return Err(Refusal::unsupported_version(requested));
    }
    if sent.is_none() {
        return Err(mismatch("The MCP-Protocol-Version header is missing"));
    }
    let has_capabilities = meta
        .and_then(|meta| meta.get(CAPABILITIES_META))
        .is_some_and(Value::is_object);
    if declared.is_none() || !has_capabilities {
        return Err(Refusal::bad_request(
            INVALID_PARAMS,
            format!("`_meta` needs `{VERSION_META}` and `{CAPABILITIES_META}`"),
        ));
    }
    if header(headers, METHOD_HEADER) != Some(method) {
        return Err(mismatch("The Mcp-Method header does not match the method"));
    }
    if method == "tools/call" {
        let name = params.get("name").and_then(Value::as_str);
        if name.is_some() && header(headers, NAME_HEADER).map(decode).as_deref() != name {
            return Err(mismatch("The Mcp-Name header does not match the name of the tool"));
        }
    }
    Ok(())
}

/// The value of an MCP header, which a client can send as `=?base64?...?=`.
fn decode(value: &str) -> String {
    value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="))
        .and_then(|encoded| STANDARD.decode(encoded).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| value.to_string())
}

/// The value of a header that is sent exactly once.
fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

fn is_json(headers: &HeaderMap) -> bool {
    header(headers, CONTENT_TYPE.as_str()).is_some_and(|value| {
        let media_type = value.split(';').next().unwrap_or_default();
        media_type.trim().eq_ignore_ascii_case("application/json")
    })
}

fn message(status: StatusCode, body: &Value) -> Response {
    (status, [(CONTENT_TYPE, "application/json")], body.to_string()).into_response()
}
