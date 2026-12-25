//! Spikard GraphQL - GraphQL support for Spikard with async-graphql integration.
//!
//! This crate provides a high-level, type-safe GraphQL implementation built on
//! async-graphql, with support for:
//!
//! - Query and Mutation operations over HTTP POST, and queries over GET
//! - The HTTP request in the context of every resolver
//! - Builder pattern for schema construction
//! - Introspection control (off by default)
//! - Complexity and depth limits (1000 and 15 by default)
//! - Integration with Spikard's HTTP runtime
//!
//! # Not supported
//!
//! GraphQL subscriptions are not supported. A schema may name a subscription root type,
//! because async-graphql requires one, but the handler has no subscription transport.
//! Use `EmptySubscription`. Apollo Federation has no dedicated support either.
//!
//! # Cargo features
//!
//! This crate declares no Cargo features. Every item is always compiled.

#![forbid(unsafe_code)]
#![warn(
    missing_docs,
    missing_debug_implementations,
    rust_2018_idioms,
    unreachable_pub,
    clippy::all
)]

pub mod context;
pub mod dynamic;
pub mod error;
pub mod executor;
pub mod handler;
pub mod limits;
pub mod routes;
pub mod schema;

pub use context::GraphQLRequestContext;
pub use dynamic::{DynamicGraphQLHandler, DynamicSchemaConfig, FieldErrorSpec, build_dynamic_schema, execute_dynamic};
pub use error::{GraphQLError, Result as GraphQLResult};
pub use executor::GraphQLExecutor;
pub use handler::{GraphQLHandler, GraphQLRequestPayload};
pub use limits::apply_schema_config;
pub use routes::GraphQLRouteConfig;
pub use schema::{
    DEFAULT_COMPLEXITY_LIMIT, DEFAULT_DEPTH_LIMIT, FullSchemaConfig, QueryMutationConfig, QueryOnlyConfig,
    SchemaBuilder, SchemaConfig, SchemaError, SchemaResult, schema_full, schema_query_mutation, schema_query_only,
};
