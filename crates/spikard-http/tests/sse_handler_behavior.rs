//! What the endpoint of a server-sent events route does with its factory and its schemas.

#[path = "common/log_capture.rs"]
mod log_capture;
#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, Response, StatusCode};
use log_capture::CapturedLogs;
use problems::read_problem;
use serde_json::{Value, json};
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    AsyncApiError, ChannelSchemas, Error, ProblemDetails, ServerConfig, SseContext, SseEvent, SseEventProducer,
    SseProducerFactory, SseRoute,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::time::timeout;
use tower::ServiceExt;
use tracing::Level;

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

const WAIT_LIMIT: Duration = Duration::from_secs(10);

fn router(route: SseRoute<impl SseProducerFactory>) -> Router {
    let mut builder = RouterBuilder::new(ServerConfig::default());
    builder.sse(route);
    builder.build().expect("a valid application").into_router()
}

async fn get_events(router: Router) -> Response<Body> {
    let request = Request::get("/events").body(Body::empty()).expect("a valid request");
    router.oneshot(request).await.expect("the router is infallible")
}

async fn read_all(response: Response<Body>) -> String {
    let body = timeout(WAIT_LIMIT, to_bytes(response.into_body(), usize::MAX))
        .await
        .expect("the stream ends in time")
        .expect("the stream ends without an error");
    String::from_utf8(body.to_vec()).expect("a text stream")
}

/// Sends the values of a list.
struct Values(std::vec::IntoIter<Value>);

impl Values {
    fn new(values: Vec<Value>) -> Self {
        Self(values.into_iter())
    }
}

impl SseEventProducer for Values {
    async fn next_event(&mut self) -> Option<SseEvent> {
        self.0.next().map(SseEvent::new)
    }
}

struct CountingProducer {
    disconnect: Arc<AtomicUsize>,
    remaining: usize,
}

impl SseEventProducer for CountingProducer {
    async fn next_event(&mut self) -> Option<SseEvent> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(SseEvent::new(json!({"message": "ok"})))
    }

    async fn on_disconnect(&mut self) {
        self.disconnect.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn sse_handler_invokes_connect_and_disconnect_per_request() {
    let connect = Arc::new(AtomicUsize::new(0));
    let disconnect = Arc::new(AtomicUsize::new(0));
    let (connects, disconnects) = (Arc::clone(&connect), Arc::clone(&disconnect));
    let router = router(SseRoute::new("/events", move |_: SseContext| {
        connects.fetch_add(1, Ordering::SeqCst);
        let producer = CountingProducer {
            disconnect: Arc::clone(&disconnects),
            remaining: 1,
        };
        async move { Ok(producer) }
    }));

    for request in 1..=2 {
        let body = read_all(get_events(router.clone()).await).await;

        assert_eq!(body, "data: {\"message\":\"ok\"}\n\n");
        assert_eq!(connect.load(Ordering::SeqCst), request);
        // The producer runs in its own task, so it can learn of the end after the client.
        let told = async {
            while disconnect.load(Ordering::SeqCst) < request {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(WAIT_LIMIT, told).await.expect("the producer is told");
        assert_eq!(disconnect.load(Ordering::SeqCst), request);
    }
}

#[tokio::test]
async fn an_error_of_the_factory_is_a_problem_response() {
    let not_found = router(SseRoute::new("/events", |_: SseContext| async {
        Err::<Values, _>(Error::from(ProblemDetails::not_found("no such room")))
    }));
    let internal = router(SseRoute::new("/events", |_: SseContext| async {
        Err::<Values, _>(Error::internal("the password of the database is wrong"))
    }));

    let refused = read_problem(get_events(not_found).await).await;
    let failed = get_events(internal).await;

    assert_eq!((refused.code.as_str(), refused.status), ("not_found", 404));
    assert_eq!(refused.detail.as_deref(), Some("no such room"));
    assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let failed = read_problem(failed).await;
    assert_eq!(failed.code, "internal_server_error");
    assert!(!format!("{failed:?}").contains("password"), "{failed:?}");
}

#[tokio::test]
async fn sse_handler_drops_and_logs_an_event_that_its_schema_rejects() {
    let logs = &*LOGS;
    let schema = json!({
        "type": "object",
        "properties": {"count": {"type": "integer"}},
        "required": ["count"]
    });
    let schemas = ChannelSchemas::new(None, Some(&schema)).expect("a valid schema");
    let route = SseRoute::new("/events", |_: SseContext| async {
        Ok(Values::new(vec![
            json!({"count": 1}),
            json!({"count": "not-an-integer"}),
            json!({"count": 3}),
        ]))
    });

    let body = read_all(get_events(router(route.schemas(schemas))).await).await;

    assert_eq!(body, "data: {\"count\":1}\n\ndata: {\"count\":3}\n\n");
    let refused = "an event does not match the schemas of its channel and was not sent";
    let logged = logs.wait_for(|event| event.has_message(refused)).await;
    assert_eq!(logged.level, Level::ERROR);
    assert_eq!(logged.field("count"), Some("1"));
    assert!(
        logged
            .field("failures")
            .is_some_and(|failures| failures.contains("count")),
        "{logged:?}"
    );
    assert!(!format!("{logged:?}").contains("not-an-integer"), "{logged:?}");
}

#[test]
fn a_catastrophic_pattern_checks_an_adversarial_event_in_bounded_time() {
    let (sender, receiver) = std::sync::mpsc::channel();
    // On its own thread, so a hang fails the test instead of blocking it. ~keep
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let body = runtime.block_on(async {
            let schema = json!({"type": "string", "pattern": "^(a+)+$"});
            let schemas = ChannelSchemas::new(None, Some(&schema)).expect("a valid schema");
            let route = SseRoute::new("/events", |_: SseContext| async {
                Ok(Values::new(vec![json!("a".repeat(100_000) + "!"), json!("aaa")]))
            });
            read_all(get_events(router(route.schemas(schemas))).await).await
        });
        sender.send(body)
    });

    let body = receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("the stream panicked or exceeded the time limit");
    assert_eq!(body, "data: \"aaa\"\n\n");
}

#[test]
fn a_pattern_that_needs_backtracking_is_refused_when_the_route_is_described() {
    let schema = json!({"type": "string", "pattern": r"^(a+)+\1$"});

    let error = ChannelSchemas::new(None, Some(&schema)).expect_err("the schema must be refused");

    assert!(
        matches!(&error, AsyncApiError::InvalidSchema { message, .. } if message == "outbound"),
        "{error}"
    );
}
