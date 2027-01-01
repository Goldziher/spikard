//! The error types of the server.
//!
//! Each enum has one job: [`Error`] ends a request, [`ConfigError`] reports an invalid setting,
//! [`BuildError`] a route table that cannot be built, `ServerError` a server that cannot bind,
//! serve or drain, [`OpenApiError`] routes that an `OpenAPI` document cannot describe, and
//! [`TestingError`] a failure of the test client.

use crate::telemetry::names;
use axum::body::Body;
use axum::http::header::{ALLOW, CONTENT_TYPE, RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, Method, Response, StatusCode};
use spikard_core::di::DependencyError;
use spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON;
use spikard_core::{
    BodyError, HostException, HttpResponse, LifecycleHookPhase, ProblemCode, ProblemDetails, ProblemFieldError,
    ResponseBody, ToolError, ValidationError,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Most failures of a validation that one log event lists.
const MAX_LOGGED_FAILURES: usize = 20;

/// The location and the type of the first failures, for the log. The other parts of a failure can hold rejected data.
pub(crate) fn loggable_failures(failures: &[ProblemFieldError]) -> Vec<String> {
    failures
        .iter()
        .take(MAX_LOGGED_FAILURES)
        .map(|failure| format!("{}: {}", failure.loc.join("."), failure.error_type))
        .collect()
}

/// Longest message of an [`Error::type_mismatch`], in bytes.
const MAX_MISMATCH_MESSAGE: usize = 1024;

/// Body of a response whose problem document cannot be serialized.
const FALLBACK_PROBLEM: &str = r#"{"type":"https://goldziher.github.io/spikard/errors/internal-server-error","title":"Internal Server Error","status":500,"code":"internal_server_error"}"#;

/// A failure that ends a request.
///
/// The server renders every variant as an RFC 9457 problem document. [`Error::to_problem`] returns the
/// document that the client receives; the other parts of an error, such as the source of
/// [`Error::Internal`], stay on the server.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum Error {
    /// The request is malformed.
    #[error("the request is malformed: {detail}")]
    BadRequest {
        /// What is wrong; sent to the client
        detail: String,
    },
    /// The request body is not valid in the format that its content type names.
    #[error("the request body could not be parsed: {detail}")]
    MalformedBody {
        /// What is wrong; sent to the client
        detail: String,
    },
    /// The `Content-Length` header does not match the body.
    #[error("content-length does not match the body")]
    ContentLengthMismatch,
    /// The route does not accept the content type of the body.
    #[error("unsupported content type {content_type:?}")]
    UnsupportedMediaType {
        /// The `Content-Type` header, when the request has one
        content_type: Option<String>,
    },
    /// The request is well formed but does not match its schema.
    #[error("{} validation error(s)", .errors.len())]
    Validation {
        /// One entry for each failure; sent to the client
        errors: Vec<ProblemFieldError>,
    },
    /// The credentials are missing or invalid.
    #[error("authentication failed: {reason}")]
    Unauthorized {
        /// Why authentication failed; not sent to the client
        reason: String,
        /// Value of the `WWW-Authenticate` header
        challenge: HeaderValue,
    },
    /// The caller is authenticated but not permitted.
    #[error("access denied: {detail}")]
    Forbidden {
        /// Why access is denied; sent to the client
        detail: String,
    },
    /// No route has the requested path.
    #[error("no route matches the request")]
    RouteNotFound,
    /// The path exists but does not accept the method.
    #[error("method not allowed")]
    MethodNotAllowed {
        /// The methods that the path accepts, for the `Allow` header
        allow: Vec<Method>,
    },
    /// The body is larger than the limit.
    #[error("the body exceeds {limit} bytes")]
    PayloadTooLarge {
        /// The limit in bytes
        limit: usize,
    },
    /// The request was not received or answered in time.
    #[error("no response headers within {after:?}")]
    Timeout {
        /// The time limit
        after: Duration,
    },
    /// The caller sent too many requests.
    #[error("rate limit exceeded")]
    RateLimited {
        /// How long the caller must wait, for the `Retry-After` header
        retry_after: Duration,
    },
    /// The server rejected the request for a reason that has no variant of its own.
    #[error("the request was rejected with {}", .code.as_str())]
    Rejected {
        /// The code of the problem
        code: ProblemCode,
        /// Explanation of this occurrence; sent to the client
        detail: Option<String>,
        /// How long the caller must wait, for the `Retry-After` header
        retry_after: Option<Duration>,
    },
    /// A dependency of the route could not be resolved.
    #[error("dependency resolution failed")]
    Dependency(#[from] DependencyError),
    /// A lifecycle hook failed.
    #[error("hook {name} failed")]
    Hook {
        /// Name of the hook
        name: String,
        /// Why it failed; not sent to the client
        #[source]
        source: BoxError,
    },
    /// The response of the handler does not match its schema.
    #[error("the response does not match its schema: {} error(s)", .errors.len())]
    ResponseValidation {
        /// One entry for each failure; not sent to the client. The log gets the location and the type only,
        /// because the other parts can hold data of the response.
        errors: Vec<ProblemFieldError>,
    },
    /// The handler panicked.
    #[error("a task panicked: {message}")]
    Panic {
        /// Message of the panic; not sent to the client
        message: String,
    },
    /// A handler or a hook chose this problem.
    #[error("{} ({})", .0.title, .0.status)]
    Problem(Box<ProblemDetails>),
    /// The handler returned a response with this 4xx or 5xx status.
    #[error("the handler returned {0}")]
    HandlerStatus(StatusCode),
    /// A call failed with this 5xx status, for example a gRPC service that is not available.
    #[error("the call failed with {status}")]
    CallFailed {
        /// The status of the response
        status: StatusCode,
        /// Why it failed; not sent to the client
        #[source]
        source: BoxError,
    },
    /// The handler failed. Build it with [`Error::internal`].
    #[error("the handler failed")]
    Internal {
        /// Type name of the exception, when a host language raised it
        host_exception: Option<String>,
        /// Why it failed; not sent to the client
        #[source]
        source: BoxError,
    },
}

impl Error {
    /// Wrap an unexpected failure of a handler. The client receives a 500 without the text of `error`.
    ///
    /// # Example
    ///
    /// ```
    /// use spikard_http::Error;
    ///
    /// let error = Error::internal("cannot open /var/lib/app/orders.db");
    ///
    /// assert_eq!(error.status().as_u16(), 500);
    /// assert!(!error.to_problem().to_json()?.contains("orders.db"));
    /// # Ok::<(), serde_json::Error>(())
    /// ```
    #[must_use]
    pub fn internal(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        let source = error.into();
        Self::Internal {
            host_exception: source
                .downcast_ref::<HostException>()
                .map(|exception| exception.type_name.clone()),
            source,
        }
    }

    /// A part of a well-formed request, such as `body` or `query`, that does not match the type that the handler
    /// asked for: a 422 with one failure. A long message is cut, because it can quote a value of the request.
    #[doc(hidden)]
    #[must_use]
    pub fn type_mismatch(part: &str, mut message: String) -> Self {
        if message.len() > MAX_MISMATCH_MESSAGE {
            let mut end = MAX_MISMATCH_MESSAGE;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
            message.push_str("...");
        }
        Self::Validation {
            errors: vec![ProblemFieldError {
                error_type: "type_error".to_string(),
                loc: vec![part.to_string()],
                msg: message,
                ..ProblemFieldError::default()
            }],
        }
    }

    /// Convert the payload of a caught panic.
    pub(crate) fn from_panic(payload: &(dyn std::any::Any + Send)) -> Self {
        let message = payload
            .downcast_ref::<&str>()
            .map(|message| (*message).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "the payload is not a string".to_string());
        Self::Panic { message }
    }

    /// The registered code of the problem.
    ///
    /// For a [`Problem`](Self::Problem), [`HandlerStatus`](Self::HandlerStatus) or
    /// [`CallFailed`](Self::CallFailed) that the registry does not have, this is the code that is closest to the status.
    #[must_use]
    pub fn code(&self) -> ProblemCode {
        match self {
            Self::BadRequest { .. } | Self::MalformedBody { .. } => ProblemCode::BadRequest,
            Self::ContentLengthMismatch => ProblemCode::ContentLengthMismatch,
            Self::UnsupportedMediaType { .. } => ProblemCode::UnsupportedMediaType,
            Self::Validation { .. } => ProblemCode::ValidationError,
            Self::Unauthorized { .. } => ProblemCode::Unauthorized,
            Self::Forbidden { .. } => ProblemCode::Forbidden,
            Self::RouteNotFound => ProblemCode::NotFound,
            Self::MethodNotAllowed { .. } => ProblemCode::MethodNotAllowed,
            Self::PayloadTooLarge { .. } => ProblemCode::PayloadTooLarge,
            Self::Timeout { .. } => ProblemCode::RequestTimeout,
            Self::RateLimited { .. } => ProblemCode::RateLimited,
            Self::Rejected { code, .. } => *code,
            Self::Dependency(_) => ProblemCode::DependencyError,
            Self::ResponseValidation { .. } => ProblemCode::ResponseValidationFailed,
            Self::Hook { .. } | Self::Panic { .. } | Self::Internal { .. } => ProblemCode::InternalServerError,
            Self::Problem(problem) => {
                ProblemCode::from_code(&problem.code).unwrap_or_else(|| closest_code(problem.status_code()))
            }
            Self::HandlerStatus(status) | Self::CallFailed { status, .. } => closest_code(*status),
        }
    }

    /// The HTTP status of the response.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Problem(problem) => problem.status_code(),
            Self::HandlerStatus(status) | Self::CallFailed { status, .. } => *status,
            _ => self.code().status(),
        }
    }

    /// The document that the client receives.
    ///
    /// The detail of a failure on the server is a fixed text. The cause is only in the error itself.
    #[must_use]
    pub fn to_problem(&self) -> ProblemDetails {
        let detail = match self {
            Self::Problem(problem) => return problem.as_ref().clone(),
            Self::HandlerStatus(status) | Self::CallFailed { status, .. } => return problem_for_status(*status),
            Self::Validation { errors } => {
                return ProblemDetails::from_code(self.code()).with_errors(errors.clone());
            }
            Self::Rejected { code, detail, .. } => {
                let problem = ProblemDetails::from_code(*code);
                return match detail {
                    Some(detail) => problem.with_detail(detail.clone()),
                    None => problem,
                };
            }
            Self::BadRequest { detail } | Self::MalformedBody { detail } | Self::Forbidden { detail } => detail.clone(),
            Self::ContentLengthMismatch => "Content-Length header does not match actual body size".to_string(),
            Self::UnsupportedMediaType { .. } => "Unsupported media type".to_string(),
            Self::Unauthorized { .. } => "The credentials are missing or invalid".to_string(),
            Self::RouteNotFound => "No route matches the request".to_string(),
            Self::MethodNotAllowed { .. } => "The path does not accept this method".to_string(),
            Self::PayloadTooLarge { limit } => format!("The request body exceeds the limit of {limit} bytes"),
            Self::Timeout { .. } => "The request did not complete within the time limit".to_string(),
            Self::RateLimited { .. } => "Too many requests; try again later".to_string(),
            Self::Dependency(_) => "A dependency of the route could not be resolved".to_string(),
            Self::ResponseValidation { .. } => "The response does not match its schema".to_string(),
            Self::Hook { .. } | Self::Panic { .. } | Self::Internal { .. } => {
                "The server failed to process the request".to_string()
            }
        };
        ProblemDetails::from_code(self.code()).with_detail(detail)
    }

    /// [`to_problem`](Self::to_problem), and with `expose_details` also the cause of a failure of the server.
    ///
    /// This is the only place that puts a cause in a document for the client. `expose_details` is
    /// `ServerConfig::expose_error_details`.
    pub(crate) fn to_client_problem(&self, expose_details: bool) -> ProblemDetails {
        let problem = self.to_problem();
        if !expose_details || !self.status().is_server_error() || matches!(self, Self::Problem(_)) {
            return problem;
        }
        let problem = problem.with_detail(self.with_causes());
        match self {
            Self::ResponseValidation { errors } => problem.with_errors(errors.clone()),
            _ => problem,
        }
    }

    /// The text of the error and of everything behind it.
    fn with_causes(&self) -> String {
        let mut text = self.to_string();
        let mut source = std::error::Error::source(self);
        while let Some(cause) = source {
            let cause_text = cause.to_string();
            // ~keep Some error types repeat their source in their own text.
            if !text.ends_with(&cause_text) {
                text.push_str(": ");
                text.push_str(&cause_text);
            }
            source = cause.source();
        }
        text
    }

    /// Log the code of the problem and the cause that [`to_problem`](Self::to_problem) hides: at `error` level for a
    /// failure of the server, at `warn` level for a connection over the limit, and at `debug` level for a refused
    /// request.
    ///
    /// Every path that answers a request with an error calls it once; [`into_axum`](Self::into_axum) already does.
    pub(crate) fn log_failure(&self) {
        if !self.status().is_server_error() {
            tracing::debug!(
                code = self.problem_code(),
                error = self.internal_detail(),
                "request refused"
            );
            return;
        }
        // ~keep A 503, but the limit works as configured: it is not a fault of the server.
        if matches!(
            self,
            Self::Rejected {
                code: ProblemCode::TooManyConnections,
                ..
            }
        ) {
            tracing::warn!(code = self.problem_code(), "connection limit reached");
            return;
        }
        let failures = match self {
            Self::ResponseValidation { errors } => Some(loggable_failures(errors)),
            _ => None,
        };
        tracing::error!(
            code = self.problem_code(),
            { names::EXCEPTION_TYPE.name } = self.host_exception(),
            error = %self,
            source = std::error::Error::source(self).map(tracing::field::display),
            failures = failures.map(tracing::field::debug),
            "request failed"
        );
    }

    /// Record the code of the problem, the cause that the client does not receive and the type of the host exception on
    /// the span of the request, which must declare the three fields.
    pub(crate) fn record_on(&self, span: &tracing::Span) {
        if span.is_disabled() {
            return;
        }
        span.record(names::PROBLEM_CODE.name, self.problem_code());
        if let Some(detail) = self.internal_detail() {
            span.record(names::ERROR_DETAIL.name, detail);
        }
        if let Some(type_name) = self.host_exception() {
            span.record(names::EXCEPTION_TYPE.name, type_name);
        }
    }

    /// The value of the span field `error.type`: the type of the host exception, or the code of the problem.
    pub(crate) fn error_type(&self) -> &str {
        self.host_exception().unwrap_or_else(|| self.code().as_str())
    }

    /// The type name of the exception that a host language raised.
    fn host_exception(&self) -> Option<&str> {
        match self {
            Self::Internal { host_exception, .. } => host_exception.as_deref(),
            _ => None,
        }
    }

    /// The code in the problem document, which can be one that the application chose.
    fn problem_code(&self) -> &str {
        match self {
            Self::Problem(problem) => &problem.code,
            _ => self.code().as_str(),
        }
    }

    /// The text of the error and its causes, when it says more than the client may know.
    ///
    /// It is `None` for most refused requests: their text can quote the request, such as a value of the body or the
    /// `Content-Type` header, and neither a span nor the log may show that.
    fn internal_detail(&self) -> Option<String> {
        (self.status().is_server_error() || self.cause().is_some()).then(|| self.with_causes())
    }

    /// The internal detail of the failure, for a hook. The client never receives it.
    ///
    /// It is `None` when the problem document already says everything.
    pub(crate) fn cause(&self) -> Option<&(dyn std::error::Error + Send + Sync + 'static)> {
        match self {
            Self::Hook { source, .. } | Self::Internal { source, .. } | Self::CallFailed { source, .. } => {
                Some(source.as_ref())
            }
            Self::Dependency(source) => Some(source),
            Self::Unauthorized { .. } | Self::ResponseValidation { .. } | Self::Panic { .. } => Some(self),
            _ => None,
        }
    }

    /// Render the error as a problem response.
    pub(crate) fn to_response(&self) -> HttpResponse {
        let body = self.to_problem().to_json().unwrap_or_else(|error| {
            tracing::error!(%error, "failed to serialize a problem document");
            FALLBACK_PROBLEM.to_string()
        });

        let mut response = HttpResponse::new(self.status()).with_body(ResponseBody::Bytes(body.into()));
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE_PROBLEM_JSON));
        match self {
            Self::Unauthorized { challenge, .. } => {
                headers.insert(WWW_AUTHENTICATE, challenge.clone());
            }
            Self::MethodNotAllowed { allow } => {
                let methods: Vec<&str> = allow.iter().map(Method::as_str).collect();
                if let Ok(methods) = HeaderValue::from_str(&methods.join(", ")) {
                    headers.insert(ALLOW, methods);
                }
            }
            Self::RateLimited { retry_after }
            | Self::Rejected {
                retry_after: Some(retry_after),
                ..
            } => {
                headers.insert(RETRY_AFTER, HeaderValue::from(retry_after_seconds(*retry_after)));
            }
            _ => {}
        }
        response
    }

    /// Render the error as a problem response and keep it in the extensions as [`FailureInfo`].
    pub(crate) fn into_axum(self) -> Response<Body> {
        self.log_failure();
        let mut response = crate::response::into_axum(self.to_response());
        response.extensions_mut().insert(FailureInfo(Arc::new(self)));
        response
    }
}

