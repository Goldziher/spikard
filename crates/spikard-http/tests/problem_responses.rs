//! Every way in which the server rejects a request, and the problem that the client receives.

mod common;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Request, Response, StatusCode};
use common::problems::{checked, parse_problem, read_problem};
use common::test_builders::load_fixture;
use serde_json::{Value, json};
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, ResolvedDependencies};
use spikard_http::__private::RouterBuilder;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    ApiKeyConfig, AsyncApiConfig, AuthorizationConfig, CONTENT_TYPE_PROBLEM_JSON, CorsConfig, Error, Handler,
    HandlerResult, HookError, HttpResponse, JsonRpcConfig, JwtConfig, LifecycleHooks, LifecycleHooksBuilder, Method,
    ParameterValidator, ProblemCode, ProblemDetails, RateLimitConfig, RateLimitKey, RequestData, Route,
    SchemaValidator, ServerConfig, StaticFilesConfig, WebSocketContext, WebSocketHandler, WebSocketPayload,
    WebSocketRoute, WebSocketSender, request_hook, response_hook,
};
use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

/// Text of a failure that must stay on the server.
const HIDDEN: &str = "hidden-cause";
const JWT_SECRET: &str = "a-test-secret-that-has-32-bytes!";

/// A request that the server rejects.
struct Case {
    source: &'static str,
    router: Router,
    /// Requests that succeed before the rejected one
    admitted: usize,
    request: fn() -> Request<Body>,
    code: ProblemCode,
}

impl Case {
    const fn new(source: &'static str, router: Router, request: fn() -> Request<Body>, code: ProblemCode) -> Self {
        Self {
            source,
            router,
            admitted: 0,
            request,
            code,
        }
    }

    const fn after(mut self, admitted: usize) -> Self {
        self.admitted = admitted;
        self
    }

    async fn rejection(&self) -> Response<Body> {
        for _ in 0..self.admitted {
            let response = call(&self.router, (self.request)()).await;
            assert_eq!(response.status(), StatusCode::OK, "{}", self.source);
        }
        call(&self.router, (self.request)()).await
    }
}

async fn call(router: &Router, request: Request<Body>) -> Response<Body> {
    router.clone().oneshot(request).await.expect("a router is infallible")
}

/// Answers with what the function returns.
struct Respond(fn() -> HandlerResult);

impl Handler for Respond {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { (self.0)() })
    }
}

/// Never answers.
struct Hang;

impl Handler for Hang {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(std::future::pending())
    }
}

/// A WebSocket handler that never answers a message.
struct Silent;

impl WebSocketHandler for Silent {
    async fn on_message(&mut self, _socket: &WebSocketSender, _message: WebSocketPayload) -> Result<(), Error> {
        Ok(())
    }
}

/// A dependency whose resolution fails with a cause.
struct Unavailable;

impl Dependency for Unavailable {
    fn resolve(
        &self,
        _request: &RequestData,
        _resolved: &ResolvedDependencies,
    ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
        Box::pin(async {
            Err(DependencyError::ResolutionFailed {
                message: HIDDEN.to_string(),
            })
        })
    }

    fn key(&self) -> &'static str {
        "database"
    }

    fn depends_on(&self) -> Vec<String> {
        Vec::new()
    }
}

fn app(route: Route, handler: impl Handler + 'static, config: ServerConfig) -> Router {
    let handler: Arc<dyn Handler> = Arc::new(handler);
    build_router_with_handlers_and_config(vec![(route, handler)], config, Vec::new()).expect("router")
}

/// An application whose handler accepts every request that reaches it.
fn accepting(route: Route, config: ServerConfig) -> Router {
    app(route, Respond(|| Ok(HttpResponse::text("ok"))), config)
}

fn get_route() -> Route {
    Route {
        method: Method::Get,
        path: "/items".to_string(),
        handler_name: "items".to_string(),
        ..Route::default()
    }
}

fn post_route() -> Route {
    Route {
        method: Method::Post,
        ..get_route()
    }
}

fn json_route() -> Route {
    Route {
        expects_json_body: true,
        ..post_route()
    }
}

fn named_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"name": {"type": "string"}},
        "required": ["name"]
    })
}

fn body_validator() -> Arc<SchemaValidator> {
    Arc::new(SchemaValidator::new(named_schema()).expect("a valid schema"))
}

