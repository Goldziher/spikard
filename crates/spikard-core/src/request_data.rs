//! The request type that handlers, hooks, dependencies and bindings share.

use crate::claims::Claims;
use crate::di::ResolvedDependencies;
use crate::trace_context::TraceContext;
use bytes::Bytes;
use http::header::{AsHeaderName, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, TRANSFER_ENCODING};
use http::{Extensions, HeaderMap, HeaderName, HeaderValue, Method, Uri};
use serde::de::DeserializeOwned;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock, OnceLock};

type Strings = HashMap<String, String>;
type StringLists = HashMap<String, Vec<String>>;
type JsonCache = Arc<OnceLock<Result<Value, BodyError>>>;

// Shared, so that a request without parameters or cookies allocates no map.
static NO_STRINGS: LazyLock<Arc<Strings>> = LazyLock::new(Arc::default);
static NO_STRING_LISTS: LazyLock<Arc<StringLists>> = LazyLock::new(Arc::default);
static EMPTY_OBJECT: LazyLock<Arc<Value>> = LazyLock::new(|| Arc::new(Value::Object(serde_json::Map::new())));
static NULL: Value = Value::Null;

fn shared_strings(map: Strings) -> Arc<Strings> {
    if map.is_empty() {
        Arc::clone(&NO_STRINGS)
    } else {
        Arc::new(map)
    }
}

fn parsed_json(value: Value) -> JsonCache {
    Arc::new(OnceLock::from(Ok(value)))
}

/// One HTTP request, as handlers, hooks, dependencies and bindings see it
///
/// A clone is cheap: it shares the headers, the parameters, the body and the parsed JSON with the original.
/// [`builder`](Self::builder) creates one.
///
/// # Wire form
///
/// `Serialize` writes the JSON object that the generated bindings read. `headers` has one string for each name:
/// repeated headers are joined with `, ` (`cookie` with `; `), and bytes that are not UTF-8 are replaced.
/// `headers_multi` lists every value. `body` is what [`json`](Self::json) returns, so a body without a content type
/// is parsed, and `null` when that is an error. `trace_context` is the JSON form of a [`TraceContext`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RequestData {
    method: Method,
    uri: Uri,
    route: Option<Arc<str>>,
    headers: Arc<HeaderMap>,
    cookies: Arc<Strings>,
    path_params: Arc<Strings>,
    query: Arc<Value>,
    raw_query: Arc<StringLists>,
    validated_params: Option<Arc<Value>>,
    body: Bytes,
    body_read: bool,
    json: JsonCache,
    claims: Option<Arc<Claims>>,
    request_id: Option<Arc<str>>,
    /// Set on first use when the server did not set it. Shared, so that clones agree on it
    trace_context: Arc<OnceLock<TraceContext>>,
    remote_addr: Option<SocketAddr>,
    dependencies: Option<Arc<ResolvedDependencies>>,
    extensions: Extensions,
}

/// Why the body of a request is not available in the requested form
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum BodyError {
    /// The server has not read the body yet
    #[error("the request body has not been read yet")]
    NotRead,
    /// The body is malformed JSON
    #[error("the request body is not valid JSON at line {line}, column {column}")]
    InvalidJson {
        /// Line of the syntax error, counted from 1
        line: usize,
        /// Column of the syntax error
        column: usize,
    },
    /// The body is JSON of another shape than the requested type
    #[error("the request body does not match the expected type: {message}")]
    Deserialize {
        /// What did not match
        message: String,
    },
    /// The request declares a content type that is not JSON
    #[error("the request content type {content_type:?} is not JSON")]
    NotJson {
        /// The declared content type
        content_type: Option<String>,
    },
}

impl Default for RequestData {
    /// A `GET` request for `/` whose body has not been read
    fn default() -> Self {
        Self::builder(Method::GET, Uri::from_static("/")).build()
    }
}

