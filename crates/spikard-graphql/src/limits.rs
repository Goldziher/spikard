//! Applies [`SchemaConfig`] limits to `async-graphql` schemas and recognises limit rejections.

use async_graphql::{ObjectType, SchemaBuilder, ServerError, SubscriptionType};

use crate::error::GraphQLError;
use crate::schema::SchemaConfig;

/// `async-graphql`'s own cap on nested selection sets, counting fragments as well as fields.
const MIN_RECURSIVE_DEPTH: usize = 32;

/// The parser's fixed nesting cap. Deeper documents never parse, and a higher recursion cap would
/// only let fragment chains use more stack.
const MAX_RECURSIVE_DEPTH: usize = 64;

/// Apply the introspection, complexity and depth settings of `config` to a schema builder.
///
/// A `None` limit leaves one already set on the builder in place. Documents nested more than 64
/// selection sets deep are rejected whatever the depth limit is.
#[must_use]
pub fn apply_schema_config<Query, Mutation, Subscription>(
    mut builder: SchemaBuilder<Query, Mutation, Subscription>,
    config: &SchemaConfig,
) -> SchemaBuilder<Query, Mutation, Subscription>
where
    Query: ObjectType + 'static,
    Mutation: ObjectType + 'static,
    Subscription: SubscriptionType + 'static,
{
    if !config.introspection_enabled {
        builder = builder.disable_introspection();
    }
    if let Some(limit) = config.complexity_limit {
        builder = builder.limit_complexity(limit);
    }
    if let Some(limit) = config.depth_limit {
        builder = builder.limit_depth(limit);
    }
    builder.limit_recursive_depth(recursive_depth_for(config.depth_limit))
}

/// The recursion cap that lets a configured depth limit take effect.
///
/// With `async-graphql`'s default of 32, a depth limit above 32 would never be reached.
pub(crate) fn recursive_depth_for(depth_limit: Option<usize>) -> usize {
    depth_limit.map_or(MAX_RECURSIVE_DEPTH, |limit| {
        limit.clamp(MIN_RECURSIVE_DEPTH, MAX_RECURSIVE_DEPTH)
    })
}

/// Identify a complexity or depth rejection raised by `async-graphql` before execution.
///
/// `async-graphql` reports these as plain messages. Errors with a path come from a resolver, so a
/// resolver message that mentions "depth" or "complex" is never mistaken for a limit.
pub(crate) fn limit_error(error: &ServerError) -> Option<GraphQLError> {
    if !error.path.is_empty() {
        return None;
    }
    match error.message.as_str() {
        "Query is too complex." => Some(GraphQLError::ComplexityLimitExceeded),
        "Query is nested too deep." | "recursion limit exceeded." => Some(GraphQLError::DepthLimitExceeded),
        message if message.starts_with("The recursion depth of the query cannot be greater than") => {
            Some(GraphQLError::DepthLimitExceeded)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_graphql::PathSegment;

    #[test]
    fn recursive_depth_follows_the_depth_limit_within_the_safe_range() {
        assert_eq!(recursive_depth_for(Some(15)), 32);
        assert_eq!(recursive_depth_for(Some(50)), 50);
        assert_eq!(recursive_depth_for(Some(100_000)), 64);
        assert_eq!(recursive_depth_for(None), 64);
    }

    #[test]
    fn unrelated_errors_mentioning_limits_are_not_limit_errors() {
        let error = ServerError::new("Unknown field \"depth\" on type \"Query\".", None);
        assert!(limit_error(&error).is_none());
    }

    #[test]
    fn resolver_errors_are_not_limit_errors() {
        let mut error = ServerError::new("Query is too complex.", None);
        error.path = vec![PathSegment::Field("report".to_string())];
        assert!(limit_error(&error).is_none());
    }
}
