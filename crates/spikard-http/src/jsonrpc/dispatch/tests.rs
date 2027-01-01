//! Calls that go through the dispatcher without an HTTP server.

use super::*;
use crate::auth::ApiKeyVerifier;
use crate::auth::jwt::JwtVerifier;
use crate::jsonrpc::protocol::error_codes;
use crate::lifecycle::{ErrorHook, HookOutcome, error_hook, request_hook};
use crate::rate_limiter::RateLimiter;
use crate::server::layers::StepProbe;
use crate::server::pipeline::testing::{policy, runtime_with};
use crate::server::route_table::{NewRoute, RouteFamily};
use crate::{
    ApiKeyConfig, AuthorizationConfig, Handler, HandlerResult, JwtConfig, LifecycleHooks, ParameterValidator,
    ProblemDetails, RateLimitConfig,
};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderValue, StatusCode};
use bytes::Bytes;
use jsonwebtoken::{EncodingKey, Header, encode, get_current_timestamp};
use serde_json::json;
use std::future::Future;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Counts its calls and does what the `params` say. It answers with the `params` when they say nothing.
#[derive(Default)]
struct Scripted {
    calls: Arc<AtomicUsize>,
    running: AtomicUsize,
    most_running: Arc<AtomicUsize>,
}

impl Handler for Scripted {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let params = request.json()?.clone();
            match params["do"].as_str() {
                Some("panic") => panic!("secret-marker"),
                Some("fail") => Err(Error::internal("secret-marker")),
                Some("stream") => {
                    let (_, chunks) = spikard_core::ByteStream::channel(NonZeroUsize::MIN);
                    Ok(HttpResponse::stream(chunks))
                }
                Some("describe") => Ok(HttpResponse::json(json!({
                    "method": request.method().as_str(),
                    "uri": request.uri().to_string(),
                    "route": request.route(),
                    "query": request.query(),
                    "cookie": request.cookie("session"),
                    "header": request.header("x-tenant").and_then(|value| value.to_str().ok()),
                    "request_id": request.request_id(),
                }))),
                Some("sleep") => {
                    let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
                    self.most_running.fetch_max(running, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(params["ms"].as_u64().unwrap_or(0))).await;
                    self.running.fetch_sub(1, Ordering::SeqCst);
                    Ok(HttpResponse::json(params))
                }
                Some("text") => Ok(HttpResponse::text("plain")),
                Some("nothing") => Ok(HttpResponse::new(StatusCode::NO_CONTENT)),
                Some("binary") => {
                    Ok(HttpResponse::new(StatusCode::OK).with_body(ResponseBody::Bytes(Bytes::from_static(&[0xff]))))
                }
                _ => Ok(HttpResponse::json(params)),
            }
        })
    }
}

fn method(name: &str) -> JsonRpcMethodInfo {
    JsonRpcMethodInfo {
        method_name: name.to_string(),
        description: None,
        params_schema: None,
        result_schema: None,
        deprecated: false,
        tags: Vec::new(),
    }
}

fn route(path: &str, name: &str) -> Route {
    Route {
        path: path.to_string(),
        jsonrpc_method: Some(method(name)),
        ..Route::default()
    }
}

/// What a test sets for the application that it calls.
struct Setup {
    route: Route,
    policy: RoutePolicy,
    default_policy: RoutePolicy,
    handler: Scripted,
    config: JsonRpcConfig,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            route: route("/pay", "pay"),
            policy: policy(),
            default_policy: policy(),
            handler: Scripted::default(),
            config: JsonRpcConfig::default(),
        }
    }
}

impl Setup {
    fn build(self) -> JsonRpcDispatcher {
        let runtime = runtime_with(self.route, Arc::new(self.handler), self.policy, StepProbe::default());
        dispatcher(vec![runtime], &self.config, self.default_policy).expect("a valid method")
    }
}