impl RequestData {
    /// Start a request with a method and a URI.
    #[must_use]
    pub fn builder(method: Method, uri: Uri) -> RequestDataBuilder {
        RequestDataBuilder {
            data: Self {
                method,
                uri,
                route: None,
                headers: Arc::default(),
                cookies: Arc::clone(&NO_STRINGS),
                path_params: Arc::clone(&NO_STRINGS),
                query: Arc::clone(&EMPTY_OBJECT),
                raw_query: Arc::clone(&NO_STRING_LISTS),
                validated_params: None,
                body: Bytes::new(),
                body_read: false,
                json: Arc::default(),
                claims: None,
                request_id: None,
                trace_context: Arc::default(),
                remote_addr: None,
                dependencies: None,
                extensions: Extensions::new(),
            },
            json: None,
        }
    }

    /// The HTTP method
    #[must_use]
    pub const fn method(&self) -> &Method {
        &self.method
    }

    /// The URI as received, with the query string
    #[must_use]
    pub const fn uri(&self) -> &Uri {
        &self.uri
    }

    /// The path of the URI, without the query string
    #[must_use]
    pub fn path(&self) -> &str {
        self.uri.path()
    }

    /// The template of the matched route, for example `/users/{id}`
    ///
    /// `None` when no route matched, or the server did not record the template.
    #[must_use]
    pub fn route(&self) -> Option<&str> {
        self.route.as_deref()
    }

    /// Every header, with repeated names and values that are not UTF-8
    #[must_use]
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// Mutable access to the headers. Clones taken earlier keep their own view.
    pub fn headers_mut(&mut self) -> &mut HeaderMap {
        Arc::make_mut(&mut self.headers)
    }

    /// The first value of a header
    #[must_use]
    pub fn header(&self, name: impl AsHeaderName) -> Option<&HeaderValue> {
        self.headers.get(name)
    }

    /// The cookies by name
    #[must_use]
    pub fn cookies(&self) -> &HashMap<String, String> {
        &self.cookies
    }

    /// The value of a cookie
    #[must_use]
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.cookies.get(name).map(String::as_str)
    }

    /// The path parameters by name
    #[must_use]
    pub fn path_params(&self) -> &HashMap<String, String> {
        &self.path_params
    }

    /// The query parameters as one JSON value
    #[must_use]
    pub fn query(&self) -> &Value {
        &self.query
    }

    /// The query parameters as strings, with every value of a repeated name
    #[must_use]
    pub fn raw_query(&self) -> &HashMap<String, Vec<String>> {
        &self.raw_query
    }

    /// The parameters that passed the validation of the route, if it declares a parameter schema
    #[must_use]
    pub fn validated_params(&self) -> Option<&Value> {
        self.validated_params.as_deref()
    }

    /// The bytes of the body. Empty until the server has read the body.
    #[must_use]
    pub const fn body(&self) -> &Bytes {
        &self.body
    }

    /// Whether the server has read the body
    #[must_use]
    pub const fn is_body_read(&self) -> bool {
        self.body_read
    }

    /// The value of the `content-type` header, if it is ASCII text
    #[must_use]
    pub fn content_type(&self) -> Option<&str> {
        self.header(CONTENT_TYPE).and_then(|value| value.to_str().ok())
    }

    /// The body as JSON
    ///
    /// The body is parsed once, on first use, and clones share the result. An empty body is `null`. A body
    /// without a content type is parsed as JSON. For a url-encoded or multipart request this is the JSON form of
    /// the fields, once the server has parsed them.
    ///
    /// # Errors
    ///
    /// - [`BodyError::NotRead`] before the server has read the body
    /// - [`BodyError::NotJson`] when the request declares another content type
    /// - [`BodyError::InvalidJson`] when the body is malformed
    pub fn json(&self) -> Result<&Value, BodyError> {
        if let Some(parsed) = self.json.get() {
            return parsed.as_ref().map_err(Clone::clone);
        }
        if !self.body_read {
            return Err(BodyError::NotRead);
        }
        if self.body.is_empty() {
            return Ok(&NULL);
        }
        if let Some(content_type) = self.content_type()
            && !is_json_content_type(content_type)
        {
            return Err(BodyError::NotJson {
                content_type: Some(content_type.to_string()),
            });
        }
        self.json
            .get_or_init(|| {
                serde_json::from_slice(&self.body).map_err(|error| BodyError::InvalidJson {
                    line: error.line(),
                    column: error.column(),
                })
            })
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The JSON body as a Rust type
    ///
    /// # Errors
    ///
    /// The errors of [`json`](Self::json), and [`BodyError::Deserialize`] when the JSON does not match `T`.
    pub fn json_as<T: DeserializeOwned>(&self) -> Result<T, BodyError> {
        T::deserialize(self.json()?).map_err(|error| BodyError::Deserialize {
            message: error.to_string(),
        })
    }

    /// Replace the body, its content type and its length, and drop the parsed JSON.
    pub fn set_body(&mut self, body: Bytes, content_type: HeaderValue) {
        let length = HeaderValue::from(body.len());
        let headers = self.headers_mut();
        headers.insert(CONTENT_TYPE, content_type);
        headers.insert(CONTENT_LENGTH, length);
        // A request has a length or a transfer encoding, never both.
        headers.remove(TRANSFER_ENCODING);
        self.mark_body_read(body);
    }

    /// Replace the body with a JSON value.
    pub fn set_json(&mut self, value: Value) {
        self.set_body(
            Bytes::from(value.to_string()),
            HeaderValue::from_static("application/json"),
        );
        self.json = parsed_json(value);
    }

    /// The verified identity of the caller, if the route authenticates with a JSON Web Token
    #[must_use]
    pub fn claims(&self) -> Option<&Claims> {
        self.claims.as_deref()
    }

    /// The ID of the request
    #[must_use]
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// The trace that the request belongs to
    ///
    /// The server continues the trace of the `traceparent` header. Without a valid one, the request starts a new trace.
    /// Clones of a request share it. A request that did not pass the server starts a trace of its own.
    #[must_use]
    pub fn trace_context(&self) -> &TraceContext {
        self.trace_context.get_or_init(TraceContext::new_root)
    }

    /// The address of the peer that opened the connection
    #[must_use]
    pub const fn remote_addr(&self) -> Option<SocketAddr> {
        self.remote_addr
    }

    /// The dependencies resolved for the request, if the route declares any
    #[must_use]
    pub fn dependencies(&self) -> Option<&ResolvedDependencies> {
        self.dependencies.as_deref()
    }

    /// Values that middleware attached to the request, by type
    #[must_use]
    pub const fn extensions(&self) -> &Extensions {
        &self.extensions
    }

    /// Mutable access to the attached values
    pub const fn extensions_mut(&mut self) -> &mut Extensions {
        &mut self.extensions
    }
}

