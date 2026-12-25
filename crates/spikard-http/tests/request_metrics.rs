//! What a recorder receives for a known sequence of requests.
//!
//! The recorder belongs to the thread of the test, and the test runtime uses only that thread.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use metrics::{
    Counter, CounterFn, Gauge, GaugeFn, Histogram, HistogramFn, Key, KeyName, Metadata, Recorder, SharedString, Unit,
    set_default_local_recorder,
};
use serde_json::json;
use spikard_http::telemetry::names::{self, MetricName};
use spikard_http::{
    Handler, HandlerResult, HttpResponse, JsonRpcConfig, JsonRpcMethodInfo, RateLimitConfig, RateLimitKey, RequestData,
    Route, RouteMetadata, RouterBuilder, ServerConfig, SseContext, SseEvent, SseEventProducer, SseRoute,
};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tower::ServiceExt;

/// Every value that one series received. A gauge has its changes.
#[derive(Debug, Default)]
struct Values(Mutex<Vec<f64>>);

impl Values {
    fn push(&self, value: f64) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(value);
    }

    fn get(&self) -> Vec<f64> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl CounterFn for Values {
    fn increment(&self, value: u64) {
        self.push(f64::from(u32::try_from(value).expect("a small count")));
    }

    fn absolute(&self, _value: u64) {
        panic!("the server counts in steps");
    }
}

impl GaugeFn for Values {
    fn increment(&self, value: f64) {
        self.push(value);
    }

    fn decrement(&self, value: f64) {
        self.push(-value);
    }

    fn set(&self, _value: f64) {
        panic!("two applications can have the same gauge, so the server only changes it");
    }
}

impl HistogramFn for Values {
    fn record(&self, value: f64) {
        self.push(value);
    }
}

/// The name of a metric and its labels
type SeriesId = (String, BTreeMap<String, String>);

#[derive(Debug, Default)]
struct TestRecorder {
    series: Mutex<BTreeMap<SeriesId, Arc<Values>>>,
    registrations: AtomicUsize,
    descriptions: Mutex<BTreeMap<String, Option<Unit>>>,
}

impl TestRecorder {
    fn register(&self, key: &Key) -> Arc<Values> {
        self.registrations.fetch_add(1, Ordering::Relaxed);
        let labels = key
            .labels()
            .map(|label| (label.key().to_string(), label.value().to_string()))
            .collect();
        let mut series = self.series.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(series.entry((key.name().to_string(), labels)).or_default())
    }

    fn describe(&self, name: &KeyName, unit: Option<Unit>) {
        self.descriptions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.as_str().to_string(), unit);
    }

    fn registrations(&self) -> usize {
        self.registrations.load(Ordering::Relaxed)
    }

    /// The series of `metric` that have values, by their label values in the order of `metric.labels`.
    fn values(&self, metric: MetricName) -> BTreeMap<String, Vec<f64>> {
        let series = self.series.lock().unwrap_or_else(PoisonError::into_inner);
        series
            .iter()
            .filter(|((name, _), values)| name == metric.name && !values.get().is_empty())
            .map(|((_, labels), values)| {
                assert_eq!(labels.len(), metric.labels.len(), "{}: {labels:?}", metric.name);
                let labels: Vec<_> = metric.labels.iter().map(|label| labels[*label].as_str()).collect();
                (labels.join(" "), values.get())
            })
            .collect()
    }

    fn sums(&self, metric: MetricName) -> BTreeMap<String, f64> {
        let values = self.values(metric).into_iter();
        values
            .map(|(labels, values)| (labels, values.iter().sum::<f64>()))
            .collect()
    }

    /// Wait until every gauge of `metric` is back at zero.
    async fn drained(&self, metric: MetricName) {
        let drained = async {
            while self.sums(metric).values().any(|sum| sum.abs() > f64::EPSILON) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), drained)
            .await
            .unwrap_or_else(|_| panic!("{}: {:?}", metric.name, self.sums(metric)));
    }
}

impl Recorder for TestRecorder {
    fn describe_counter(&self, key: KeyName, unit: Option<Unit>, _description: SharedString) {
        self.describe(&key, unit);
    }

    fn describe_gauge(&self, key: KeyName, unit: Option<Unit>, _description: SharedString) {
        self.describe(&key, unit);
    }

    fn describe_histogram(&self, key: KeyName, unit: Option<Unit>, _description: SharedString) {
        self.describe(&key, unit);
    }

