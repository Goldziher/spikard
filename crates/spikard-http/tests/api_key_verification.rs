//! API keys: where the server reads them, what a rejected request gets, and what a trace shows.
//!
//! Every test sends requests through the router that the server uses.

mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, Response, StatusCode};
use common::test_builders::load_fixture;
use http_body_util::BodyExt;
use serde_json::Value;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, CONTENT_TYPE_PROBLEM_JSON, Handler, HandlerResult, HttpResponse, Method, RequestData, Route,
    ServerConfig,
};
use std::convert::Infallible;
use std::fmt::{Debug, Write};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use tower::{ServiceBuilder, ServiceExt, service_fn};
use tower_http::trace::{DefaultMakeSpan, TraceLayer};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id};
use tracing::{Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

const KEY: &str = "sk_live_marker_7f3a";
const PATH: &str = "/protected";

/// Where the API key requirement is configured.
#[derive(Clone, Copy, Debug)]
enum Scope {
    Server,
    Route,
}

const SCOPES: [Scope; 2] = [Scope::Server, Scope::Route];

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("reached")) })
    }
}

fn server_config(api_key: ApiKeyConfig) -> ServerConfig {
    ServerConfig {
        api_key_auth: Some(api_key),
        ..ServerConfig::default()
    }
}

fn protected_route(api_key: Option<ApiKeyConfig>) -> Route {
    Route {
        method: Method::Get,
        path: PATH.to_string(),
        handler_name: "protected".to_string(),
        api_key_auth: api_key,
        ..Route::default()
    }
}

fn try_router(
    scope: Scope,
    keys: &[&str],
    header_name: &str,
    query_parameter: Option<&str>,
    handler: Arc<dyn Handler>,
) -> Result<Router, spikard_http::BuildError> {
    let api_key = ApiKeyConfig {
        header_name: Some(header_name.to_string()),
        query_parameter: query_parameter.map(str::to_string),
        ..ApiKeyConfig::from_keys(keys.iter().copied())
    };
    let (route, config) = match scope {
        Scope::Server => (protected_route(None), server_config(api_key)),
        Scope::Route => (protected_route(Some(api_key)), ServerConfig::default()),
    };
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new())
}

fn router(scope: Scope, query_parameter: Option<&str>) -> Router {
    try_router(
        scope,
        &["another-key", KEY],
        "X-API-Key",
        query_parameter,
        Arc::new(OkHandler),
    )
    .expect("router")
}

