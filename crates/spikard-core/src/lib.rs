//! HTTP types without a server, shared by the Spikard crates: routes, request data, validation,
//! problem details, lifecycle hooks and dependency injection.
//!
//! # Cargo features
//!
//! This crate declares no Cargo features. Every item, dependency injection included, is always
//! compiled.

pub mod di;
pub mod errors;
mod host_exception;
pub mod http;
pub mod lifecycle;
pub mod parameters;
pub mod problem;
pub mod problem_code;
pub mod request_data;
pub mod router;
pub mod schema_registry;
pub mod type_hints;
pub mod validation;

pub use di::{
    Dependency, DependencyContainer, DependencyError, FactoryDependency, FactoryDependencyBuilder,
    ResolvedDependencies, ValueDependency,
};
#[doc(hidden)]
pub use host_exception::HostException;
pub use http::{CompressionConfig, CorsConfig, Method, RateLimitConfig, RouteMetadata};
pub use lifecycle::{
    HookResult, LifecycleHook, LifecycleHookPhase, LifecycleHooks, LifecycleHooksBuilder, request_hook, response_hook,
};
pub use parameters::ParameterValidator;
pub use problem::{ProblemDetails, ProblemFieldError};
pub use problem_code::ProblemCode;
pub use request_data::RequestData;
pub use router::{JsonRpcMethodInfo, Route};
pub use schema_registry::SchemaRegistry;
pub use validation::{SchemaValidator, ValidationError, ValidationErrorDetail};