fn cross_origin(method: &Method, origin: &str) -> Request<Body> {
    Request::builder()
        .method(method.as_str())
        .uri("/items")
        .header("origin", origin)
        .header("access-control-request-method", "DELETE")
        .body(Body::empty())
        .expect("request")
}

fn get() -> Request<Body> {
    Request::get("/items").body(Body::empty()).expect("request")
}

fn post(content_type: &str, body: impl Into<Body>) -> Request<Body> {
    post_to("/items", content_type, body)
}

fn post_to(path: &str, content_type: &str, body: impl Into<Body>) -> Request<Body> {
    Request::post(path)
        .header("content-type", content_type)
        .body(body.into())
        .expect("request")
}

/// A body whose connection breaks before the first byte.
fn broken_body() -> Body {
    Body::from_stream(futures::stream::once(async {
        Err::<Bytes, _>(std::io::Error::other("connection reset"))
    }))
}

/// Requests that are malformed or do not match the schema.
fn invalid_requests() -> Vec<Case> {
    let validated = || Route {
        request_validator: Some(body_validator()),
        ..json_route()
    };
    let validated_by_handler = || Route {
        request_validator: Some(body_validator()),
        ..post_route()
    };
    let with_parameters = Route {
        parameter_validator: Some(
            ParameterValidator::new(json!({
                "type": "object",
                "properties": {"limit": {"type": "integer", "source": "query"}},
                "required": ["limit"]
            }))
            .expect("a valid schema"),
        ),
        ..get_route()
    };
    let with_id = Route {
        path: "/items/{id}".to_string(),
        ..get_route()
    };

    vec![
        Case::new(
            "malformed JSON in the content type middleware",
            accepting(validated(), ServerConfig::default()),
            || post("application/json", r#"{"name": "#),
            ProblemCode::BadRequest,
        ),
        Case::new(
            "malformed JSON in the validating handler",
            accepting(validated_by_handler(), ServerConfig::default()),
            || post("application/json", r#"{"name": "#),
            ProblemCode::BadRequest,
        ),
        Case::new(
            "empty body on a route with a request schema",
            accepting(validated(), ServerConfig::default()),
            || post("application/json", Body::empty()),
            ProblemCode::BadRequest,
        ),
        Case::new(
            "body that fails its schema",
            accepting(validated(), ServerConfig::default()),
            || post("application/json", r#"{"name": 1}"#),
            ProblemCode::ValidationError,
        ),
        Case::new(
            "parameters that fail their schema",
            accepting(with_parameters, ServerConfig::default()),
            get,
            ProblemCode::ValidationError,
        ),
        Case::new(
            "path parameter that is not UTF-8",
            accepting(with_id, ServerConfig::default()),
            || Request::get("/items/%FF").body(Body::empty()).expect("request"),
            ProblemCode::BadRequest,
        ),
    ]
}

/// Requests whose body the server does not accept or cannot read.
fn rejected_bodies() -> Vec<Case> {
    let limited = Route {
        body_limit: Some(8),
        ..post_route()
    };
    let with_files = Route {
        file_params: Some(json!({"file": {}})),
        ..post_route()
    };
    let json_app = || accepting(json_route(), ServerConfig::default());

    vec![
        Case::new(
            "body that breaks off in the content type middleware",
            json_app(),
            || post("application/json", broken_body()),
            ProblemCode::BadRequest,
        ),
        Case::new(
            "body that breaks off in the request extraction",
            accepting(post_route(), ServerConfig::default()),
            || post("application/octet-stream", broken_body()),
            ProblemCode::BadRequest,
        ),
        Case::new(
            "body shorter than its content length",
            json_app(),
            || {
                Request::post("/items")
                    .header("content-type", "application/json")
                    .header("content-length", "100")
                    .body(Body::from("{}"))
                    .expect("request")
            },
            ProblemCode::ContentLengthMismatch,
        ),
        Case::new(
            "body larger than the limit of the route",
            accepting(limited.clone(), ServerConfig::default()),
            || post("application/octet-stream", "123456789"),
            ProblemCode::PayloadTooLarge,
        ),
        Case::new(
            "declared content length larger than the limit of the route",
            accepting(limited, ServerConfig::default()),
            || {
                Request::post("/items")
                    .header("content-length", "9")
                    .body(Body::empty())
                    .expect("request")
            },
            ProblemCode::PayloadTooLarge,
        ),
        Case::new(
            "content type that the route does not accept",
            json_app(),
            || post("text/plain", "name"),
            ProblemCode::UnsupportedMediaType,
        ),
        Case::new(
            "character set other than UTF-8",
            json_app(),
            || post("application/json; charset=utf-16", "{}"),
            ProblemCode::UnsupportedCharset,
        ),
        Case::new(
            "multipart body without a boundary",
            accepting(with_files, ServerConfig::default()),
            || post("multipart/form-data", "name"),
            ProblemCode::BadRequest,
        ),
    ]
}

fn exhausted_after_one() -> RateLimitConfig {
    RateLimitConfig::per_second(1).with_key(RateLimitKey::Global)
}

fn rate_limited_route() -> Case {
    let route = Route {
        rate_limit: Some(exhausted_after_one()),
        ..get_route()
    };
    let router = accepting(route, ServerConfig::default());
    Case::new("rate limit of the route", router, get, ProblemCode::RateLimited).after(1)
}

fn rate_limited_server() -> Case {
    let config = ServerConfig {
        rate_limit: Some(exhausted_after_one()),
        ..ServerConfig::default()
    };
    let router = accepting(get_route(), config);
    Case::new("rate limit of the server", router, get, ProblemCode::RateLimited).after(1)
}

/// Requests that take too long or come too often.
fn exceeded_limits() -> Vec<Case> {
    let slow_route = Route {
        request_timeout_secs: Some(1),
        ..get_route()
    };
    let slow_server = ServerConfig {
        response_headers_timeout_ms: Some(1_000),
        ..ServerConfig::default()
    };

    vec![
        Case::new(
            "timeout of the route",
            app(slow_route, Hang, ServerConfig::default()),
            get,
            ProblemCode::RequestTimeout,
        ),
        Case::new(
            "timeout of the server",
            app(get_route(), Hang, slow_server),
            get,
            ProblemCode::RequestTimeout,
        ),
        rate_limited_route(),
        rate_limited_server(),
    ]
}

/// A request of a caller without a role.
fn get_with_token() -> Request<Body> {
    let claims = json!({"sub": "user-1", "exp": jsonwebtoken::get_current_timestamp() + 60});
    let key = jsonwebtoken::EncodingKey::from_secret(JWT_SECRET.as_bytes()).expect("a usable secret");
    let token = jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key).expect("the token encodes");
    let mut request = get();
    let value = format!("Bearer {token}").parse().expect("a header value");
    request.headers_mut().insert("authorization", value);
    request
}

/// Requests of callers that may not do what they ask for.
fn denied_requests() -> Vec<Case> {
    let jwt = Route {
        jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET)),
        ..get_route()
    };
    let api_key = Route {
        api_key_auth: Some(ApiKeyConfig::from_keys(["valid-key"])),
        ..get_route()
    };
    let authorized = Route {
        jwt_auth: Some(JwtConfig::from_secret(JWT_SECRET)),
        authorization: Some(AuthorizationConfig {
            required_roles: vec!["admin".to_string()],
            ..AuthorizationConfig::default()
        }),
        ..get_route()
    };
    let cors = Route {
        cors: Some(CorsConfig {
            allowed_origins: vec!["https://trusted.example.com".to_string()],
            allowed_methods: vec!["GET".to_string()],
            ..CorsConfig::default()
        }),
        ..get_route()
    };

    vec![
        Case::new(
            "missing bearer token",
            accepting(jwt, ServerConfig::default()),
            get,
            ProblemCode::Unauthorized,
        ),
        Case::new(
            "missing API key",
            accepting(api_key, ServerConfig::default()),
            get,
            ProblemCode::Unauthorized,
        ),
        Case::new(
            "missing role",
            accepting(authorized, ServerConfig::default()),
            get_with_token,
            ProblemCode::Forbidden,
        ),
        Case::new(
            "origin that is not allowed",
            accepting(cors.clone(), ServerConfig::default()),
            || cross_origin(&Method::Get, "https://evil.example.com"),
            ProblemCode::OriginNotAllowed,
        ),
        Case::new(
            "preflight for a method that is not allowed",
            accepting(cors, ServerConfig::default()),
            || cross_origin(&Method::Options, "https://trusted.example.com"),
            ProblemCode::Forbidden,
        ),
    ]
}

