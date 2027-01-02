//! HTTP types without a server, shared by the Spikard crates: routes, request data, validation,
//! problem details, lifecycle hooks and dependency injection.
//!
//! # Cargo features
//!
//! This crate declares no Cargo features. Every item, dependency injection included, is always
//! compiled.

#![warn(missing_docs)]

mod claims;
pub mod di;
mod error;
mod host_exception;
pub mod http;
pub mod lifecycle;
pub mod parameters;
pub mod problem;
pub mod problem_code;
pub mod request_data;
pub mod response;
pub mod router;
pub mod schema_registry;
pub mod secret;
pub mod security;
mod sse_event;
pub mod tool;
mod trace_context;
pub mod type_hints;
pub mod validation;

pub use claims::Claims;
pub use di::{
    Dependency, DependencyContainer, DependencyError, FactoryDependency, FactoryDependencyBuilder,
    ResolvedDependencies, ValueDependency,
};
pub use error::Error;
#[doc(hidden)]
pub use host_exception::HostException;
pub use http::{CompressionConfig, CorsConfig, Method, MultipartConfig, RateLimitConfig, RateLimitKey, RouteMetadata};
pub use lifecycle::{
    ErrorContext, ErrorHook, HookError, HookFuture, HookOutcome, LifecycleHookPhase, LifecycleHooks,
    LifecycleHooksBuilder, RequestHook, ResponseHook, error_hook, request_hook, response_hook,
};
pub use parameters::ParameterValidator;
pub use problem::{ProblemDetails, ProblemFieldError};
pub use problem_code::ProblemCode;
pub use request_data::{BodyError, RequestData, RequestDataBuilder};
pub use response::{
    ByteSender, ByteStream, ConnectionClosed, EventSender, EventStream, HttpResponse, InvalidCookie, ResponseBody,
    SameSite, SetCookie, StreamError, TrySendError,
};
pub use router::{JsonRpcMethodInfo, Route};
pub use schema_registry::SchemaRegistry;
pub use secret::SecretString;
pub use security::{ApiKeyConfig, JwtAlgorithm, JwtConfig, JwtKeySource};
pub use sse_event::{InvalidSseField, SseEvent};
pub use tool::{
    RouteTool, ToolAnnotations, ToolDefinition, ToolError, ToolInfo, ToolRequest, route_tool_definitions,
    tool_definitions,
};
pub use trace_context::TraceContext;
pub use validation::{SchemaValidator, ValidationError, ValidationErrorDetail};