impl From<ProblemDetails> for Error {
    fn from(problem: ProblemDetails) -> Self {
        Self::Problem(Box::new(problem))
    }
}

impl From<ValidationError> for Error {
    fn from(error: ValidationError) -> Self {
        Self::Validation {
            errors: error.errors.into_iter().map(ProblemFieldError::from).collect(),
        }
    }
}

impl From<BodyError> for Error {
    fn from(error: BodyError) -> Self {
        match error {
            // ~keep The server reads the body before the call, so this is not the fault of the client.
            BodyError::NotRead => Self::internal(error),
            BodyError::NotJson { content_type } => Self::UnsupportedMediaType { content_type },
            BodyError::Deserialize { .. } => Self::type_mismatch("body", error.to_string()),
            error => Self::MalformedBody {
                detail: error.to_string(),
            },
        }
    }
}

/// The error behind a problem response, in the extensions of the response.
///
/// Outer layers read it to record the failure without looking at the body.
#[derive(Debug, Clone)]
pub(crate) struct FailureInfo(pub(crate) Arc<Error>);

/// The whole seconds of a `Retry-After` header: rounded up, and never 0, which would invite an immediate retry.
fn retry_after_seconds(retry_after: Duration) -> u64 {
    let rounded_up = retry_after
        .as_secs()
        .saturating_add(u64::from(retry_after.subsec_nanos() > 0));
    rounded_up.max(1)
}