fn dispatcher(
    runtimes: Vec<RouteRuntime>,
    config: &JsonRpcConfig,
    default_policy: RoutePolicy,
) -> Result<JsonRpcDispatcher, BuildError> {
    let mut table = RouteTable::default();
    for runtime in runtimes {
        let new = NewRoute {
            family: RouteFamily::User,
            method: Some(Method::from(&runtime.route.method)),
            template: runtime.template.to_string(),
            policy: Arc::clone(&runtime.policy),
            endpoint: Endpoint::Handler(Arc::new(runtime)),
        };
        table.insert(new).expect("a valid path");
    }
    JsonRpcDispatcher::from_table(&table, config, Arc::new(default_policy))
}

fn build(routes: Vec<Route>) -> Result<JsonRpcDispatcher, BuildError> {
    let runtimes = routes
        .into_iter()
        .map(|route| runtime_with(route, Arc::new(Scripted::default()), policy(), StepProbe::default()))
        .collect();
    dispatcher(runtimes, &JsonRpcConfig::default(), policy())
}

fn call(name: &str, params: &Value, id: u16) -> Value {
    json!({"jsonrpc": "2.0", "method": name, "params": params, "id": id})
}

fn protected() -> RoutePolicy {
    let verifier = ApiKeyVerifier::new("api_key_auth", &ApiKeyConfig::from_keys(["secret"])).unwrap();
    RoutePolicy {
        api_key: Some(Arc::new(verifier)),
        ..policy()
    }
}

fn with_key() -> RequestData {
    let mut carrier = RequestData::default();
    carrier
        .headers_mut()
        .insert("x-api-key", HeaderValue::from_static("secret"));
    carrier
}

/// The answer as the client reads it. `None` when there is no body.
async fn send(dispatcher: &JsonRpcDispatcher, carrier: &RequestData, body: &Value) -> Option<Value> {
    match dispatcher.handle(&body.to_string(), carrier).await {
        JsonRpcReply::Single(answer) => Some(serde_json::to_value(answer).unwrap()),
        JsonRpcReply::Batch(answers) => Some(serde_json::to_value(answers).unwrap()),
        JsonRpcReply::NoContent => None,
    }
}

async fn answer(dispatcher: &JsonRpcDispatcher, carrier: &RequestData, body: &Value) -> Value {
    send(dispatcher, carrier, body).await.expect("an answer")
}

/// Assert the code of an error object, and that its `data` is a problem with a code of the registry.
#[track_caller]
fn assert_error(answer: &Value, code: i32, problem_code: ProblemCode) -> ProblemDetails {
    assert_eq!(answer["jsonrpc"], "2.0", "{answer}");
    assert_eq!(answer["error"]["code"], code, "{answer}");
    assert!(answer.get("result").is_none(), "{answer}");
    let problem: ProblemDetails = serde_json::from_value(answer["error"]["data"].clone()).expect("a problem");
    assert_eq!(ProblemCode::from_code(&problem.code), Some(problem_code), "{answer}");
    problem
}

#[test]
fn duplicate_method_is_a_build_error() {
    let error = build(vec![route("/a", "pay"), route("/b", "pay")])
        .err()
        .expect("an error");

    let (method, route, reason) = match error {
        BuildError::InvalidJsonRpcMethod { method, route, reason } => (method, route, reason),
        other => panic!("{other}"),
    };
    assert_eq!((method.as_str(), route.as_str()), ("pay", "GET /b"));
    assert!(reason.contains("GET /a"), "{reason}");
}

#[test]
#[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
fn a_method_that_no_call_can_reach_is_a_build_error() {
    for (path, name, text) in [
        ("/a", "", "empty"),
        ("/a", "pay now", "invalid character"),
        ("/a", "rpc.discover", "reserved"),
        ("/a/{id}", "pay", "parameters"),
        ("/a/{id:uuid}", "pay", "parameters"),
        ("/a/{*rest}", "pay", "parameters"),
    ] {
        let error = build(vec![route(path, name)]).err().expect("an error");

        assert!(
            matches!(&error, BuildError::InvalidJsonRpcMethod { reason, .. } if reason.contains(text)),
            "{path} {name}: {error}"
        );
    }
    assert!(build(vec![route("/a/{{id}}", "pay"), route("/b", "rpc_pay")]).is_ok());
}