fn websocket_without_handshake() -> Case {
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.websocket(WebSocketRoute::new("/ws", |_: WebSocketContext| async { Ok(Silent) }));
    let router = builder.build().expect("a valid application").into_router();
    Case::new(
        "request for a WebSocket that is not a handshake",
        router,
        || Request::get("/ws").body(Body::empty()).expect("request"),
        ProblemCode::BadRequest,
    )
}

/// Requests that no handler of the application receives.
fn unrouted_requests() -> Vec<Case> {
    let static_files = ServerConfig {
        static_files: vec![StaticFilesConfig {
            directory: env!("CARGO_MANIFEST_DIR").to_string(),
            route_prefix: "/static".to_string(),
            index_file: false,
            ..StaticFilesConfig::default()
        }],
        ..ServerConfig::default()
    };
    let asyncapi = || ServerConfig {
        asyncapi: Some(AsyncApiConfig {
            enabled: true,
            spec: None,
            enable_dev_endpoints: true,
        }),
        max_body_size: Some(8),
        ..ServerConfig::default()
    };
    let jsonrpc = || ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        max_body_size: Some(8),
        ..ServerConfig::default()
    };

    vec![
        Case::new(
            "unknown route",
            accepting(get_route(), ServerConfig::default()),
            || Request::get("/nowhere").body(Body::empty()).expect("request"),
            ProblemCode::NotFound,
        ),
        Case::new(
            "method that the path does not accept",
            accepting(get_route(), ServerConfig::default()),
            || Request::delete("/items").body(Body::empty()).expect("request"),
            ProblemCode::MethodNotAllowed,
        ),
        Case::new(
            "missing static file",
            accepting(get_route(), static_files),
            || {
                Request::get("/static/missing.txt")
                    .body(Body::empty())
                    .expect("request")
            },
            ProblemCode::NotFound,
        ),
        Case::new(
            "malformed JSON for an AsyncAPI endpoint",
            accepting(get_route(), asyncapi()),
            || post_to("/asyncapi/parse", "application/json", "{"),
            ProblemCode::BadRequest,
        ),
        Case::new(
            "AsyncAPI document larger than the limit of the server",
            accepting(get_route(), asyncapi()),
            || post_to("/asyncapi/parse", "application/json", r#"{"asyncapi": "3.0.0"}"#),
            ProblemCode::PayloadTooLarge,
        ),
        Case::new(
            "JSON-RPC request with another content type",
            accepting(get_route(), jsonrpc()),
            || post_to("/rpc", "text/plain", "{}"),
            ProblemCode::UnsupportedMediaType,
        ),
        Case::new(
            "JSON-RPC request larger than the limit of the server",
            accepting(get_route(), jsonrpc()),
            || post_to("/rpc", "application/json", "[1, 2, 3, 4]"),
            ProblemCode::PayloadTooLarge,
        ),
        websocket_without_handshake(),
    ]
}

