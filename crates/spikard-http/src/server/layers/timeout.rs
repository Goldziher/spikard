//! Step 4: the time until the response headers.

use super::{LayerState, Step};
use crate::error::Error;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

/// Answer 408 when the later steps do not return the response headers within `policy.timeout`.
///
/// Records [`Step::Timeout`]. The time covers the arrival of the request body, and does not
/// cover the response body, so a stream is not cut off.
pub(crate) async fn enforce(State(state): State<LayerState>, request: Request, next: Next) -> Response {
    state.probe.record(Step::Timeout);
    let Some(after) = state.policy_of(request.extensions()).timeout else {
        return next.run(request).await;
    };
    tokio::time::timeout(after, next.run(request))
        .await
        .unwrap_or_else(|_| Error::Timeout { after }.into_axum())
}

/// What the unit tests of steps 4 to 6 share.
#[cfg(test)]
pub(super) mod test_support {
    use super::super::{LayerState, SelectedPolicy, Step, StepProbe};
    use crate::ServerConfig;
    use crate::server::client_address::TrustedProxies;
    use crate::server::policy::{PolicyResolver, PolicyTable};
    use crate::server::route_table::RouteTable;
    use crate::service::AppResources;
    use axum::body::to_bytes;
    use axum::response::Response;
    use serde_json::Value;
    use std::sync::{Arc, Mutex};

    /// The state for an application without routes: a request has the settings of `config`, unless the test selects
    /// another policy for it.
    pub fn state_of(config: &ServerConfig) -> LayerState {
        let resolver = PolicyResolver::new(config).expect("a valid configuration");
        LayerState {
            policies: Arc::new(PolicyTable::new(&RouteTable::default(), resolver.default_policy())),
            trusted_proxies: Arc::new(TrustedProxies::from_config("trusted_proxies", &[]).expect("an empty list")),
            resources: Arc::new(AppResources::start(&config.background_tasks).expect("no background tasks")),
            probe: StepProbe::default(),
        }
    }

    /// The settings of `config` as the policy of one route.
    pub fn selected(config: &ServerConfig) -> SelectedPolicy {
        SelectedPolicy(
            PolicyResolver::new(config)
                .expect("a valid configuration")
                .default_policy(),
        )
    }

    /// Make `state` record the steps that a request enters.
    pub fn record_steps(state: &mut LayerState) -> Arc<Mutex<Vec<Step>>> {
        let steps = Arc::new(Mutex::new(Vec::new()));
        state.probe = StepProbe::new(Arc::clone(&steps));
        steps
    }

    /// The status, the code and the detail of a problem response.
    pub async fn problem(response: Response) -> (u16, Value, Value) {
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body reads");
        let mut problem: Value = serde_json::from_slice(&body).expect("the body is JSON");
        (status, problem["code"].take(), problem["detail"].take())
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{problem, record_steps, selected, state_of};
    use super::*;
    use crate::ServerConfig;
    use crate::error::FailureInfo;
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::StatusCode;
    use axum::middleware::from_fn_with_state;
    use axum::routing::{MethodRouter, any};
    use bytes::Bytes;
    use futures::StreamExt;
    use std::convert::Infallible;
    use std::time::Duration;
    use tokio::time::{Instant, sleep};
    use tower::ServiceExt;

    /// The server without a time limit for `None`
    fn limit(seconds: Option<u64>) -> ServerConfig {
        ServerConfig {
            response_headers_timeout_ms: Some(seconds.map_or(0, |seconds| seconds * 1_000)),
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

    fn answers_after(seconds: u64) -> MethodRouter {
        any(move || async move { sleep(Duration::from_secs(seconds)).await })
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_endpoint_gets_a_408_when_the_time_is_over() {
        let start = Instant::now();
        let response = send(state_of(&limit(Some(2))), answers_after(3), Request::default()).await;

        assert_eq!(start.elapsed().as_secs(), 2);
        assert!(response.extensions().get::<FailureInfo>().is_some());
        let (status, code, detail) = problem(response).await;
        assert_eq!(status, 408);
        assert_eq!(code, "request_timeout");
        assert_eq!(detail, "The request did not complete within the time limit");

        let response = send(state_of(&limit(Some(2))), answers_after(1), Request::default()).await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test(start_paused = true)]
    async fn the_time_covers_the_arrival_of_the_request_body() {
        let endpoint = || any(|body: Bytes| async move { body });
        let chunks = |pauses: [u64; 2]| {
            Body::from_stream(futures::stream::iter(pauses).then(|seconds| async move {
                sleep(Duration::from_secs(seconds)).await;
                Ok::<_, Infallible>(Bytes::from_static(b"ab"))
            }))
        };

        let slow = send(state_of(&limit(Some(5))), endpoint(), Request::new(chunks([2, 2]))).await;
        assert_eq!(slow.status(), StatusCode::OK);
        let body = to_bytes(slow.into_body(), usize::MAX).await.expect("the body reads");
        assert_eq!(body, "abab");

        let stalled = send(state_of(&limit(Some(5))), endpoint(), Request::new(chunks([2, 3600]))).await;
        assert_eq!(stalled.status(), StatusCode::REQUEST_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_response_stream_may_take_longer_than_the_limit() {
        let endpoint = any(|| async {
            Body::from_stream(futures::stream::iter([b"a", b"b", b"c"]).then(|chunk| async move {
                sleep(Duration::from_secs(60)).await;
                Ok::<_, Infallible>(Bytes::from_static(chunk))
            }))
        });

        let response = send(state_of(&limit(Some(1))), endpoint, Request::default()).await;

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the stream is not cut off");
        assert_eq!(body, "abc");
    }

    #[tokio::test(start_paused = true)]
    async fn the_limit_of_the_route_replaces_the_one_of_the_server() {
        for (server, route, status) in [
            (Some(1), Some(60), StatusCode::OK),
            (Some(60), Some(1), StatusCode::REQUEST_TIMEOUT),
            (None, Some(1), StatusCode::REQUEST_TIMEOUT),
            (Some(1), None, StatusCode::OK),
        ] {
            let mut request = Request::default();
            request.extensions_mut().insert(selected(&limit(route)));

            let response = send(state_of(&limit(server)), answers_after(30), request).await;

            assert_eq!(response.status(), status, "server {server:?}, route {route:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_without_a_limit_enters_the_step_too() {
        let mut state = state_of(&limit(None));
        let steps = record_steps(&mut state);

        let response = send(state, answers_after(3600), Request::default()).await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*steps.lock().expect("no test panicked"), [Step::Timeout]);
    }
}
