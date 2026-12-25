//! Allocations of six canonical requests, compared with the budget in `allocation_budget.json`.
//!
//! Any difference fails: an increase is a regression, and a decrease must be recorded or the next
//! increase would hide behind it. `mise run bench:allocations:update` measures the budget again.
//!
//! The allocation counter covers the process, so this binary holds one test. The numbers depend on the
//! target, the Cargo features and the release profile of the build, so measure through the mise tasks,
//! which select the same packages as `mise run rust:test`.

#[path = "../../spikard-core/tests/common/counting_allocator.rs"]
mod counting_allocator;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode, header};
use bytes::Bytes;
use counting_allocator::{Allocations, measure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use spikard_http::{
    Handler, HandlerResult, Method, ParameterValidator, RequestData, Route, SchemaValidator, Server, ServerConfig,
};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::hint::black_box;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use tokio::runtime::{Builder, Runtime};
use tower::ServiceExt;

const KB: usize = 1_024;

/// Requests per case before measuring, so that lazily built state exists.
const WARM_UP: usize = 8;

/// The lowest of these is reported. Some requests pay for state that later ones share, and the test
/// harness has a thread of its own; what every request allocates is in the lowest too.
const ROUNDS: usize = 32;

/// Set by `mise run bench:allocations:update`: write the budget, measured at this commit.
const UPDATE_COMMIT: &str = "ALLOCATION_BUDGET_COMMIT";

type Measurements = BTreeMap<String, Allocations>;

type Reply = fn(&RequestData) -> Response<Body>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    /// The commit whose sources were measured.
    commit: String,
    requests: Measurements,
}

struct Case {
    name: &'static str,
    target: String,
    body: Option<Value>,
    /// The JSON the handler answers with, or `None` for plain text.
    reply: Option<Value>,
    /// The target and body of a request that validation must refuse, if the route validates.
    refused: Option<(String, Option<Value>)>,
}

/// Answers with what `reply` makes of the request.
struct ReplyHandler {
    reply: Reply,
}

impl Handler for ReplyHandler {
    fn call(
        &self,
        _request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok((self.reply)(&request_data)) })
    }
}

fn text_reply(_request: &RequestData) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("Hello, World!"))
        .expect("the response is valid")
}

fn json_reply(value: &impl Serialize) -> Response<Body> {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(serde_json::to_vec(value).expect("the reply serializes")))
        .expect("the response is valid")
}

#[derive(Serialize)]
struct Greeting {
    message: &'static str,
    active: bool,
    score: f64,
}

fn greeting_reply(_request: &RequestData) -> Response<Body> {
    json_reply(&Greeting {
        message: "Hello, World!",
        active: true,
        score: 98.5,
    })
}

fn parameters_reply(request: &RequestData) -> Response<Body> {
    json_reply(
        request
            .validated_params
            .as_deref()
            .expect("the route validates parameters"),
    )
}

fn body_reply(request: &RequestData) -> Response<Body> {
    json_reply(&*request.body)
}

/// The schema of a route in the benchmark workloads, which measure the same requests over HTTP.
fn workload_schema(route: &str, kind: &str) -> Value {
    let workloads: Value = serde_json::from_str(include_str!("../../../testing_data/bench/workloads.json"))
        .expect("the workload file is JSON");
    let schema = workloads["routes"]
        .as_array()
        .and_then(|routes| routes.iter().find(|candidate| candidate["id"] == route))
        .and_then(|found| found.get(kind));
    schema
        .unwrap_or_else(|| panic!("workload route {route} has no {kind}"))
        .clone()
}

fn build_router() -> Router {
    let route = |method, path: &str| Route {
        method,
        path: path.to_string(),
        handler_name: path.to_string(),
        ..Route::default()
    };
    let parameters = |schema| Some(ParameterValidator::new(schema).expect("the parameter schema compiles"));
    let path_schema = json!({
        "type": "object",
        "required": ["user_id", "order_id"],
        "properties": {
            "user_id": { "type": "integer", "minimum": 1, "source": "path" },
            "order_id": { "type": "string", "format": "uuid", "source": "path" }
        }
    });
    let body_validator = SchemaValidator::new(workload_schema("validated", "request_schema"));

    let routes: [(Route, Reply); 5] = [
        (route(Method::Get, "/plain-text"), text_reply),
        (route(Method::Get, "/json"), greeting_reply),
        (
            Route {
                parameter_validator: parameters(path_schema),
                ..route(Method::Get, "/users/{user_id}/orders/{order_id}")
            },
            parameters_reply,
        ),
        (
            Route {
                parameter_validator: parameters(workload_schema("query-15", "parameter_schema")),
                ..route(Method::Get, "/query")
            },
            parameters_reply,
        ),
        (
            Route {
                request_validator: Some(Arc::new(body_validator.expect("the body schema compiles"))),
                expects_json_body: true,
                ..route(Method::Post, "/validated")
            },
            body_reply,
        ),
    ];
    let routes = routes
        .into_iter()
        .map(|(route, reply)| (route, Arc::new(ReplyHandler { reply }) as Arc<dyn Handler>))
        .collect();
    Server::with_handlers(ServerConfig::default(), routes).expect("the routes are valid")
}