/// The general code of a status, when the registry has one.
fn general_code(status: StatusCode) -> Option<ProblemCode> {
    match status {
        StatusCode::BAD_REQUEST => Some(ProblemCode::BadRequest),
        StatusCode::UNAUTHORIZED => Some(ProblemCode::Unauthorized),
        StatusCode::FORBIDDEN => Some(ProblemCode::Forbidden),
        StatusCode::NOT_FOUND => Some(ProblemCode::NotFound),
        StatusCode::METHOD_NOT_ALLOWED => Some(ProblemCode::MethodNotAllowed),
        StatusCode::REQUEST_TIMEOUT => Some(ProblemCode::RequestTimeout),
        StatusCode::CONFLICT => Some(ProblemCode::Conflict),
        StatusCode::PAYLOAD_TOO_LARGE => Some(ProblemCode::PayloadTooLarge),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => Some(ProblemCode::UnsupportedMediaType),
        StatusCode::UNPROCESSABLE_ENTITY => Some(ProblemCode::ValidationError),
        StatusCode::TOO_MANY_REQUESTS => Some(ProblemCode::RateLimited),
        StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE => Some(ProblemCode::HeadersTooLarge),
        StatusCode::INTERNAL_SERVER_ERROR => Some(ProblemCode::InternalServerError),
        StatusCode::SERVICE_UNAVAILABLE => Some(ProblemCode::ServiceUnavailable),
        StatusCode::GATEWAY_TIMEOUT => Some(ProblemCode::GatewayTimeout),
        _ => None,
    }
}

