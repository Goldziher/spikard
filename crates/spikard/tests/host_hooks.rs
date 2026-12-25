//! Hooks that a host language provides, registered on an `App`.

#[path = "../../spikard-http/tests/common/log_capture.rs"]
mod log_capture;

use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, header};
use bytes::Bytes;
use log_capture::CapturedLogs;
use serde_json::{Value, json};
use spikard::host::{
    ErrorHookFn, HostBody, HostCall, HostException, HostFailure, HostRequest, HostResponse, HostResponseEdit,
    HostResponseView, Reply, RequestHookFn, ResponseHookFn, error_hook, request_hook, response_hook,
};
use spikard::{
    App, ByteStream, HandlerError, HttpResponse, ProblemCode, ProblemDetails, RequestContext, RequestHook, get,
};
use std::num::NonZeroUsize;
use std::sync::{Arc, LazyLock, Mutex};
use tower::util::ServiceExt;
use tracing::Level;

/// Text that must stay on the server.
const MARKER: &str = "secret-marker";
const FIXED_DETAIL: &str = "The server failed to process the request";
const MAX_BODY: usize = 64 * 1024;
/// A file name in Latin-1, which is not UTF-8.
const LATIN_1_DISPOSITION: &[u8] = b"attachment; filename=\"caf\xe9.txt\"";

static LOGS: LazyLock<CapturedLogs> = LazyLock::new(CapturedLogs::install_globally);

/// What ran, in order.
#[derive(Clone, Default)]
struct Journal(Arc<Mutex<Vec<&'static str>>>);

impl Journal {
    fn add(&self, entry: &'static str) {
        self.0.lock().expect("journal").push(entry);
    }

    fn take(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.0.lock().expect("journal"))
    }

    /// A hook that records its name and continues.
    fn hook(&self, name: &'static str) -> Arc<dyn RequestHook> {
        let journal = self.clone();
        request_hook(
            name,
            Arc::new(move |_| {
                let journal = journal.clone();
                call_host(move || {
                    journal.add(name);
                    Ok(None)
                })
            }),
        )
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

fn exception(message: &str) -> HostException {
    HostException {
        type_name: "OperationalError".to_string(),
        message: message.to_string(),
    }
}

fn failing(failure: fn() -> HostFailure) -> RequestHookFn {
    Arc::new(move |_| call_host(move || Err(failure())))
}

/// Keep the status, the headers and the body, and add one header.
fn with_header(view: HostResponseView, name: &str, value: &str) -> HostResponseEdit {
    let mut headers = view.headers;
    headers.push((name.to_string(), value.to_string()));
    HostResponseEdit {
        status: i64::from(view.status),
        headers,
        body: None,
    }
}

/// An application with the routes `/user`, `/file`, `/stream` and `/broken`.
fn app(journal: &Journal) -> App {
    LazyLock::force(&LOGS);
    let mut app = App::new();
    let journal = journal.clone();
    app.route(get("/user"), move |ctx: RequestContext| {
        journal.add("handler");
        async move { Ok(HttpResponse::json(json!({"user": ctx.header("x-user")}))) }
    })
    .expect("route");
    app.route(get("/file"), |_: RequestContext| async {
        let disposition = HeaderValue::from_bytes(LATIN_1_DISPOSITION).expect("a header value");
        Ok(HttpResponse::text("original")
            .with_header(header::CONTENT_LENGTH, HeaderValue::from_static("8"))
            .with_header(header::CONTENT_DISPOSITION, disposition))
    })
    .expect("route");
    app.route(get("/stream"), |_: RequestContext| async {
        let (sender, chunks) = ByteStream::channel(NonZeroUsize::MIN);
        sender.send(Bytes::from_static(b"chunk")).await.expect("a receiver");
        Ok(HttpResponse::stream(chunks))
    })
    .expect("route");
    app.route(get("/broken"), |_: RequestContext| async {
        Err(HandlerError::from(HostFailure::Exception(exception(
            "secret-marker in the handler",
        ))))
    })
    .expect("route");
    app
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("a JSON body")
    }
}

async fn send(app: App, path: &str) -> Answer {
    let request = Request::get(path)
        .header("x-client", "test")
        .body(Body::empty())
        .expect("request");
    let response = app
        .into_router()
        .expect("router")
        .oneshot(request)
        .await
        .expect("the router answers every request");
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: to_bytes(body, MAX_BODY).await.expect("body"),
    }
}

fn assert_internal_error(answer: &Answer) {
    assert_eq!(answer.status, StatusCode::INTERNAL_SERVER_ERROR);
    let problem = answer.json();
    assert_eq!(problem["code"], ProblemCode::InternalServerError.as_str());
    assert_eq!(problem["detail"], FIXED_DETAIL);
    let text = problem.to_string();
    assert!(!text.contains(MARKER), "{text}");
    assert!(!text.contains("OperationalError"), "{text}");
}

fn is_logged(source: &str) -> bool {
    LOGS.events()
        .iter()
        .any(|event| event.level == Level::ERROR && event.field("source") == Some(source))
}

