//! Step 1: a panic becomes a 500 problem.

use super::{FailureReport, LayerState, RequestIdCell, Step};
use crate::error::{Error, FailureInfo};
use crate::server::request_id::set_request_id;
use crate::telemetry::span::RequestSpan;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::Extensions;
use axum::middleware::Next;
use axum::response::Response;
use futures::FutureExt;
use std::any::Any;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, OnceLock};
use tower::ServiceExt;
use tower_http::catch_panic::{CatchPanic, ResponseForPanic};

/// The place where step 2 leaves the span of the request, so that a panic is logged inside it.
#[derive(Clone, Default)]
pub(super) struct RequestSpanCell(pub(super) Arc<OnceLock<RequestSpan>>);

/// Answer a panic of any later step with [`Error::Panic`](crate::Error::Panic).
///
/// Records [`Step::PanicShield`](super::Step::PanicShield), inserts an empty [`RequestIdCell`](super::RequestIdCell),
/// an empty [`FailureReport`](super::FailureReport) and an empty [`RequestSpanCell`], and runs `next` inside
/// `tower_http::catch_panic::CatchPanic`, whose responder holds a clone of each. The body of the response has no text of
/// the panic, unless `ServerConfig::expose_error_details` is on. The log has it, in the span of the request.
pub async fn catch_panic(State(state): State<LayerState>, mut request: Request, next: Next) -> Response {
    state.probe.record(Step::PanicShield);

    let id = RequestIdCell::default();
    let report = FailureReport::default();
    let span = RequestSpanCell::default();
    let extensions = request.extensions_mut();
    extensions.insert(id.clone());
    extensions.insert(report.clone());
    extensions.insert(span.clone());

    // ~keep The policy of the route is not selected yet. This setting is the same for every route.
    let expose_details = state.policies.default_policy().expose_error_details;
    let responder = PanicResponder {
        id,
        report,
        span,
        expose_details,
    };
    match CatchPanic::custom(next, responder).oneshot(request).await {
        Ok(response) => response.map(Body::new),
        Err(never) => match never {},
    }
}

/// Makes the response for a panic of the steps behind [`catch_panic`].
///
/// It is a type because the compiler cannot prove that a future is `Send` while it holds a closure for the `dyn Any`.
#[derive(Clone)]
struct PanicResponder {
    id: RequestIdCell,
    report: FailureReport,
    span: RequestSpanCell,
    expose_details: bool,
}

impl ResponseForPanic for PanicResponder {
    type ResponseBody = Body;

    fn response_for_panic(&mut self, payload: Box<dyn Any + Send + 'static>) -> Response {
        let error = Error::from_panic(payload.as_ref());
        // ~keep Step 2 is gone, so its span is not the current one and nothing has recorded the response.
        let Some(span) = self.span.0.get() else {
            error.log_failure();
            return panic_response(error, Some(&self.id), Some(&self.report), self.expose_details);
        };
        span.span().in_scope(|| error.log_failure());
        let response = panic_response(error, Some(&self.id), Some(&self.report), self.expose_details);
        span.finish(&response);
        response
    }
}

/// Answer a panic of `steps` like [`catch_panic`], inside step 7, so that the `on_error` hooks receive it.
///
/// `extensions` are those of the request, with the cells of step 1. Step 7 adds the text of the panic, if the client may
/// have it.
pub(super) async fn catch_panic_for_hooks(
    extensions: &Extensions,
    steps: impl Future<Output = Response> + Send,
) -> Response {
    match AssertUnwindSafe(steps).catch_unwind().await {
        Ok(response) => response,
        Err(payload) => {
            let error = Error::from_panic(payload.as_ref());
            error.log_failure();
            panic_response(error, extensions.get(), extensions.get(), false)
        }
    }
}

/// The problem of a panic. The step that returns it can be outside step 2, so the request ID is added here. When request
/// IDs are off, only the header has the ID of the failure.
fn panic_response(
    error: Error,
    id: Option<&RequestIdCell>,
    report: Option<&FailureReport>,
    expose_details: bool,
) -> Response {
    let id = id.and_then(|cell| cell.0.get());
    let mut problem = error.to_client_problem(expose_details);
    if let Some(id) = id {
        problem = problem.with_request_id(id);
    }
    let mut response = crate::response::into_axum(Error::from(problem).to_response());
    if let Some(id) = id.or_else(|| report.and_then(FailureReport::id)) {
        set_request_id(&mut response, id);
    }
    response.extensions_mut().insert(FailureInfo(Arc::new(error)));
    response
}

/// Run a part of a stream connection, which outlives the request and so is not covered by [`catch_panic`].
///
/// A panic is logged and gives `None`; the caller then ends its connection.
#[cfg_attr(alef, alef(skip))]
pub async fn shield_task<T: Send>(task: impl Future<Output = T> + Send) -> Option<T> {
    match AssertUnwindSafe(task).catch_unwind().await {
        Ok(output) => Some(output),
        Err(payload) => {
            Error::from_panic(payload.as_ref()).log_failure();
            None
        }
    }
}