    fn register_counter(&self, key: &Key, _metadata: &Metadata<'_>) -> Counter {
        Counter::from_arc(self.register(key))
    }

    fn register_gauge(&self, key: &Key, _metadata: &Metadata<'_>) -> Gauge {
        Gauge::from_arc(self.register(key))
    }

    fn register_histogram(&self, key: &Key, _metadata: &Metadata<'_>) -> Histogram {
        Histogram::from_arc(self.register(key))
    }
}

/// Answers with two bytes.
struct Answer;

impl Handler for Answer {
    fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async { Ok(HttpResponse::text("ok")) })
    }
}

/// Sends one event, and then nothing until the client is gone.
struct OneEvent {
    is_sent: bool,
}

impl SseEventProducer for OneEvent {
    async fn next_event(&mut self) -> Option<SseEvent> {
        if std::mem::replace(&mut self.is_sent, true) {
            std::future::pending::<()>().await;
        }
        Some(SseEvent::new(json!("event")))
    }
}

/// An application with `GET /users/{id}`, `POST /upload`, which is a JSON-RPC method too, and the event stream `/events`.
fn router(config: ServerConfig) -> Router {
    let read = Route {
        path: "/users/{id}".to_string(),
        ..Route::default()
    };
    let upload = Route {
        method: "POST".parse().expect("a method"),
        path: "/upload".to_string(),
        jsonrpc_method: Some(JsonRpcMethodInfo {
            method_name: "upload".to_string(),
            description: None,
            params_schema: None,
            result_schema: None,
            deprecated: false,
            tags: Vec::new(),
        }),
        ..Route::default()
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(read, RouteMetadata::default(), Arc::new(Answer))
        .and_then(|builder| builder.route(upload, RouteMetadata::default(), Arc::new(Answer)))
        .expect("valid paths")
        .sse(SseRoute::new("/events", |_: SseContext| async {
            Ok(OneEvent { is_sent: false })
        }));
    builder.build().expect("valid settings").into_router()
}

fn limited(requests: u32) -> ServerConfig {
    ServerConfig {
        rate_limit: Some(
            RateLimitConfig::per_period(requests, Duration::from_secs(3600)).with_key(RateLimitKey::Global),
        ),
        ..ServerConfig::default()
    }
}

async fn send(router: &Router, request: Request<Body>) -> Response {
    router.clone().oneshot(request).await.expect("the router cannot fail")
}

fn get(uri: &str) -> Request<Body> {
    Request::get(uri).body(Body::empty()).expect("a valid request")
}

/// Send a `GET` request and read the response to its end.
async fn status_of(router: &Router, uri: &str) -> StatusCode {
    let response = send(router, get(uri)).await;
    let status = response.status();
    to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    status
}

fn labelled<T, const N: usize>(series: [(&str, T); N]) -> BTreeMap<String, T> {
    series
        .into_iter()
        .map(|(labels, value)| (labels.to_string(), value))
        .collect()
}

#[tokio::test]
async fn known_sequence() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(limited(4));

    let mut statuses = Vec::new();
    for uri in ["/users/1", "/users/2", "/users/3", "/unknown", "/users/4"] {
        statuses.push(status_of(&router, uri).await.as_u16());
    }

    assert_eq!(statuses, [200, 200, 200, 404, 429]);
    let answered = [
        ("GET /users/{id} 2xx 200", 3_u8),
        ("GET _unmatched 4xx 404", 1),
        ("GET /users/{id} 4xx 429", 1),
    ];
    assert_eq!(
        recorder.sums(names::REQUESTS),
        labelled(answered.map(|(labels, count)| (labels, f64::from(count))))
    );
    let durations = recorder.values(names::REQUEST_DURATION);
    assert!(
        durations
            .values()
            .flatten()
            .all(|seconds| (0.0..60.0).contains(seconds))
    );
    let counts = durations
        .into_iter()
        .map(|(labels, seconds)| (labels, seconds.len()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        counts,
        labelled(answered.map(|(labels, count)| (labels, usize::from(count))))
    );
    assert_eq!(
        recorder.sums(names::RATE_LIMIT_REJECTIONS),
        labelled([("/users/{id}", 1.0)])
    );
    assert_eq!(
        recorder.values(names::ACTIVE_REQUESTS),
        labelled([("GET", [1.0, -1.0].repeat(5))])
    );
}

#[tokio::test]
async fn two_unknown_paths_share_one_series() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(ServerConfig::default());

    for uri in ["/unknown", "/unknown/too"] {
        assert_eq!(status_of(&router, uri).await, StatusCode::NOT_FOUND);
    }

    assert_eq!(
        recorder.sums(names::REQUESTS),
        labelled([("GET _unmatched 4xx 404", 2.0)])
    );
}

