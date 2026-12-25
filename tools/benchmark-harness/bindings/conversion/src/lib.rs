//! What the conversion benchmark of every binding has in common.
//!
//! A binding wraps a host function in a [`Handler`]. The benchmark calls that handler with a prepared
//! [`RequestData`], and next to it [`DirectHandler`], which does the same work in Rust. The difference is
//! the cost of taking the request into the host language and the response back.
//!
//! The host function must return the parsed body as the content of a 200 response, and the length of the raw
//! body in the header [`BODY_LENGTH_HEADER`]. [`Pair::prepare`] checks both before anything is timed.
//!
//! To add a binding, build an extension that passes its handler bridge to [`run`] and [`Pair::prepare`], as
//! the crates `binding-conversion-python` and `binding-conversion-node` next to this one do.

use axum::body::to_bytes;
use axum::http::{HeaderValue, StatusCode};
use bytes::Bytes;
use criterion::{BenchmarkId, Criterion};
use serde_json::{Value, json};
use spikard::{Body, Handler, HandlerResult, Request, RequestData, Response};
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;
use tokio::runtime::Handle;

const KB: usize = 1_024;

/// The response header in which a handler reports how many body bytes it was given.
pub const BODY_LENGTH_HEADER: &str = "x-body-length";

/// Why a benchmark did not run, or did not measure what it should.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the binding was built in debug mode; build it with --release")]
    DebugBuild,
    #[error("there is no case {0:?}")]
    UnknownCase(String),
    #[error("the handler failed with {status}: {message}")]
    Handler { status: StatusCode, message: String },
    #[error("the handler task did not finish: {0}")]
    Task(#[from] tokio::task::JoinError),
    #[error("the response body could not be read: {0}")]
    Body(#[from] axum::Error),
    #[error("the handler of case {case} answered with the wrong {what}")]
    WrongResponse { case: Case, what: &'static str },
}

/// The size of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Case {
    body_kb: usize,
    headers: usize,
}

/// Every binding is measured with these.
pub const CASES: [Case; 4] = [Case::new(1, 5), Case::new(1, 50), Case::new(100, 5), Case::new(100, 50)];

impl Case {
    const fn new(body_kb: usize, headers: usize) -> Self {
        Self { body_kb, headers }
    }

    /// A JSON object that serializes to at least the size of the case, and to little more.
    fn body(self) -> Value {
        let mut items = Vec::new();
        let mut item_bytes = 0;
        while item_bytes < self.body_kb * KB {
            let item = json!({
                "sku": format!("SKU-{}", items.len()),
                "quantity": items.len() + 1,
                "price": 19.99,
                "in_stock": true
            });
            item_bytes += item.to_string().len();
            items.push(item);
        }
        json!({ "id": 1, "items": items })
    }

    fn request(self) -> RequestData {
        let body = self.body();
        let headers = (0..self.headers)
            .map(|index| (format!("x-bench-{index}"), format!("value-{index}")))
            .collect();
        RequestData {
            path_params: Arc::new(HashMap::new()),
            query_params: Arc::new(Value::Null),
            validated_params: None,
            raw_query_params: Arc::new(HashMap::new()),
            raw_body: Some(Bytes::from(body.to_string())),
            body: Arc::new(body),
            headers: Arc::new(headers),
            cookies: Arc::new(HashMap::new()),
            method: "POST".to_string(),
            path: "/conversion".to_string(),
            dependencies: None,
        }
    }
}

impl fmt::Display for Case {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}kb_{}_headers", self.body_kb, self.headers)
    }
}

impl FromStr for Case {
    type Err = Error;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        CASES
            .into_iter()
            .find(|case| case.to_string() == name)
            .ok_or_else(|| Error::UnknownCase(name.to_string()))
    }
}

/// The host function of the benchmark, written in Rust.
///
/// Its time includes one copy of the parsed body: the prepared request keeps a reference to it for the next
/// call, and a response owns its content.
struct DirectHandler;

