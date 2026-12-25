//! Dependencies that a host language provides, resolved for the routes of an `App`.

#[path = "../../spikard-http/tests/common/log_capture.rs"]
mod log_capture;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use log_capture::CapturedLogs;
use serde_json::{Value, json};
use spikard::host::{
    CreateFn, DisposeFn, HostCall, HostDependency, HostException, HostFailure, Reply, Scope, resolved,
};
use spikard::{App, Handler, HandlerResult, HttpResponse, RequestData, ServerConfig, get};
use spikard_core::di::{Dependency, DependencyContainer, ResolvedDependencies};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};
use std::time::Duration;
use tower::util::ServiceExt;
use tracing::Level;

/// Text that must stay on the server.
const MARKER: &str = "secret-marker";
const CONCURRENT_REQUESTS: usize = 50;
const MAX_BODY: usize = 64 * 1024;
/// Long enough for every concurrent request to arrive while the factory runs.
const SLOW_FACTORY: Duration = Duration::from_millis(50);
const WAIT_LIMIT: Duration = Duration::from_secs(10);

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

/// What happened, in order.
#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<String>>>);

impl Journal {
    fn add(&self, entry: impl Into<String>) {
        self.0.lock().expect("journal").push(entry.into());
    }

    fn entries(&self) -> Vec<String> {
        self.0.lock().expect("journal").clone()
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().expect("journal"))
    }
}

/// Run `function` on a thread of the host and answer with its result.
fn call_host<T: Send + 'static>(function: impl FnOnce() -> Result<T, HostFailure> + Send + 'static) -> HostCall<T> {
    let (reply, call) = Reply::channel();
    std::thread::spawn(move || match function() {
        Ok(value) => reply.resolve(value),
        Err(failure) => reply.fail(failure),
    });
    call
}

fn exception(message: &str) -> HostFailure {
    HostFailure::Exception(HostException {
        type_name: "OperationalError".to_string(),
        message: message.to_string(),
    })
}

/// A factory whose value is `<name>-<call>`, followed by the values that it received.
fn numbered(name: &'static str, calls: &Arc<AtomicUsize>) -> CreateFn<String> {
    let calls = Arc::clone(calls);
    Arc::new(move |_request, arguments| {
        let calls = Arc::clone(&calls);
        call_host(move || {
            let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
            let received: Vec<String> = arguments
                .iter()
                .map(|(name, value)| format!(" {name}={value}"))
                .collect();
            Ok(Arc::new(format!("{name}-{call}{}", received.concat())))
        })
    })
}

fn journaled_dispose(journal: &Journal) -> DisposeFn<String> {
    let journal = journal.clone();
    Arc::new(move |value| {
        let journal = journal.clone();
        call_host(move || {
            journal.add(format!("dispose {value}"));
            Ok(())
        })
    })
}

/// Answers with the values of the named dependencies.
struct Values {
    names: &'static [&'static str],
    journal: Journal,
}

impl Handler for Values {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            self.journal.add("handler");
            let values: Vec<Option<String>> = self
                .names
                .iter()
                .map(|name| resolved::<String>(&request, name).map(|value| value.to_string()))
                .collect();
            Ok(HttpResponse::json(json!(values)))
        })
    }
}

/// `GET /values`, whose handler needs `names`.
fn router(dependencies: Vec<Arc<HostDependency<String>>>, names: &'static [&'static str], journal: &Journal) -> Router {
    LazyLock::force(&LOGS);
    let mut container = DependencyContainer::new();
    for dependency in dependencies {
        container
            .register(dependency.key().to_string(), dependency)
            .expect("a new name");
    }
    let config = ServerConfig {
        di_container: Some(Arc::new(container)),
        ..ServerConfig::default()
    };
    let mut app = App::new().config(config);
    let handler: Arc<dyn Handler> = Arc::new(Values {
        names,
        journal: journal.clone(),
    });
    let names = names.iter().map(|name| (*name).to_string()).collect();
    app.route(get("/values").handler_dependencies(names), handler)
        .expect("route");
    app.into_router().expect("router")
}