fn closest_code(status: StatusCode) -> ProblemCode {
    general_code(status).unwrap_or_else(|| {
        if status.is_client_error() {
            ProblemCode::BadRequest
        } else {
            ProblemCode::InternalServerError
        }
    })
}

/// The problem of a status. RFC 9457 names `about:blank` as the type when the status says everything; `code` is
/// then the registered code that is closest to the status.
fn problem_for_status(status: StatusCode) -> ProblemDetails {
    general_code(status).map_or_else(
        || ProblemDetails {
            code: closest_code(status).as_str().to_string(),
            ..ProblemDetails::new(
                "about:blank",
                status.canonical_reason().unwrap_or("Unknown Status"),
                status,
            )
        },
        ProblemDetails::from_code,
    )
}

/// An invalid setting. `field` is a path such as `server.jwt_auth` or `routes[GET /users].cors`.
///
/// No variant carries the value of a secret.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum ConfigError {
    /// A route requires an authentication scheme that the server configuration does not define.
    #[error(
        "route {route} requires auth scheme `{scheme}`, which is not defined; define it or remove it from the route"
    )]
    UndefinedAuthScheme {
        /// Method and path of the route
        route: String,
        /// Name of the scheme
        scheme: String,
    },
    /// The key of a JWT configuration cannot be used with its algorithm.
    #[error("{field}: algorithm {algorithm} has no usable key; {hint}")]
    UnusableJwtKey {
        /// Path of the setting
        field: String,
        /// Name of the algorithm, for example `RS256`
        algorithm: String,
        /// What to change
        hint: String,
    },
    /// An HMAC secret is too short.
    #[error("{field}: the HMAC secret has {actual} bytes; use at least {minimum} bytes")]
    WeakSecret {
        /// Path of the setting
        field: String,
        /// Length of the secret in bytes
        actual: usize,
        /// Shortest accepted length in bytes
        minimum: usize,
    },
    /// A CORS policy allows credentials for every origin.
    #[error("{field}: a wildcard origin cannot be combined with credentials; list the allowed origins")]
    ForbiddenCorsPolicy {
        /// Path of the setting
        field: String,
    },
    /// A setting has no effect in this runtime.
    #[error("{field} is not supported by the {runtime} runtime; remove it")]
    UnsupportedField {
        /// Path of the setting
        field: String,
        /// Name of the runtime
        runtime: String,
    },
    /// A setting has a value that the server cannot use.
    #[error("{field}: {reason}")]
    InvalidValue {
        /// Path of the setting, for example `server.port`
        field: String,
        /// Why the value is rejected
        reason: String,
    },
    /// A dependency could not be registered, for example because its key is already taken.
    #[error(transparent)]
    Dependency(#[from] DependencyError),
}