impl Handler for DirectHandler {
    fn call(
        &self,
        _request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let length = request_data.raw_body.as_ref().map_or(0, Bytes::len);
            let mut response = Response::with_status(Some((*request_data.body).clone()), 200);
            response.set_header(BODY_LENGTH_HEADER.to_string(), length.to_string());
            spikard::handler_result_from_response(Ok(response))
        })
    }
}

/// A handler and the request it is called with.
pub struct Conversion {
    case: Case,
    handler: Arc<dyn Handler>,
    request: RequestData,
}

impl Conversion {
    fn new(case: Case, handler: Arc<dyn Handler>) -> Self {
        Self {
            case,
            handler,
            request: case.request(),
        }
    }

    async fn respond(&self) -> Result<axum::response::Response, Error> {
        let handler = Arc::clone(&self.handler);
        let request = self.request.clone();
        // On a worker thread, where the server calls handlers too.
        tokio::spawn(async move { handler.call(Request::new(Body::empty()), request).await })
            .await?
            .map_err(|(status, message)| Error::Handler { status, message })
    }

    /// Calls the handler once, on a worker of the current runtime.
    ///
    /// # Errors
    /// If the handler fails.
    pub async fn call(&self) -> Result<(), Error> {
        self.respond().await.map(drop)
    }

    /// Checks that the handler saw the whole request and that its response came back intact.
    async fn check(&self) -> Result<(), Error> {
        let case = self.case;
        let wrong = |what| Error::WrongResponse { case, what };
        let response = self.respond().await?;
        if response.status() != StatusCode::OK {
            return Err(wrong("status"));
        }
        let expected = self.request.raw_body.as_ref().map_or(0, Bytes::len).to_string();
        if response.headers().get(BODY_LENGTH_HEADER).map(HeaderValue::as_bytes) != Some(expected.as_bytes()) {
            return Err(wrong("body length"));
        }
        let body = to_bytes(response.into_body(), usize::MAX).await?;
        if serde_json::from_slice::<Value>(&body).ok().as_ref() != Some(&*self.request.body) {
            return Err(wrong("body"));
        }
        Ok(())
    }
}

/// The bridge of a binding and the Rust handler it is compared with, both checked.
pub struct Pair {
    pub bridge: Conversion,
    pub direct: Conversion,
}

impl Pair {
    /// Calls both handlers once and checks what they answer.
    ///
    /// # Errors
    /// In a debug build, or if a handler fails or answers with anything but the expected response.
    pub async fn prepare(case: Case, bridge: Arc<dyn Handler>) -> Result<Self, Error> {
        require_release(cfg!(debug_assertions))?;
        let pair = Self {
            bridge: Conversion::new(case, bridge),
            direct: Conversion::new(case, Arc::new(DirectHandler)),
        };
        pair.direct.check().await?;
        pair.bridge.check().await?;
        Ok(pair)
    }
}

/// The extension of a binding is compiled with the profile of this crate.
const fn require_release(debug: bool) -> Result<(), Error> {
    if debug { Err(Error::DebugBuild) } else { Ok(()) }
}

/// How [`run`] measures.
pub struct Options {
    /// Call each handler once and measure nothing.
    pub smoke: bool,
    /// Where criterion keeps its results.
    pub output: PathBuf,
}