#[test]
fn a_schema_of_the_params_that_cannot_be_compiled_is_a_build_error() {
    let mut route = route("/pay", "pay");
    route.jsonrpc_method.as_mut().unwrap().params_schema = Some(json!({"type": 1}));

    let error = build(vec![route]).err().expect("an error");

    assert!(matches!(error, BuildError::InvalidSchema { .. }), "{error}");
}

#[test]
fn openrpc_lists_exactly_the_table_methods() {
    let mut described = route("/described", "b.described");
    described.jsonrpc_method = Some(JsonRpcMethodInfo {
        description: Some("Describes".to_string()),
        params_schema: Some(json!({
            "type": "object",
            "properties": {"to": {"type": "string"}, "amount": {"type": "integer"}},
            "required": ["amount"]
        })),
        result_schema: Some(json!({"type": "boolean"})),
        deprecated: true,
        tags: vec!["money".to_string()],
        ..method("b.described")
    });
    let http_only = Route {
        path: "/http-only".to_string(),
        ..Route::default()
    };
    let dispatcher = build(vec![described, http_only, route("/plain", "a.plain")]).unwrap();

    let document = dispatcher.openrpc_document(&ServerConfig::default()).unwrap();

    let methods = document["methods"].as_array().unwrap();
    let names: Vec<_> = methods.iter().map(|method| method["name"].as_str().unwrap()).collect();
    assert_eq!(names, dispatcher.methods.keys().collect::<Vec<_>>());
    assert_eq!(names, ["a.plain", "b.described"]);
    assert_eq!(
        methods[1],
        json!({
            "name": "b.described",
            "summary": "Describes",
            "description": "Describes",
            "params": [
                {"name": "amount", "required": true, "schema": {"type": "integer"}},
                {"name": "to", "schema": {"type": "string"}}
            ],
            "result": {"name": "result", "description": "Describes", "schema": {"type": "boolean"}},
            "tags": [{"name": "money"}],
            "deprecated": true
        })
    );
}

#[test]
fn openrpc_has_the_schemas_of_the_route_when_the_method_has_none() {
    let validator = |schema: Value| Some(Arc::new(SchemaValidator::new(schema).unwrap()));
    let of_the_route = || Route {
        request_validator: validator(json!({
            "type": "object",
            "properties": {"amount": {"type": "integer"}},
            "required": ["amount"]
        })),
        response_validator: validator(json!({"type": "boolean"})),
        ..route("/a", "a")
    };
    let of_the_method = Route {
        path: "/b".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            params_schema: Some(json!({"type": "array"})),
            result_schema: Some(json!({"type": "string"})),
            ..method("b")
        }),
        ..of_the_route()
    };

    let document = build(vec![of_the_route(), of_the_method])
        .unwrap()
        .openrpc_document(&ServerConfig::default())
        .unwrap();

    let methods = &document["methods"];
    assert_eq!(
        methods[0]["params"],
        json!([{"name": "amount", "required": true, "schema": {"type": "integer"}}])
    );
    assert_eq!(methods[0]["result"]["schema"], json!({"type": "boolean"}));
    assert_eq!(methods[1]["params"][0]["schema"], json!({"type": "array"}));
    assert_eq!(methods[1]["result"]["schema"], json!({"type": "string"}));
}