/// A set of routes that cannot be built into a router.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum BuildError {
    /// A route has an invalid path or method.
    #[error("the route {method} {path} is not valid: {reason}")]
    InvalidRoute {
        /// HTTP method of the route
        method: String,
        /// Path of the route
        path: String,
        /// Why the route is rejected
        reason: String,
    },
    /// Two routes have the same method and path.
    #[error("the route {method} {path} is registered twice")]
    DuplicateRoute {
        /// HTTP method of the route
        method: String,
        /// Path of the route
        path: String,
    },
    /// An entry of the public routes matches no route.
    #[error("the public route pattern `{pattern}` matches no route")]
    UnknownPublicRoute {
        /// The pattern
        pattern: String,
    },
    /// A route names a hook that is not registered for the phase.
    #[error("route {route} names the hook `{name}`, which is not registered for the phase {phase:?}")]
    UnknownHook {
        /// Method and path of the route
        route: String,
        /// Phase of the hook
        phase: LifecycleHookPhase,
        /// Name of the hook
        name: String,
    },
    /// A JSON Schema of a route cannot be compiled.
    #[error("route {route} has an invalid schema: {reason}")]
    InvalidSchema {
        /// Method and path of the route
        route: String,
        /// Why the schema is rejected
        reason: String,
    },
    /// A configured header name is not valid.
    #[error("`{name}` is not a valid header name")]
    InvalidHeaderName {
        /// The header name
        name: String,
    },
    /// A route names a JSON-RPC method that a call cannot reach.
    #[error("the JSON-RPC method `{method}` of the route {route} is not valid: {reason}")]
    InvalidJsonRpcMethod {
        /// Name of the JSON-RPC method
        method: String,
        /// Method and path of the route
        route: String,
        /// Why the method is rejected
        reason: String,
    },
    /// An API document cannot be generated from the routes.
    #[error("the API documentation could not be generated: {reason}")]
    Documentation {
        /// Why the generation failed
        reason: String,
    },
    /// A directory of static files cannot be served.
    #[error("the static files in {} cannot be served", .directory.display())]
    StaticFiles {
        /// The directory
        directory: PathBuf,
        /// The error of the file system
        #[source]
        source: std::io::Error,
    },
    /// A route cannot be exposed as the tool that its metadata describes.
    #[error(transparent)]
    Tool(#[from] ToolError),
    /// A setting is invalid.
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// Routes or schemas that an `OpenAPI` document cannot describe.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum OpenApiError {
    /// `OpenAPI` has no operation for the method of a route.
    #[error("Unsupported HTTP method: {method}")]
    UnsupportedMethod {
        /// Method of the route
        method: String,
    },
    /// A parameter schema has no `properties` object.
    #[error("Parameter schema missing 'properties' field")]
    MissingProperties,
    /// A schema has a `type` that the conversion does not know.
    #[error("Unsupported schema type: {schema_type}")]
    UnsupportedSchemaType {
        /// The `type` of the schema
        schema_type: String,
    },
}

