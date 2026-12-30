//! Load is generated only after the response assertions passed.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::Query;
use axum::routing::get;
use benchmark_harness::Error;
use benchmark_harness::results::{Load, Measurement};
use benchmark_harness::run::{LoadGenerator, VerifiedWorkload, measure};
use benchmark_harness::statistics::Percentiles;
use benchmark_harness::workload::{self, Reply, WorkloadSuite};

use crate::app;

const LOAD: Load = Load::ClosedLoop { concurrency: 64 };
const REQUESTS_PER_RUN: u64 = 10;

/// Records where each run starts instead of sending anything.
#[derive(Default)]
struct FakeLoad {
    runs: AtomicU64,
    last_first_sequence: AtomicU64,
}

impl LoadGenerator for FakeLoad {
    async fn run(&self, workload: &VerifiedWorkload<'_>, _load: Load) -> Result<Measurement, Error> {
        self.runs.fetch_add(1, Ordering::Relaxed);
        self.last_first_sequence
            .store(workload.first_sequence(), Ordering::Relaxed);
        Ok(run_without_errors())
    }
}

const fn run_without_errors() -> Measurement {
    Measurement {
        duration: Duration::from_secs(1),
        request_count: REQUESTS_PER_RUN,
        unexpected: BTreeMap::new(),
        latency_us: Percentiles {
            p50: 1.0,
            p90: 1.0,
            p99: 1.0,
            p99_9: 1.0,
        },
        cpu_time: Duration::from_millis(1),
        peak_memory_bytes: 1,
    }
}

/// Load under which the app starts to give wrong answers with the right status.
struct BreakingLoad(Arc<AtomicBool>);

impl LoadGenerator for BreakingLoad {
    async fn run(&self, _workload: &VerifiedWorkload<'_>, _load: Load) -> Result<Measurement, Error> {
        self.0.store(true, Ordering::Relaxed);
        Ok(run_without_errors())
    }
}

/// Load under which the app stops, so that it does not answer any more.
struct StoppingLoad(tokio::task::AbortHandle);

impl LoadGenerator for StoppingLoad {
    async fn run(&self, _workload: &VerifiedWorkload<'_>, _load: Load) -> Result<Measurement, Error> {
        self.0.abort();
        Ok(run_without_errors())
    }
}

/// Run a workload against an app with a fault; return the problems and the number of runs.
async fn problems_with(id: &str, fault: app::Fault) -> (Vec<String>, u64) {
    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let address = app::start(&suite, fault).await;
    let generator = FakeLoad::default();
    let result = measure(suite.case(id).expect(id), address, LOAD, 1, &generator).await;
    let runs = generator.runs.load(Ordering::Relaxed);
    match result {
        Err(Error::AssertionFailed { workload, problems }) => {
            assert_eq!(workload, id);
            (problems, runs)
        }
        other => panic!("expected a failed assertion, got {other:?}"),
    }
}

fn wrong_text(route: &mut workload::Route) {
    route.handler.respond = Reply::Text("Bye, ${query.n}".to_string());
}

fn no_schema(route: &mut workload::Route) {
    route.metadata.remove("request_schema");
}

const fn no_wait(route: &mut workload::Route) {
    route.handler.wait_ms = None;
}

fn no_middleware(route: &mut workload::Route) {
    route.jwt_auth = None;
    route.metadata.remove("compression");
    route.metadata.remove("request_id");
}

#[tokio::test]
async fn should_run_load_when_the_assertions_pass() {
    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let address = app::start(&suite, app::no_fault).await;
    let generator = FakeLoad::default();
    let case = suite.case("plain-text").expect("plain-text");
    let samples = measure(case, address, LOAD, 2, &generator)
        .await
        .expect("a correct app");
    assert_eq!(samples.len(), 2);
    // The first of the three runs warms the app up.
    assert_eq!(generator.runs.load(Ordering::Relaxed), 3);
    // Three requests before the load. Each of the two earlier runs could choose from 10,000 numbers, although
    // it sent ten requests, and had one more after it.
    assert_eq!(generator.last_first_sequence.load(Ordering::Relaxed), 20_005);
}

#[tokio::test]
async fn should_invalidate_a_run_after_which_the_body_is_wrong() {
    let broken = Arc::new(AtomicBool::new(false));
    let app_state = Arc::clone(&broken);
    let answer = move |Query(query): Query<HashMap<String, String>>| {
        let greeting = if app_state.load(Ordering::Relaxed) {
            "Bye"
        } else {
            "Hello"
        };
        async move { format!("{greeting}, {}", query["n"]) }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    let router = axum::Router::new().route("/plain-text", get(answer));
    tokio::spawn(async move { axum::serve(listener, router).await });

    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let case = suite.case("plain-text").expect("plain-text");
    let samples = measure(case, address, LOAD, 1, &BreakingLoad(broken))
        .await
        .expect("an app that is correct at first");
    assert_eq!(samples.len(), 1);
    assert!(!samples[0].valid);
    // The warm-up run took 3 to 10,003, so that the measured one starts at 10,004.
    assert_eq!(
        samples[0].unexpected,
        BTreeMap::from([(
            "after the run: body is \"Bye, 20004\", expected \"Hello, 20004\"".to_string(),
            1
        )])
    );
}

#[tokio::test]
async fn should_invalidate_a_run_after_which_there_is_no_response() {
    let answer = |Query(query): Query<HashMap<String, String>>| async move { format!("Hello, {}", query["n"]) };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    let router = axum::Router::new().route("/plain-text", get(answer));
    let server = tokio::spawn(async move { axum::serve(listener, router).await });

    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let case = suite.case("plain-text").expect("plain-text");
    let samples = measure(case, address, LOAD, 2, &StoppingLoad(server.abort_handle()))
        .await
        .expect("a missing response after a run is not an error");
    assert_eq!(samples.len(), 2);
    for sample in samples {
        assert!(!sample.valid);
        assert_eq!(sample.error_count, 1);
        let problem = sample.unexpected.keys().next().expect("a problem");
        assert!(problem.starts_with("after the run: no response: "), "{problem}");
    }
}

#[tokio::test]
async fn should_not_run_load_when_the_body_is_wrong() {
    let (problems, runs) = problems_with("plain-text", wrong_text).await;
    assert_eq!(problems[0], "request 0: body is \"Bye, 0\", expected \"Hello, 0\"");
    assert_eq!(runs, 0);
}

#[tokio::test]
async fn should_not_run_load_when_the_app_does_not_validate() {
    let (problems, runs) = problems_with("validated-1kb-invalid", no_schema).await;
    assert_eq!(problems[0], "request 0: status is 200, expected 422");
    assert_eq!(runs, 0);
}

#[tokio::test]
async fn should_not_run_load_when_the_app_does_not_wait() {
    let (problems, runs) = problems_with("wait-50ms", no_wait).await;
    assert!(problems[0].contains("expected a wait of 50ms"), "{problems:?}");
    assert_eq!(runs, 0);
}

#[tokio::test]
async fn should_not_run_load_when_the_middleware_is_missing() {
    let (problems, runs) = problems_with("middleware", no_middleware).await;
    assert_eq!(
        problems[..3],
        [
            "rejects a request without a token: status is 200, expected 401",
            "request 0: header 'content-encoding' is missing",
            "request 0: header 'x-request-id' is missing",
        ]
    );
    assert_eq!(runs, 0);
}
