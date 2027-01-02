//! `ServerConfig::public_routes` lists the paths that need no credentials of the server.

#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use problems::checked;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    ApiKeyConfig, AppService, BuildError, Handler, HandlerResult, HttpResponse, OpenApiConfig, RequestData, Route,
    RouteMetadata, SchemaRegistry, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

const SERVER_KEY: &str = "server-key";
const ROUTE_KEY: &str = "route-key";

struct Ok200;

impl Handler for Ok200 {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ok")) })
    }
}

fn get_route(path: &str) -> RouteMetadata {
    RouteMetadata {
        path: path.to_string(),
        handler_name: "handler".to_string(),
        ..RouteMetadata::default()
    }
}

/// An application whose server requires an API key everywhere but on `public`.
fn build(public: &[&str], routes: Vec<RouteMetadata>) -> Result<AppService, BuildError> {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys([SERVER_KEY])),
        openapi: Some(OpenApiConfig {
            enabled: true,
            ..OpenApiConfig::default()
        }),
        public_routes: public.iter().copied().map(String::from).collect(),
        ..ServerConfig::default()
    };
    let registry = SchemaRegistry::new();
    let mut builder = RouterBuilder::new(config);
    for metadata in routes {
        let route = Route::from_metadata(metadata.clone(), &registry).expect("route");
        builder.route(route, metadata, Arc::new(Ok200))?;
    }
    builder.build()
}

async fn status_of(router: &axum::Router, path: &str, key: Option<&str>) -> StatusCode {
    let mut request = Request::get(path);
    if let Some(key) = key {
        request = request.header("x-api-key", key);
    }
    let request = request.body(Body::empty()).expect("request");
    router.clone().oneshot(request).await.expect("response").status()
}

#[tokio::test]
async fn a_listed_path_needs_no_credentials_and_the_others_do() {
    let public = ["/docs", "/health", "/orders/{id}", "/files/*"];
    let registered = [
        "/health",
        "/health/details",
        "/orders",
        "/orders/{id}",
        "/files",
        "/files/{name}",
    ];
    let service = build(&public, Vec::from(registered.map(get_route))).expect("router");
    let router = checked(service.into_router());

    for path in ["/docs", "/health", "/orders/7", "/files/a.txt"] {
        assert_eq!(status_of(&router, path, None).await, StatusCode::OK, "{path}");
    }
    // A prefix pattern does not cover the path of the prefix itself, and any other pattern is one path. ~keep
    for path in ["/openapi.json", "/redoc", "/health/details", "/orders", "/files"] {
        assert_eq!(status_of(&router, path, None).await, StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(
            status_of(&router, path, Some(SERVER_KEY)).await,
            StatusCode::OK,
            "{path}"
        );
    }
}

/// A client without credentials cannot tell the paths that exist from those that do not.
#[tokio::test]
async fn an_unknown_path_needs_credentials() {
    let service = build(&["/health"], vec![get_route("/health")]).expect("router");
    let router = checked(service.into_router());

    assert_eq!(status_of(&router, "/nowhere", None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        status_of(&router, "/nowhere", Some(SERVER_KEY)).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_listed_route_still_requires_its_own_credentials() {
    let protected = RouteMetadata {
        api_key_auth: Some(ApiKeyConfig::from_keys([ROUTE_KEY])),
        ..get_route("/reports")
    };
    let service = build(&["/reports"], vec![protected]).expect("router");
    let router = checked(service.into_router());

    for key in [None, Some(SERVER_KEY)] {
        assert_eq!(status_of(&router, "/reports", key).await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(status_of(&router, "/reports", Some(ROUTE_KEY)).await, StatusCode::OK);
}

#[test]
fn a_pattern_that_matches_no_route_does_not_build() {
    for pattern in ["/status", "/health/*", "health", "/heal*"] {
        let error = build(&["/docs", pattern], vec![get_route("/health")])
            .err()
            .expect("the pattern matches no route");

        assert!(
            matches!(&error, BuildError::UnknownPublicRoute { pattern: unknown } if unknown == pattern),
            "{pattern}: {error}"
        );
    }
}

/// The server adds `/orders/` for the route `/orders`, but the attached route is the one that answers there.
#[tokio::test]
async fn an_attached_route_keeps_its_path_and_the_credentials_of_the_server() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys([SERVER_KEY])),
        public_routes: vec!["/orders".to_string()],
        ..ServerConfig::default()
    };
    let metadata = get_route("/orders");
    let route = Route::from_metadata(metadata.clone(), &SchemaRegistry::new()).expect("route");
    let mut builder = RouterBuilder::new(config);
    builder.route(route, metadata, Arc::new(Ok200)).expect("a valid path");
    builder.attach(axum::Router::new().route("/orders/", axum::routing::get(|| async { StatusCode::ACCEPTED })));
    let router = checked(builder.build().expect("no conflict").into_router());

    assert_eq!(status_of(&router, "/orders", None).await, StatusCode::OK);
    assert_eq!(status_of(&router, "/orders/", None).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        status_of(&router, "/orders/", Some(SERVER_KEY)).await,
        StatusCode::ACCEPTED
    );
}

#[test]
fn an_attached_route_that_the_application_has_already_is_an_error() {
    let metadata = get_route("/orders");
    let route = Route::from_metadata(metadata.clone(), &SchemaRegistry::new()).expect("route");
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.route(route, metadata, Arc::new(Ok200)).expect("a valid path");
    builder.attach(axum::Router::new().route("/orders", axum::routing::get(|| async { "attached" })));

    let error = builder.build().err().expect("two routes for one method and path");

    assert!(
        matches!(&error, BuildError::InvalidRoute { method, path, .. } if method == "GET" && path == "/orders"),
        "{error}"
    );
}

#[test]
fn registering_a_path_that_is_not_valid_is_an_invalid_route() {
    let metadata = get_route("/orders");
    let mut route = Route::from_metadata(metadata.clone(), &SchemaRegistry::new()).expect("route");
    route.path = "/orders/:id".to_string();
    let mut builder = RouterBuilder::new(ServerConfig::default());

    let error = builder
        .route(route, metadata, Arc::new(Ok200))
        .err()
        .expect("the old parameter syntax is refused");

    assert!(
        matches!(&error, BuildError::InvalidRoute { path, .. } if path == "/orders/:id"),
        "{error}"
    );
}
