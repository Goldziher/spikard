#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
//! Spikard HTTP Server
//!
//! Pure Rust HTTP server with language-agnostic handler trait.
//! Language bindings (Python, Node, WASM) implement the Handler trait.
//!
//! # Cargo features
//!
//! - `jwks`, off by default: fetches the public keys of a JWT issuer from the URL in
//!   [`JwtKeySource::Jwks`]. It has no effect when the target is `wasm32`. Without it, a JWKS key
//!   source is an error when the router is built.
//! - `unstable-axum`, off by default: adds the items that name axum or axum-test types, such as
//!   `AppService::into_router` and `TestClient::from_router`. It is outside the stability policy (ADR 0027): these
//!   items change when axum does, in any release.
//! - `unstable-grpc`, off by default: adds the module `grpc`, which serves gRPC
//!   services. This is a preview: it can change in any release. It has no effect when the target is
//!   `wasm32`.
//!
//! The server, health, telemetry, SSE, WebSocket, background task and testing modules are left out only when the
//! target is `wasm32`.

#![warn(missing_docs)]

#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub mod __private;
pub mod asyncapi;
pub mod auth;
#[cfg(not(target_arch = "wasm32"))]
pub mod background;
pub mod config;
#[cfg(not(target_arch = "wasm32"))]
mod connection;
pub mod cors;
pub mod di_handler;
pub mod error;
#[cfg(all(feature = "unstable-grpc", not(target_arch = "wasm32")))]
pub mod grpc;
pub mod handler_trait;
#[cfg(not(target_arch = "wasm32"))]
pub mod health;
pub mod jsonrpc;
pub mod lifecycle;
pub mod mcp;
pub(crate) mod middleware;
pub mod openapi;
pub(crate) mod query_parser;
#[cfg(not(target_arch = "wasm32"))]
mod rate_limiter;
pub mod response;
#[cfg(not(target_arch = "wasm32"))]
mod router_builder;
#[cfg(not(target_arch = "wasm32"))]
pub mod server;
#[cfg(not(target_arch = "wasm32"))]
mod service;
#[cfg(not(target_arch = "wasm32"))]
pub mod sse;
#[cfg(not(target_arch = "wasm32"))]
pub mod telemetry;
/// The names alone: the handler wrapper of `di_handler` opens spans on `wasm32` too.
#[cfg(target_arch = "wasm32")]
mod telemetry {
    pub mod names;
}
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
#[cfg(not(target_arch = "wasm32"))]
pub mod websocket;

#[cfg(test)]
mod handler_trait_tests;

pub use asyncapi::{
    AsyncApiConfig, AsyncApiError, ChannelSchemas, ParseResult, ParsedChannel, ParsedMessage, ParsedOperation,
    ValidateRequest, ValidationResponse, parse_asyncapi_value, validate_message,
};
#[cfg(feature = "unstable-axum")]
pub use auth::{api_key_auth_middleware, authorization_middleware};
pub use auth::{ApiKeyVerifier, Claims};
#[cfg(not(target_arch = "wasm32"))]
pub use background::{BackgroundHandle, BackgroundJobError, BackgroundJobMetadata, BackgroundTaskConfig};
#[cfg(not(target_arch = "wasm32"))]
pub use config::build_server_runtime;
pub use config::{ResponseValidationMode, ServerConfig, ServerConfigBuilder, StaticFilesConfig};
#[cfg(not(target_arch = "wasm32"))]
pub use connection::{Cancellation, ConnectionId};
pub use di_handler::DependencyInjectingHandler;
#[cfg(not(target_arch = "wasm32"))]
pub use error::ServerError;
pub use error::{BuildError, ConfigError, Error, OpenApiError, TestingError};
pub use handler_trait::{
    Handler, HandlerCapabilities, HandlerCapabilitiesBuilder, HandlerResult, RequestData, StaticResponse,
    StaticResponseHandler, ValidatedParams,
};
#[cfg(not(target_arch = "wasm32"))]
pub use health::{HealthConfig, ReadinessCheck};
pub use jsonrpc::JsonRpcConfig;
pub use lifecycle::{
    ErrorContext, ErrorHook, HookError, HookFuture, HookOutcome, LifecycleHookPhase, LifecycleHooks,
    LifecycleHooksBuilder, RequestHook, ResponseHook, error_hook, request_hook, response_hook,
};
pub use openapi::{ContactInfo, LicenseInfo, OpenApiConfig, SecuritySchemeInfo, ServerInfo};
pub use response::Response;
#[cfg(not(target_arch = "wasm32"))]
pub use server::security_headers::{FrameOptions, HstsConfig, ReferrerPolicy, SecurityHeadersConfig};
#[cfg(not(target_arch = "wasm32"))]
pub use server::{Server, ServerHandle, ServerState};
#[cfg(not(target_arch = "wasm32"))]
pub use service::AppService;
pub use spikard_core::Error as CoreError;
pub use spikard_core::ToolInfo;
pub use spikard_core::di::DependencyError;
pub use spikard_core::http::{AuthorizationConfig, LifecycleHookRef, LifecycleHooksConfig, RequestIdConfig};
pub use spikard_core::parameters::ParameterSource;
/// The module path under which the generated bindings name [`RequestData`].
#[doc(hidden)]
pub use spikard_core::request_data;
pub use spikard_core::router::JsonRpcMethodInfo;
pub use spikard_core::{
    ApiKeyConfig, CompressionConfig, CorsConfig, JwtAlgorithm, JwtConfig, JwtKeySource, Method, MultipartConfig,
    ParameterValidator, ProblemCode, ProblemDetails, ProblemFieldError, RateLimitConfig, RateLimitKey, Route,
    RouteMetadata, SchemaRegistry, SchemaValidator, SecretString, ValidationError, ValidationErrorDetail,
};
pub use spikard_core::{
    BodyError, ByteSender, ByteStream, ConnectionClosed, EventSender, EventStream, HttpResponse, InvalidCookie,
    InvalidSseField, RequestDataBuilder, ResponseBody, SameSite, SetCookie, StreamError, TraceContext, TrySendError,
};
#[cfg(not(target_arch = "wasm32"))]
pub use sse::{SseConfig, SseContext, SseEvent, SseEventProducer, SseProducerFactory, SseRoute};
#[cfg(not(target_arch = "wasm32"))]
pub use testing::{ResponseSnapshot, SnapshotError};
#[cfg(all(feature = "unstable-axum", not(target_arch = "wasm32")))]
pub use testing::snapshot_response;
#[cfg(not(target_arch = "wasm32"))]
pub use websocket::{
    CloseFrame, CloseReason, InvalidCloseFrame, MessageFormat, WebSocketConfig, WebSocketContext, WebSocketHandler,
    WebSocketHandlerFactory, WebSocketPayload, WebSocketRoute, WebSocketSendError, WebSocketSender,
};

/// Reexport from `spikard_core` for convenience
pub use spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON;
