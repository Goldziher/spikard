//! Step 6: the rate limit.

use super::{ClientAddress, LayerState, Step};
use crate::error::Error;
use crate::rate_limiter::RateLimiter;
use crate::server::policy::RoutePolicy;
use crate::server::route_table::RouteFamily;
use crate::telemetry::metrics::HttpMetrics;
use axum::extract::{Request, State};
use axum::http::Extensions;
use axum::middleware::Next;
use axum::response::Response;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The token that a request for the JSON-RPC endpoint took. The first call behind the same limiter uses it.
#[derive(Clone)]
pub(crate) struct CarrierToken {
    limiter: Arc<RateLimiter>,
    is_used: Arc<AtomicBool>,
}

impl CarrierToken {
    fn new(limiter: &Arc<RateLimiter>) -> Self {
        Self {
            limiter: Arc::clone(limiter),
            is_used: Arc::default(),
        }
    }

    /// Use the token for a call behind `limiter`. False when it is of another limiter or used already.
    fn take(&self, limiter: &Arc<RateLimiter>) -> bool {
        Arc::ptr_eq(&self.limiter, limiter) && !self.is_used.swap(true, Ordering::Relaxed)
    }
}

/// Answer 429 when [`check`] refuses the request.
///
/// Records [`Step::RateLimit`]. A request without a [`ClientAddress`] shares one bucket with all others like it.
pub(crate) async fn enforce(State(state): State<LayerState>, mut request: Request, next: Next) -> Response {
    state.probe.record(Step::RateLimit);
    let address = request
        .extensions()
        .get::<ClientAddress>()
        .copied()
        .unwrap_or(ClientAddress(None));
    let policy = state.policy_of(request.extensions());
    if let Err(error) = check(&policy, address) {
        HttpMetrics::rate_limited(request.extensions());
        return error.into_axum();
    }
    if policy.family == RouteFamily::JsonRpc
        && let Some(limiter) = &policy.rate_limit
    {
        request.extensions_mut().insert(CarrierToken::new(limiter));
    }
    next.run(request).await
}

/// Take a token of `policy.rate_limit` for the address. A policy without a limiter accepts every request.
///
/// # Errors
///
/// Returns [`Error::RateLimited`].
fn check(policy: &RoutePolicy, address: ClientAddress) -> Result<(), Error> {
    let Some(limiter) = &policy.rate_limit else {
        return Ok(());
    };
    limiter
        .check(address.0)
        .map_err(|retry_after| Error::RateLimited { retry_after })
}

/// Take a token for a JSON-RPC call. `extensions` are those of the request that carried it.
///
/// The request took a token in step 6 already. It counts for the first call that has the same limiter, so that a
/// single call costs one token and a batch one for each item.
///
/// # Errors
///
/// Returns [`Error::RateLimited`].
pub(crate) fn check_call(policy: &RoutePolicy, extensions: &Extensions) -> Result<(), Error> {
    let is_paid = policy
        .rate_limit
        .as_ref()
        .zip(extensions.get::<CarrierToken>())
        .is_some_and(|(limiter, token)| token.take(limiter));
    if is_paid {
        return Ok(());
    }
    let address = extensions.get::<ClientAddress>().copied();
    check(policy, address.unwrap_or(ClientAddress(None))).inspect_err(|_| HttpMetrics::rate_limited(extensions))
}

#[cfg(test)]
mod tests {
    use super::super::timeout::test_support::{problem, record_steps, selected, state_of};
    use super::*;
    use crate::{RateLimitConfig, ServerConfig};
    use axum::Router;
    use axum::http::StatusCode;
    use axum::http::header::RETRY_AFTER;
    use axum::middleware::from_fn_with_state;
    use axum::routing::any;
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::Duration;
    use tower::ServiceExt;

    fn limit(rate_limit: Option<RateLimitConfig>) -> ServerConfig {
        ServerConfig {
            rate_limit,
            ..ServerConfig::default()
        }
    }

    async fn send(state: &LayerState, request: Request) -> Response {
        let router = Router::new().route("/", any(|| async { StatusCode::OK }));
        Router::layer(router, from_fn_with_state(state.clone(), enforce))
            .oneshot(request)
            .await
            .expect("the router is infallible")
    }

    fn from_client(host: u8) -> Request {
        let mut request = Request::default();
        let address = IpAddr::from(Ipv4Addr::new(192, 0, 2, host));
        request.extensions_mut().insert(ClientAddress(Some(address)));
        request
    }

    #[tokio::test(start_paused = true)]
    async fn one_request_over_the_limit_gets_a_429_until_a_token_is_back() {
        let state = state_of(&limit(Some(RateLimitConfig::per_period(3, Duration::from_secs(30)))));
        for _ in 0..3 {
            assert_eq!(send(&state, from_client(1)).await.status(), StatusCode::OK);
        }

        let refused = send(&state, from_client(1)).await;
        assert_eq!(refused.headers()[RETRY_AFTER], "10");
        let (status, code, detail) = problem(refused).await;
        assert_eq!(status, 429);
        assert_eq!(code, "rate_limited");
        assert_eq!(detail, "Too many requests; try again later");

        tokio::time::advance(Duration::from_secs(10)).await;
        assert_eq!(send(&state, from_client(1)).await.status(), StatusCode::OK);
    }

    #[tokio::test(start_paused = true)]
    async fn the_client_address_of_the_request_is_the_key() {
        let state = state_of(&limit(Some(RateLimitConfig::per_second(1))));

        assert_eq!(send(&state, from_client(1)).await.status(), StatusCode::OK);
        assert_eq!(send(&state, from_client(2)).await.status(), StatusCode::OK);
        assert_eq!(
            send(&state, from_client(1)).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test(start_paused = true)]
    async fn requests_without_an_address_are_limited_together() {
        let state = state_of(&limit(Some(RateLimitConfig::per_second(1))));
        let mut unknown = Request::default();
        unknown.extensions_mut().insert(ClientAddress(None));

        assert_eq!(send(&state, unknown).await.status(), StatusCode::OK);
        assert_eq!(
            send(&state, Request::default()).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_limiter_of_the_route_takes_no_token_from_the_one_of_the_server() {
        let state = state_of(&limit(Some(RateLimitConfig::per_second(1))));
        let route = selected(&limit(Some(RateLimitConfig::per_second(2))));
        let to_route = || {
            let mut request = from_client(1);
            request.extensions_mut().insert(route.clone());
            request
        };

        for expected in [StatusCode::OK, StatusCode::OK, StatusCode::TOO_MANY_REQUESTS] {
            assert_eq!(send(&state, to_route()).await.status(), expected);
        }
        assert_eq!(send(&state, from_client(1)).await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn a_request_without_a_limiter_enters_the_step_too() {
        let mut state = state_of(&limit(None));
        let steps = record_steps(&mut state);

        assert_eq!(send(&state, from_client(1)).await.status(), StatusCode::OK);

        assert_eq!(*steps.lock().expect("no test panicked"), [Step::RateLimit]);
    }
}