/// A server with the given hooks.
fn with_hooks(hooks: LifecycleHooksBuilder) -> Router {
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(hooks.build())),
        ..ServerConfig::default()
    };
    accepting(get_route(), config)
}

/// One server for each phase, with a hook that fails with a cause in that phase only.
fn failing_hooks() -> [(&'static str, Router); 4] {
    let request = || request_hook("failing", |_request| async { Err(HookError::new(HIDDEN)) });
    let response = response_hook("failing", |_response| async { Err(HookError::new(HIDDEN)) });
    let hooks = LifecycleHooks::builder;
    [
        ("on_request hook", with_hooks(hooks().on_request(request()))),
        ("pre_validation hook", with_hooks(hooks().pre_validation(request()))),
        ("pre_handler hook", with_hooks(hooks().pre_handler(request()))),
        ("on_response hook", with_hooks(hooks().on_response(response))),
    ]
}

/// Failures of the server. The cause contains [`HIDDEN`] where the application supplies it.
fn server_failures() -> Vec<Case> {
    let mut container = DependencyContainer::new();
    container
        .register("database".to_string(), Arc::new(Unavailable))
        .expect("a new key");
    let with_dependency = Route {
        handler_dependencies: vec!["database".to_string()],
        ..get_route()
    };
    let config = ServerConfig {
        di_container: Some(Arc::new(container)),
        ..ServerConfig::default()
    };

    let mut cases = vec![
        Case::new(
            "handler error",
            app(
                get_route(),
                Respond(|| Err(Error::internal(HIDDEN))),
                ServerConfig::default(),
            ),
            get,
            ProblemCode::InternalServerError,
        ),
        Case::new(
            "handler panic",
            app(get_route(), Respond(|| panic!("{HIDDEN}")), ServerConfig::default()),
            get,
            ProblemCode::InternalServerError,
        ),
        Case::new(
            "dependency that cannot be resolved",
            accepting(with_dependency, config),
            get,
            ProblemCode::DependencyError,
        ),
    ];
    cases.extend(
        failing_hooks().map(|(source, router)| Case::new(source, router, get, ProblemCode::InternalServerError)),
    );
    cases
}

#[tokio::test]
async fn every_rejection_is_a_problem_with_its_code() {
    let groups = [
        invalid_requests(),
        rejected_bodies(),
        exceeded_limits(),
        denied_requests(),
        unrouted_requests(),
        server_failures(),
    ];
    let cases: Vec<Case> = groups.into_iter().flatten().collect();

    let mut broken = Vec::new();
    for case in &cases {
        let (parts, body) = case.rejection().await.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX)
            .await
            .expect("the body is readable");
        match parse_problem(parts.status, &parts.headers, &body) {
            Ok(problem) if problem.code == case.code.as_str() && parts.status == case.code.status() => {
                assert_eq!(problem.type_uri, case.code.type_uri(), "{}", case.source);
                assert_eq!(problem.title, case.code.title(), "{}", case.source);
            }
            Ok(problem) => broken.push(format!(
                "{}: expected {}, got {} with the code {}",
                case.source,
                case.code.as_str(),
                parts.status,
                problem.code
            )),
            Err(reason) => broken.push(format!("{}: {reason}", case.source)),
        }
    }

    assert!(broken.is_empty(), "{}", broken.join("\n"));
    assert_eq!(cases.len(), 38);
}