/// Benchmarks the bridge of a binding in every case and returns the ids of the benchmarks that ran.
///
/// It blocks. Call it from a thread that is not a worker of `runtime`, and that the host function does not
/// need.
///
/// # Errors
/// As [`Pair::prepare`], or if a handler fails while it is timed.
pub fn run(
    binding: &str,
    bridge: &Arc<dyn Handler>,
    runtime: &Handle,
    options: &Options,
) -> Result<Vec<String>, Error> {
    let name = format!("conversion_{binding}");
    let mut finished = Vec::new();
    let mut criterion = Criterion::default().without_plots().output_directory(&options.output);
    let mut group = criterion.benchmark_group(&name);

    for case in CASES {
        let pair = runtime.block_on(Pair::prepare(case, Arc::clone(bridge)))?;
        for (label, conversion) in [("direct", &pair.direct), ("bridge", &pair.bridge)] {
            if options.smoke {
                runtime.block_on(conversion.call())?;
            } else {
                let mut failure = None;
                group.bench_function(BenchmarkId::new(label, case), |bencher| {
                    bencher.iter(|| {
                        if let Err(error) = runtime.block_on(conversion.call()) {
                            failure.get_or_insert(error);
                        }
                    });
                });
                if let Some(error) = failure {
                    return Err(error);
                }
            }
            finished.push(format!("{name}/{label}/{case}"));
        }
    }

    group.finish();
    Ok(finished)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers like the direct handler, after `change` has damaged what it was given.
    struct ChangedHandler(fn(&mut RequestData));

    impl Handler for ChangedHandler {
        fn call(
            &self,
            request: Request<Body>,
            mut request_data: RequestData,
        ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            (self.0)(&mut request_data);
            Box::pin(async move { DirectHandler.call(request, request_data).await })
        }
    }

    struct FailingHandler;

    impl Handler for FailingHandler {
        fn call(
            &self,
            _request: Request<Body>,
            _request_data: RequestData,
        ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async { Err((StatusCode::INTERNAL_SERVER_ERROR, "no".to_string())) })
        }
    }

    #[test]
    fn should_prepare_requests_of_the_size_the_case_names() {
        for case in CASES {
            let request = case.request();
            let length = request.raw_body.as_ref().map_or(0, Bytes::len);
            let wanted = case.body_kb * KB;
            assert!(
                (wanted..wanted + wanted / 5).contains(&length),
                "{case} has {length} bytes"
            );
            assert_eq!(request.headers.len(), case.headers);
        }
    }

    #[test]
    fn should_find_every_case_by_its_name() {
        for case in CASES {
            assert_eq!(case.to_string().parse::<Case>().expect("the name of a case"), case);
        }
        assert!(matches!("2kb_5_headers".parse::<Case>(), Err(Error::UnknownCase(name)) if name == "2kb_5_headers"));
    }

    #[tokio::test]
    async fn should_accept_the_direct_handler_in_every_case() {
        for case in CASES {
            let conversion = Conversion::new(case, Arc::new(DirectHandler));
            conversion.check().await.expect("the expected response");
        }
    }

    #[tokio::test]
    async fn should_reject_a_handler_that_saw_a_shorter_body() {
        let handler = ChangedHandler(|data| data.raw_body = Some(Bytes::from_static(b"{}")));
        let error = Conversion::new(CASES[0], Arc::new(handler)).check().await;
        assert!(
            matches!(
                error,
                Err(Error::WrongResponse {
                    what: "body length",
                    ..
                })
            ),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn should_reject_a_handler_that_returns_another_body() {
        let handler = ChangedHandler(|data| data.body = Arc::new(Value::Null));
        let error = Conversion::new(CASES[0], Arc::new(handler)).check().await;
        assert!(
            matches!(error, Err(Error::WrongResponse { what: "body", .. })),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn should_report_the_failure_of_a_handler() {
        let error = Conversion::new(CASES[0], Arc::new(FailingHandler)).call().await;
        assert!(matches!(error, Err(Error::Handler { message, .. }) if message == "no"));
    }

    #[test]
    fn should_refuse_a_debug_build() {
        assert!(matches!(require_release(true), Err(Error::DebugBuild)));
        assert!(require_release(false).is_ok());
    }

    #[test]
    #[cfg_attr(debug_assertions, ignore = "a debug build is refused")]
    fn should_smoke_test_both_handlers_in_every_case() {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let options = Options {
            smoke: true,
            output: std::env::temp_dir(),
        };
        let handler: Arc<dyn Handler> = Arc::new(DirectHandler);
        let finished = run("test", &handler, runtime.handle(), &options).expect("handlers that succeed");
        assert_eq!(finished.len(), 2 * CASES.len());
        assert_eq!(finished[0], "conversion_test/direct/1kb_5_headers");
        assert_eq!(finished[1], "conversion_test/bridge/1kb_5_headers");
    }
}