#[tokio::test]
async fn an_unknown_method_has_a_fixed_label() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(ServerConfig::default());
    let request = Request::builder()
        .method("PURGE")
        .uri("/unknown")
        .body(Body::empty())
        .expect("a valid request");

    send(&router, request).await;

    assert_eq!(
        recorder.sums(names::REQUESTS),
        labelled([("_OTHER _unmatched 4xx 404", 1.0)])
    );
}

#[tokio::test]
async fn the_sizes_are_those_of_the_bodies() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(ServerConfig::default());
    let request = Request::post("/upload")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from("12345"))
        .expect("a valid request");

    let response = send(&router, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(recorder.values(names::RESPONSE_BODY_SIZE).is_empty());
    to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body reads");
    status_of(&router, "/users/1").await;

    assert_eq!(
        recorder.values(names::REQUEST_BODY_SIZE),
        labelled([("POST /upload 2xx", vec![5.0]), ("GET /users/{id} 2xx", vec![0.0])])
    );
    assert_eq!(
        recorder.values(names::RESPONSE_BODY_SIZE),
        labelled([("POST /upload 2xx", vec![2.0]), ("GET /users/{id} 2xx", vec![2.0])])
    );
}

#[tokio::test]
async fn sse_stream_gauge_returns_to_zero() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(ServerConfig::default());

    let mut response = send(&router, get("/events")).await;
    let first = response.body_mut().frame().await.expect("an event");
    assert!(first.is_ok_and(|frame| frame.is_data()));
    assert_eq!(recorder.sums(names::ACTIVE_STREAMS), labelled([("/events sse", 1.0)]));
    assert_eq!(recorder.sums(names::ACTIVE_REQUESTS), labelled([("GET", 0.0)]));

    drop(response);
    recorder.drained(names::ACTIVE_STREAMS).await;
}

/// The token of the HTTP request pays for the first call of the batch.
#[tokio::test]
async fn each_refused_call_of_a_batch_counts() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(ServerConfig {
        jsonrpc: Some(JsonRpcConfig::default()),
        ..limited(1)
    });
    let call = json!({"jsonrpc": "2.0", "method": "upload", "id": 1});
    let request = Request::post("/rpc")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(json!([call, call, call]).to_string()))
        .expect("a valid request");

    let response = send(&router, request).await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(recorder.sums(names::RATE_LIMIT_REJECTIONS), labelled([("/rpc", 2.0)]));
}

#[tokio::test]
async fn no_registration_at_request_time() {
    let router = router(limited(1));
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);

    for status in [StatusCode::OK, StatusCode::TOO_MANY_REQUESTS] {
        assert_eq!(status_of(&router, "/users/1").await, status);
    }

    assert_eq!(recorder.registrations(), 0);
}

#[tokio::test]
async fn a_series_is_registered_once() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let router = router(ServerConfig::default());

    status_of(&router, "/users/1").await;
    let registrations = recorder.registrations();
    status_of(&router, "/users/2").await;

    assert!(registrations > 0);
    assert_eq!(recorder.registrations(), registrations);
}

#[tokio::test]
async fn the_recorder_learns_the_unit_of_every_metric() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let _router = router(limited(1));

    let descriptions = recorder.descriptions.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(descriptions.len(), names::METRICS.len());
    assert_eq!(descriptions[names::REQUEST_DURATION.name], Some(Unit::Seconds));
    assert_eq!(descriptions[names::REQUEST_BODY_SIZE.name], Some(Unit::Bytes));
    assert_eq!(descriptions[names::REQUESTS.name], Some(Unit::Count));
    drop(descriptions);
}

/// A dashboard can tell a route that refused nothing from one that has no limit.
#[tokio::test]
async fn a_rate_limit_starts_with_a_count_of_zero() {
    let recorder = TestRecorder::default();
    let _guard = set_default_local_recorder(&recorder);
    let _router = router(limited(1));

    let labels = BTreeMap::from([(names::HTTP_ROUTE.name.to_string(), "/users/{id}".to_string())]);
    let id = (names::RATE_LIMIT_REJECTIONS.name.to_string(), labels);
    let series = recorder.series.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(series.get(&id).is_some_and(|values| values.get().is_empty()));
    drop(series);
}