fn query_case() -> Case {
    let target = |limit: usize| {
        format!(
            "/query?page=1&limit={limit}&search=term%201&category=books&sort=price&order=desc&price_min=1.5\
             &price_max=99.5&rating=4&in_stock=true&featured=false&brand=acme&color=blue\
             &session=6f1c2f0a-9d3e-4b52-8a41-000000000001&since=2026-01-31"
        )
    };
    Case {
        name: "query_parameters_15",
        target: target(20),
        body: None,
        reply: Some(json!({
            "page": 1, "limit": 20, "search": "term 1", "category": "books", "sort": "price", "order": "desc",
            "price_min": 1.5, "price_max": 99.5, "rating": 4, "in_stock": true, "featured": false,
            "brand": "acme", "color": "blue", "session": "6f1c2f0a-9d3e-4b52-8a41-000000000001",
            "since": "2026-01-31"
        })),
        refused: Some((target(101), None)),
    }
}

/// A request whose body serializes to at least `min_bytes`, and to at most one item more.
fn validated_case(name: &'static str, min_bytes: usize) -> Case {
    let mut items = Vec::new();
    let mut item_bytes = 0;
    while item_bytes < min_bytes {
        let item = json!({ "sku": format!("SKU-1-{}", items.len()), "quantity": 2, "price": 19.99, "in_stock": true });
        item_bytes += item.to_string().len();
        items.push(item);
    }
    let body = json!({ "id": 1, "items": items });
    let mut refused = body.clone();
    refused["id"] = json!("one");
    Case {
        name,
        target: "/validated".to_string(),
        body: Some(body.clone()),
        reply: Some(body),
        refused: Some(("/validated".to_string(), Some(refused))),
    }
}

fn cases() -> [Case; 6] {
    let order_id = "6f1c2f0a-9d3e-4b52-8a41-000000000001";
    [
        Case {
            name: "plain_text_get",
            target: "/plain-text".to_string(),
            body: None,
            reply: None,
            refused: None,
        },
        Case {
            name: "json_get",
            target: "/json".to_string(),
            body: None,
            reply: Some(json!({ "message": "Hello, World!", "active": true, "score": 98.5 })),
            refused: None,
        },
        Case {
            name: "path_parameters",
            target: format!("/users/7/orders/{order_id}"),
            body: None,
            reply: Some(json!({ "user_id": 7, "order_id": order_id })),
            refused: Some((format!("/users/seven/orders/{order_id}"), None)),
        },
        query_case(),
        validated_case("validated_json_post_1kb", KB),
        validated_case("validated_json_post_100kb", 100 * KB),
    ]
}

fn build_request(target: &str, body: Option<&Value>) -> Request<Body> {
    let request = Request::builder().uri(target);
    match body {
        None => request.body(Body::empty()),
        Some(body) => request
            .method("POST")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
    }
    .expect("the request is valid")
}

fn send(runtime: &Runtime, router: Router, request: Request<Body>) -> (StatusCode, Bytes) {
    runtime.block_on(async {
        let response = router.oneshot(request).await.expect("the router is infallible");
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await;
        (status, body.expect("the response body is buffered"))
    })
}

