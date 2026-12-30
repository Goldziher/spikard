//! Step 3: cross-origin requests.

use super::{LayerState, Step};
use crate::cors::{handle_preflight, run_with_cors};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::http::header::{ACCESS_CONTROL_REQUEST_METHOD, ORIGIN};
use axum::middleware::Next;
use axum::response::Response;

/// Answer a preflight request, and add the CORS headers to every other response, rejections included.
///
/// Records [`Step::Cors`](super::Step::Cors). Without `policy.cors` it only calls `next`. The policy of a preflight
/// is the one of the method that it asks for, see
/// [`PolicyTable::for_request`](crate::server::policy::PolicyTable::for_request). A preflight ends here, so it needs
/// no credentials and takes no token of the rate limit.
pub(crate) async fn apply(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    state.probe.record(Step::Cors);
    let policy = state.policy_of(request.extensions());
    let Some(config) = &policy.cors else {
        return next.run(request).await;
    };
    if is_preflight(&request) {
        return handle_preflight(request.headers(), config).unwrap_or_else(|rejection| *rejection);
    }
    run_with_cors(config, request, next).await
}

/// Whether a browser asks for permission. Any other `OPTIONS` request is for the route itself.
fn is_preflight(request: &Request) -> bool {
    let headers = request.headers();
    request.method() == Method::OPTIONS
        && headers.contains_key(ORIGIN)
        && headers.contains_key(ACCESS_CONTROL_REQUEST_METHOD)
}

#[cfg(test)]
mod tests {
    use super::super::shield::test_support;
    use super::*;
    use crate::{CorsConfig, Route, ServerConfig};
    use axum::Router;
    use axum::body::Body;
    use axum::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, VARY};
    use axum::http::{Request as HttpRequest, StatusCode};
    use axum::middleware::from_fn_with_state;
    use axum::routing::any;
    use tower::ServiceExt;

    const ORIGIN_VALUE: &str = "https://app.example.com";

    /// Send a request to an endpoint that refuses everything, as a later step does.
    async fn send(cors: bool, method: Method, headers: &[(&str, &str)]) -> Response {
        let cors = cors.then(|| CorsConfig {
            allowed_origins: vec![ORIGIN_VALUE.to_string()],
            allowed_methods: vec!["GET".to_string()],
            ..CorsConfig::default()
        });
        let route = Route {
            cors,
            ..Route::default()
        };
        let (state, steps) = test_support::state(&ServerConfig::default(), &route);
        let router = Router::new()
            .route(
                "/",
                any(|| async { ([(VARY, "accept-encoding")], StatusCode::UNAUTHORIZED) }),
            )
            .layer(from_fn_with_state(state, apply));
        let mut request = HttpRequest::builder().method(method).uri("/");
        for (name, value) in headers {
            request = request.header(*name, *value);
        }

        let response = router
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("response");

        assert_eq!(*steps.lock().expect("steps"), [Step::Cors]);
        response
    }

    fn vary(response: &Response) -> Vec<&str> {
        let values = response.headers().get_all(VARY).iter();
        values.map(|value| value.to_str().expect("ASCII")).collect()
    }

    #[tokio::test]
    async fn a_preflight_is_answered_before_the_later_steps() {
        let preflight = |method| [("origin", ORIGIN_VALUE), ("access-control-request-method", method)];

        let accepted = send(true, Method::OPTIONS, &preflight("GET")).await;
        assert_eq!(accepted.status(), StatusCode::NO_CONTENT);
        assert_eq!(accepted.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN_VALUE);
        assert_eq!(vary(&accepted), ["Origin"]);

        let refused = send(true, Method::OPTIONS, &preflight("DELETE")).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_plain_options_request_reaches_the_later_steps() {
        for headers in [
            &[][..],
            &[("origin", ORIGIN_VALUE)],
            &[("access-control-request-method", "GET")],
        ] {
            let response = send(true, Method::OPTIONS, headers).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{headers:?}");
        }
    }

    #[tokio::test]
    async fn a_rejection_of_a_later_step_has_the_cors_headers() {
        let response = send(true, Method::GET, &[("origin", ORIGIN_VALUE)]).await;

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN_VALUE);
        assert_eq!(vary(&response), ["accept-encoding", "Origin"]);
    }

    #[tokio::test]
    async fn a_foreign_origin_is_refused_and_a_route_without_cors_ignores_it() {
        let foreign = [("origin", "https://evil.example")];

        let refused = send(true, Method::GET, &foreign).await;
        assert_eq!(refused.status(), StatusCode::FORBIDDEN);
        assert!(!refused.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));

        let ignored = send(false, Method::GET, &foreign).await;
        assert_eq!(ignored.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(vary(&ignored), ["accept-encoding"]);
    }
}
