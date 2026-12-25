//! GraphQL executor for executing queries and mutations.
//!
//! This module provides a thin wrapper around `async-graphql` execution that
//! produces JSON payloads suitable for Spikard's HTTP handlers.

use async_graphql::{ObjectType, Request, Schema, SchemaBuilder, SubscriptionType};
use async_graphql_parser::types::{ExecutableDocument, Selection, SelectionSet};
use serde_json::Value;
use std::sync::Arc;

use crate::context::GraphQLRequestContext;
use crate::error::GraphQLError;
use crate::handler::GraphQLRequestPayload;
use crate::limits::{apply_schema_config, limit_error};
use crate::schema::SchemaConfig;

/// Generic GraphQL executor that wraps an `async-graphql` schema.
///
/// # Type Parameters
///
/// - `Query`: The root Query type
/// - `Mutation`: The root Mutation type
/// - `Subscription`: The root Subscription type
pub struct GraphQLExecutor<Query, Mutation, Subscription> {
    /// The underlying GraphQL schema, wrapped in Arc for thread safety.
    schema: Arc<Schema<Query, Mutation, Subscription>>,
    /// Whether introspection queries (`__schema`, `__type`) are permitted.
    ///
    /// `async-graphql`'s own `disable_introspection()` silently returns `null`
    /// for introspection fields rather than raising an error. Spikard instead
    /// rejects introspection queries outright when disabled, matching the
    /// project's GraphQL error-response fixtures.
    introspection_enabled: bool,
}

impl<Query, Mutation, Subscription> std::fmt::Debug for GraphQLExecutor<Query, Mutation, Subscription> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphQLExecutor")
            .field("schema", &"<async_graphql::Schema>")
            .finish()
    }
}

impl<Query, Mutation, Subscription> GraphQLExecutor<Query, Mutation, Subscription>
where
    Query: ObjectType + Send + Sync + 'static,
    Mutation: ObjectType + Send + Sync + 'static,
    Subscription: SubscriptionType + Send + Sync + 'static,
{
    /// Create an executor with the default [`SchemaConfig`]: introspection off, depth limited to
    /// 15 and complexity to 1000.
    #[must_use]
    pub fn new(builder: SchemaBuilder<Query, Mutation, Subscription>) -> Self {
        Self::with_config(builder, &SchemaConfig::default())
    }

    /// Create an executor whose introspection, depth and complexity settings come from `config`.
    #[must_use]
    pub fn with_config(builder: SchemaBuilder<Query, Mutation, Subscription>, config: &SchemaConfig) -> Self {
        Self::with_introspection(
            apply_schema_config(builder, config).finish(),
            config.introspection_enabled,
        )
    }

    /// Create an executor from a finished schema, with explicit control over introspection.
    ///
    /// Only the depth and complexity limits already set on `schema` are enforced: a finished
    /// schema cannot be given any. Prefer [`Self::with_config`], which applies them.
    ///
    /// When `introspection_enabled` is `false`, queries selecting `__schema` or
    /// `__type` are rejected with `GraphQLError::IntrospectionDisabled` instead of the
    /// underlying `async-graphql` behavior of silently returning `null`.
    #[must_use]
    pub fn with_introspection(schema: Schema<Query, Mutation, Subscription>, introspection_enabled: bool) -> Self {
        Self {
            schema: Arc::new(schema),
            introspection_enabled,
        }
    }

    /// Execute a GraphQL query or mutation and return GraphQL-spec JSON.
    ///
    /// Resolvers read `context` with `ctx.data::<GraphQLRequestContext>()`.
    ///
    /// # Errors
    ///
    /// Returns:
    /// - `GraphQLError::ValidationError` for empty query strings
    /// - `GraphQLError::IntrospectionDisabled` for introspection queries
    ///   (`__schema`/`__type`) when introspection has been disabled
    /// - `GraphQLError::ComplexityLimitExceeded` when limits are hit
    /// - `GraphQLError::DepthLimitExceeded` when limits are hit
    /// - `GraphQLError::SerializationError` when response JSON conversion fails
    pub async fn execute(
        &self,
        payload: GraphQLRequestPayload,
        context: GraphQLRequestContext,
    ) -> Result<Value, GraphQLError> {
        self.execute_request(payload.into_request(context)).await
    }

    /// Execute a request that already carries its context.
    pub(crate) async fn execute_request(&self, mut request: Request) -> Result<Value, GraphQLError> {
        if request.query.trim().is_empty() {
            return Err(GraphQLError::ValidationError(
                "Query string cannot be empty".to_string(),
            ));
        }

        // ~keep A document that does not parse selects nothing; executing it reports the syntax error.
        if !self.introspection_enabled && request.parsed_query().is_ok_and(selects_introspection) {
            return Err(GraphQLError::IntrospectionDisabled);
        }

        let response = self.schema.execute(request).await;

        if let Some(error) = response.errors.iter().find_map(limit_error) {
            return Err(error);
        }

        serde_json::to_value(response)
            .map_err(|error| GraphQLError::SerializationError(format!("Failed to serialize GraphQL response: {error}")))
    }

    /// Get a reference to the underlying schema.
    #[must_use]
    pub const fn schema_ref(&self) -> &Arc<Schema<Query, Mutation, Subscription>> {
        &self.schema
    }

    /// Clone the Arc to the schema for sharing across async tasks.
    #[must_use]
    pub fn clone_schema(&self) -> Arc<Schema<Query, Mutation, Subscription>> {
        Arc::clone(&self.schema)
    }
}