/// Setters for the stages of the server pipeline, which live in another crate
#[doc(hidden)]
impl RequestData {
    /// Store the body as received. The headers stay as the client sent them.
    pub fn mark_body_read(&mut self, body: Bytes) {
        self.body = body;
        self.body_read = true;
        self.json = Arc::default();
    }

    /// Store the JSON form of a body whose bytes are not JSON, for example url-encoded fields.
    pub fn set_parsed_body(&mut self, value: Value) {
        self.json = parsed_json(value);
    }

    /// Parse the body and drop its bytes, for a bridge that forwards only the parsed value.
    pub fn discard_raw_body(&mut self) {
        // The result is in the cache; a body that is not JSON leaves nothing to forward.
        let _ = self.json();
        self.body = Bytes::new();
    }

    pub fn set_route(&mut self, template: impl Into<Arc<str>>) {
        self.route = Some(template.into());
    }

    pub fn set_cookies(&mut self, cookies: HashMap<String, String>) {
        self.cookies = shared_strings(cookies);
    }

    pub fn set_path_params(&mut self, params: HashMap<String, String>) {
        self.path_params = shared_strings(params);
    }

    pub fn set_validated_params(&mut self, params: Value) {
        self.validated_params = Some(Arc::new(params));
    }

    pub fn set_claims(&mut self, claims: Arc<Claims>) {
        self.claims = Some(claims);
    }

    /// Remove the claims, for a handler that does not read them.
    pub fn clear_claims(&mut self) {
        self.claims = None;
    }

    pub fn set_request_id(&mut self, id: impl Into<Arc<str>>) {
        self.request_id = Some(id.into());
    }

    pub fn set_trace_context(&mut self, context: TraceContext) {
        self.trace_context = Arc::new(OnceLock::from(context));
    }