async fn send(router: Router, uri: &str, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = common::problems::checked(router)
        .oneshot(request.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let (parts, body) = response.into_parts();
    let body = body.collect().await.expect("body").to_bytes();
    (
        parts.status,
        parts.headers,
        String::from_utf8(body.to_vec()).expect("the body is UTF-8"),
    )
}

#[tokio::test]
async fn every_configured_key_is_accepted_from_the_header() {
    for scope in SCOPES {
        for key in ["another-key", KEY] {
            let (status, _, body) = send(router(scope, None), PATH, &[("x-api-key", key)]).await;
            assert_eq!(status, StatusCode::OK, "{scope:?} {key}");
            assert_eq!(body, "reached", "{scope:?} {key}");
        }
    }
}

#[tokio::test]
async fn a_valid_key_in_the_query_is_rejected_by_default() {
    for scope in SCOPES {
        for name in ["api_key", "apiKey", "key"] {
            let uri = format!("{PATH}?{name}={KEY}");
            let (status, _, _) = send(router(scope, None), &uri, &[]).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{scope:?} {name}");
        }
    }
}

#[tokio::test]
async fn a_valid_key_in_the_named_query_parameter_is_accepted() {
    for scope in SCOPES {
        let named = format!("{PATH}?api_key={KEY}");
        let (status, _, body) = send(router(scope, Some("api_key")), &named, &[]).await;
        assert_eq!(status, StatusCode::OK, "{scope:?}");
        assert_eq!(body, "reached", "{scope:?}");

        let other = format!("{PATH}?key={KEY}");
        let (status, _, _) = send(router(scope, Some("api_key")), &other, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{scope:?} other parameter");

        let wrong = format!("{PATH}?api_key=wrong");
        let (status, _, _) = send(router(scope, Some("api_key")), &wrong, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{scope:?} wrong key");
    }
}

#[tokio::test]
async fn a_missing_and_a_wrong_key_get_the_same_problem_document() {
    for scope in SCOPES {
        let (missing_status, missing_headers, missing) = send(router(scope, None), PATH, &[]).await;
        let (wrong_status, _, wrong) = send(router(scope, None), PATH, &[("x-api-key", "wrong")]).await;

        assert_eq!(missing_status, StatusCode::UNAUTHORIZED, "{scope:?}");
        assert_eq!(wrong_status, StatusCode::UNAUTHORIZED, "{scope:?}");
        assert_eq!(missing, wrong, "{scope:?}");
        assert_eq!(missing_headers["content-type"], CONTENT_TYPE_PROBLEM_JSON, "{scope:?}");
        assert_eq!(missing_headers["www-authenticate"], "ApiKey", "{scope:?}");

        let problem: Value = serde_json::from_str(&missing).expect("a JSON body");
        assert_eq!(problem["code"], "unauthorized", "{scope:?}");
        assert!(!missing.contains("query"), "{scope:?}: {missing}");
        assert!(!missing.contains("api_key"), "{scope:?}: {missing}");
    }
}

#[test]
fn a_configuration_that_cannot_work_fails_the_router_build() {
    for scope in SCOPES {
        let build = |keys: &[&str], header_name: &str| try_router(scope, keys, header_name, None, Arc::new(OkHandler));

        assert!(build(&[KEY], "X-API-Key").is_ok(), "{scope:?}");
        assert!(build(&[], "X-API-Key").is_err(), "{scope:?} no key");
        assert!(build(&[""], "X-API-Key").is_err(), "{scope:?} empty key");
        let error = build(&[KEY], "not a header").expect_err("an invalid header name");
        assert!(error.to_string().contains("header_name"), "{scope:?}: {error}");
        assert!(!error.to_string().contains(KEY), "{scope:?}: {error}");
    }
}

/// Send the request of each API key fixture to a router with the middleware of that fixture.
#[tokio::test]
async fn the_server_answers_the_api_key_fixtures() {
    for (id, expected_status) in [
        ("api_key_authentication_valid_key", StatusCode::OK),
        ("api_key_authentication_invalid_key", StatusCode::UNAUTHORIZED),
        ("api_key_authentication_missing_header", StatusCode::UNAUTHORIZED),
        ("api_key_in_query_parameter", StatusCode::UNAUTHORIZED),
        ("api_key_with_custom_header_name", StatusCode::OK),
        ("api_key_rotation_old_key_still_valid", StatusCode::OK),
        ("api_key_in_query_parameter_opt_in", StatusCode::OK),
    ] {
        let fixture = load_fixture(&format!("fixtures/auth.json#{id}")).expect("fixture");
        let api_key: ApiKeyConfig =
            serde_json::from_value(fixture["handler"]["middleware"]["api_key_auth"].clone()).expect("api_key_auth");
        let route = Route {
            path: fixture["handler"]["route"].as_str().expect("route").to_string(),
            ..protected_route(Some(api_key))
        };
        let router = build_router_with_handlers_and_config(
            vec![(route, Arc::new(OkHandler) as Arc<dyn Handler>)],
            ServerConfig::default(),
            Vec::new(),
        )
        .expect("router");
        let headers: Vec<(&str, &str)> = fixture["request"]["headers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.as_str(), value.as_str().expect("header value")))
            .collect();
        let expected = &fixture["expected_response"];

        let (status, _, body) = send(router, fixture["request"]["path"].as_str().expect("path"), &headers).await;

        assert_eq!(status, expected_status, "{id}");
        assert_eq!(expected["status_code"], expected_status.as_u16(), "{id}");
        if expected_status == StatusCode::UNAUTHORIZED {
            let body: Value = serde_json::from_str(&body).expect("a JSON body");
            assert_eq!(body, expected["body"], "{id}");
        }
    }
}

/// Keeps the fields of every span.
#[derive(Clone, Default)]
struct SpanFields(Arc<Mutex<Vec<String>>>);

impl SpanFields {
    fn text(&self) -> String {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).join("\n")
    }
}

impl<S: Subscriber> Layer<S> for SpanFields {
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: Context<'_, S>) {
        let mut line = Line(attributes.metadata().name().to_string());
        attributes.record(&mut line);
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(line.0);
    }
}

struct Line(String);

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        write!(self.0, " {}={value:?}", field.name()).expect("writing to a string cannot fail");
    }
}

/// Passes the headers that the server delivers through a `TraceLayer` that records the headers.
struct TracingHandler;

impl Handler for TracingHandler {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let key_is_sensitive = request_data.headers()["x-custom-key"].is_sensitive();
            let mut request = Request::new(Body::empty());
            *request.headers_mut() = request_data.headers().clone();
            let make_span = DefaultMakeSpan::new().level(Level::INFO).include_headers(true);
            let traced = ServiceBuilder::new()
                .layer(TraceLayer::new_for_http().make_span_with(make_span))
                .service(service_fn(|_request: Request<Body>| async {
                    Ok::<_, Infallible>(Response::new(Body::empty()))
                }));
            traced.oneshot(request).await.expect("the service cannot fail");
            Ok(HttpResponse::text(key_is_sensitive.to_string()))
        })
    }
}

#[tokio::test]
async fn the_api_key_header_is_redacted_in_a_trace() {
    for scope in SCOPES {
        let spans = SpanFields::default();
        let _guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(spans.clone()));
        let router = try_router(scope, &[KEY], "X-Custom-Key", None, Arc::new(TracingHandler)).expect("router");

        let headers = [("x-custom-key", KEY), ("x-visible", "visible-marker")];
        let (status, _, key_is_sensitive) = send(router, PATH, &headers).await;

        assert_eq!(status, StatusCode::OK, "{scope:?}");
        assert_eq!(key_is_sensitive, "true", "{scope:?}");
        let text = spans.text();
        assert!(
            text.contains("visible-marker"),
            "{scope:?}: no header was recorded: {text}"
        );
        assert!(text.contains("\"x-custom-key\": Sensitive"), "{scope:?}: {text}");
        assert!(!text.contains(KEY), "{scope:?}: {text}");
    }
}
