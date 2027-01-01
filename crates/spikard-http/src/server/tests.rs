use super::*;
use crate::__private::{RouteHandlerPair, build_router_with_handlers_and_config};
use crate::Handler;
use crate::{ApiKeyConfig, JwtConfig, JwtKeySource, RequestData};
use axum::body::Body;
use axum::http::StatusCode;
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use std::pin::Pin;
use std::time::Duration;
use tower::ServiceExt;

struct TestHandler;

impl Handler for TestHandler {
    fn call(
        &self,
        _request: RequestData,
    ) -> Pin<Box<dyn std::future::Future<Output = crate::handler_trait::HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(spikard_core::HttpResponse::new(StatusCode::OK)) })
    }
}

fn build_test_route(path: &str, method: &str, handler_name: &str, expects_json_body: bool) -> crate::Route {
    use std::str::FromStr;
    crate::Route {
        path: path.to_string(),
        method: spikard_core::Method::from_str(method).expect("valid method"),
        handler_name: handler_name.to_string(),
        expects_json_body,
        cors: None,
        is_async: true,
        file_params: None,
        request_validator: None,
        response_validator: None,
        parameter_validator: None,
        jsonrpc_method: None,
        compression: None,
        body_limit: None,
        multipart: None,
        request_timeout_secs: None,
        stream_idle_timeout_ms: None,
        rate_limit: None,
        request_id: None,
        jwt_auth: None,
        api_key_auth: None,
        authorization: None,
        lifecycle_hooks: None,
        openrpc_spec: None,
        tool: None,
        handler_dependencies: vec![],
    }
}

fn build_test_route_with_cors(
    path: &str,
    method: &str,
    handler_name: &str,
    expects_json_body: bool,
    cors: crate::CorsConfig,
) -> crate::Route {
    use std::str::FromStr;
    crate::Route {
        path: path.to_string(),
        method: spikard_core::Method::from_str(method).expect("valid method"),
        handler_name: handler_name.to_string(),
        expects_json_body,
        cors: Some(cors),
        is_async: true,
        file_params: None,
        request_validator: None,
        response_validator: None,
        parameter_validator: None,
        jsonrpc_method: None,
        compression: None,
        body_limit: None,
        multipart: None,
        request_timeout_secs: None,
        stream_idle_timeout_ms: None,
        rate_limit: None,
        request_id: None,
        jwt_auth: None,
        api_key_auth: None,
        authorization: None,
        lifecycle_hooks: None,
        openrpc_spec: None,
        tool: None,
        handler_dependencies: vec![],
    }
}