#[tokio::test]
async fn the_cause_of_a_server_failure_is_not_in_the_response() {
    let cases = server_failures();

    for case in &cases {
        let response = case.rejection().await;
        assert!(
            response.status().is_server_error(),
            "{}: {}",
            case.source,
            response.status()
        );
        let headers = format!("{:?}", response.headers());
        assert!(!headers.contains(HIDDEN), "{}: {headers}", case.source);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body is readable");
        let body = String::from_utf8_lossy(&body);
        assert!(!body.contains(HIDDEN), "{}: {body}", case.source);
    }

    assert_eq!(cases.len(), 7);
}

/// The default key of the rate limiter is the address of the client, which this transport does not have.
#[tokio::test]
async fn a_rate_limiter_that_cannot_identify_the_client_still_limits_it() {
    let route = Route {
        rate_limit: Some(RateLimitConfig::per_second(1)),
        ..get_route()
    };
    let router = accepting(route, ServerConfig::default());

    assert_eq!(call(&router, get()).await.status(), StatusCode::OK);

    let response = call(&router, get()).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(read_problem(response).await.code, "rate_limited");
}

#[tokio::test]
async fn a_problem_that_the_handler_chooses_reaches_the_client_unchanged() {
    fn out_of_stock() -> ProblemDetails {
        ProblemDetails::from_code(ProblemCode::Conflict)
            .with_detail("Item 7 is out of stock")
            .with_instance("/items/7")
    }
    let router = app(
        get_route(),
        Respond(|| Err(Error::from(out_of_stock()))),
        ServerConfig::default(),
    );

    let response = call(&router, get()).await;

    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        serde_json::to_value(read_problem(response).await).expect("a problem serializes"),
        serde_json::to_value(out_of_stock()).expect("a problem serializes")
    );
}

#[tokio::test]
async fn rate_limited_response_has_retry_after() {
    for case in [rate_limited_route(), rate_limited_server()] {
        let response = case.rejection().await;

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS, "{}", case.source);
        assert_eq!(response.headers()["retry-after"], "1", "{}", case.source);
    }
}

#[tokio::test]
async fn a_method_not_allowed_response_lists_the_methods_of_the_path() {
    let router = accepting(get_route(), ServerConfig::default());

    let response = call(&router, Request::delete("/items").body(Body::empty()).expect("request")).await;

    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    let allow = response.headers()["allow"].to_str().expect("a text header");
    let methods: Vec<&str> = allow.split(',').map(str::trim).collect();
    assert!(methods.contains(&"GET"), "{allow}");
    assert!(!methods.contains(&"DELETE"), "{allow}");
}