/// Whether any operation or fragment of a document selects `__schema` or `__type`.
fn selects_introspection(document: &ExecutableDocument) -> bool {
    let operations = document
        .operations
        .iter()
        .map(|(_, operation)| &operation.node.selection_set);
    let fragments = document.fragments.values().map(|fragment| &fragment.node.selection_set);
    operations
        .chain(fragments)
        .any(|selection_set| has_introspection_field(&selection_set.node))
}

/// Spreads are not followed: the caller checks every fragment definition itself.
fn has_introspection_field(selection_set: &SelectionSet) -> bool {
    selection_set.items.iter().any(|selection| match &selection.node {
        Selection::Field(field) => {
            matches!(field.node.name.node.as_str(), "__schema" | "__type")
                || has_introspection_field(&field.node.selection_set.node)
        }
        Selection::InlineFragment(fragment) => has_introspection_field(&fragment.node.selection_set.node),
        Selection::FragmentSpread(_) => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::empty_request;
    use async_graphql::{Context, EmptyMutation, EmptySubscription, Object};

    #[derive(Default)]
    struct TestQuery;

    #[Object]
    #[allow(clippy::unused_async, reason = "async-graphql accepts only async resolvers")]
    impl TestQuery {
        async fn hello(&self) -> &'static str {
            "world"
        }

        async fn greet(&self, name: String) -> String {
            format!("Hello, {name}")
        }

        async fn path(&self, ctx: &Context<'_>) -> async_graphql::Result<String> {
            Ok(ctx.data::<GraphQLRequestContext>()?.request().path().to_owned())
        }
    }

    fn make_executor() -> GraphQLExecutor<TestQuery, EmptyMutation, EmptySubscription> {
        GraphQLExecutor::new(Schema::build(TestQuery, EmptyMutation, EmptySubscription))
    }

    fn context() -> GraphQLRequestContext {
        GraphQLRequestContext::new(empty_request())
    }

    #[tokio::test]
    async fn test_executor_creation() {
        let executor = make_executor();
        let _ = executor.schema_ref();
        let _ = executor.clone_schema();
    }

    #[tokio::test]
    async fn test_execute_with_empty_query_fails() {
        let executor = make_executor();
        let result = executor.execute(GraphQLRequestPayload::new(""), context()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_execute_with_variables() {
        let executor = make_executor();
        let payload = GraphQLRequestPayload {
            variables: Some(serde_json::json!({ "name": "Alice" })),
            ..GraphQLRequestPayload::new("query($name: String!) { greet(name: $name) }")
        };
        let result = executor
            .execute(payload, context())
            .await
            .expect("query should execute");

        assert_eq!(result["data"]["greet"], "Hello, Alice");
    }

    #[tokio::test]
    async fn test_execute_with_operation_name() {
        let executor = make_executor();
        let payload = GraphQLRequestPayload {
            operation_name: Some("First".to_string()),
            ..GraphQLRequestPayload::new("query First { hello } query Second { greet(name: \"Bob\") }")
        };
        let result = executor
            .execute(payload, context())
            .await
            .expect("query with operation name should execute");

        assert_eq!(result["data"]["hello"], "world");
    }

    #[tokio::test]
    async fn resolvers_read_the_request_context() {
        let result = make_executor()
            .execute(GraphQLRequestPayload::new("{ path }"), context())
            .await
            .expect("query should execute");

        assert_eq!(result, serde_json::json!({"data": {"path": "/graphql"}}));
    }
}