    pub const fn set_remote_addr(&mut self, addr: SocketAddr) {
        self.remote_addr = Some(addr);
    }

    pub fn set_dependencies(&mut self, dependencies: Arc<ResolvedDependencies>) {
        self.dependencies = Some(dependencies);
    }
}

fn is_json_content_type(content_type: &str) -> bool {
    let media_type = content_type.split(';').next().unwrap_or_default().trim().as_bytes();
    // ~keep A gRPC or gRPC-Web body is framed messages, so it is not a JSON document even with `+json`.
    let is_grpc = [&b"application/grpc+"[..], b"application/grpc-web"]
        .iter()
        .any(|prefix| {
            media_type
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        });
    if is_grpc {
        return false;
    }
    let suffix = media_type.len().saturating_sub("+json".len());
    media_type.eq_ignore_ascii_case(b"application/json") || media_type[suffix..].eq_ignore_ascii_case(b"+json")
}

/// Builder for [`RequestData`]
#[derive(Debug)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct RequestDataBuilder {
    data: RequestData,
    json: Option<Value>,
}

impl RequestDataBuilder {
    /// Set the template of the matched route.
    #[must_use]
    pub fn route(mut self, template: impl Into<Arc<str>>) -> Self {
        self.data.set_route(template);
        self
    }

    /// Replace all headers.
    #[must_use]
    pub fn headers(mut self, headers: HeaderMap) -> Self {
        self.data.headers = Arc::new(headers);
        self
    }

    /// Add a header. Values already present under the name stay.
    #[must_use]
    pub fn header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.data.headers_mut().append(name, value);
        self
    }

    /// Set the cookies.
    #[must_use]
    pub fn cookies(mut self, cookies: HashMap<String, String>) -> Self {
        self.data.set_cookies(cookies);
        self
    }

    /// Set the path parameters.
    #[must_use]
    pub fn path_params(mut self, params: HashMap<String, String>) -> Self {
        self.data.set_path_params(params);
        self
    }

    /// Set the query parameters, as one JSON value and as strings.
    #[must_use]
    pub fn query(mut self, parsed: Value, raw: HashMap<String, Vec<String>>) -> Self {
        self.data.query = Arc::new(parsed);
        self.data.raw_query = if raw.is_empty() {
            Arc::clone(&NO_STRING_LISTS)
        } else {
            Arc::new(raw)
        };
        self
    }

    /// Set the validated parameters.
    #[must_use]
    pub fn validated_params(mut self, params: Value) -> Self {
        self.data.set_validated_params(params);
        self
    }

    /// Set the bytes of the body. The request then counts as read.
    #[must_use]
    pub fn body(mut self, body: Bytes) -> Self {
        self.data.mark_body_read(body);
        self
    }

    /// Set the JSON form of the body. Without [`body`](Self::body), the bytes are the value as compact JSON.
    #[must_use]
    pub fn json(mut self, value: Value) -> Self {
        self.json = Some(value);
        self
    }

    /// Set the verified identity of the caller.
    #[must_use]
    pub fn claims(mut self, claims: Arc<Claims>) -> Self {
        self.data.set_claims(claims);
        self
    }

    /// Set the ID of the request.
    #[must_use]
    pub fn request_id(mut self, id: impl Into<Arc<str>>) -> Self {
        self.data.set_request_id(id);
        self
    }

    /// Set the trace that the request belongs to.
    #[must_use]
    pub fn trace_context(mut self, context: TraceContext) -> Self {
        self.data.set_trace_context(context);
        self
    }

    /// Set the address of the peer.
    #[must_use]
    pub const fn remote_addr(mut self, addr: SocketAddr) -> Self {
        self.data.set_remote_addr(addr);
        self
    }

    /// Set the resolved dependencies.
    #[must_use]
    pub fn dependencies(mut self, dependencies: Arc<ResolvedDependencies>) -> Self {
        self.data.set_dependencies(dependencies);
        self
    }

    /// Set the values that middleware attached to the request.
    #[must_use]
    pub fn extensions(mut self, extensions: Extensions) -> Self {
        self.data.extensions = extensions;
        self
    }

    /// Create the request.
    #[must_use]
    pub fn build(self) -> RequestData {
        let Self { mut data, json } = self;
        if let Some(value) = json {
            if !data.body_read {
                data.mark_body_read(Bytes::from(value.to_string()));
            }
            data.set_parsed_body(value);
        }
        data
    }
}