/// Malformed syntax is a 400 and a well-formed body that fails its schema a 422, as the fixtures say.
#[tokio::test]
async fn the_body_fixtures_fix_the_400_and_422_mapping() {
    let fixtures = load_fixture("fixtures/validation_errors.json").expect("fixtures");
    let fixtures = fixtures.as_array().expect("a list of fixtures");

    for (id, status) in [
        ("malformed_json_body", 400),
        ("empty_json_body", 400),
        ("missing_required_body_field", 422),
    ] {
        let fixture = fixtures
            .iter()
            .find(|fixture| fixture["id"] == id)
            .unwrap_or_else(|| panic!("fixture {id} is missing"));
        let http = &fixture["http"];
        let route = Route {
            path: http["handler"]["route"].as_str().expect("a route").to_string(),
            request_validator: Some(Arc::new(
                SchemaValidator::new(http["handler"]["body_schema"].clone()).expect("a valid schema"),
            )),
            ..json_route()
        };
        let body = &http["request"]["body"];
        let body = match body {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            document => document.to_string(),
        };
        let request = Request::post(http["request"]["path"].as_str().expect("a path"))
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("request");

        let response = call(&accepting(route, ServerConfig::default()), request).await;

        assert_eq!(response.status().as_u16(), status, "{id}");
        assert_eq!(
            serde_json::to_value(read_problem(response).await).expect("a problem serializes"),
            http["expected_response"]["body"],
            "{id}"
        );
    }
}

/// The checks of this suite are worth nothing if they accept a response in another shape.
#[test]
fn a_response_that_breaks_the_contract_is_refused() {
    let problem = ProblemDetails::from_code(ProblemCode::NotFound);
    let valid = serde_json::to_value(&problem).expect("a problem serializes");
    let with = |member: &str, value: Value| {
        let mut document = valid.clone();
        document[member] = value;
        document
    };
    let without_code = {
        let mut document = valid.clone();
        document.as_object_mut().expect("an object").remove("code");
        document
    };
    let parse = |content_type: &'static str, body: &str| {
        let mut headers = HeaderMap::new();
        headers.insert("content-type", content_type.parse().expect("a header value"));
        parse_problem(StatusCode::NOT_FOUND, &headers, body.as_bytes())
    };

    assert!(parse(CONTENT_TYPE_PROBLEM_JSON, &valid.to_string()).is_ok());
    assert!(parse_problem(StatusCode::NOT_FOUND, &HeaderMap::new(), valid.to_string().as_bytes()).is_err());
    for (content_type, body) in [
        ("application/json", valid.to_string()),
        (CONTENT_TYPE_PROBLEM_JSON, String::new()),
        (CONTENT_TYPE_PROBLEM_JSON, r#"{"error": "not found"}"#.to_string()),
        (CONTENT_TYPE_PROBLEM_JSON, without_code.to_string()),
        (
            CONTENT_TYPE_PROBLEM_JSON,
            with("code", json!("no_such_code")).to_string(),
        ),
        (CONTENT_TYPE_PROBLEM_JSON, with("status", json!(400)).to_string()),
    ] {
        assert!(parse(content_type, &body).is_err(), "{content_type}: {body}");
    }
}

#[tokio::test]
#[should_panic(expected = "GET /items: 404 Not Found has the content type")]
async fn a_checked_router_panics_when_an_error_is_not_a_problem() {
    let router = app(
        get_route(),
        Respond(|| Ok(HttpResponse::text("no such item").with_status(StatusCode::NOT_FOUND))),
        ServerConfig::default(),
    );

    call(&checked(router), get()).await;
}

/// A JWT setting that cannot verify a token stops the server from starting, so no request meets it.
#[test]
fn jwt_authentication_without_a_secret_is_a_startup_error() {
    let config = ServerConfig {
        jwt_auth: Some(JwtConfig::default()),
        ..ServerConfig::default()
    };
    let routes: Vec<(Route, Arc<dyn Handler>)> = vec![(get_route(), Arc::new(Hang))];

    let error = build_router_with_handlers_and_config(routes, config, Vec::new()).expect_err("the router is not built");

    assert!(error.to_string().starts_with("server.jwt_auth"), "{error}");
}