async fn values(router: Router) -> (StatusCode, Value) {
    let request = Request::get("/values").body(Body::empty()).expect("request");
    let response = router.oneshot(request).await.expect("the router answers every request");
    let status = response.status();
    let body = to_bytes(response.into_body(), MAX_BODY).await.expect("body");
    (status, serde_json::from_slice(&body).expect("a JSON body"))
}

fn assert_dependency_error((status, problem): &(StatusCode, Value)) {
    assert_eq!(*status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(problem["code"], "dependency_error");
    let text = problem.to_string();
    assert!(!text.contains(MARKER), "{text}");
}

/// Whether an error event has `text` in its field `source`.
fn is_logged(text: &str) -> bool {
    LOGS.events()
        .iter()
        .any(|event| event.level == Level::ERROR && event.field("source").is_some_and(|source| source.contains(text)))
}

#[tokio::test]
async fn a_handler_reads_a_value() {
    let journal = Journal::default();
    let greeting = Arc::new(HostDependency::value("greeting", Arc::new("hello".to_string())));

    let answer = values(router(vec![greeting], &["greeting"], &journal)).await;

    assert_eq!(answer, (StatusCode::OK, json!(["hello"])));
}

#[tokio::test]
async fn a_name_that_nobody_provides_is_a_dependency_error() {
    let journal = Journal::default();

    let answer = values(router(Vec::new(), &["greeting"], &journal)).await;

    assert_dependency_error(&answer);
    assert!(journal.take().is_empty(), "the handler does not run");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_singleton_is_made_once_for_concurrent_first_requests() {
    let calls = Arc::new(AtomicUsize::new(0));
    let create: CreateFn<String> = {
        let calls = Arc::clone(&calls);
        Arc::new(move |request, _| {
            assert!(request.is_none(), "a singleton does not depend on a request");
            let calls = Arc::clone(&calls);
            call_host(move || {
                let call = calls.fetch_add(1, Ordering::SeqCst) + 1;
                std::thread::sleep(SLOW_FACTORY);
                Ok(Arc::new(format!("pool-{call}")))
            })
        })
    };
    let pool = Arc::new(HostDependency::factory(
        "pool",
        Scope::Singleton,
        Vec::new(),
        create,
        None,
    ));
    let router = router(vec![pool], &["pool"], &Journal::default());

    let requests: Vec<_> = (0..CONCURRENT_REQUESTS)
        .map(|_| tokio::spawn(values(router.clone())))
        .collect();
    for request in requests {
        assert_eq!(request.await.expect("request"), (StatusCode::OK, json!(["pool-1"])));
    }

    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_request_factory_runs_once_for_each_request() {
    let calls = Arc::new(AtomicUsize::new(0));
    let unused = Arc::new(AtomicUsize::new(0));
    let needs_session = || vec!["session".to_string()];
    let dependencies = vec![
        Arc::new(HostDependency::factory(
            "session",
            Scope::Request,
            Vec::new(),
            numbered("session", &calls),
            None,
        )),
        Arc::new(HostDependency::factory(
            "orders",
            Scope::Request,
            needs_session(),
            numbered("orders", &Arc::default()),
            None,
        )),
        Arc::new(HostDependency::factory(
            "users",
            Scope::Request,
            needs_session(),
            numbered("users", &Arc::default()),
            None,
        )),
        Arc::new(HostDependency::factory(
            "unused",
            Scope::Request,
            Vec::new(),
            numbered("unused", &unused),
            None,
        )),
    ];
    let router = router(dependencies, &["orders", "users"], &Journal::default());

    for request in 1..=2 {
        let expected = json!([
            format!("orders-{request} session=session-{request}"),
            format!("users-{request} session=session-{request}"),
        ]);
        assert_eq!(values(router.clone()).await, (StatusCode::OK, expected));
    }

    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(unused.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_request_factory_sees_the_request() {
    let create: CreateFn<String> = Arc::new(|request, _| {
        call_host(move || {
            let path = request.and_then(|request| request.with(|request| request.path().to_string()));
            Ok(Arc::new(path.unwrap_or_default()))
        })
    });
    let path = Arc::new(HostDependency::factory(
        "path",
        Scope::Request,
        Vec::new(),
        create,
        None,
    ));

    let answer = values(router(vec![path], &["path"], &Journal::default())).await;

    assert_eq!(answer, (StatusCode::OK, json!(["/values"])));
}

#[tokio::test]
async fn the_values_of_a_request_are_disposed_once_after_the_handler() {
    let journal = Journal::default();
    let session = Arc::new(HostDependency::factory(
        "session",
        Scope::Request,
        Vec::new(),
        numbered("session", &Arc::default()),
        Some(journaled_dispose(&journal)),
    ));
    let orders = Arc::new(HostDependency::factory(
        "orders",
        Scope::Request,
        vec!["session".to_string()],
        numbered("orders", &Arc::default()),
        Some(journaled_dispose(&journal)),
    ));
    let router = router(vec![session, orders], &["orders"], &journal);

    for request in 1..=2 {
        assert_eq!(values(router.clone()).await.0, StatusCode::OK);
        assert_eq!(
            journal.take(),
            [
                "handler".to_string(),
                format!("dispose orders-{request} session=session-{request}"),
                format!("dispose session-{request}"),
            ]
        );
    }
}

#[tokio::test]
async fn a_singleton_is_disposed_only_when_it_is_closed() {
    let journal = Journal::default();
    let pool = Arc::new(HostDependency::factory(
        "pool",
        Scope::Singleton,
        Vec::new(),
        numbered("pool", &Arc::default()),
        Some(journaled_dispose(&journal)),
    ));
    let router = router(vec![Arc::clone(&pool)], &["pool"], &journal);

    pool.close().await;
    assert!(journal.take().is_empty(), "there is no value yet");

    assert_eq!(values(router.clone()).await.0, StatusCode::OK);
    assert_eq!(values(router).await.0, StatusCode::OK);
    assert_eq!(journal.take(), ["handler", "handler"]);

    pool.close().await;
    pool.close().await;
    assert_eq!(journal.take(), ["dispose pool-1"]);
}

#[tokio::test]
async fn a_failed_factory_is_a_dependency_error_and_the_next_request_tries_again() {
    let calls = Arc::new(AtomicUsize::new(0));
    let create: CreateFn<String> = {
        let calls = Arc::clone(&calls);
        Arc::new(move |_, _| {
            let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
            call_host(move || {
                if first {
                    Err(exception("secret-marker in a factory"))
                } else {
                    Ok(Arc::new("pool".to_string()))
                }
            })
        })
    };
    let pool = Arc::new(HostDependency::factory(
        "pool",
        Scope::Singleton,
        Vec::new(),
        create,
        None,
    ));
    let journal = Journal::default();
    let router = router(vec![pool], &["pool"], &journal);

    let failed = values(router.clone()).await;
    assert_dependency_error(&failed);
    assert!(!failed.1.to_string().contains("OperationalError"), "{}", failed.1);
    assert!(journal.take().is_empty(), "the handler does not run");
    assert!(is_logged(
        "dependency `pool`: the host raised an exception: OperationalError: secret-marker in a factory"
    ));

    assert_eq!(values(router).await, (StatusCode::OK, json!(["pool"])));
}

#[tokio::test]
async fn a_dependency_of_a_failed_factory_is_disposed() {
    let journal = Journal::default();
    let session = Arc::new(HostDependency::factory(
        "session",
        Scope::Request,
        Vec::new(),
        numbered("session", &Arc::default()),
        Some(journaled_dispose(&journal)),
    ));
    let create: CreateFn<String> = Arc::new(|_, _| call_host(|| Err(exception("no table"))));
    let orders = Arc::new(HostDependency::factory(
        "orders",
        Scope::Request,
        vec!["session".to_string()],
        create,
        Some(journaled_dispose(&journal)),
    ));

    let answer = values(router(vec![session, orders], &["orders"], &journal)).await;

    assert_dependency_error(&answer);
    assert_eq!(journal.take(), ["dispose session-1"]);
}

#[tokio::test]
async fn a_failed_dispose_is_logged_and_the_client_keeps_its_response() {
    let dispose: DisposeFn<String> = Arc::new(|_| call_host(|| Err(exception("the socket is closed"))));
    let session = Arc::new(HostDependency::factory(
        "session",
        Scope::Request,
        Vec::new(),
        numbered("session", &Arc::default()),
        Some(dispose),
    ));

    let answer = values(router(vec![session], &["session"], &Journal::default())).await;

    assert_eq!(answer, (StatusCode::OK, json!(["session-1"])));
    assert!(is_logged("OperationalError: the socket is closed"));
}

#[tokio::test]
async fn a_client_that_goes_away_does_not_stop_the_first_singleton() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (release, released) = mpsc::channel::<()>();
    let released = Arc::new(Mutex::new(released));
    let create: CreateFn<String> = {
        let calls = Arc::clone(&calls);
        Arc::new(move |_, _| {
            let (calls, released) = (Arc::clone(&calls), Arc::clone(&released));
            call_host(move || {
                calls.fetch_add(1, Ordering::SeqCst);
                released.lock().expect("the channel").recv().expect("a release");
                Ok(Arc::new("pool".to_string()))
            })
        })
    };
    let pool = HostDependency::factory("pool", Scope::Singleton, Vec::new(), create, None);
    let (request, none) = (RequestData::default(), ResolvedDependencies::new());

    let cancelled = tokio::time::timeout(Duration::from_millis(10), pool.resolve(&request, &none)).await;
    assert!(cancelled.is_err(), "the factory has not answered yet");
    release.send(()).expect("the factory waits");
    let value = tokio::time::timeout(WAIT_LIMIT, pool.resolve(&request, &none))
        .await
        .expect("the first call of the factory answers")
        .expect("a value");

    assert_eq!(*value.downcast::<String>().expect("a host value"), "pool");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_client_that_goes_away_does_not_cancel_a_dispose() {
    let journal = Journal::default();
    let (release, released) = mpsc::channel::<()>();
    let released = Arc::new(Mutex::new(released));
    let dispose: DisposeFn<String> = {
        let journal = journal.clone();
        Arc::new(move |_| {
            let (journal, released) = (journal.clone(), Arc::clone(&released));
            let (reply, call) = Reply::channel();
            std::thread::spawn(move || {
                released.lock().expect("the channel").recv().expect("a release");
                journal.add(if reply.is_cancelled() { "cancelled" } else { "disposed" });
                reply.resolve(())
            });
            call
        })
    };
    let session = HostDependency::factory(
        "session",
        Scope::Request,
        Vec::new(),
        numbered("session", &Arc::default()),
        Some(dispose),
    );
    let (request, resolved) = (RequestData::default(), ResolvedDependencies::new());
    session.resolve(&request, &resolved).await.expect("a value");

    let cancelled = tokio::time::timeout(Duration::from_millis(10), resolved.cleanup()).await;
    assert!(cancelled.is_err(), "the host has not answered yet");
    release.send(()).expect("the host waits");
    tokio::time::timeout(WAIT_LIMIT, async {
        while journal.entries().is_empty() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("the dispose ends");

    assert_eq!(journal.take(), ["disposed"]);
}

#[tokio::test]
async fn a_value_of_another_type_is_not_a_host_dependency() {
    let mut others = ResolvedDependencies::new();
    others.insert("session".to_string(), Arc::new(7_i32));
    let orders = HostDependency::factory(
        "orders",
        Scope::Request,
        vec!["session".to_string()],
        numbered("orders", &Arc::default()),
        None,
    );

    let error = orders
        .resolve(&RequestData::default(), &others)
        .await
        .expect_err("the session is not a host value");

    assert_eq!(error.to_string(), "Type mismatch for dependency: session");
}