#[cfg(test)]
pub(super) mod test_support {
    use super::*;
    use crate::server::client_address::TrustedProxies;
    use crate::server::layers::StepProbe;
    use crate::server::policy::{PolicyResolver, PolicyTable, RoutePolicy};
    use crate::server::route_table::{RouteFamily, RouteTable};
    use crate::service::AppResources;
    use crate::{BackgroundTaskConfig, Route, ServerConfig};
    use std::sync::Mutex;

    /// The policy that `route` has on a server with `config`.
    pub(in crate::server::layers) fn policy(config: &ServerConfig, route: &Route) -> Arc<RoutePolicy> {
        PolicyResolver::new(config)
            .expect("valid server settings")
            .resolve(RouteFamily::User, &route.path, route)
            .expect("valid route settings")
    }

    /// A state that gives every request the policy of `route`, and the steps that it records.
    pub(in crate::server::layers) fn state(
        config: &ServerConfig,
        route: &Route,
    ) -> (LayerState, Arc<Mutex<Vec<Step>>>) {
        let background = BackgroundTaskConfig {
            enabled: false,
            ..BackgroundTaskConfig::default()
        };
        let steps = Arc::new(Mutex::new(Vec::new()));
        let state = LayerState {
            policies: Arc::new(PolicyTable::new(&RouteTable::default(), policy(config, route))),
            trusted_proxies: Arc::new(TrustedProxies::from_config("trusted_proxies", &[]).expect("no proxies")),
            resources: Arc::new(AppResources::start(&background).expect("nothing to start")),
            telemetry: Arc::default(),
            probe: StepProbe::new(Arc::clone(&steps)),
        };
        (state, steps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::layers::request_id;
    use crate::{RequestIdConfig, Route, ServerConfig};
    use axum::Router;
    use axum::http::header::CONTENT_TYPE;
    use axum::http::{Request as HttpRequest, StatusCode};
    use axum::middleware::from_fn_with_state;
    use axum::routing::get;
    use serde_json::{Value, json};
    use std::sync::Mutex;

    const MARKER: &str = "secret panic text";

    async fn panicking() -> StatusCode {
        panic!("{MARKER}")
    }

    fn router(request_id: bool) -> (Router, Arc<Mutex<Vec<Step>>>) {
        let route = Route {
            request_id: Some(RequestIdConfig { enabled: request_id }),
            ..Route::default()
        };
        let (state, steps) = test_support::state(&ServerConfig::default(), &route);
        let router = Router::new()
            .route("/panic", get(panicking))
            .route("/ok", get(|| async { "ok" }))
            .layer(from_fn_with_state(state.clone(), request_id::identify))
            .layer(from_fn_with_state(state, catch_panic));
        (router, steps)
    }

    async fn send(router: &Router, path: &str) -> Response {
        let request = HttpRequest::get(path)
            .header("x-request-id", "req-1")
            .body(Body::empty())
            .expect("request");
        router.clone().oneshot(request).await.expect("response")
    }

    #[tokio::test]
    async fn a_panic_is_a_500_problem_with_the_request_id_and_without_the_text() {
        let (router, steps) = router(true);

        let response = send(&router, "/panic").await;

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            response.headers()[CONTENT_TYPE],
            "application/problem+json; charset=utf-8"
        );
        assert_eq!(response.headers()["x-request-id"], "req-1");
        let failure = response.extensions().get::<FailureInfo>().expect("the failure is kept");
        assert!(matches!(&*failure.0, Error::Panic { message } if message == MARKER));
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(
            serde_json::from_slice::<Value>(&body).expect("a JSON body"),
            json!({
                "type": "https://goldziher.github.io/spikard/errors/internal-server-error",
                "title": "Internal Server Error",
                "status": 500,
                "detail": "The server failed to process the request",
                "code": "internal_server_error",
                "request_id": "req-1"
            })
        );
        assert_eq!(*steps.lock().expect("steps"), [Step::PanicShield, Step::RequestId]);

        assert_eq!(send(&router, "/ok").await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn a_panic_on_a_route_without_request_ids_has_a_new_id_in_the_header_only() {
        let (router, _) = router(false);

        let response = send(&router, "/panic").await;

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let id = response.headers()["x-request-id"].to_str().expect("ASCII");
        assert!(uuid::Uuid::parse_str(id).is_ok(), "{id}");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let problem: Value = serde_json::from_slice(&body).expect("a JSON body");
        assert_eq!(problem.get("request_id"), None);
    }

    #[tokio::test]
    async fn a_shielded_task_gives_its_output_or_none() {
        assert_eq!(shield_task(async { 7 }).await, Some(7));
        assert_eq!(shield_task::<()>(async { panic!("{MARKER}") }).await, None);
    }
}
