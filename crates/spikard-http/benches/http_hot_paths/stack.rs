//! What Spikard and each of its middlewares add to a request.
//!
//! `stack/axum` is an axum handler with the same reply and nothing around it. `stack/no_middleware` is the
//! smallest Spikard server, and every other benchmark changes one setting of that server. The request and the
//! reply are the same in all of them. `mise run bench:micro` prints what each adds to the first two.
//!
//! `stack/no_middleware` is also the build without hooks: it sets no `lifecycle_hooks`, where
//! `stack/hooks_not_registered` sets an empty set of them. The run says whether the two are within noise.
//!
//! Each `Case` checks that its middleware runs, and that no other one that marks the response does. The rate
//! limiter is checked on a router that differs from the timed one only in its burst.

use crate::support::{KB, RecordingHandler, bench_requests, json_document, runtime, send};
use axum::Router;
use axum::body::Body;
use axum::http::response::Parts;
use axum::http::{HeaderValue, Request, Response, StatusCode, header};
use axum::routing::get;
use bytes::Bytes;
use criterion::{BenchmarkId, Criterion};
use flate2::read::GzDecoder;
use jsonwebtoken::{EncodingKey, Header, encode};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Claims, CompressionConfig, Handler, HandlerResult, HookOutcome, JwtConfig, LifecycleHooks, RateLimitConfig,
    RateLimitKey, RequestData, Route, ServerConfig, request_hook, response_hook,
};
use std::future::{Future, pending};
use std::io::Read;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::runtime::Runtime;

const PATH: &str = "/stack";
/// A route that never answers, so only a timeout ends the request.
const STALLED_PATH: &str = "/stalled";
const REQUEST_ID_HEADER: &str = "x-request-id";
const HOOK_HEADER: &str = "x-bench-hook";
const HOOK_NAME: &str = "bench";
const JWT_SECRET: &str = "the benchmark signs its own tokens with this text";
/// 2100-01-01, so the token never expires.
const TOKEN_EXPIRY: usize = 4_102_444_800;
/// More requests than a run sends.
const UNREACHED_BURST: u32 = 1_000_000_000;

/// The response headers that only a middleware or a hook sets.
const MARKERS: [&str; 3] = [REQUEST_ID_HEADER, "content-encoding", HOOK_HEADER];

struct Case {
    label: &'static str,
    router: fn(reply: &Bytes) -> Router,
    /// The one of `MARKERS` that the response has.
    marker: Option<&'static str>,
    /// Shows that the middleware runs if it adds nothing to a successful response.
    refuses: Option<fn(&Runtime, &Router, reply: &Bytes)>,
}

const CASES: [Case; 9] = [
    Case::new("axum", axum_router),
    Case::new("no_middleware", |reply| server(reply, no_middleware())),
    Case {
        marker: Some(REQUEST_ID_HEADER),
        ..Case::new("request_id", |reply| {
            let config = ServerConfig {
                enable_request_id: true,
                ..no_middleware()
            };
            server(reply, config)
        })
    },
    Case {
        marker: Some("content-encoding"),
        ..Case::new("compression", |reply| {
            let config = ServerConfig {
                compression: Some(CompressionConfig::default()),
                ..no_middleware()
            };
            server(reply, config)
        })
    },
    Case {
        refuses: Some(refuses_a_stalled_handler),
        ..Case::new("timeout", |reply| {
            let config = ServerConfig {
                response_headers_timeout_ms: Some(1_000),
                ..no_middleware()
            };
            server(reply, config)
        })
    },
    Case {
        refuses: Some(refuses_a_missing_token),
        ..Case::new("jwt_auth", |reply| {
            let config = ServerConfig {
                jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET)),
                ..no_middleware()
            };
            server(reply, config)
        })
    },
    Case {
        refuses: Some(refuses_a_burst),
        ..Case::new("rate_limit", |reply| rate_limited(reply, UNREACHED_BURST))
    },
    Case::new("hooks_not_registered", |reply| with_hooks(reply, LifecycleHooks::new())),
    Case {
        marker: Some(HOOK_HEADER),
        ..Case::new("hooks_registered", hooked)
    },
];

impl Case {
    const fn new(label: &'static str, router: fn(&Bytes) -> Router) -> Self {
        Self {
            label,
            router,
            marker: None,
            refuses: None,
        }
    }

    /// Checks the response to an accepted request.
    fn check(&self, parts: &Parts, body: &Bytes, reply: &Bytes) {
        let label = self.label;
        assert_eq!(parts.status, StatusCode::OK, "{label}");
        let found: Vec<&str> = MARKERS
            .into_iter()
            .filter(|marker| parts.headers.contains_key(*marker))
            .collect();
        assert_eq!(found, Vec::from_iter(self.marker), "{label} ran other middleware");

        if self.marker == Some("content-encoding") {
            assert_eq!(parts.headers[header::CONTENT_ENCODING], "gzip");
            let mut text = Vec::new();
            GzDecoder::new(&body[..])
                .read_to_end(&mut text)
                .expect("the body is valid gzip");
            assert_eq!(text, reply[..], "{label}");
        } else {
            assert_eq!(body, reply, "{label}");
        }
    }
}

struct StalledHandler;

impl Handler for StalledHandler {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(pending())
    }
}