/// `route_to_metadata()` must carry every per-route middleware field through, not just the
/// ones that existed before this field set grew — a dropped field here silently disables
/// per-route middleware for anything that rebuilds `RouteMetadata` from a live `Route` (e.g.
/// `OpenAPI` spec generation). This round-trips `Route -> RouteMetadata -> Route` and asserts
/// every new field survives both hops.
#[test]
fn should_round_trip_new_per_route_middleware_fields_through_route_to_metadata() {
    let mut route = build_test_route("/secure", "GET", "get_secure", false);
    route.rate_limit = Some(crate::RateLimitConfig::per_second(5).with_burst(10));
    route.request_id = Some(crate::RequestIdConfig { enabled: true });
    route.jwt_auth = Some(JwtConfig::from_secret("s3cr3t").with_issuer("issuer"));
    route.api_key_auth = Some(ApiKeyConfig::from_keys(["k1"]).with_header_name("X-Key"));
    route.authorization = Some(crate::AuthorizationConfig {
        required_roles: vec!["admin".to_string()],
        ..Default::default()
    });
    route.lifecycle_hooks = Some(crate::LifecycleHooksConfig {
        on_request: vec![crate::LifecycleHookRef {
            name: "audit_log".to_string(),
            handler: "run_audit_log".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    });
    route.openrpc_spec = Some(serde_json::json!({ "name": "get.secure" }));
    route.tool = Some(Arc::new(spikard_core::ToolInfo::new(
        "get_secure",
        "Return the secure page.",
    )));

    // The auth types do not implement `PartialEq`, because `==` on a secret is not constant-time.
    let assert_auth_matches = |jwt: &Option<JwtConfig>, api_key: &Option<ApiKeyConfig>| {
        let jwt = jwt.as_ref().expect("jwt_auth survives the round trip");
        assert!(matches!(&jwt.key, Some(JwtKeySource::Secret { secret }) if secret.expose_secret() == "s3cr3t"));
        assert_eq!(jwt.issuer.as_deref(), Some("issuer"));
        let api_key = api_key.as_ref().expect("api_key_auth survives the round trip");
        let keys: Vec<&str> = api_key.keys.iter().map(crate::SecretString::expose_secret).collect();
        assert_eq!(keys, ["k1"]);
        assert_eq!(api_key.header_name.as_deref(), Some("X-Key"));
    };

    let metadata = route_to_metadata(&route);

    assert_eq!(metadata.rate_limit, route.rate_limit);
    assert_eq!(metadata.request_id, route.request_id);
    assert_auth_matches(&metadata.jwt_auth, &metadata.api_key_auth);
    assert_eq!(metadata.authorization, route.authorization);
    assert_eq!(metadata.lifecycle_hooks, route.lifecycle_hooks);
    assert_eq!(metadata.openrpc_spec, route.openrpc_spec);
    assert_eq!(metadata.tool.as_ref(), route.tool.as_deref());

    let registry = spikard_core::SchemaRegistry::new();
    let rebuilt = crate::Route::from_metadata(metadata, &registry).expect("metadata round-trips");

    assert_eq!(rebuilt.rate_limit, route.rate_limit);
    assert_eq!(rebuilt.request_id, route.request_id);
    assert_auth_matches(&rebuilt.jwt_auth, &rebuilt.api_key_auth);
    assert_eq!(rebuilt.authorization, route.authorization);
    assert_eq!(rebuilt.lifecycle_hooks, route.lifecycle_hooks);
    assert_eq!(rebuilt.openrpc_spec, route.openrpc_spec);
    assert_eq!(rebuilt.tool, route.tool);
}

#[test]
fn test_make_request_uuid_generates_valid_uuid() {
    let mut maker = MakeRequestUuid;
    let request = axum::http::Request::builder().body(Body::empty()).unwrap();

    let id = maker.make_request_id(&request);

    assert!(id.is_some());
    let id_val = id.unwrap();
    let id_str = id_val.header_value().to_str().expect("valid utf8");
    assert!(!id_str.is_empty());
    assert!(Uuid::parse_str(id_str).is_ok());
}

#[test]
fn test_make_request_uuid_unique_per_call() {
    let mut maker = MakeRequestUuid;
    let request = axum::http::Request::builder().body(Body::empty()).unwrap();

    let id1 = maker.make_request_id(&request).unwrap();
    let id2 = maker.make_request_id(&request).unwrap();

    let id1_str = id1.header_value().to_str().expect("valid utf8");
    let id2_str = id2.header_value().to_str().expect("valid utf8");
    assert_ne!(id1_str, id2_str);
}

#[test]
fn test_make_request_uuid_v4_format() {
    let mut maker = MakeRequestUuid;
    let request = axum::http::Request::builder().body(Body::empty()).unwrap();

    let id = maker.make_request_id(&request).unwrap();
    let id_str = id.header_value().to_str().expect("valid utf8");

    let uuid = Uuid::parse_str(id_str).expect("valid UUID");
    assert_eq!(uuid.get_version(), Some(uuid::Version::Random));
}

#[test]
fn test_make_request_uuid_multiple_independent_makers() {
    let request = axum::http::Request::builder().body(Body::empty()).unwrap();

    let id1 = {
        let mut maker1 = MakeRequestUuid;
        maker1.make_request_id(&request).unwrap()
    };
    let id2 = {
        let mut maker2 = MakeRequestUuid;
        maker2.make_request_id(&request).unwrap()
    };

    let id1_str = id1.header_value().to_str().expect("valid utf8");
    let id2_str = id2.header_value().to_str().expect("valid utf8");
    assert_ne!(id1_str, id2_str);
}

#[test]
fn test_make_request_uuid_clone_independence() {
    let mut maker1 = MakeRequestUuid;
    let mut maker2 = maker1.clone();
    let request = axum::http::Request::builder().body(Body::empty()).unwrap();

    let id1 = maker1.make_request_id(&request).unwrap();
    let id2 = maker2.make_request_id(&request).unwrap();

    let id1_str = id1.header_value().to_str().expect("valid utf8");
    let id2_str = id2.header_value().to_str().expect("valid utf8");
    assert_ne!(id1_str, id2_str);
}

#[test]
fn test_server_config_default_values() {
    let config = ServerConfig::default();

    assert_eq!(config.host, "127.0.0.1");
    assert_eq!(config.port, 8000);
    assert_eq!(config.workers, 1);
    assert!(!config.enable_request_id);
    assert_eq!(config.max_body_size, Some(1024 * 1024));
    assert!(config.handle_signals);
    assert!(!config.expose_error_details);
}

#[test]
fn test_server_config_builder_pattern() {
    let config = ServerConfig::builder()
        .port(9000)
        .host("0.0.0.0".to_string())
        .build()
        .expect("config should build");

    assert_eq!(config.port, 9000);
    assert_eq!(config.host, "0.0.0.0");
}

fn build_router_for_tests(
    routes: Vec<(crate::Route, Arc<dyn Handler>)>,
    hooks: Option<Arc<crate::LifecycleHooks>>,
) -> Result<AxumRouter, crate::BuildError> {
    let config = ServerConfig {
        lifecycle_hooks: hooks,
        ..ServerConfig::default()
    };
    build_router_with_handlers_and_config(routes, config, Vec::new())
}

#[test]
fn test_route_registry_empty_routes() {
    let routes: Vec<(crate::Route, Arc<dyn Handler>)> = vec![];
    let _result = build_router_for_tests(routes, None);
}

#[test]
fn test_route_registry_single_route() {
    let route = build_test_route("/test", "GET", "test_handler", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_path_normalization_without_leading_slash() {
    let route = build_test_route("api/users", "GET", "list_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_path_normalization_with_leading_slash() {
    let route = build_test_route("/api/users", "GET", "list_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_multiple_routes_same_path_different_methods() {
    let get_route = build_test_route("/users", "GET", "list_users", false);
    let post_route = build_test_route("/users", "POST", "create_user", true);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(get_route, handler.clone()), (post_route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_multiple_different_routes() {
    let users_route = build_test_route("/users", "GET", "list_users", false);
    let posts_route = build_test_route("/posts", "GET", "list_posts", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(users_route, handler.clone()), (posts_route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_single_path_parameter() {
    let route = build_test_route("/users/{id}", "GET", "get_user", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_multiple_path_parameters() {
    let route = build_test_route("/users/{user_id}/posts/{post_id}", "GET", "get_user_post", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_path_parameter_post_with_body() {
    let route = build_test_route("/users/{id}", "PUT", "update_user", true);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_path_parameter_delete() {
    let route = build_test_route("/users/{id}", "DELETE", "delete_user", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_post_method_with_body() {
    let route = build_test_route("/users", "POST", "create_user", true);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_put_method_with_body() {
    let route = build_test_route("/users/{id}", "PUT", "update_user", true);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_patch_method_with_body() {
    let route = build_test_route("/users/{id}", "PATCH", "patch_user", true);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_head_method() {
    let route = build_test_route("/users", "HEAD", "head_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_options_method() {
    let route = build_test_route("/users", "OPTIONS", "options_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_trace_method() {
    let route = build_test_route("/users", "TRACE", "trace_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_cors_config() {
    let cors_config = crate::CorsConfig {
        allowed_origins: vec!["https://example.com".to_string()],
        allowed_methods: vec!["GET".to_string(), "POST".to_string()],
        allowed_headers: vec!["Content-Type".to_string()],
        expose_headers: None,
        max_age: Some(3600),
        allow_credentials: Some(true),
        ..Default::default()
    };

    let route = build_test_route_with_cors("/users", "GET", "list_users", false, cors_config);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_multiple_routes_with_cors_same_path() {
    let cors_config = crate::CorsConfig {
        allowed_origins: vec!["https://example.com".to_string()],
        allowed_methods: vec!["GET".to_string(), "POST".to_string()],
        allowed_headers: vec!["Content-Type".to_string()],
        expose_headers: None,
        max_age: Some(3600),
        allow_credentials: Some(true),
        ..Default::default()
    };

    let get_route = build_test_route_with_cors("/users", "GET", "list_users", false, cors_config.clone());
    let post_route = build_test_route_with_cors("/users", "POST", "create_user", true, cors_config);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(get_route, handler.clone()), (post_route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_routes_sorted_by_path() {
    let zebra_route = build_test_route("/zebra", "GET", "get_zebra", false);
    let alpha_route = build_test_route("/alpha", "GET", "get_alpha", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(zebra_route, handler.clone()), (alpha_route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_routes_with_nested_paths() {
    let parent_route = build_test_route("/api", "GET", "get_api", false);
    let child_route = build_test_route("/api/users", "GET", "get_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(parent_route, handler.clone()), (child_route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_routes_with_lifecycle_hooks() {
    let hooks = crate::LifecycleHooks::new();
    let hooks = Arc::new(hooks);

    let route = build_test_route("/users", "GET", "list_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, Some(hooks));
    assert!(result.is_ok());
}

#[test]
fn test_routes_without_lifecycle_hooks() {
    let route = build_test_route("/users", "GET", "list_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_trailing_slash() {
    let route = build_test_route("/users/", "GET", "list_users", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_root_path() {
    let route = build_test_route("/", "GET", "root_handler", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_large_number_of_routes() {
    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let mut routes = vec![];

    for i in 0..50 {
        let route = build_test_route(&format!("/route{i}"), "GET", &format!("handler_{i}"), false);
        routes.push((route, handler.clone()));
    }

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_route_with_query_params_in_path_definition() {
    let route = build_test_route("/search", "GET", "search", false);

    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let routes = vec![(route, handler)];

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

#[test]
fn test_all_http_methods_on_same_path() {
    let handler: Arc<dyn Handler> = Arc::new(TestHandler);
    let methods = vec!["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

    let mut routes = vec![];
    for method in methods {
        let expects_body = matches!(method, "POST" | "PUT" | "PATCH");
        let route = build_test_route("/resource", method, &format!("handler_{method}"), expects_body);
        routes.push((route, handler.clone()));
    }

    let result = build_router_for_tests(routes, None);
    assert!(result.is_ok());
}

/// Never answers.
struct PendingHandler;

impl Handler for PendingHandler {
    fn call(
        &self,
        _request: RequestData,
    ) -> Pin<Box<dyn std::future::Future<Output = crate::handler_trait::HandlerResult> + Send + '_>> {
        Box::pin(std::future::pending())
    }
}

fn build_configured_router(route: crate::Route, handler: Arc<dyn Handler>, config: ServerConfig) -> AxumRouter {
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new()).expect("the router builds")
}

async fn send(router: &AxumRouter, method: &str, uri: &str) -> axum::response::Response {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .expect("a valid request");
    router.clone().oneshot(request).await.expect("the router is infallible")
}

/// Assert that the response is a problem with this status and code, and return the document.
async fn assert_problem(response: axum::response::Response, status: u16, code: &str) -> serde_json::Value {
    assert_eq!(response.status().as_u16(), status);
    assert_eq!(
        response.headers().get(CONTENT_TYPE).expect("a content type"),
        spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
    );
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body can be read");
    let problem: serde_json::Value = serde_json::from_slice(&body).expect("the body is JSON");
    assert_eq!(problem["status"], status);
    assert_eq!(problem["code"], code);
    problem
}

#[tokio::test]
async fn an_unknown_route_is_a_problem() {
    let route = build_test_route("/users", "GET", "list_users", false);
    let router = build_configured_router(route, Arc::new(TestHandler), ServerConfig::default());

    assert_problem(send(&router, "GET", "/missing").await, 404, "not_found").await;
}

#[tokio::test]
async fn a_wrong_method_is_a_problem_that_lists_the_methods() {
    let route = build_test_route("/users", "GET", "list_users", false);
    let config = ServerConfig {
        openapi: Some(crate::OpenApiConfig {
            enabled: true,
            title: "Test".to_string(),
            version: "1.0.0".to_string(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let router = build_configured_router(route, Arc::new(TestHandler), config);

    for path in ["/users", "/openapi.json"] {
        let response = send(&router, "DELETE", path).await;
        assert_eq!(response.headers().get(ALLOW).expect("an Allow header"), "GET,HEAD");
        assert_problem(response, 405, "method_not_allowed").await;
    }
}

fn route_with_api_key(method: &str) -> crate::Route {
    let mut route = build_test_route("/orders", method, "orders", false);
    route.api_key_auth = Some(ApiKeyConfig::from_keys(["valid-key"]));
    route
}

async fn send_with_header(
    router: &AxumRouter,
    method: &str,
    uri: &str,
    header: (&str, &str),
) -> axum::response::Response {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(header.0, header.1)
        .body(Body::empty())
        .expect("a valid request");
    router.clone().oneshot(request).await.expect("the router is infallible")
}

#[tokio::test]
async fn a_wrong_method_needs_the_credentials_of_the_server() {
    let config = ServerConfig {
        api_key_auth: Some(ApiKeyConfig::from_keys(["server-key"])),
        ..ServerConfig::default()
    };
    let route = build_test_route("/orders", "GET", "orders", false);
    let router = build_configured_router(route, Arc::new(TestHandler), config);

    let response = send(&router, "DELETE", "/orders").await;
    assert_problem(response, 401, "unauthorized").await;

    let response = send_with_header(&router, "DELETE", "/orders", ("x-api-key", "server-key")).await;
    assert_eq!(response.headers().get(ALLOW).expect("an Allow header"), "GET,HEAD");
    assert_problem(response, 405, "method_not_allowed").await;
}

#[tokio::test]
async fn a_wrong_method_has_no_setting_of_the_other_methods_of_the_path() {
    let cors = crate::CorsConfig {
        allowed_origins: vec!["https://trusted.example.com".to_string()],
        allowed_methods: vec!["GET".to_string()],
        ..Default::default()
    };
    for (protected, open) in [("GET", "POST"), ("POST", "GET")] {
        let mut protected = route_with_api_key(protected);
        protected.cors = Some(cors.clone());
        let routes: Vec<RouteHandlerPair> = vec![
            (
                build_test_route("/orders", open, "open_orders", false),
                Arc::new(TestHandler) as Arc<dyn Handler>,
            ),
            (protected, Arc::new(TestHandler) as Arc<dyn Handler>),
        ];
        let app =
            build_router_with_handlers_and_config(routes, ServerConfig::default(), Vec::new()).expect("the app builds");

        let origin = ("origin", "https://trusted.example.com");
        let response = send_with_header(&app, "DELETE", "/orders", origin).await;
        assert!(!response.headers().contains_key("access-control-allow-origin"));
        assert_problem(response, 405, "method_not_allowed").await;
    }
}

#[tokio::test]
async fn a_route_that_is_registered_twice_is_an_error() {
    let routes: Vec<RouteHandlerPair> = ["first", "second"]
        .into_iter()
        .map(|name| {
            (
                build_test_route("/orders", "GET", name, false),
                Arc::new(TestHandler) as Arc<dyn Handler>,
            )
        })
        .collect();

    let error = build_router_with_handlers_and_config(routes, ServerConfig::default(), Vec::new())
        .expect_err("one of the handlers would never run");

    assert!(
        matches!(&error, crate::BuildError::DuplicateRoute { method, path } if method == "GET" && path == "/orders"),
        "{error}"
    );
}

#[tokio::test]
async fn a_path_parameter_that_is_not_utf8_is_a_problem() {
    let route = build_test_route("/users/{id}", "GET", "get_user", false);
    let router = build_configured_router(route, Arc::new(TestHandler), ServerConfig::default());

    assert_problem(send(&router, "GET", "/users/%FF").await, 400, "bad_request").await;
}

#[tokio::test]
async fn a_slow_handler_is_a_timeout_problem() {
    let mut limited_route = build_test_route("/slow", "GET", "slow", false);
    limited_route.request_timeout_secs = Some(1);
    let route = build_test_route("/slow", "GET", "slow", false);
    let global = ServerConfig {
        response_headers_timeout_ms: Some(1_000),
        ..Default::default()
    };

    for (route, config) in [(limited_route, ServerConfig::default()), (route, global)] {
        let router = build_configured_router(route, Arc::new(PendingHandler), config);
        assert_problem(send(&router, "GET", "/slow").await, 408, "request_timeout").await;
    }
}

#[tokio::test]
async fn a_rate_limited_request_is_a_problem_with_retry_after() {
    let rate_limit =
        crate::RateLimitConfig::per_period(1, Duration::from_secs(60)).with_key(crate::RateLimitKey::Global);
    let mut limited_route = build_test_route("/limited", "GET", "limited", false);
    limited_route.rate_limit = Some(rate_limit.clone());
    let route = build_test_route("/limited", "GET", "limited", false);
    let global = ServerConfig {
        rate_limit: Some(rate_limit),
        ..Default::default()
    };

    for (route, config) in [(limited_route, ServerConfig::default()), (route, global)] {
        let router = build_configured_router(route, Arc::new(TestHandler), config);
        assert_eq!(send(&router, "GET", "/limited").await.status(), StatusCode::OK);

        let response = send(&router, "GET", "/limited").await;
        let retry_after = response.headers()[RETRY_AFTER].to_str().expect("ASCII").to_string();
        let seconds: u64 = retry_after.parse().expect("whole seconds");
        assert!((1..=60).contains(&seconds), "{seconds}");
        assert_problem(response, 429, "rate_limited").await;
    }
}

#[tokio::test]
async fn requests_without_a_peer_address_share_one_limit() {
    let mut route = build_test_route("/limited", "GET", "limited", false);
    route.rate_limit = Some(crate::RateLimitConfig::per_second(1));
    let router = build_configured_router(route, Arc::new(TestHandler), ServerConfig::default());

    // ~keep `oneshot` gives the request no peer address.
    assert_eq!(send(&router, "GET", "/limited").await.status(), StatusCode::OK);
    assert_problem(send(&router, "GET", "/limited").await, 429, "rate_limited").await;
}

#[tokio::test]
async fn a_static_file_error_is_a_problem() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join("hello.txt"), "hello").expect("the file is written");
    let config = ServerConfig {
        static_files: vec![crate::StaticFilesConfig {
            directory: directory.path().to_string_lossy().into_owned(),
            route_prefix: "/static".to_string(),
            index_file: false,
            ..Default::default()
        }],
        ..Default::default()
    };
    let route = build_test_route("/users", "GET", "list_users", false);
    let router = build_configured_router(route, Arc::new(TestHandler), config);

    let found = send(&router, "GET", "/static/hello.txt").await;
    assert_eq!(found.status(), StatusCode::OK);
    let body = axum::body::to_bytes(found.into_body(), usize::MAX)
        .await
        .expect("the body can be read");
    assert_eq!(body.as_ref(), b"hello");

    assert_problem(send(&router, "GET", "/static/missing.txt").await, 404, "not_found").await;
    let response = send(&router, "POST", "/static/hello.txt").await;
    assert!(response.headers().contains_key(ALLOW));
    assert_problem(response, 405, "method_not_allowed").await;
}

#[tokio::test]
async fn a_static_response_answers_the_method_and_path_of_its_route_only() {
    let header = (
        axum::http::HeaderName::from_static("x-custom"),
        axum::http::HeaderValue::from_static("value"),
    );
    let response = |status, body: &'static str| -> Arc<dyn Handler> {
        Arc::new(crate::StaticResponseHandler::from_parts(
            status,
            body,
            Some("application/json"),
            vec![header.clone()],
        ))
    };
    let routes: Vec<RouteHandlerPair> = vec![
        (
            build_test_route("/health", "GET", "health", false),
            response(200, r#""OK""#),
        ),
        (
            build_test_route("/ready", "GET", "ready", false),
            response(200, r#""ready""#),
        ),
        (
            build_test_route("/health", "POST", "report", false),
            response(201, r#""created""#),
        ),
    ];
    let app =
        build_router_with_handlers_and_config(routes, ServerConfig::default(), Vec::new()).expect("the app builds");

    for (method, path, status, expected) in [
        ("GET", "/health", StatusCode::OK, r#""OK""#),
        ("GET", "/health/", StatusCode::OK, r#""OK""#),
        ("GET", "/ready", StatusCode::OK, r#""ready""#),
        ("POST", "/health", StatusCode::CREATED, r#""created""#),
    ] {
        let response = send(&app, method, path).await;
        assert_eq!(response.status(), status, "{method} {path}");
        assert_eq!(response.headers()["x-custom"], "value");
        assert_eq!(response.headers()[CONTENT_TYPE], "application/json");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body can be read");
        assert_eq!(body, expected);
    }

    assert_problem(send(&app, "DELETE", "/health").await, 405, "method_not_allowed").await;
    assert_problem(send(&app, "GET", "/missing").await, 404, "not_found").await;
}
