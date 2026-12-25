//! Step 2: the request ID and the request span.

use super::shield::RequestSpanCell;
use super::{FailureReport, LayerState, RequestIdCell, Step};
use crate::error::FailureInfo;
use crate::server::request_id::{request_id_layer, set_request_id};
use crate::telemetry::span::RequestSpan;
use crate::telemetry::{Telemetry, trace_context};
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;
use std::convert::Infallible;
use std::sync::Arc;
use tower::{Layer, ServiceExt, service_fn};
use tower_http::request_id::RequestId;
use tracing::Instrument;
use uuid::Uuid;

/// Accept or create the `x-request-id` of a request, and run the later steps in the span of the request.
///
/// Records [`Step::RequestId`](super::Step::RequestId). Keeps a valid ID of the client and replaces any other, with
/// the rules of `server/request_id.rs`. Leaves the ID in the request header, in
/// [`RequestIdCell`](super::RequestIdCell) and on the response. With `request_id` off in the policy, see
/// [`run_without_request_id`].
pub(crate) async fn identify(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    state.probe.record(Step::RequestId);
    if !state.policy_of(request.extensions()).request_id {
        return run_without_request_id(&state.telemetry, request, next).await;
    }

    let telemetry = Arc::clone(&state.telemetry);
    let run = service_fn(move |request: Request| {
        let next = next.clone();
        let telemetry = Arc::clone(&telemetry);
        async move {
            let id = request
                .extensions()
                .get::<RequestId>()
                .and_then(|id| id.header_value().to_str().ok())
                .map(Arc::<str>::from);
            if let (Some(cell), Some(id)) = (request.extensions().get::<RequestIdCell>(), &id) {
                cell.0.get_or_init(|| Arc::clone(id));
            }
            Ok::<_, Infallible>(run_in_span(&telemetry, request, next, id.as_deref()).await)
        }
    });
    let identified = Layer::layer(&request_id_layer(), run);
    match identified.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

/// Run the later steps of a request that has no ID, and return a new ID if the server fails.
///
/// The client then has something to quote that finds the cause in the log, where the span has the ID. No other response
/// has an ID, the handler does not see it, and an ID that the client sent is not returned.
async fn run_without_request_id(telemetry: &Telemetry, request: Request, next: Next) -> Response {
    let id: Arc<str> = Uuid::new_v4().to_string().into();
    let report = request.extensions().get::<FailureReport>().cloned().unwrap_or_default();
    report.assign(Arc::clone(&id));

    let mut response = run_in_span(telemetry, request, next, Some(&id)).await;
    let failed = response
        .extensions()
        .get::<FailureInfo>()
        .is_some_and(|FailureInfo(error)| error.status().is_server_error());
    if failed || report.is_failed() {
        set_request_id(&mut response, &id);
    }
    response
}

/// Run the later steps in the span of the request, and leave the span where step 1 finds it.
///
/// The span ends with the head of the response, unless the response is a WebSocket connection, server-sent events or a
/// gRPC call: the span of these is a child, so it keeps this one open. A request that is dropped before that counts as
/// one with the status 499.
///
/// No step after this one can reach the cell of step 1, because a stream keeps the extensions of its request and would
/// keep the span open.
async fn run_in_span(telemetry: &Telemetry, mut request: Request, next: Next, id: Option<&str>) -> Response {
    let trace = trace_context::extract(request.headers());
    let span = RequestSpan::open(telemetry, &request, id, &trace);
    let _active = telemetry.metrics.active_request(request.method());

    let extensions = request.extensions_mut();
    if let Some(cell) = extensions.remove::<RequestSpanCell>() {
        cell.0.get_or_init(|| span.clone());
    }
    extensions.insert(trace);
    extensions.insert(Arc::clone(&telemetry.metrics));

    let request = span.metrics.measure_request(request);
    let pending = span.await_response();
    let response = next.run(request).instrument(span.span().clone()).await;
    pending.finish(&response);
    span.metrics.measure_response(response)
}

#[cfg(test)]
mod tests {
    use super::super::shield::test_support;
    use super::*;
    use crate::{Error, RequestIdConfig, Route, ServerConfig};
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
            assert!(Uuid::parse_str(&returned).is_ok(), "{returned}");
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

    #[tokio::test]
    async fn only_a_failure_of_the_server_has_an_id_when_request_ids_are_off() {
        let (state, _) = test_support::state(&ServerConfig::default(), &Route::default());
        let router = Router::new()
            .route("/failed", get(|| async { Error::internal("no database").into_axum() }))
            .route("/refused", get(|| async { Error::RouteNotFound.into_axum() }))
            .route(
                "/reported",
                get(|request: Request| async move {
                    let report = request
                        .extensions()
                        .get::<FailureReport>()
                        .expect("the report of step 1");
                    report.mark_failed();
                }),
            )
            .layer(from_fn_with_state(state, identify));

        for (path, has_id) in [("/failed", true), ("/refused", false), ("/reported", true)] {
            let request = HttpRequest::get(path)
                .extension(FailureReport::default())
                .header("x-request-id", "trace-1")
                .body(Body::empty())
                .expect("request");
            let response = router.clone().oneshot(request).await.expect("response");

            let returned = response
                .headers()
                .get("x-request-id")
                .map(|id| id.to_str().expect("ASCII"));
            assert_eq!(returned.is_some(), has_id, "{path}");
            assert!(
                returned.is_none_or(|id| Uuid::parse_str(id).is_ok()),
                "{path}: {returned:?}"
            );
        }
    }
}