#[tokio::test]
async fn hooks_run_in_the_order_of_the_phases_and_of_registration() {
    let journal = Journal::default();
    let mut app = app(&journal);
    let responses = journal.clone();
    let on_response: ResponseHookFn = Arc::new(move |_, _| {
        let journal = responses.clone();
        call_host(move || {
            journal.add("on_response");
            Ok(None)
        })
    });
    app.on_response(response_hook("on_response", on_response))
        .pre_handler(journal.hook("pre_handler"))
        .pre_validation(journal.hook("pre_validation"))
        .on_request(journal.hook("first"))
        .on_request(journal.hook("second"));

    let answer = send(app, "/user").await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(
        journal.take(),
        [
            "first",
            "second",
            "pre_validation",
            "pre_handler",
            "handler",
            "on_response"
        ]
    );
}

#[tokio::test]
async fn a_hook_that_answers_replaces_the_handler() {
    let journal = Journal::default();
    let closed: RequestHookFn = Arc::new(|_| {
        call_host(|| {
            Ok(Some(HostResponse {
                status: 503,
                headers: vec![("retry-after".to_string(), "60".to_string())],
                body: HostBody::Text("closed".to_string()),
            }))
        })
    });
    let mut app = app(&journal);
    app.on_request(journal.hook("first"))
        .on_request(request_hook("closed", closed))
        .on_request(journal.hook("never"));

    let answer = send(app, "/user").await;

    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.headers[header::RETRY_AFTER], "60");
    assert_eq!(answer.body, "closed");
    assert_eq!(journal.take(), ["first"]);
}

#[tokio::test]
async fn a_header_of_a_hook_reaches_the_handler() {
    let kept: Arc<Mutex<Option<HostRequest>>> = Arc::default();
    let set_user: RequestHookFn = {
        let kept = Arc::clone(&kept);
        Arc::new(move |request| {
            let kept = Arc::clone(&kept);
            call_host(move || {
                let changed = request.with_mut(|request| {
                    request.headers_mut().insert("x-user", HeaderValue::from_static("7"));
                });
                assert_eq!(changed, Some(()));
                *kept.lock().expect("the request") = Some(request);
                Ok(None)
            })
        })
    };
    let mut app = app(&Journal::default());
    app.pre_handler(request_hook("user", set_user));

    let answer = send(app, "/user").await;

    assert_eq!(answer.json(), json!({"user": "7"}));
    let kept = kept.lock().expect("the request").take().expect("the hook ran");
    assert!(kept.with(|_| ()).is_none(), "the host no longer shares the request");
}

#[tokio::test]
async fn a_hook_that_raises_is_an_internal_error() {
    let journal = Journal::default();
    let mut app = app(&journal);
    let hook = failing(|| exception("secret-marker in a hook").into());
    app.on_request(request_hook("audit", hook));

    let answer = send(app, "/user").await;

    assert_internal_error(&answer);
    assert!(is_logged("OperationalError: secret-marker in a hook"));
    assert!(journal.take().is_empty(), "the handler does not run");
}

#[tokio::test]
async fn a_hook_can_reject_with_a_problem() {
    let journal = Journal::default();
    let mut app = app(&journal);
    let hook = failing(|| {
        let problem = ProblemDetails::from_code(ProblemCode::Forbidden).with_detail("the tenant is closed");
        HostFailure::Problem(Box::new(problem))
    });
    app.on_request(request_hook("tenant", hook));

    let answer = send(app, "/user").await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(answer.json()["code"], ProblemCode::Forbidden.as_str());
    assert_eq!(answer.json()["detail"], "the tenant is closed");
    assert!(journal.take().is_empty(), "the handler does not run");
}