impl Serialize for RequestData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let headers_multi: BTreeMap<&str, Vec<Cow<'_, str>>> = self
            .headers
            .keys()
            .map(|name| {
                let values = self.headers.get_all(name).iter();
                let values = values.map(|value| String::from_utf8_lossy(value.as_bytes()));
                (name.as_str(), values.collect())
            })
            .collect();
        let headers: BTreeMap<&str, String> = headers_multi
            .iter()
            .map(|(name, values)| {
                let separator = if *name == COOKIE.as_str() { "; " } else { ", " };
                (*name, values.join(separator))
            })
            .collect();
        let raw_body = (!self.body.is_empty()).then_some(&self.body[..]);

        let mut state = serializer.serialize_struct("RequestData", 14)?;
        state.serialize_field("path_params", &*self.path_params)?;
        state.serialize_field("query_params", &*self.query)?;
        state.serialize_field("validated_params", &self.validated_params())?;
        state.serialize_field("raw_query_params", &*self.raw_query)?;
        state.serialize_field("body", self.json().unwrap_or(&NULL))?;
        state.serialize_field("raw_body", &raw_body)?;
        state.serialize_field("headers", &headers)?;
        state.serialize_field("headers_multi", &headers_multi)?;
        state.serialize_field("cookies", &*self.cookies)?;
        state.serialize_field("method", self.method.as_str())?;
        state.serialize_field("path", self.path())?;
        state.serialize_field("claims", &self.claims())?;
        state.serialize_field("request_id", &self.request_id())?;
        state.serialize_field("trace_context", self.trace_context())?;
        state.end()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRequest {
    path_params: Strings,
    query_params: Value,
    validated_params: Option<Value>,
    raw_query_params: StringLists,
    body: Value,
    raw_body: Option<Vec<u8>>,
    headers: Strings,
    headers_multi: Option<StringLists>,
    cookies: Strings,
    method: String,
    path: String,
    claims: Option<Claims>,
    request_id: Option<String>,
    trace_context: Option<TraceContext>,
}

impl TryFrom<WireRequest> for RequestData {
    type Error = http::Error;

    fn try_from(wire: WireRequest) -> Result<Self, Self::Error> {
        let headers_multi = wire.headers_multi.unwrap_or_else(|| {
            let single = wire.headers.into_iter();
            single.map(|(name, value)| (name, vec![value])).collect()
        });
        let mut headers = HeaderMap::new();
        for (name, values) in headers_multi {
            let name = HeaderName::from_bytes(name.as_bytes())?;
            for value in values {
                headers.try_append(name.clone(), HeaderValue::from_bytes(value.as_bytes())?)?;
            }
        }

        let mut builder = Self::builder(Method::from_bytes(wire.method.as_bytes())?, Uri::try_from(wire.path)?)
            .headers(headers)
            .cookies(wire.cookies)
            .path_params(wire.path_params)
            .query(wire.query_params, wire.raw_query_params);
        if let Some(params) = wire.validated_params {
            builder = builder.validated_params(params);
        }
        if let Some(claims) = wire.claims {
            builder = builder.claims(Arc::new(claims));
        }
        if let Some(id) = wire.request_id {
            builder = builder.request_id(id);
        }
        if let Some(context) = wire.trace_context {
            builder = builder.trace_context(context);
        }
        // `null` stands for an empty body or one that is not JSON; the bytes tell which.
        if !wire.body.is_null() {
            builder = builder.json(wire.body);
        }
        if let Some(bytes) = wire.raw_body {
            builder = builder.body(Bytes::from(bytes));
        } else if builder.json.is_none() {
            builder = builder.body(Bytes::new());
        }
        Ok(builder.build())
    }
}

impl<'de> Deserialize<'de> for RequestData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = WireRequest::deserialize(deserializer)?;
        Self::try_from(wire).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests;
