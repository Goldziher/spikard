//! What a resolver can read about the HTTP request.

use axum::body::Body;
use axum::http::Request;
use spikard_http::{Claims, RequestData};
use std::fmt;
use std::sync::Arc;

/// The HTTP request behind a GraphQL operation.
///
/// Both GraphQL handlers add it to the `async-graphql` context of every operation. A clone shares the
/// same request.
///
/// # Example
///
/// ```
/// use async_graphql::{Context, Object};
/// use spikard_graphql::GraphQLRequestContext;
///
/// struct Query;
///
/// #[Object]
/// impl Query {
///     async fn tenant(&self, ctx: &Context<'_>) -> async_graphql::Result<Option<String>> {
///         let context = ctx.data::<GraphQLRequestContext>()?;
///         Ok(context.request().headers.get("x-tenant").cloned())
///     }
/// }
/// ```
#[derive(Clone)]
pub struct GraphQLRequestContext {
    request: Arc<RequestData>,
    claims: Option<Arc<Claims>>,
}

impl GraphQLRequestContext {
    /// Create the context of a request without JWT claims, for example to run an executor in a test.
    #[must_use]
    pub fn new(request: RequestData) -> Self {
        Self {
            request: Arc::new(request),
            claims: None,
        }
    }

    /// Create the context of a request that the server passes to a handler.
    pub(crate) fn from_http(http_request: &Request<Body>, request: RequestData) -> Self {
        Self {
            claims: http_request.extensions().get::<Claims>().cloned().map(Arc::new),
            ..Self::new(request)
        }
    }

    /// The headers, cookies, parameters and resolved dependencies of the request.
    #[must_use]
    pub fn request(&self) -> &RequestData {
        &self.request
    }

    /// The claims of the token, when JWT authentication accepted the request.
    #[must_use]
    pub fn claims(&self) -> Option<&Claims> {
        self.claims.as_deref()
    }
}

// ~keep Headers, cookies and claims hold credentials, so they stay out of debug output.
impl fmt::Debug for GraphQLRequestContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphQLRequestContext")
            .field("method", &self.request.method)
            .field("path", &self.request.path)
            .finish_non_exhaustive()
    }
}

/// A POST request to `/graphql` without headers and body.
#[cfg(test)]
pub(crate) fn empty_request() -> RequestData {
    RequestData {
        path_params: Arc::default(),
        query_params: Arc::default(),
        validated_params: None,
        raw_query_params: Arc::default(),
        body: Arc::default(),
        raw_body: None,
        headers: Arc::default(),
        cookies: Arc::default(),
        method: "POST".to_string(),
        path: "/graphql".to_string(),
        dependencies: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn debug_output_has_no_header_values() {
        let context = GraphQLRequestContext::new(RequestData {
            headers: Arc::new(HashMap::from([(
                "authorization".to_string(),
                "Bearer secret-token".to_string(),
            )])),
            ..empty_request()
        });

        let output = format!("{context:?}");

        assert!(output.contains("/graphql"), "{output}");
        assert!(!output.contains("secret-token"), "{output}");
    }

    #[test]
    fn claims_come_from_the_request_extensions() {
        let claims: Claims =
            serde_json::from_value(serde_json::json!({"sub": "user-1", "exp": 1})).expect("claims are valid");
        let mut http_request = Request::new(Body::empty());
        assert!(
            GraphQLRequestContext::from_http(&http_request, empty_request())
                .claims()
                .is_none()
        );

        http_request.extensions_mut().insert(claims);
        let context = GraphQLRequestContext::from_http(&http_request, empty_request());

        assert_eq!(context.claims().map(|claims| claims.sub.as_str()), Some("user-1"));
    }
}
