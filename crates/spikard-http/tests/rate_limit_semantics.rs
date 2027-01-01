//! What a rate limit means to a client: units, refill, client identity, and rejected configurations.
//!
//! Time is paused, so a test controls the refill exactly. The number of tracked addresses is not
//! visible from outside; the unit tests in `src/rate_limiter.rs` cover it.
#![allow(clippy::pedantic, clippy::nursery)]

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, Response, StatusCode, header};
use http_body_util::BodyExt;
use spikard_http::server::build_router_with_handlers_and_config;
use spikard_http::{
    CONTENT_TYPE_PROBLEM_JSON, Handler, HandlerResult, HttpResponse, RateLimitConfig, RateLimitKey, RequestData, Route,
    ServerConfig,
};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;

const CLIENT: &str = "192.0.2.1:4000";
const PROXY: &str = "10.0.0.1:4000";

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ok")) })
    }
}

fn build(route_limit: Option<RateLimitConfig>, config: ServerConfig) -> Result<Router, spikard_http::BuildError> {
    let route = Route {
        method: "GET".parse().expect("method"),
        path: "/limited".to_string(),
        handler_name: "ok".to_string(),
        rate_limit: route_limit,
        ..Default::default()
    };
    build_router_with_handlers_and_config(
        vec![(route, Arc::new(OkHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    )
}

fn server(rate_limit: RateLimitConfig, trusted_proxies: &[&str]) -> Router {
    let config = ServerConfig::builder()
        .rate_limit(Some(rate_limit))
        .trusted_proxies(trusted_proxies.iter().copied())
        .build()
        .expect("config");
    build(None, config).expect("router")
}

async fn send(router: &Router, peer: &str, forwarded_for: Option<&str>) -> Response<Body> {
    let mut request = Request::builder().uri("/limited");
    if let Some(value) = forwarded_for {
        request = request.header("x-forwarded-for", value);
    }
    let mut request = request.body(Body::empty()).expect("request");
    let peer: SocketAddr = peer.parse().expect("socket address");
    request.extensions_mut().insert(ConnectInfo(peer));
    router.clone().oneshot(request).await.expect("infallible")
}

async fn status(router: &Router, peer: &str, forwarded_for: Option<&str>) -> StatusCode {
    send(router, peer, forwarded_for).await.status()
}

async fn statuses(router: &Router, count: usize) -> Vec<StatusCode> {
    let mut statuses = Vec::with_capacity(count);
    for _ in 0..count {
        statuses.push(status(router, CLIENT, None).await);
    }
    statuses
}

#[tokio::test(start_paused = true)]
async fn n_plus_one_requests_in_a_second_give_exactly_one_429() {
    const LIMIT: usize = 5;
    let router = server(RateLimitConfig::per_second(LIMIT as u32), &[]);

    let mut expected = vec![StatusCode::OK; LIMIT];
    expected.push(StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(statuses(&router, LIMIT + 1).await, expected);

    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(
        statuses(&router, LIMIT + 1).await,
        expected,
        "one period later the bucket is full again"
    );
}

#[tokio::test(start_paused = true)]
async fn the_limit_applies_to_the_configured_period() {
    let router = server(RateLimitConfig::per_period(2, Duration::from_secs(60)), &[]);
    assert_eq!(statuses(&router, 2).await, [StatusCode::OK; 2]);

    let refused = send(&router, CLIENT, None).await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.headers()[header::RETRY_AFTER], "30");

    tokio::time::advance(Duration::from_secs(29)).await;
    assert_eq!(status(&router, CLIENT, None).await, StatusCode::TOO_MANY_REQUESTS);
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(status(&router, CLIENT, None).await, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_is_a_problem_document() {
    let router = server(RateLimitConfig::per_second(1), &[]);
    assert_eq!(status(&router, CLIENT, None).await, StatusCode::OK);

    let refused = send(&router, CLIENT, None).await;
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.headers()[header::RETRY_AFTER], "1");
    assert_eq!(refused.headers()[header::CONTENT_TYPE], CONTENT_TYPE_PROBLEM_JSON);
    let body = refused.into_body().collect().await.expect("body").to_bytes();
    let problem: serde_json::Value = serde_json::from_slice(&body).expect("JSON");
    assert_eq!(problem["code"], "rate_limited");
    assert_eq!(problem["status"], 429);
}

#[tokio::test(start_paused = true)]
async fn each_peer_address_has_its_own_bucket() {
    let router = server(RateLimitConfig::per_second(1), &[]);
    assert_eq!(status(&router, "192.0.2.1:4000", None).await, StatusCode::OK);
    assert_eq!(status(&router, "192.0.2.2:4000", None).await, StatusCode::OK);
    assert_eq!(
        status(&router, "192.0.2.1:4001", None).await,
        StatusCode::TOO_MANY_REQUESTS,
        "a new connection from the same address is the same client"
    );
}

#[tokio::test(start_paused = true)]
async fn the_addresses_of_one_ipv6_network_are_one_client() {
    let router = server(RateLimitConfig::per_second(1), &[]);
    assert_eq!(status(&router, "[2001:db8:0:1::1]:4000", None).await, StatusCode::OK);
    assert_eq!(
        status(&router, "[2001:db8:0:1:ffff::2]:4000", None).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(status(&router, "[2001:db8:0:2::1]:4000", None).await, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn the_ipv6_prefix_length_is_a_setting() {
    let router = server(RateLimitConfig::per_second(1).with_ipv6_prefix_length(128), &[]);
    assert_eq!(status(&router, "[2001:db8::1]:4000", None).await, StatusCode::OK);
    assert_eq!(status(&router, "[2001:db8::2]:4000", None).await, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn an_ipv4_mapped_peer_is_its_ipv4_client() {
    let router = server(RateLimitConfig::per_second(1), &[]);
    assert_eq!(status(&router, "[::ffff:192.0.2.1]:4000", None).await, StatusCode::OK);
    assert_eq!(
        status(&router, "192.0.2.1:4000", None).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test(start_paused = true)]
async fn the_address_that_a_trusted_proxy_names_is_grouped() {
    let router = server(RateLimitConfig::per_second(1), &["10.0.0.0/8"]);
    assert_eq!(status(&router, PROXY, Some("2001:db8:0:1::1")).await, StatusCode::OK);
    assert_eq!(
        status(&router, PROXY, Some("2001:db8:0:1::2")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(status(&router, PROXY, Some("2001:db8:0:2::1")).await, StatusCode::OK);
}

#[test]
fn an_ipv6_prefix_length_out_of_range_does_not_build() {
    for length in [0, 129] {
        let config = ServerConfig {
            rate_limit: Some(RateLimitConfig::per_second(1).with_ipv6_prefix_length(length)),
            ..Default::default()
        };
        let error = build(None, config).expect_err("an unusable prefix length");
        assert!(
            error.to_string().starts_with("rate_limit.ipv6_prefix_length: "),
            "{error}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_global_key_counts_every_client_together() {
    let router = server(RateLimitConfig::per_second(1).with_key(RateLimitKey::Global), &[]);
    assert_eq!(status(&router, "192.0.2.1:4000", None).await, StatusCode::OK);
    assert_eq!(
        status(&router, "192.0.2.2:4000", None).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test(start_paused = true)]
async fn addresses_beyond_the_cap_share_one_bucket() {
    let router = server(RateLimitConfig::per_second(1).with_max_keys(8), &[]);
    let mut admitted = 0;
    for host in 1..=20 {
        if status(&router, &format!("192.0.2.{host}:4000"), None).await == StatusCode::OK {
            admitted += 1;
        }
    }
    assert_eq!(admitted, 8 + 1, "8 addresses with a bucket each, 12 that share one");
}

#[tokio::test(start_paused = true)]
async fn the_forwarding_header_is_ignored_without_trusted_proxies() {
    let router = server(RateLimitConfig::per_second(1), &[]);
    assert_eq!(status(&router, PROXY, Some("203.0.113.1")).await, StatusCode::OK);
    assert_eq!(
        status(&router, PROXY, Some("203.0.113.2")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test(start_paused = true)]
async fn a_trusted_proxy_names_the_client() {
    let router = server(RateLimitConfig::per_second(1), &["10.0.0.0/8"]);
    assert_eq!(status(&router, PROXY, Some("203.0.113.1")).await, StatusCode::OK);
    assert_eq!(status(&router, PROXY, Some("203.0.113.2")).await, StatusCode::OK);
    assert_eq!(
        status(&router, PROXY, Some("203.0.113.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test(start_paused = true)]
async fn an_untrusted_peer_cannot_name_the_client() {
    let router = server(RateLimitConfig::per_second(1), &["10.0.0.0/8"]);
    assert_eq!(status(&router, CLIENT, Some("203.0.113.1")).await, StatusCode::OK);
    assert_eq!(
        status(&router, CLIENT, Some("203.0.113.2")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test(start_paused = true)]
async fn an_address_the_client_put_in_front_is_ignored() {
    let router = server(RateLimitConfig::per_second(1), &["10.0.0.0/8"]);
    assert_eq!(
        status(&router, PROXY, Some("198.51.100.1, 203.0.113.1")).await,
        StatusCode::OK
    );
    assert_eq!(
        status(&router, PROXY, Some("198.51.100.2, 203.0.113.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test(start_paused = true)]
async fn a_route_limit_uses_the_trusted_proxies() {
    let config = ServerConfig::builder()
        .trusted_proxies(["10.0.0.1"])
        .build()
        .expect("config");
    let router = build(Some(RateLimitConfig::per_second(1)), config).expect("router");
    assert_eq!(status(&router, PROXY, Some("203.0.113.1")).await, StatusCode::OK);
    assert_eq!(status(&router, PROXY, Some("203.0.113.2")).await, StatusCode::OK);
    assert_eq!(
        status(&router, PROXY, Some("203.0.113.2")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn the_limiter_is_off_by_default() {
    let config = ServerConfig::default();
    assert!(config.rate_limit.is_none());
    assert!(config.trusted_proxies.is_empty());

    let router = build(None, config).expect("router");
    assert_eq!(statuses(&router, 300).await, [StatusCode::OK; 300]);
}

#[test]
fn an_unusable_configuration_does_not_build() {
    let zero = RateLimitConfig::per_second(0);
    let global = ServerConfig {
        rate_limit: Some(zero.clone()),
        ..Default::default()
    };
    let error = build(None, global).expect_err("server-wide limit of zero");
    assert!(error.to_string().starts_with("rate_limit.requests: "), "{error}");

    let error = build(Some(zero), ServerConfig::default()).expect_err("route limit of zero");
    assert!(
        error
            .to_string()
            .starts_with("routes[GET /limited].rate_limit.requests: "),
        "{error}"
    );

    let proxies = ServerConfig {
        trusted_proxies: vec!["proxy.internal".to_string()],
        ..Default::default()
    };
    let error = build(None, proxies).expect_err("a host name is not an address");
    assert!(error.to_string().starts_with("trusted_proxies[0]: "), "{error}");
}
