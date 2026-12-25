//! Shared primitives for the Spikard crates: routes, request data, validation, lifecycle hooks
//! and dependency injection.
//!
//! # Cargo features
//!
//! This crate declares no Cargo features. Every item, dependency injection included, is always
//! compiled.

pub mod bindings;
pub mod di;
pub mod errors;
pub mod http;
pub mod lifecycle;
pub mod parameters;
pub mod problem;
pub mod request_data;
pub mod router;
pub mod schema_registry;
pub mod type_hints;
pub mod validation;

pub use bindings::response::{RawResponse, StaticAsset};
pub use di::{
    Dependency, DependencyContainer, DependencyError, FactoryDependency, FactoryDependencyBuilder,
    ResolvedDependencies, ValueDependency,
};
pub use http::{CompressionConfig, CorsConfig, Method, RateLimitConfig, RouteMetadata};
pub use lifecycle::{
    HookResult, LifecycleHook, LifecycleHookPhase, LifecycleHooks, LifecycleHooksBuilder, request_hook, response_hook,
};
pub use parameters::ParameterValidator;
pub use problem::ProblemDetails;
pub use request_data::RequestData;
pub use router::{JsonRpcMethodInfo, Route};
pub use schema_registry::SchemaRegistry;
pub use validation::{SchemaValidator, ValidationError, ValidationErrorDetail};