/// A failure of the test client, its WebSocket connection or its server-sent events.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum TestingError {
    /// The test server cannot be created.
    #[error("Failed to create test server: {reason}")]
    CreateServer {
        /// Why it cannot be created
        reason: String,
    },
    /// A value cannot be encoded as `application/x-www-form-urlencoded`.
    #[error("{reason}")]
    FormEncoding {
        /// Why it cannot be encoded
        reason: String,
    },
    /// A WebSocket message that has to be text is not.
    #[error("Message is not text")]
    NotText,
    /// A message or an event is not valid JSON.
    #[error("Failed to parse JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
    /// A response body is not valid UTF-8.
    #[error("Failed to read response body: {0}")]
    InvalidUtf8(#[source] std::string::FromUtf8Error),
    /// The server did not accept the request for a stream or a WebSocket.
    #[error("the server answered {status}{}", body.as_ref().map_or_else(String::new, |body| format!(": {body}")))]
    Refused {
        /// The status of the response
        status: u16,
        /// The body of the response, where the client reads it
        body: Option<String>,
    },
    /// The connection is closed.
    #[error("the connection is closed")]
    Closed,
    /// An event of a stream is larger than the client keeps.
    #[error("an event is too large")]
    EventTooLarge,
    /// The connection fails, or the request cannot be built.
    #[error("{0}")]
    Connection(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// A server that cannot start, serve or stop.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum ServerError {
    /// The router could not be built.
    #[error(transparent)]
    Build(#[from] BuildError),
    /// The host and the port do not form an address.
    #[error("`{address}` is not a valid address")]
    InvalidAddress {
        /// The configured host and port
        address: String,
    },
    /// The address could not be bound, for example because another process uses the port.
    #[error("cannot bind {address}")]
    Bind {
        /// The address
        address: std::net::SocketAddr,
        /// The error of the operating system
        #[source]
        source: std::io::Error,
    },
    /// The handlers for the stop signals could not be installed.
    #[error("cannot install the signal handlers")]
    Signal(#[source] std::io::Error),
    /// The background task runtime failed.
    #[error("the background task runtime failed")]
    Background(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The accept loop failed.
    #[error("the server stopped with an error")]
    Serve(#[source] std::io::Error),
    /// The shutdown timeout ended first, and the remaining connections were aborted.
    #[error("the shutdown timeout ended; {aborted_connections} connection(s) were aborted")]
    DrainTimeout {
        /// Number of aborted connections
        aborted_connections: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use spikard_core::ValidationErrorDetail;

    const MARKER: &str = "secret-marker";

    fn marked_field_error() -> ProblemFieldError {
        ProblemFieldError {
            error_type: "missing".to_string(),
            loc: vec!["body".to_string()],
            msg: MARKER.to_string(),
            input: None,
            ctx: None,
        }
    }

    #[test]
    fn body_errors_keep_their_status() {
        let not_json = BodyError::NotJson {
            content_type: Some("text/plain".to_string()),
        };
        let mismatch = BodyError::Deserialize {
            message: "missing field `id`".to_string(),
        };
        for (error, status) in [
            (BodyError::NotRead, 500),
            (not_json, 415),
            (BodyError::InvalidJson { line: 1, column: 2 }, 400),
            (mismatch, 422),
        ] {
            assert_eq!(Error::from(error.clone()).status().as_u16(), status, "{error}");
        }
    }

    #[test]
    fn a_long_type_mismatch_message_is_cut_at_a_character() {
        let error = Error::type_mismatch("body", "\u{e9}".repeat(MAX_MISMATCH_MESSAGE));

        let problem = error.to_problem();
        assert_eq!(problem.status, 422);
        assert_eq!(problem.errors[0].loc, ["body"]);
        assert!(problem.errors[0].msg.len() <= MAX_MISMATCH_MESSAGE + "...".len());
        assert!(problem.errors[0].msg.ends_with("..."));
    }

    /// Every variant with the status and the code it must have.
    fn every_variant() -> Vec<(Error, u16, &'static str)> {
        let detail = || "detail".to_string();
        vec![
            (Error::BadRequest { detail: detail() }, 400, "bad_request"),
            (Error::MalformedBody { detail: detail() }, 400, "bad_request"),
            (Error::ContentLengthMismatch, 400, "content_length_mismatch"),
            (
                Error::UnsupportedMediaType { content_type: None },
                415,
                "unsupported_media_type",
            ),
            (Error::Validation { errors: vec![] }, 422, "validation_error"),
            (
                Error::Unauthorized {
                    reason: MARKER.to_string(),
                    challenge: HeaderValue::from_static("Bearer"),
                },
                401,
                "unauthorized",
            ),
            (Error::Forbidden { detail: detail() }, 403, "forbidden"),
            (Error::RouteNotFound, 404, "not_found"),
            (
                Error::MethodNotAllowed {
                    allow: vec![Method::GET],
                },
                405,
                "method_not_allowed",
            ),
            (Error::PayloadTooLarge { limit: 10 }, 413, "payload_too_large"),
            (
                Error::Timeout {
                    after: Duration::from_secs(1),
                },
                408,
                "request_timeout",
            ),
            (
                Error::RateLimited {
                    retry_after: Duration::from_secs(1),
                },
                429,
                "rate_limited",
            ),
            (
                Error::Rejected {
                    code: ProblemCode::OriginNotAllowed,
                    detail: None,
                    retry_after: None,
                },
                403,
                "origin_not_allowed",
            ),
            (
                Error::Dependency(DependencyError::ResolutionFailed {
                    message: MARKER.to_string(),
                }),
                500,
                "dependency_error",
            ),
            (
                Error::Hook {
                    name: MARKER.to_string(),
                    source: MARKER.into(),
                },
                500,
                "internal_server_error",
            ),
            (
                Error::ResponseValidation {
                    errors: vec![marked_field_error()],
                },
                500,
                "response_validation_failed",
            ),
            (
                Error::Panic {
                    message: MARKER.to_string(),
                },
                500,
                "internal_server_error",
            ),
            (
                Error::from(ProblemDetails::from_code(ProblemCode::Conflict)),
                409,
                "conflict",
            ),
            (Error::HandlerStatus(StatusCode::NOT_FOUND), 404, "not_found"),
            (
                Error::CallFailed {
                    status: StatusCode::SERVICE_UNAVAILABLE,
                    source: MARKER.into(),
                },
                503,
                "service_unavailable",
            ),
            (Error::internal(MARKER), 500, "internal_server_error"),
        ]
    }

    async fn body_of(response: Response<Body>) -> String {
        let bytes = response.into_body().collect().await.expect("the body is readable");
        String::from_utf8(bytes.to_bytes().to_vec()).expect("the body is UTF-8")
    }

    #[tokio::test]
    async fn every_variant_renders_a_problem_with_a_registered_code() {
        for (error, status, code) in every_variant() {
            let name = format!("{error:?}");
            assert_eq!(error.code().as_str(), code, "{name}");
            assert_eq!(error.status().as_u16(), status, "{name}");

            let response = error.into_axum();
            assert_eq!(response.status().as_u16(), status, "{name}");
            assert_eq!(response.headers()[CONTENT_TYPE], CONTENT_TYPE_PROBLEM_JSON, "{name}");
            let failure = response.extensions().get::<FailureInfo>().expect("the error is kept");
            assert_eq!(failure.0.code().as_str(), code, "{name}");

            let problem: ProblemDetails = serde_json::from_str(&body_of(response).await).expect("a problem document");
            assert_eq!(problem.status, status, "{name}");
            assert_eq!(problem.code, code, "{name}");
        }
    }

    #[tokio::test]
    async fn text_that_is_not_for_the_client_stays_out_of_the_response() {
        let mut examined = 0;
        for (error, ..) in every_variant() {
            let name = format!("{error:?}");
            if name.contains(MARKER) {
                let response = error.into_axum();
                assert!(!format!("{:?}", response.headers()).contains(MARKER), "{name}");
                assert!(!body_of(response).await.contains(MARKER), "{name}");
                examined += 1;
            }
        }
        assert_eq!(examined, 7);
    }

    #[test]
    fn only_the_switch_adds_the_cause_of_a_server_failure() {
        let document = |problem: ProblemDetails| serde_json::to_value(problem).expect("a problem serializes");
        for (error, status, code) in every_variant() {
            let hidden = document(error.to_client_problem(false));
            let exposed = document(error.to_client_problem(true));

            assert_eq!(hidden, document(error.to_problem()), "{code}");
            assert_eq!(exposed["status"], status, "{code}");
            assert_eq!(exposed["code"], hidden["code"], "{code}");
            if !error.status().is_server_error() || matches!(error, Error::Problem(_)) {
                assert_eq!(exposed, hidden, "{code}");
            }
        }

        let problem = Error::internal("cannot open orders.db").to_client_problem(true);
        assert_eq!(
            problem.detail.as_deref(),
            Some("the handler failed: cannot open orders.db")
        );

        let problem = Error::ResponseValidation {
            errors: vec![marked_field_error()],
        }
        .to_client_problem(true);
        assert_eq!(
            problem.detail.as_deref(),
            Some("the response does not match its schema: 1 error(s)")
        );
        assert_eq!(problem.errors.len(), 1);
    }

    #[test]
    fn protocol_headers_come_from_the_variant() {
        let unauthorized = Error::Unauthorized {
            reason: "no header".to_string(),
            challenge: HeaderValue::from_static("Bearer realm=\"api\""),
        };
        let not_allowed = Error::MethodNotAllowed {
            allow: vec![Method::GET, Method::HEAD],
        };
        let limited = Error::RateLimited {
            retry_after: Duration::from_millis(1_200),
        };
        let rejected = Error::Rejected {
            code: ProblemCode::TooManyConnections,
            detail: None,
            retry_after: Some(Duration::ZERO),
        };

        assert_eq!(
            unauthorized.into_axum().headers()[WWW_AUTHENTICATE],
            "Bearer realm=\"api\""
        );
        assert_eq!(not_allowed.into_axum().headers()[ALLOW], "GET, HEAD");
        assert_eq!(limited.into_axum().headers()[RETRY_AFTER], "2");
        assert_eq!(rejected.into_axum().headers()[RETRY_AFTER], "1");
    }

    #[test]
    fn a_validation_error_lists_its_failures() {
        let error = Error::from(ValidationError {
            errors: vec![ValidationErrorDetail {
                error_type: "missing".to_string(),
                loc: vec!["body".to_string(), "name".to_string()],
                msg: "Field required".to_string(),
                input: json!({}),
                ctx: None,
            }],
        });

        let document = serde_json::to_value(error.to_problem()).expect("a problem serializes");

        assert_eq!(document["detail"], "1 validation error in request");
        assert_eq!(
            document["errors"],
            json!([{"type": "missing", "loc": ["body", "name"], "msg": "Field required", "input": {}}])
        );
    }

    #[test]
    fn a_host_exception_gives_its_type_name() {
        let error = Error::internal(HostException {
            type_name: "KeyError".to_string(),
            message: MARKER.to_string(),
        });

        let Error::Internal { host_exception, source } = &error else {
            panic!("expected Error::Internal, got {error:?}");
        };
        assert_eq!(host_exception.as_deref(), Some("KeyError"));
        assert_eq!(source.to_string(), format!("KeyError: {MARKER}"));

        assert!(matches!(
            Error::internal("plain"),
            Error::Internal {
                host_exception: None,
                ..
            }
        ));
    }

    #[test]
    fn only_what_the_server_hides_is_an_internal_detail() {
        for (error, status, code) in every_variant() {
            let is_hidden = status >= 500 || status == 401;
            assert_eq!(error.internal_detail().is_some(), is_hidden, "{code}");
        }

        assert_eq!(
            Error::internal("cannot open orders.db").internal_detail().as_deref(),
            Some("the handler failed: cannot open orders.db")
        );
    }

    #[test]
    fn an_internal_detail_does_not_quote_the_request() {
        let quoting = [
            Error::BadRequest {
                detail: MARKER.to_string(),
            },
            Error::MalformedBody {
                detail: MARKER.to_string(),
            },
            Error::UnsupportedMediaType {
                content_type: Some(MARKER.to_string()),
            },
            Error::Validation {
                errors: vec![marked_field_error()],
            },
        ];
        for error in quoting {
            assert_eq!(error.internal_detail(), None, "{error:?}");
        }
    }

    #[test]
    fn the_recorded_code_is_the_one_in_the_document() {
        for (error, _, code) in every_variant() {
            assert_eq!(error.problem_code(), code);
        }

        let mut problem = ProblemDetails::new("about:blank", "Payment Required", StatusCode::PAYMENT_REQUIRED);
        problem.code = "out_of_credit".to_string();
        assert_eq!(Error::from(problem).problem_code(), "out_of_credit");
    }

    #[test]
    fn a_problem_of_the_handler_is_rendered_unchanged() {
        let problem = ProblemDetails::new(
            "https://example.com/probs/out-of-credit",
            "You do not have enough credit",
            StatusCode::PAYMENT_REQUIRED,
        )
        .with_extension("balance", json!(30));
        let expected = serde_json::to_value(&problem).expect("a problem serializes");

        let error = Error::from(problem);

        assert_eq!(error.status(), StatusCode::PAYMENT_REQUIRED);
        assert_eq!(error.code(), ProblemCode::BadRequest);
        assert_eq!(
            serde_json::to_value(error.to_problem()).expect("a problem serializes"),
            expected
        );
    }

    #[test]
    fn a_status_without_a_code_gives_about_blank_and_the_closest_code() {
        for (status, title, code) in [
            (StatusCode::IM_A_TEAPOT, "I'm a teapot", ProblemCode::BadRequest),
            (StatusCode::BAD_GATEWAY, "Bad Gateway", ProblemCode::InternalServerError),
        ] {
            let error = Error::HandlerStatus(status);
            let problem = error.to_problem();

            assert_eq!(problem.type_uri, "about:blank");
            assert_eq!(problem.title, title);
            assert_eq!(problem.status, status.as_u16());
            assert_eq!(problem.code, code.as_str());
            assert_eq!(error.code(), code);
        }
    }

    #[test]
    fn a_panic_keeps_its_message_on_the_server() {
        let text = Error::from_panic(&MARKER);
        let formatted = Error::from_panic(&MARKER.to_string());
        let other = Error::from_panic(&7_u8);

        assert_eq!(text.to_string(), format!("a task panicked: {MARKER}"));
        assert_eq!(formatted.to_string(), format!("a task panicked: {MARKER}"));
        assert_eq!(other.to_string(), "a task panicked: the payload is not a string");
    }

    #[test]
    fn the_fallback_document_is_the_problem_of_an_internal_error() {
        let fallback: Value = serde_json::from_str(FALLBACK_PROBLEM).expect("valid JSON");
        let problem = ProblemDetails::from_code(ProblemCode::InternalServerError);

        assert_eq!(fallback, serde_json::to_value(problem).expect("a problem serializes"));
    }

    #[test]
    fn every_error_type_can_cross_threads() {
        const fn assert_error<T: std::error::Error + Send + Sync + 'static>() {}

        assert_error::<Error>();
        assert_error::<ConfigError>();
        assert_error::<BuildError>();
        #[cfg(not(target_arch = "wasm32"))]
        assert_error::<ServerError>();
    }

    #[test]
    fn a_config_error_shows_a_dependency_error_once() {
        let error = BuildError::from(ConfigError::from(DependencyError::DuplicateKey {
            key: "db".to_string(),
        }));

        assert_eq!(
            error.to_string(),
            DependencyError::DuplicateKey { key: "db".to_string() }.to_string()
        );
        assert!(std::error::Error::source(&error).is_none());
    }
}
