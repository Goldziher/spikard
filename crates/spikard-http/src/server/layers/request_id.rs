//! Step 2: the request ID and the request span.

use super::shield::RequestSpanCell;
use super::{LayerState, RequestIdCell, Step};
use crate::server::request_id::request_id_layer;
use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use std::convert::Infallible;
use std::sync::Arc;
use tower::{Layer, ServiceExt, service_fn};
use tower_http::request_id::RequestId;
use tracing::Instrument;
use tracing::field::Empty;

/// Accept or create the `x-request-id` of a request, and run the later steps in the span of the request.
///
/// Records [`Step::RequestId`](super::Step::RequestId). Keeps a valid ID of the client and replaces any other, with
/// the rules of `server/request_id.rs`. Leaves the ID in the request header, in
/// [`RequestIdCell`](super::RequestIdCell) and on the response. A policy with `request_id` off gets the span only,
/// and an ID that the client sent is not returned.
pub(crate) async fn identify(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    state.probe.record(Step::RequestId);
    if !state.policy_of(request.extensions()).request_id {
        return run_in_span(request, next, None).await;
    }

    let run = service_fn(move |request: Request| {
        let next = next.clone();
        async move {
            let id = request
                .extensions()
                .get::<RequestId>()
                .and_then(|id| id.header_value().to_str().ok())
                .map(Arc::<str>::from);
            Ok::<_, Infallible>(run_in_span(request, next, id).await)
        }
    });
    let identified = Layer::layer(&request_id_layer(), run);
    match identified.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

/// Run the later steps in a new span, and leave the ID and the span where step 1 finds them.
///
/// The span has the template of the route and not the path, which can hold data of the client.
async fn run_in_span(request: Request, next: Next, id: Option<Arc<str>>) -> Response {
    let extensions = request.extensions();
    let span = tracing::info_span!(
        "http.request",
        http.request.method = request.method().as_str(),
        http.route = extensions.get::<MatchedPath>().map(MatchedPath::as_str),
        http.response.status_code = Empty,
        request_id = id.as_deref(),
    );
    if let Some(cell) = extensions.get::<RequestSpanCell>() {
        cell.0.get_or_init(|| span.clone());
    }
    if let (Some(cell), Some(id)) = (extensions.get::<RequestIdCell>(), id) {
        cell.0.get_or_init(|| id);
    }

    let response = next.run(request).instrument(span.clone()).await;
    span.record("http.response.status_code", response.status().as_u16());
    response
}

#[cfg(test)]
mod tests {
    use super::super::shield::test_support;
    use super::*;
    use crate::{RequestIdConfig, Route, ServerConfig};
    use axum::Router;
    use axum::body::Body;
    use axum::http::{HeaderMap, Request as HttpRequest};
    use axum::middleware::from_fn_with_state;
    use axum::routing::get;

    /// Answers with the ID that the later steps see, from the header and from the cell of step 1.
    async fn echo(headers: HeaderMap, request: Request) -> String {
        let header = headers
            .get("x-request-id")
            .map_or("-", |id| id.to_str().expect("ASCII"));
        let cell = request.extensions().get::<RequestIdCell>().expect("the cell of step 1");
        format!("{header} {}", cell.0.get().map_or("-", |id| &**id))
    }

    async fn exchange(server_wide: bool, route: Option<bool>, sent: Option<&str>) -> (Option<String>, String) {
        let config = ServerConfig {
            enable_request_id: server_wide,
            ..ServerConfig::default()
        };
        let route = Route {
            request_id: route.map(|enabled| RequestIdConfig { enabled }),
            ..Route::default()
        };
        let (state, steps) = test_support::state(&config, &route);
        let router = Router::new()
            .route("/", get(echo))
            .layer(from_fn_with_state(state, identify));
        let mut request = HttpRequest::get("/").extension(RequestIdCell::default());
        if let Some(sent) = sent {
            request = request.header("x-request-id", sent);
        }

        let response = router
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("response");

        assert_eq!(*steps.lock().expect("steps"), [Step::RequestId]);
        let returned = response
            .headers()
            .get("x-request-id")
            .map(|id| id.to_str().expect("ASCII").to_string());
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        (returned, String::from_utf8(body.to_vec()).expect("UTF-8"))
    }

    #[tokio::test]
    async fn a_valid_id_is_kept_and_an_invalid_one_is_replaced() {
        let (returned, seen) = exchange(true, None, Some("trace-1")).await;
        assert_eq!(returned.as_deref(), Some("trace-1"));
        assert_eq!(seen, "trace-1 trace-1");

        for sent in [None, Some("not valid")] {
            let (returned, seen) = exchange(true, None, sent).await;
            let returned = returned.expect("an ID is created");
            assert!(uuid::Uuid::parse_str(&returned).is_ok(), "{returned}");
            assert_eq!(seen, format!("{returned} {returned}"));
        }
    }

    #[tokio::test]
    async fn a_route_turns_the_server_setting_off_and_on() {
        let (returned, seen) = exchange(true, Some(false), Some("trace-1")).await;
        assert_eq!(returned, None);
        assert_eq!(seen, "trace-1 -");

        let (returned, _) = exchange(false, Some(true), Some("trace-1")).await;
        assert_eq!(returned.as_deref(), Some("trace-1"));
    }
}
