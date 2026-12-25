//! Step 5: the size of the request body.

use super::{LayerState, Step};
use crate::middleware::{check_declared_length, declared_length};
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use http_body_util::Limited;

/// Answer 413 to a `Content-Length` over `policy.body_limit`, and limit the body stream of every other request.
///
/// Records [`Step::BodyLimit`]. Reads and buffers nothing: whoever reads the body gets the
/// error of [`Limited`]. Turns off the 2 MiB default of axum, so that `None` means no limit.
pub(crate) async fn enforce(State(state): State<LayerState>, mut request: Request, next: Next) -> Response {
    state.probe.record(Step::BodyLimit);
    let limit = state.policy_of(request.extensions()).body_limit;
    if let Err(error) = check_declared_length(declared_length(request.headers()), limit) {
        return error.into_axum();
    }

    DefaultBodyLimit::disable().apply(&mut request);
    let request = match limit {
        Some(limit) => request.map(|body| Body::new(Limited::new(body, limit))),
        None => request,
    };
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::super::timeout::test_support::{problem, record_steps, selected, state_of};
    use super::*;
    use crate::ServerConfig;
    use crate::error::Error;
    use crate::middleware::read_within_limit;
    use axum::Router;
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use axum::http::header::CONTENT_LENGTH;
    use axum::middleware::from_fn_with_state;
    use axum::routing::{MethodRouter, any};
    use bytes::Bytes;
    use std::convert::Infallible;
    use tower::ServiceExt;

    const MIB: usize = 1024 * 1024;

    /// The server without a body limit for `None`
    fn limit(bytes: Option<usize>) -> ServerConfig {
        ServerConfig {
            max_body_size: Some(bytes.unwrap_or(0)),
            ..ServerConfig::default()
        }
    }

    async fn send(state: LayerState, endpoint: MethodRouter, request: Request) -> Response {
        let router = Router::new().route("/", endpoint);
        Router::layer(router, from_fn_with_state(state, enforce))
            .oneshot(request)
            .await
            .expect("the router is infallible")
    }

    /// Reads the body without a limit of its own, as a step after this one does.
    fn reader() -> MethodRouter {
        any(|request: Request| async {
            let (parts, body) = request.into_parts();
            match read_within_limit(&parts.headers, body, None, Error::internal).await {
                Ok(bytes) => Response::new(Body::from(bytes)),
                Err(error) => error.into_axum(),
            }
        })
    }

    fn stalled_body() -> Body {
        Body::from_stream(futures::stream::pending::<Result<Bytes, Infallible>>())
    }

    #[tokio::test]
    async fn a_declared_length_over_the_limit_is_refused_before_the_body_arrives() {
        let request = Request::builder()
            .header(CONTENT_LENGTH, "9")
            .body(stalled_body())
            .expect("a request");

        let (status, code, detail) = problem(send(state_of(&limit(Some(8))), reader(), request).await).await;

        assert_eq!(status, 413);
        assert_eq!(code, "payload_too_large");
        assert_eq!(detail, "The request body exceeds the limit of 8 bytes");
    }

    #[tokio::test]
    async fn a_body_without_a_declared_length_ends_at_the_limit() {
        let chunks = |chunks: Vec<&'static str>| {
            let chunks = chunks.into_iter().map(Ok::<_, Infallible>);
            Request::new(Body::from_stream(futures::stream::iter(chunks)))
        };

        let refused = send(state_of(&limit(Some(8))), reader(), chunks(vec!["12345", "6789"])).await;
        let (status, code, _) = problem(refused).await;
        assert_eq!(status, 413);
        assert_eq!(code, "payload_too_large");

        let accepted = send(state_of(&limit(Some(8))), reader(), chunks(vec!["12345", "678"])).await;
        assert_eq!(accepted.status(), StatusCode::OK);
        let body = to_bytes(accepted.into_body(), usize::MAX)
            .await
            .expect("the body reads");
        assert_eq!(body, "12345678");
    }

    #[tokio::test]
    async fn the_step_does_not_wait_for_the_body() {
        let endpoint = any(|| async { StatusCode::ACCEPTED });

        let response = send(state_of(&limit(Some(8))), endpoint, Request::new(stalled_body())).await;

        assert_eq!(response.status(), StatusCode::ACCEPTED);
    }

    /// The extractor for `Bytes` applies the 2 MiB of axum unless this step turns it off.
    #[tokio::test]
    async fn the_default_limit_of_axum_does_not_apply() {
        for configured in [None, Some(4 * MIB)] {
            let endpoint = any(|body: Bytes| async move { body.len().to_string() });
            let request = Request::new(Body::from(vec![b'a'; 3 * MIB]));

            let response = send(state_of(&limit(configured)), endpoint, request).await;

            assert_eq!(response.status(), StatusCode::OK, "{configured:?}");
            let length = to_bytes(response.into_body(), usize::MAX)
                .await
                .expect("the body reads");
            assert_eq!(length, (3 * MIB).to_string(), "{configured:?}");
        }
    }

    #[tokio::test]
    async fn the_limit_of_the_route_replaces_the_one_of_the_server() {
        for (server, route, status) in [
            (Some(4), Some(16), StatusCode::OK),
            (Some(16), Some(4), StatusCode::PAYLOAD_TOO_LARGE),
            (None, Some(4), StatusCode::PAYLOAD_TOO_LARGE),
        ] {
            let mut request = Request::new(Body::from("12345678"));
            request.extensions_mut().insert(selected(&limit(route)));

            let response = send(state_of(&limit(server)), reader(), request).await;

            assert_eq!(response.status(), status, "server {server:?}, route {route:?}");
        }
    }

    #[tokio::test]
    async fn a_request_without_a_limit_enters_the_step_too() {
        let mut state = state_of(&limit(None));
        let steps = record_steps(&mut state);

        let response = send(state, reader(), Request::default()).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*steps.lock().expect("no test panicked"), [Step::BodyLimit]);
    }
}