fn axum_router(reply: &Bytes) -> Router {
    let reply = reply.clone();
    let handler = move || {
        let reply = reply.clone();
        async move { Response::new(Body::from(reply)) }
    };
    Router::new()
        .route(PATH, get(handler))
        .route(STALLED_PATH, get(pending::<Response<Body>>))
}

/// Every setting is off here, whatever its default is.
/// `Some(0)` turns a limit off; `None` would be its default.
fn no_middleware() -> ServerConfig {
    ServerConfig {
        enable_request_id: false,
        max_body_size: Some(0),
        response_headers_timeout_ms: Some(0),
        stream_idle_timeout_ms: Some(0),
        compression: None,
        rate_limit: None,
        jwt_auth: None,
        api_key_auth: None,
        lifecycle_hooks: None,
        ..ServerConfig::default()
    }
}

fn server(reply: &Bytes, config: ServerConfig) -> Router {
    let route = |path: &str| Route {
        path: path.to_string(),
        handler_name: path.to_string(),
        ..Route::default()
    };
    let routes: Vec<(Route, Arc<dyn Handler>)> = vec![
        (route(PATH), Arc::new(RecordingHandler::new(reply.clone()))),
        (route(STALLED_PATH), Arc::new(StalledHandler)),
    ];
    build_router_with_handlers_and_config(routes, config, Vec::new()).expect("the benchmark server is valid")
}

fn rate_limited(reply: &Bytes, burst: u32) -> Router {
    let config = ServerConfig {
        rate_limit: Some(
            RateLimitConfig::per_second(1)
                .with_burst(burst)
                .with_key(RateLimitKey::Global),
        ),
        ..no_middleware()
    };
    server(reply, config)
}

/// The hooks of the server run on every route.
fn with_hooks(reply: &Bytes, registered: LifecycleHooks) -> Router {
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(registered)),
        ..no_middleware()
    };
    server(reply, config)
}

/// The response hook sets its header only if the request hook ran before it, so the header shows both.
fn hooked(reply: &Bytes) -> Router {
    let request_hook_ran = Arc::new(AtomicBool::new(false));
    let ran = Arc::clone(&request_hook_ran);
    let registered = LifecycleHooks::builder()
        .on_request(request_hook(HOOK_NAME, move |request| {
            ran.store(true, Ordering::Relaxed);
            async move { Ok(HookOutcome::Continue(request)) }
        }))
        .on_response(response_hook(HOOK_NAME, move |mut response| {
            if request_hook_ran.swap(false, Ordering::Relaxed) {
                response
                    .headers_mut()
                    .insert(HOOK_HEADER, HeaderValue::from_static("ran"));
            }
            async move { Ok(response) }
        }))
        .build();
    with_hooks(reply, registered)
}

fn refuses_a_stalled_handler(runtime: &Runtime, router: &Router, _reply: &Bytes) {
    let request = Request::builder()
        .uri(STALLED_PATH)
        .body(Body::empty())
        .expect("the request is valid");
    assert_eq!(send(runtime, router, request).0.status, StatusCode::REQUEST_TIMEOUT);
}

fn refuses_a_missing_token(runtime: &Runtime, router: &Router, _reply: &Bytes) {
    let request = Request::builder()
        .uri(PATH)
        .body(Body::empty())
        .expect("the request is valid");
    assert_eq!(send(runtime, router, request).0.status, StatusCode::UNAUTHORIZED);
}

/// The timed router never refuses a request, so this checks one that differs from it only in the burst.
fn refuses_a_burst(runtime: &Runtime, _router: &Router, reply: &Bytes) {
    let router = rate_limited(reply, 1);
    let request = |sequence| stack_request("", sequence);
    assert_eq!(send(runtime, &router, request(1)).0.status, StatusCode::OK);
    let (parts, _) = send(runtime, &router, request(2));
    assert_eq!(parts.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(parts.headers.contains_key(header::RETRY_AFTER));
}

fn bearer_token() -> String {
    let claims = Claims::new("bench", TOKEN_EXPIRY);
    let key = EncodingKey::from_secret(JWT_SECRET.as_bytes()).expect("the secret is not empty");
    let token = encode(&Header::default(), &claims, &key).expect("the claims can be signed");
    format!("Bearer {token}")
}

fn stack_request(authorization: &str, sequence: usize) -> Request<Body> {
    Request::builder()
        .uri(format!("{PATH}?page={sequence}"))
        .header(header::ACCEPT_ENCODING, "gzip")
        .header(header::AUTHORIZATION, authorization)
        .body(Body::empty())
        .expect("the benchmark request is valid")
}

pub fn benches(criterion: &mut Criterion) {
    let runtime = runtime();
    let reply = Bytes::from(json_document(0, KB).to_string());
    let authorization = bearer_token();
    let make_request = |sequence| stack_request(&authorization, sequence);
    let mut group = criterion.benchmark_group("stack");

    for case in CASES {
        let router = (case.router)(&reply);
        let check = || {
            let (parts, body) = send(&runtime, &router, make_request(0));
            case.check(&parts, &body, &reply);
        };

        check();
        if let Some(refuses) = case.refuses {
            refuses(&runtime, &router, &reply);
        }
        bench_requests(
            &mut group,
            &runtime,
            BenchmarkId::from_parameter(case.label),
            &router,
            make_request,
        );
        // A rate limiter that ran dry while the clock ran would have measured refusals.
        check();
    }

    group.finish();
}