#[tokio::test]
async fn a_response_hook_adds_a_header_to_every_kind_of_body() {
    for (path, body, visible) in [
        ("/user", r#"{"user":null}"#, Some(r#"{"user":null}"#)),
        ("/stream", "chunk", None),
    ] {
        let seen: Arc<Mutex<Vec<Option<Bytes>>>> = Arc::default();
        let hook: ResponseHookFn = {
            let seen = Arc::clone(&seen);
            Arc::new(move |request, view| {
                let seen = Arc::clone(&seen);
                call_host(move || {
                    let client = request.with(|request| request.header("x-client").cloned());
                    assert_eq!(client, Some(Some(HeaderValue::from_static("test"))));
                    seen.lock().expect("the bodies").push(view.body.clone());
                    Ok(Some(with_header(view, "x-frame-options", "DENY")))
                })
            })
        };
        let mut app = app(&Journal::default());
        app.on_response(response_hook("frame", hook));

        let answer = send(app, path).await;

        assert_eq!(answer.status, StatusCode::OK, "{path}");
        assert_eq!(answer.headers["x-frame-options"], "DENY", "{path}");
        assert_eq!(answer.body, body, "{path}");
        let expected = visible.map(|text| Bytes::from_static(text.as_bytes()));
        assert_eq!(*seen.lock().expect("the bodies"), [expected], "{path}");
    }
}

#[tokio::test]
async fn a_response_hook_replaces_the_body() {
    let hook: ResponseHookFn = Arc::new(|_, _| {
        call_host(|| {
            Ok(Some(HostResponseEdit {
                status: 202,
                headers: Vec::new(),
                body: Some(HostBody::Text("replaced".to_string())),
            }))
        })
    });
    let mut app = app(&Journal::default());
    app.on_response(response_hook("replace", hook));

    let answer = send(app, "/user").await;

    assert_eq!(answer.status, StatusCode::ACCEPTED);
    assert_eq!(answer.headers[header::CONTENT_TYPE], "text/plain; charset=utf-8");
    assert_eq!(answer.body, "replaced");
}

#[tokio::test]
async fn a_replaced_body_does_not_keep_the_length_of_the_previous_one() {
    let hook: ResponseHookFn = Arc::new(|_, view| {
        call_host(move || {
            let length = ("content-length".to_string(), "8".to_string());
            assert!(
                view.headers.contains(&length),
                "the hook sees the length of the handler"
            );
            Ok(Some(HostResponseEdit {
                status: i64::from(view.status),
                headers: view.headers,
                body: Some(HostBody::Text("a longer replacement".to_string())),
            }))
        })
    });
    let mut app = app(&Journal::default());
    app.on_response(response_hook("replace", hook));

    let answer = send(app, "/file").await;

    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.body, "a longer replacement");
    let lengths: Vec<_> = answer.headers.get_all(header::CONTENT_LENGTH).iter().collect();
    assert_eq!(lengths, ["20"]);
}

#[tokio::test]
async fn a_header_that_is_not_utf_8_passes_through_a_hook() {
    let hook: ResponseHookFn =
        Arc::new(|_, view| call_host(move || Ok(Some(with_header(view, "x-frame-options", "DENY")))));
    let mut app = app(&Journal::default());
    app.on_response(response_hook("frame", hook));

    let answer = send(app, "/file").await;

    assert_eq!(answer.headers["x-frame-options"], "DENY");
    assert_eq!(
        answer.headers[header::CONTENT_DISPOSITION].as_bytes(),
        LATIN_1_DISPOSITION
    );
    assert_eq!(answer.headers[header::CONTENT_LENGTH], "8");
    assert_eq!(answer.body, "original");
}

#[tokio::test]
async fn a_status_without_content_drops_the_body() {
    let hook: ResponseHookFn = Arc::new(|_, _| {
        call_host(|| {
            Ok(Some(HostResponseEdit {
                status: 204,
                headers: Vec::new(),
                body: None,
            }))
        })
    });
    let mut app = app(&Journal::default());
    app.on_response(response_hook("empty", hook));

    let answer = send(app, "/user").await;

    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert!(answer.body.is_empty());
}

#[tokio::test]
async fn an_invalid_response_of_a_hook_is_an_internal_error() {
    let hook: ResponseHookFn = Arc::new(|_, view| call_host(move || Ok(Some(with_header(view, "bad hook name", "1")))));
    let mut app = app(&Journal::default());
    app.on_response(response_hook("invalid", hook));

    let answer = send(app, "/user").await;

    assert_internal_error(&answer);
    assert!(is_logged(
        r#"InvalidResponse: the handler returned a header with the invalid name "bad hook name""#
    ));
}

#[tokio::test]
async fn an_error_hook_sees_the_exception_and_edits_the_problem() {
    let hook: ErrorHookFn = Arc::new(|error, view| {
        call_host(move || {
            assert_eq!(error.code, ProblemCode::InternalServerError.as_str());
            assert_eq!(error.status, 500);
            assert_eq!(error.exception, Some(exception("secret-marker in the handler")));
            assert_eq!(
                error.request.with(|request| request.path().to_string()).as_deref(),
                Some("/broken")
            );
            Ok(Some(with_header(view, "x-reported", "yes")))
        })
    });
    let mut app = app(&Journal::default());
    app.on_error(error_hook("report", hook));

    let answer = send(app, "/broken").await;

    assert_internal_error(&answer);
    assert_eq!(answer.headers["x-reported"], "yes");
    assert_eq!(answer.headers[header::CONTENT_TYPE], "application/problem+json");
}

#[tokio::test]
async fn an_error_hook_that_raises_keeps_the_problem() {
    let journal = Journal::default();
    let hook: ErrorHookFn = {
        let journal = journal.clone();
        Arc::new(move |_, _| {
            let journal = journal.clone();
            call_host(move || {
                journal.add("on_error");
                Err(exception("no network").into())
            })
        })
    };
    let mut app = app(&journal);
    app.on_error(error_hook("report", hook));

    let answer = send(app, "/broken").await;

    assert_internal_error(&answer);
    assert_eq!(journal.take(), ["on_error"]);
    let failures = LOGS.events().into_iter().filter(|event| {
        event.level == Level::ERROR
            && event.has_message("an on_error hook failed")
            && event.field("error") == Some("OperationalError: no network")
    });
    assert_eq!(failures.count(), 1);
}