/// Checks that the case exercises what its name says, then returns what one request allocates. Building
/// the request and cloning the router are not counted.
fn measure_case(runtime: &Runtime, router: &Router, case: &Case) -> Allocations {
    let check = |(status, body): (StatusCode, Bytes)| {
        assert_eq!(status, StatusCode::OK, "{}: {body:?}", case.name);
        match &case.reply {
            None => assert_eq!(&body[..], b"Hello, World!", "{}", case.name),
            Some(reply) => {
                let body: Value = serde_json::from_slice(&body).expect("the reply is JSON");
                assert_eq!(body, *reply, "{}", case.name);
            }
        }
    };
    if let Some((target, body)) = &case.refused {
        let (status, body) = send(runtime, router.clone(), build_request(target, body.as_ref()));
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{}: {body:?}", case.name);
    }
    for _ in 0..WARM_UP {
        check(send(
            runtime,
            router.clone(),
            build_request(&case.target, case.body.as_ref()),
        ));
    }
    (0..ROUNDS)
        .map(|_| {
            let request = build_request(&case.target, case.body.as_ref());
            let router = router.clone();
            let (response, allocations) = measure(|| send(runtime, router, request));
            check(response);
            allocations
        })
        .min()
        .expect("there is at least one round")
}

/// Says how the measurements differ from the budget; empty only if both hold the same requests and numbers.
fn differences(budget: &Measurements, measured: &Measurements) -> Vec<String> {
    let names: BTreeSet<&String> = budget.keys().chain(measured.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| match (budget.get(name), measured.get(name)) {
            (Some(budget), Some(measured)) if budget == measured => None,
            (Some(budget), Some(measured)) => {
                let advice = if measured.count > budget.count || measured.bytes > budget.bytes {
                    "over budget"
                } else {
                    "under budget: lower it with `mise run bench:allocations:update`"
                };
                Some(format!("{name}: {measured:?}, budget {budget:?}: {advice}"))
            }
            (None, _) => Some(format!("{name}: not in the budget")),
            (_, None) => Some(format!("{name}: in the budget but not measured")),
        })
        .collect()
}

/// The gate below is worthless if the counter or the comparison misses a difference.
fn assert_the_gate_works() {
    let (_, allocations) = measure(|| black_box(Vec::<u8>::with_capacity(black_box(KB))));
    assert!(
        allocations.count >= 1 && allocations.bytes >= KB as u64,
        "the counter missed an allocation: {allocations:?}"
    );

    let measurements = |count, bytes| Measurements::from([("request".to_string(), Allocations { count, bytes })]);
    let budget = measurements(10, 100);
    assert!(differences(&budget, &budget).is_empty());
    for (count, bytes, advice) in [
        (11, 100, "over budget"),
        (10, 101, "over budget"),
        (9, 101, "over budget"),
        (9, 100, "under budget"),
        (10, 99, "under budget"),
    ] {
        let found = differences(&budget, &measurements(count, bytes));
        assert!(found.len() == 1 && found[0].contains(advice), "{found:?}");
    }
    assert_eq!(differences(&budget, &Measurements::new()).len(), 1);
    assert_eq!(differences(&Measurements::new(), &budget).len(), 1);
}

fn budget_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/allocation_budget.json")
}

fn assert_commit(commit: &str) {
    assert!(
        commit.len() == 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "the budget must name the full commit it was measured at, not {commit:?}"
    );
}

#[test]
#[cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64", not(debug_assertions))),
    ignore = "the budget holds for release builds on x86_64 Linux"
)]
fn requests_allocate_what_the_budget_allows() {
    assert_the_gate_works();

    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the runtime starts");
    let router = build_router();
    let measured: Measurements = cases()
        .iter()
        .map(|case| (case.name.to_string(), measure_case(&runtime, &router, case)))
        .collect();
    assert_eq!(measured.len(), 6, "two cases share a name");

    // Unlike `println!`, this shows when the test passes. ~keep
    let mut stderr = std::io::stderr();
    for (name, Allocations { count, bytes }) in &measured {
        writeln!(stderr, "{name}: {count} allocations, {bytes} bytes").expect("stderr is writable");
    }

    if let Ok(commit) = std::env::var(UPDATE_COMMIT) {
        assert_commit(&commit);
        let budget = Budget {
            commit,
            requests: measured,
        };
        let text = serde_json::to_string_pretty(&budget).expect("the budget serializes");
        std::fs::write(budget_path(), text + "\n").expect("the budget file is writable");
        return;
    }

    let text = std::fs::read_to_string(budget_path())
        .expect("there is no budget file; create it with `mise run bench:allocations:update`");
    let budget: Budget = serde_json::from_str(&text).expect("the budget file has the expected shape");
    assert_commit(&budget.commit);
    let differences = differences(&budget.requests, &measured);
    assert!(
        differences.is_empty(),
        "allocations differ from the budget measured at {}:\n{}",
        budget.commit,
        differences.join("\n")
    );
}
