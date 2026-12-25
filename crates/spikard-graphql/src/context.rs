//! What a resolver can read about the HTTP request.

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
///         Ok(context.request().header("x-tenant").and_then(|value| value.to_str().ok()).map(str::to_string))
///     }
/// }
/// ```
#[derive(Clone)]
pub struct GraphQLRequestContext {
    request: Arc<RequestData>,
}

impl GraphQLRequestContext {
    /// Create the context of a request, for example to run an executor in a test.
    #[must_use]
    pub fn new(request: RequestData) -> Self {
        Self {
            request: Arc::new(request),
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
        self.request.claims()
    }
}

// ~keep Headers, cookies and claims hold credentials, so they stay out of debug output.
impl fmt::Debug for GraphQLRequestContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphQLRequestContext")
            .field("method", self.request.method())
            .field("path", &self.request.path())
            .finish_non_exhaustive()
    }
}

/// A POST request to `/graphql` without headers and body.
#[cfg(test)]
pub(crate) fn empty_request() -> RequestData {
    use axum::http::{Method, Uri};

    RequestData::builder(Method::POST, Uri::from_static("/graphql"))
        .body(axum::body::Bytes::new())
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::AUTHORIZATION;
    use axum::http::{HeaderValue, Method, Uri};

    #[test]
    fn debug_output_has_no_header_values() {
        let request = RequestData::builder(Method::POST, Uri::from_static("/graphql"))
            .header(AUTHORIZATION, HeaderValue::from_static("Bearer secret-token"))
            .build();

        let output = format!("{:?}", GraphQLRequestContext::new(request));

        assert!(output.contains("/graphql"), "{output}");
        assert!(!output.contains("secret-token"), "{output}");
    }

    #[test]
    fn claims_come_from_the_request() {
        assert!(GraphQLRequestContext::new(empty_request()).claims().is_none());

        let request = RequestData::builder(Method::POST, Uri::from_static("/graphql"))
            .claims(Arc::new(Claims::new("user-1", 1)))
            .build();
        let context = GraphQLRequestContext::new(request);

        assert_eq!(context.claims().map(|claims| claims.sub.as_str()), Some("user-1"));
    }
}
