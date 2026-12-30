//! Steps 1 to 9 of the request pipeline (ADR 0028).
//!
//! `stack.rs` applies each layer once, for every route. The table below is the contract between the steps: what
//! a step finds in the extensions of the request, and who puts it there.
//!
//! | Extension | Set by | Read by |
//! | --- | --- | --- |
//! | [`SelectedPolicy`] | [`select_policy`] | every step, through [`LayerState::policy_of`] |
//! | [`ClientAddress`] | [`select_policy`] | step 6, and [`admit`](super::pipeline::admit) for a JSON-RPC call |
//! | [`CarrierToken`](rate_limit::CarrierToken) | step 6, on the JSON-RPC endpoint | [`admit`](super::pipeline::admit) |
//! | `BackgroundHandle` | [`select_policy`] | handlers |
//! | [`WriteLimit`](super::idle::WriteLimit) | the server, for each HTTP/1 connection or HTTP/2 request | step 4 sets the limit of the route |
//! | [`ServerDrain`](super::shutdown::ServerDrain) | the server | WebSocket and SSE connections |
//! | [`ServingState`](super::shutdown::ServingState) | the server | the readiness endpoint |
//! | [`RequestIdCell`] | step 1, empty | step 2 fills it, so that the problem of a panic can carry the ID |
//! | [`FailureReport`] | step 1, empty | step 2 fills it when request IDs are off, so that a failure still has an ID |
//! | `RequestSpanCell` | step 1, empty | step 2 fills and removes it, so that a panic is logged in the span of the request |
//! | `TraceContext` | step 2 | step 7, for `RequestData::trace_context` |
//! | `Arc<HttpMetrics>` | step 2 | the steps and streams that count something of their own |
//! | `RequestData` without a body | step 7, after the `on_request` hooks | step 8 adds the claims, step 10 takes it |
//! | `Claims` | step 8 | services that read the axum request themselves |
//!
//! On the response, an [`Error`](crate::Error) that a step answers with leaves
//! [`FailureInfo`](crate::error::FailureInfo) behind. Step 7 is the boundary that runs the `on_error` hooks for it.
//! [`ResponseHooksRan`](on_response::ResponseHooksRan) tells step 7 that step 13 ran the `on_response` hooks.
//!
//! A layer that finds no policy uses the default one, which requires the credentials of the server.

pub(crate) mod auth;
pub(crate) mod body_limit;
pub(crate) mod compression;
pub(crate) mod cors;
pub(crate) mod hooks;
pub(crate) mod on_response;
pub(crate) mod rate_limit;
pub(crate) mod request_id;
pub(crate) mod shield;
pub(crate) mod timeout;

use super::client_address::TrustedProxies;
use super::policy::{PolicyTable, RoutePolicy};
use crate::service::AppResources;
use crate::telemetry::Telemetry;
use axum::extract::{MatchedPath, Request, State};
use axum::http::Extensions;
use axum::middleware::Next;
use axum::response::Response;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// A step of the request pipeline, in the order of ADR 0028.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(alef, alef(skip))]
pub enum Step {
    PanicShield,
    RequestId,
    Cors,
    Timeout,
    BodyLimit,
    RateLimit,
    OnRequest,
    Authentication,
    Compression,
    BodyRead,
    Validation,
    Handler,
    ResponseValidation,
}

/// Records the steps that a request enters. Off unless a test turns it on.
#[derive(Debug, Clone, Default)]
pub(crate) struct StepProbe(Option<Arc<Mutex<Vec<Step>>>>);

impl StepProbe {
    pub(crate) const fn new(steps: Arc<Mutex<Vec<Step>>>) -> Self {
        Self(Some(steps))
    }

    /// Every step calls this first, whether or not the route uses the step.
    pub(crate) fn record(&self, step: Step) {
        if let Some(steps) = &self.0 {
            steps.lock().unwrap_or_else(PoisonError::into_inner).push(step);
        }
    }
}

/// What the layers share. It keeps the resources of the application alive as long as the router.
#[derive(Clone)]
pub(crate) struct LayerState {
    pub(crate) policies: Arc<PolicyTable>,
    pub(crate) trusted_proxies: Arc<TrustedProxies>,
    pub(crate) resources: Arc<AppResources>,
    pub(crate) telemetry: Arc<Telemetry>,
    pub(crate) probe: StepProbe,
}

impl LayerState {
    /// The policy of a request, or the default policy when [`select_policy`] did not run.
    pub(crate) fn policy_of(&self, extensions: &Extensions) -> Arc<RoutePolicy> {
        let selected = extensions.get::<SelectedPolicy>().map(|SelectedPolicy(policy)| policy);
        Arc::clone(selected.unwrap_or_else(|| self.policies.default_policy()))
    }
}

/// The policy of the matched route.
#[derive(Clone)]
pub(crate) struct SelectedPolicy(pub(crate) Arc<RoutePolicy>);

/// The address of the client, behind the trusted proxies. `None` when the connection has no peer address.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClientAddress(pub(crate) Option<IpAddr>);

/// The place where step 2 leaves the request ID for step 1.
#[derive(Debug, Clone, Default)]
pub(crate) struct RequestIdCell(pub(crate) Arc<OnceLock<Arc<str>>>);

/// The ID that joins a failure of the server to its log entries when request IDs are off.
///
/// The span of the request always has it. The client receives it only with a failure.
#[derive(Debug, Clone, Default)]
pub(crate) struct FailureReport {
    id: Arc<OnceLock<Arc<str>>>,
    failed: Arc<AtomicBool>,
}

impl FailureReport {
    /// Set the ID. The first one stays.
    fn assign(&self, id: Arc<str>) {
        self.id.get_or_init(|| id);
    }

    fn id(&self) -> Option<&Arc<str>> {
        self.id.get()
    }

    /// Note a failure that the status and the extensions of the response do not show, such as that of a JSON-RPC call.
    pub(crate) fn mark_failed(&self) {
        self.failed.store(true, Ordering::Relaxed);
    }

    fn is_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

/// Put the policy, the client address and the background handle in the extensions of the request.
///
/// It runs between steps 1 and 2. It is not a step of its own, because it cannot refuse a request.
pub(crate) async fn select_policy(State(state): State<LayerState>, mut request: Request, next: Next) -> Response {
    let matched_path = request.extensions().get::<MatchedPath>().map(MatchedPath::as_str);
    let policy = Arc::clone(
        state
            .policies
            .for_request(matched_path, request.method(), request.headers()),
    );
    let address = state
        .trusted_proxies
        .client_address(request.headers(), request.extensions());

    let extensions = request.extensions_mut();
    extensions.insert(SelectedPolicy(policy));
    extensions.insert(ClientAddress(address));
    if let Some(handle) = state.resources.background_handle() {
        extensions.insert(handle);
    }
    next.run(request).await
}