#[tokio::test]
async fn params_that_are_not_an_array_or_an_object_are_an_invalid_request() {
    let setup = Setup::default();
    let calls = Arc::clone(&setup.handler.calls);
    let dispatcher = setup.build();

    for params in [json!(5), json!("text"), json!(true)] {
        let body = call("pay", &params, 7);
        let single = answer(&dispatcher, &RequestData::default(), &body).await;
        let batch = answer(&dispatcher, &RequestData::default(), &json!([body])).await;

        for answer in [&single, &batch[0]] {
            let problem = assert_error(answer, error_codes::INVALID_REQUEST, ProblemCode::JsonrpcInvalidRequest);
            assert_eq!(
                problem.detail.as_deref(),
                Some("`params` must be an array or an object")
            );
            assert_eq!(answer["id"], 7);
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_notification_gets_no_answer_even_if_it_fails() {
    let setup = Setup::default();
    let calls = Arc::clone(&setup.handler.calls);
    let dispatcher = setup.build();
    let carrier = RequestData::default();
    let notify = |name: &str, params: Value| json!({"jsonrpc": "2.0", "method": name, "params": params});

    for body in [
        notify("pay", json!({"amount": 1})),
        notify("pay", json!({"do": "fail"})),
        notify("unknown", json!({})),
        json!([notify("pay", json!([1])), notify("pay", json!([2]))]),
    ] {
        assert_eq!(send(&dispatcher, &carrier, &body).await, None, "{body}");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    let mixed = json!([notify("pay", json!([1])), call("pay", &json!([2]), 2)]);
    let answers = answer(&dispatcher, &carrier, &mixed).await;
    assert_eq!(answers, json!([{"jsonrpc": "2.0", "result": [2], "id": 2}]));
}

#[tokio::test]
async fn a_null_id_is_answered() {
    let body = json!({"jsonrpc": "2.0", "method": "pay", "params": [1], "id": null});

    let answer = answer(&Setup::default().build(), &RequestData::default(), &body).await;

    assert_eq!(answer, json!({"jsonrpc": "2.0", "result": [1], "id": null}));
}

#[tokio::test]
async fn a_body_that_is_not_json_is_a_parse_error() {
    let dispatcher = Setup::default().build();

    for body in ["", "{\"invalid json\"}", "[1,"] {
        let answer = match dispatcher.handle(body, &RequestData::default()).await {
            JsonRpcReply::Single(answer) => serde_json::to_value(answer).unwrap(),
            other => panic!("{body}: {other:?}"),
        };
        assert_error(&answer, error_codes::PARSE_ERROR, ProblemCode::BadRequest);
        assert_eq!(answer["id"], Value::Null);
    }
}

#[tokio::test]
async fn a_batch_that_is_refused_as_a_whole_gets_one_error() {
    let batch_of = |size: u16| Value::from((0..size).map(|id| call("pay", &json!({}), id)).collect::<Vec<_>>());
    let limited = JsonRpcConfig {
        max_batch_size: 2,
        ..JsonRpcConfig::default()
    };
    let disabled = JsonRpcConfig {
        enable_batch: false,
        ..JsonRpcConfig::default()
    };
    for (config, body, detail) in [
        (limited.clone(), batch_of(0), "empty"),
        (limited.clone(), batch_of(3), "the limit is 2"),
        (disabled, batch_of(1), "not enabled"),
    ] {
        let setup = Setup {
            config,
            ..Setup::default()
        };
        let calls = Arc::clone(&setup.handler.calls);

        let answer = answer(&setup.build(), &RequestData::default(), &body).await;

        let problem = assert_error(
            &answer,
            error_codes::INVALID_REQUEST,
            ProblemCode::JsonrpcInvalidRequest,
        );
        assert!(problem.detail.unwrap().contains(detail));
        assert_eq!(answer["id"], Value::Null);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    let setup = Setup {
        config: limited,
        ..Setup::default()
    };
    let answers = answer(&setup.build(), &RequestData::default(), &batch_of(2)).await;
    assert_eq!(answers.as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn mixed_batch_reports_per_item() {
    let body = json!([1, call("pay", &json!([1]), 1), {"jsonrpc": "1.0", "method": "pay", "id": 2}]);

    let answers = answer(&Setup::default().build(), &RequestData::default(), &body).await;

    for (index, id) in [(0, Value::Null), (2, json!(2))] {
        assert_error(
            &answers[index],
            error_codes::INVALID_REQUEST,
            ProblemCode::JsonrpcInvalidRequest,
        );
        assert_eq!(answers[index]["id"], id);
    }
    assert_eq!(answers[1], json!({"jsonrpc": "2.0", "result": [1], "id": 1}));
}

#[tokio::test]
async fn an_unknown_method_needs_the_credentials_of_the_server() {
    let setup = Setup {
        default_policy: protected(),
        ..Setup::default()
    };
    let dispatcher = setup.build();
    let unknown = call("rpc.discover", &json!({}), 1);

    let refused = answer(&dispatcher, &RequestData::default(), &unknown).await;
    let accepted = answer(&dispatcher, &with_key(), &json!([unknown])).await;

    assert_error(&refused, error_codes::UNAUTHORIZED, ProblemCode::Unauthorized);
    let problem = assert_error(
        &accepted[0],
        error_codes::METHOD_NOT_FOUND,
        ProblemCode::JsonrpcMethodNotFound,
    );
    assert_eq!(problem.detail.as_deref(), Some("No method has the name 'rpc.discover'"));
}

#[tokio::test]
async fn public_rpc_endpoint_does_not_expose_protected_method() {
    let setup = Setup {
        policy: protected(),
        ..Setup::default()
    };
    let calls = Arc::clone(&setup.handler.calls);
    let dispatcher = setup.build();
    let pay = call("pay", &json!({"amount": 1}), 1);

    let single = answer(&dispatcher, &RequestData::default(), &pay).await;
    let batch = answer(&dispatcher, &RequestData::default(), &json!([pay, pay])).await;

    assert_error(&single, error_codes::UNAUTHORIZED, ProblemCode::Unauthorized);
    assert_eq!(batch.as_array().map(Vec::len), Some(2));
    assert_error(&batch[1], error_codes::UNAUTHORIZED, ProblemCode::Unauthorized);
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let accepted = answer(&dispatcher, &with_key(), &pay).await;

    assert_eq!(accepted["result"], json!({"amount": 1}));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_token_and_the_roles_of_the_route_are_checked_for_each_call() {
    const SECRET: &str = "a-test-secret-that-has-32-bytes!";

    let verifier = JwtVerifier::from_config("jwt_auth", &JwtConfig::from_secret(SECRET)).unwrap();
    let setup = Setup {
        policy: RoutePolicy {
            jwt: Some(Arc::new(verifier)),
            authorization: Some(Arc::new(AuthorizationConfig {
                required_roles: vec!["admin".to_string()],
                ..AuthorizationConfig::default()
            })),
            ..policy()
        },
        ..Setup::default()
    };
    let calls = Arc::clone(&setup.handler.calls);
    let dispatcher = setup.build();
    let with_role = |role: &str| {
        let claims = json!({"sub": "user-1", "exp": get_current_timestamp() + 60, "roles": [role]});
        let key = EncodingKey::from_secret(SECRET.as_bytes()).unwrap();
        let token = encode(&Header::default(), &claims, &key).unwrap();
        let mut carrier = RequestData::default();
        carrier
            .headers_mut()
            .insert(AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
        carrier
    };
    let pay = call("pay", &json!({"amount": 1}), 1);
    let batch = json!([pay, pay]);

    for (carrier, code, problem_code) in [
        (
            RequestData::default(),
            error_codes::UNAUTHORIZED,
            ProblemCode::Unauthorized,
        ),
        (with_role("reader"), error_codes::FORBIDDEN, ProblemCode::Forbidden),
    ] {
        let single = answer(&dispatcher, &carrier, &pay).await;
        let items = answer(&dispatcher, &carrier, &batch).await;

        assert_eq!(items.as_array().map(Vec::len), Some(2));
        for refused in [&single, &items[0], &items[1]] {
            assert_error(refused, code, problem_code);
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    let single = answer(&dispatcher, &with_role("admin"), &pay).await;
    let items = answer(&dispatcher, &with_role("admin"), &batch).await;

    assert_eq!(single["result"], json!({"amount": 1}));
    assert_eq!(items[1]["result"], json!({"amount": 1}));
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn the_parameter_schema_of_the_route_does_not_apply_to_a_call() {
    let schema = json!({
        "type": "object",
        "properties": {"limit": {"type": "integer", "source": "query"}},
        "required": ["limit"]
    });
    let setup = Setup {
        route: Route {
            parameter_validator: Some(ParameterValidator::new(schema).unwrap()),
            ..route("/pay", "pay")
        },
        ..Setup::default()
    };

    let answer = answer(
        &setup.build(),
        &RequestData::default(),
        &call("pay", &json!({"amount": 1}), 1),
    )
    .await;

    assert_eq!(answer["result"], json!({"amount": 1}));
}

#[tokio::test]
async fn the_schema_checks_the_params() {
    let schema = json!({"type": "object", "required": ["amount"]});
    let of_the_route = Route {
        request_validator: Some(Arc::new(SchemaValidator::new(schema.clone()).unwrap())),
        ..route("/pay", "pay")
    };
    let mut of_the_method = Route {
        request_validator: Some(Arc::new(
            SchemaValidator::new(json!({"type": "object", "required": ["other"]})).unwrap(),
        )),
        ..route("/pay", "pay")
    };
    of_the_method.jsonrpc_method.as_mut().unwrap().params_schema = Some(schema);

    for route in [of_the_route, of_the_method] {
        let setup = Setup {
            route,
            ..Setup::default()
        };
        let calls = Arc::clone(&setup.handler.calls);
        let body = json!([
            call("pay", &json!({}), 1),
            call("pay", &json!([1]), 2),
            {"jsonrpc": "2.0", "method": "pay", "id": 3},
            call("pay", &json!({"amount": 1}), 4)
        ]);

        let answers = answer(&setup.build(), &RequestData::default(), &body).await;

        for index in 0..3 {
            let problem = assert_error(
                &answers[index],
                error_codes::INVALID_PARAMS,
                ProblemCode::ValidationError,
            );
            assert!(!problem.errors.is_empty());
        }
        assert_eq!(answers[3]["result"], json!({"amount": 1}));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn internal_error_has_no_exception_text() {
    let carrier = RequestData::builder(Method::POST, Uri::from_static("/rpc"))
        .request_id("req-1")
        .build();
    let body = json!([
        call("pay", &json!({"do": "panic"}), 1),
        call("pay", &json!({"do": "fail"}), 2),
        call("pay", &json!({"do": "stream"}), 3),
        call("pay", &json!({"amount": 1}), 4)
    ]);

    let answers = answer(&Setup::default().build(), &carrier, &body).await;

    for index in 0..3 {
        let problem = assert_error(
            &answers[index],
            error_codes::INTERNAL_ERROR,
            ProblemCode::InternalServerError,
        );
        assert_eq!(problem.extensions["request_id"], "req-1");
    }
    assert!(!answers.to_string().contains("secret-marker"));
    assert!(!answers.to_string().contains("stream"));
    assert_eq!(answers[3]["result"], json!({"amount": 1}));
}

#[tokio::test]
async fn the_body_of_an_answer_becomes_the_result() {
    let body = json!([
        call("pay", &json!({"do": "text"}), 1),
        call("pay", &json!({"do": "nothing"}), 2),
        call("pay", &json!({"do": "binary"}), 3),
        {"jsonrpc": "2.0", "method": "pay", "id": 4}
    ]);

    let answers = answer(&Setup::default().build(), &RequestData::default(), &body).await;

    let results: Vec<_> = (0..4).map(|index| answers[index]["result"].clone()).collect();
    assert_eq!(
        results,
        [json!("plain"), Value::Null, json!("[binary data]"), Value::Null]
    );
}

#[tokio::test]
async fn a_call_is_a_request_to_its_route_with_the_context_of_the_carrier() {
    let mut carrier = RequestData::builder(Method::POST, Uri::from_static("/rpc?page=2"))
        .query(
            json!({"page": 2}),
            std::iter::once(("page".to_string(), vec!["2".to_string()])).collect(),
        )
        .cookies(std::iter::once(("session".to_string(), "s1".to_string())).collect())
        .request_id("req-1")
        .build();
    carrier
        .headers_mut()
        .insert("x-tenant", HeaderValue::from_static("acme"));

    let answer = answer(
        &Setup::default().build(),
        &carrier,
        &call("pay", &json!({"do": "describe"}), 1),
    )
    .await;

    assert_eq!(
        answer["result"],
        json!({
            "method": "GET",
            "uri": "/pay?page=2",
            "route": "/pay",
            "query": {"page": 2},
            "cookie": "s1",
            "header": "acme",
            "request_id": "req-1"
        })
    );
}

#[tokio::test(start_paused = true)]
async fn the_calls_of_a_batch_overlap_and_keep_their_order() {
    let setup = Setup::default();
    let most_running = Arc::clone(&setup.handler.most_running);
    let calls: Vec<_> = (0..20)
        .map(|id| call("pay", &json!({"do": "sleep", "ms": 100 - id}), id))
        .collect();

    let answers = answer(&setup.build(), &RequestData::default(), &Value::from(calls)).await;

    let ids: Vec<_> = answers.as_array().unwrap().iter().map(|answer| &answer["id"]).collect();
    assert_eq!(ids, (0..20_u16).collect::<Vec<_>>());
    assert_eq!(most_running.load(Ordering::SeqCst), MAX_CONCURRENT_CALLS);
}

type Reported = Arc<Mutex<Vec<StatusCode>>>;

/// A hook that records the status of each failure.
fn record(reported: &Reported) -> Arc<dyn ErrorHook> {
    let reported = Arc::clone(reported);
    error_hook("record", move |_code, response| {
        reported.lock().unwrap().push(response.status());
        async move { Ok(response) }
    })
}

#[tokio::test]
async fn the_status_of_an_answer_decides_between_result_and_error() {
    let reported = Reported::default();
    let respond = request_hook("answer", |request| async move {
        let status = request.json().ok().and_then(|params| params["status"].as_u64());
        let status = status.map(|status| StatusCode::from_u16(status.try_into().unwrap()).unwrap());
        Ok(status.map_or_else(
            || HookOutcome::Continue(request),
            |status| HookOutcome::Respond(HttpResponse::json(json!("the answer")).with_status(status)),
        ))
    });
    let hooks = LifecycleHooks::builder()
        .pre_handler(respond)
        .on_error(record(&reported));
    let setup = Setup {
        policy: RoutePolicy {
            hooks: Arc::new(hooks.build()),
            ..policy()
        },
        ..Setup::default()
    };
    let calls = Arc::clone(&setup.handler.calls);
    let pay = |status: u16| call("pay", &json!({"status": status}), status);
    let batch = json!([pay(202), pay(400), pay(401), pay(403), pay(404), pay(409), pay(503)]);

    let answers = answer(&setup.build(), &RequestData::default(), &batch).await;

    assert_eq!(answers[0]["result"], "the answer");
    for (index, code, problem_code) in [
        (1, error_codes::INVALID_PARAMS, ProblemCode::BadRequest),
        (2, error_codes::UNAUTHORIZED, ProblemCode::Unauthorized),
        (3, error_codes::FORBIDDEN, ProblemCode::Forbidden),
        (4, error_codes::NOT_FOUND, ProblemCode::NotFound),
        (5, error_codes::SERVER_ERROR, ProblemCode::Conflict),
    ] {
        let problem = assert_error(&answers[index], code, problem_code);
        assert_eq!(problem.extensions["body"], "the answer");
    }
    let problem = assert_error(&answers[6], error_codes::SERVER_ERROR, ProblemCode::ServiceUnavailable);
    assert!(!problem.extensions.contains_key("body"));
    assert_eq!(*reported.lock().unwrap(), [StatusCode::SERVICE_UNAVAILABLE]);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_error_hooks_run_for_each_call_that_fails() {
    let reported = Reported::default();
    let hooks = Arc::new(LifecycleHooks::builder().on_error(record(&reported)).build());
    let limit = RateLimitConfig {
        requests: 2,
        ..RateLimitConfig::default()
    };
    let schema = json!({"type": "object", "required": ["amount"]});
    let setup = Setup {
        route: Route {
            request_validator: Some(Arc::new(SchemaValidator::new(schema).unwrap())),
            ..route("/pay", "pay")
        },
        policy: RoutePolicy {
            hooks: Arc::clone(&hooks),
            rate_limit: Some(Arc::new(RateLimiter::from_config("rate_limit", &limit).unwrap())),
            ..protected()
        },
        default_policy: RoutePolicy { hooks, ..policy() },
        ..Setup::default()
    };
    let dispatcher = setup.build();
    let invalid = call("pay", &json!({}), 1);

    answer(&dispatcher, &RequestData::default(), &invalid).await;
    answer(&dispatcher, &with_key(), &invalid).await;
    let limited = answer(&dispatcher, &with_key(), &invalid).await;
    answer(&dispatcher, &with_key(), &call("unknown", &json!({}), 1)).await;

    let problem = assert_error(&limited, error_codes::RATE_LIMITED, ProblemCode::RateLimited);
    assert!(
        problem.extensions["retry_after"]
            .as_u64()
            .is_some_and(|seconds| seconds > 0)
    );
    assert_eq!(
        *reported.lock().unwrap(),
        [StatusCode::UNAUTHORIZED, StatusCode::UNPROCESSABLE_ENTITY]
    );
}

#[tokio::test]
async fn a_panic_in_an_error_hook_does_not_end_the_batch() {
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let panics = error_hook("panics", move |_code, response| {
        let counted = Arc::clone(&counted);
        async move {
            assert!(counted.fetch_add(1, Ordering::SeqCst) > 0, "secret-marker");
            Ok(response)
        }
    });
    let setup = Setup {
        policy: RoutePolicy {
            hooks: Arc::new(LifecycleHooks::builder().on_error(panics).build()),
            ..policy()
        },
        ..Setup::default()
    };
    let batch = json!([call("pay", &json!({"do": "fail"}), 1), call("pay", &json!([2]), 2)]);

    let answers = answer(&setup.build(), &RequestData::default(), &batch).await;

    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_error(
        &answers[0],
        error_codes::INTERNAL_ERROR,
        ProblemCode::InternalServerError,
    );
    assert!(!answers.to_string().contains("secret-marker"));
    assert_eq!(answers[1], json!({"jsonrpc": "2.0", "result": [2], "id": 2}));
}

#[tokio::test]
async fn the_rate_limit_of_the_route_counts_each_item_of_a_batch() {
    let config = RateLimitConfig {
        requests: 1,
        ..RateLimitConfig::default()
    };
    let setup = Setup {
        policy: RoutePolicy {
            rate_limit: Some(Arc::new(RateLimiter::from_config("rate_limit", &config).unwrap())),
            ..policy()
        },
        ..Setup::default()
    };
    let calls = Arc::clone(&setup.handler.calls);
    let batch = json!([call("pay", &json!([1]), 1), call("pay", &json!([2]), 2)]);

    let answers = answer(&setup.build(), &RequestData::default(), &batch).await;

    assert_eq!(answers[0]["result"], json!([1]));
    assert_error(&answers[1], error_codes::RATE_LIMITED, ProblemCode::RateLimited);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failure_of_the_server_is_reported_to_the_carrier() {
    for (params, reported) in [(json!({"do": "fail"}), true), (json!({"do": "text"}), false)] {
        let mut carrier = RequestData::default();
        let report = FailureReport::default();
        carrier.extensions_mut().insert(report.clone());

        answer(&Setup::default().build(), &carrier, &call("pay", &params, 1)).await;

        assert_eq!(format!("{report:?}").contains("true"), reported, "{report:?}");
    }
}
