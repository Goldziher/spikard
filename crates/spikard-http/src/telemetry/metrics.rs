//! The metrics of the server, through the `metrics` facade. [`names`] has the metrics and their labels.
//!
//! The server looks for a recorder once, when the router is built, and records nothing when there is none. A series is
//! registered when it gets its first value, and its handle is kept.

use super::method_name;
use super::names::{self, FieldName, MetricKind, MetricName};
use crate::server::idle::IdleLimit;
use crate::server::route_table::RouteTable;
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{MatchedPath, Request};
use axum::http::header::{CONTENT_ENCODING, CONTENT_LENGTH};
use axum::http::{Extensions, Method, StatusCode};
use axum::response::Response;
use http_body::{Frame, SizeHint};
use metrics::{Counter, Gauge, Histogram, IntoF64, Key, KeyName, Label, Level, Metadata, SharedString, Unit};
use rustc_hash::FxHashMap;
use std::borrow::Borrow;
use std::cell::Cell;
use std::hash::Hash;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::task::{Context, Poll, ready};
use std::time::Duration;

/// What a recorder learns about the origin of a metric.
static ORIGIN: Metadata<'static> = Metadata::new("spikard_http", Level::INFO, None);

/// The metrics of one application. [`Telemetry`](super::Telemetry) has it, and so do the extensions of a request.
///
/// It is empty if the router was built before the application installed a recorder.
#[derive(Debug)]
pub(crate) struct HttpMetrics(Option<Series>);

impl HttpMetrics {
    /// The rejections of each route in `routes` that has a rate limit start at zero.
    ///
    /// The routes of an attached router are not in the table. The labels are bounded without it, because the callers
    /// pass templates.
    pub(crate) fn new(routes: &RouteTable) -> Self {
        if !is_recorder_installed() {
            return Self(None);
        }
        describe();
        let series = Series::default();
        for entry in routes.iter().filter(|entry| entry.policy.rate_limit.is_some()) {
            series.route(&entry.template).rejections();
        }
        Self(Some(series))
    }

    /// Count a request as active until the guard is dropped, also when the client goes away or a later step panics.
    pub(crate) fn active_request(&self, method: &Method) -> ActiveGauge {
        ActiveGauge::raise(
            self.0
                .as_ref()
                .map(|series| series.active_requests(method_name(method))),
        )
    }

    /// The metrics of one request. `route` is the template of the matched route.
    pub(crate) fn request(&self, method: &Method, route: Option<&str>) -> RequestMetrics {
        RequestMetrics(self.0.as_ref().map(|series| {
            Arc::new(Exchange {
                route: series.route(route.unwrap_or(names::UNMATCHED_ROUTE)),
                method: method_name(method),
                request_body: Mutex::default(),
                has_stream: AtomicBool::new(false),
            })
        }))
    }

    /// Count a request or a JSON-RPC call that the rate limit refuses. `extensions` are those of the request.
    pub(crate) fn rate_limited(extensions: &Extensions) {
        let Some(series) = Series::of(extensions) else {
            return;
        };
        let route = extensions
            .get::<MatchedPath>()
            .map_or(names::UNMATCHED_ROUTE, MatchedPath::as_str);
        series.route(route).rejections().increment(1);
    }
}

/// Raises a gauge by one for as long as it lives.
#[derive(Debug)]
pub(crate) struct ActiveGauge(Option<Gauge>);

impl ActiveGauge {
    fn raise(gauge: Option<Gauge>) -> Self {
        if let Some(gauge) = &gauge {
            gauge.increment(1.0);
        }
        Self(gauge)
    }
}

impl Drop for ActiveGauge {
    fn drop(&mut self) {
        if let Some(gauge) = &self.0 {
            gauge.decrement(1.0);
        }
    }
}

/// The metrics of one request, with its labels. Clones describe the same request.
#[derive(Debug, Clone)]
pub(crate) struct RequestMetrics(Option<Arc<Exchange>>);

impl RequestMetrics {
    /// Count the bytes of the request body as the later steps read them.
    ///
    /// Leaves a clone in the extensions of the request, where [`ActiveStream::open`] finds it.
    pub(crate) fn measure_request(&self, mut request: Request) -> Request {
        let Some(exchange) = &self.0 else {
            return request;
        };
        request.extensions_mut().insert(self.clone());
        let size = BodySize::Request(Arc::clone(exchange));
        request.map(|body| measure(body, size, ActiveGauge(None)))
    }

    /// Record the status of the request, and the time until it was known.
    pub(crate) fn finish(&self, status: StatusCode, duration: Duration) {
        let Some(exchange) = &self.0 else {
            return;
        };
        let head = exchange.route.head(exchange.method, status);
        head.requests.increment(1);
        head.duration.record(duration);
        exchange.note_request_body(|body| body.class = Some(status_class(status)));
    }

    /// Record the size of the response body when the body ends or is dropped.
    ///
    /// A body without a known length also counts as an open stream, unless an [`ActiveStream`] counts it already.
    pub(crate) fn measure_response(&self, response: Response) -> Response {
        let Some(exchange) = &self.0 else {
            return response;
        };
        let route = &exchange.route;
        let sizes = route.bodies(exchange.method, status_class(response.status()));
        let is_counted = exchange.has_stream.load(Ordering::Relaxed);
        let stream = StreamKind::of_body(&response).filter(|_| !is_counted);
        let stream = ActiveGauge::raise(stream.map(|kind| route.streams(kind)));
        response.map(|body| measure(body, BodySize::Response(sizes.response), stream))
    }
}

/// Marks a response whose body had a known length before step 9.
#[derive(Debug, Clone, Copy)]
struct KnownLength;

/// Mark a response with a known length before it is compressed, because a compressed body has none.
pub(crate) fn mark_known_length(mut response: Response) -> Response {
    if has_known_length(&response) {
        response.extensions_mut().insert(KnownLength);
    }
    response
}

/// Whether the body or the header tells the length of the body as it is now.
fn has_known_length(response: &Response) -> bool {
    // ~keep A response hook turns a body of a known length into a stream and leaves the length in the header.
    response.body().size_hint().exact().is_some() || response.headers().contains_key(CONTENT_LENGTH)
}

/// What kind of stream an [`ActiveStream`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum StreamKind {
    /// Server-sent events
    Sse,
    /// A WebSocket connection
    WebSocket,
    /// Any other response body without a known length
    Body,
}

impl StreamKind {
    /// `None` when the length of the body is known, or was before step 9. An empty body, such as that of a handshake, has a
    /// known length.
    fn of_body(response: &Response) -> Option<Self> {
        // ~keep The mark is about the compressed body. A hook that replaces that body removes its coding too.
        let is_compressed = response.headers().contains_key(CONTENT_ENCODING);
        let had_known_length = is_compressed && response.extensions().get::<KnownLength>().is_some();
        if had_known_length || has_known_length(response) {
            return None;
        }
        // ~keep Of the responses with a body, only an event stream measures its own silence.
        let is_event_stream = response.extensions().get::<IdleLimit>().is_some();
        Some(if is_event_stream { Self::Sse } else { Self::Body })
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Sse => "sse",
            Self::WebSocket => "websocket",
            Self::Body => "body",
        }
    }
}

/// Counts one stream as open for as long as it lives. The task of the stream owns it.
#[derive(Debug)]
pub(crate) struct ActiveStream {
    _gauge: ActiveGauge,
}

impl ActiveStream {
    /// `extensions` are those of the request that opened the stream, and `route` is the template of its route.
    ///
    /// Call it before the response is returned, so that the body of the response is not counted as another stream.
    pub(crate) fn open(extensions: &Extensions, route: &str, kind: StreamKind) -> Self {
        if let Some(RequestMetrics(Some(exchange))) = extensions.get::<RequestMetrics>() {
            exchange.has_stream.store(true, Ordering::Relaxed);
        }
        let gauge = Series::of(extensions).map(|series| series.route(route).streams(kind));
        Self {
            _gauge: ActiveGauge::raise(gauge),
        }
    }
}

/// What the parts of one request have in common.
#[derive(Debug)]
struct Exchange {
    route: Arc<RouteSeries>,
    method: &'static str,
    request_body: Mutex<RequestBody>,
    /// An [`ActiveStream`] counts the response
    has_stream: AtomicBool,
}

/// The body can end before or after the head of the response is known, and its metric needs both.
#[derive(Debug, Clone, Copy, Default)]
struct RequestBody {
    size: Option<u64>,
    class: Option<&'static str>,
}

impl Exchange {
    /// Set one part, and record the size when it was the second one.
    fn note_request_body(&self, set: impl FnOnce(&mut RequestBody)) {
        let body = {
            let mut body = self.request_body.lock().unwrap_or_else(PoisonError::into_inner);
            set(&mut body);
            *body
        };
        if let RequestBody {
            size: Some(size),
            class: Some(class),
        } = body
        {
            self.route.bodies(self.method, class).request.record(as_float(size));
        }
    }
}

/// Where the size of a body goes.
#[derive(Debug)]
enum BodySize {
    Request(Arc<Exchange>),
    Response(Histogram),
}

/// Records a size when it is dropped.
#[derive(Debug)]
struct BodyMeter {
    bytes: u64,
    size: BodySize,
}

impl Drop for BodyMeter {
    fn drop(&mut self) {
        match &self.size {
            BodySize::Request(exchange) => exchange.note_request_body(|body| body.size = Some(self.bytes)),
            BodySize::Response(histogram) => histogram.record(as_float(self.bytes)),
        }
    }
}

/// A body that counts the bytes that were read from it.
struct MeasuredBody {
    body: Body,
    meter: BodyMeter,
    _stream: ActiveGauge,
}

/// Record the size of `body` when it is dropped, which its reader does at its end. An empty body has a size of zero.
fn measure(body: Body, size: BodySize, stream: ActiveGauge) -> Body {
    let meter = BodyMeter { bytes: 0, size };
    if body.is_end_stream() {
        return body;
    }
    Body::new(MeasuredBody {
        body,
        meter,
        _stream: stream,
    })
}

impl HttpBody for MeasuredBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        let frame = ready!(Pin::new(&mut this.body).poll_frame(context));
        if let Some(Ok(frame)) = &frame
            && let Some(data) = frame.data_ref()
        {
            this.meter.bytes += data.len() as u64;
        }
        Poll::Ready(frame)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// The handles of every series that has a value.
#[derive(Debug, Default)]
struct Series {
    routes: Cache<String, Arc<RouteSeries>>,
    active_requests: Cache<&'static str, Gauge>,
}

impl Series {
    /// The series of the application that serves the request. `None` without a recorder.
    fn of(extensions: &Extensions) -> Option<&Self> {
        extensions.get::<Arc<HttpMetrics>>()?.0.as_ref()
    }

    /// `route` is a template or [`names::UNMATCHED_ROUTE`], never a path of a client.
    fn route(&self, route: &str) -> Arc<RouteSeries> {
        self.routes
            .get_or_insert_with(route, || Arc::new(RouteSeries::new(route)))
    }

    fn active_requests(&self, method: &'static str) -> Gauge {
        self.active_requests.get_or_insert_with(&method, || {
            gauge(names::ACTIVE_REQUESTS, vec![label(names::HTTP_REQUEST_METHOD, method)])
        })
    }
}

/// The handles with one value of the route label.
#[derive(Debug)]
struct RouteSeries {
    route: SharedString,
    /// By method and status
    heads: Cache<(&'static str, StatusCode), HeadSeries>,
    /// By method and status class
    bodies: Cache<(&'static str, &'static str), BodySeries>,
    streams: Cache<StreamKind, Gauge>,
    rejections: OnceLock<Counter>,
}

#[derive(Debug, Clone)]
struct HeadSeries {
    requests: Counter,
    duration: Histogram,
}

#[derive(Debug, Clone)]
struct BodySeries {
    request: Histogram,
    response: Histogram,
}

impl RouteSeries {
    fn new(route: &str) -> Self {
        Self {
            route: SharedString::from(Arc::<str>::from(route)),
            heads: Cache::default(),
            bodies: Cache::default(),
            streams: Cache::default(),
            rejections: OnceLock::new(),
        }
    }

    fn head(&self, method: &'static str, status: StatusCode) -> HeadSeries {
        self.heads.get_or_insert_with(&(method, status), || {
            let labels = vec![
                label(names::HTTP_REQUEST_METHOD, method),
                self.label(),
                label(names::HTTP_STATUS_CLASS, status_class(status)),
                label(names::HTTP_RESPONSE_STATUS_CODE, status.as_str().to_owned()),
            ];
            HeadSeries {
                requests: counter(names::REQUESTS, labels.clone()),
                duration: histogram(names::REQUEST_DURATION, labels),
            }
        })
    }

    fn bodies(&self, method: &'static str, class: &'static str) -> BodySeries {
        self.bodies.get_or_insert_with(&(method, class), || {
            let labels = vec![
                label(names::HTTP_REQUEST_METHOD, method),
                self.label(),
                label(names::HTTP_STATUS_CLASS, class),
            ];
            BodySeries {
                request: histogram(names::REQUEST_BODY_SIZE, labels.clone()),
                response: histogram(names::RESPONSE_BODY_SIZE, labels),
            }
        })
    }

    fn streams(&self, kind: StreamKind) -> Gauge {
        self.streams.get_or_insert_with(&kind, || {
            let labels = vec![self.label(), label(names::STREAM_KIND, kind.label())];
            gauge(names::ACTIVE_STREAMS, labels)
        })
    }

    fn rejections(&self) -> &Counter {
        self.rejections
            .get_or_init(|| counter(names::RATE_LIMIT_REJECTIONS, vec![self.label()]))
    }

    fn label(&self) -> Label {
        label(names::HTTP_ROUTE, self.route.clone())
    }
}

/// Values that are made once for each key and never removed.
#[derive(Debug)]
struct Cache<K, V>(RwLock<FxHashMap<K, V>>);

impl<K, V> Default for Cache<K, V> {
    fn default() -> Self {
        Self(RwLock::new(FxHashMap::default()))
    }
}

impl<K: Eq + Hash, V: Clone> Cache<K, V> {
    fn get_or_insert_with<Q>(&self, key: &Q, create: impl FnOnce() -> V) -> V
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ToOwned<Owned = K> + ?Sized,
    {
        let known = self.0.read().unwrap_or_else(PoisonError::into_inner).get(key).cloned();
        known.unwrap_or_else(|| {
            self.0
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(key.to_owned())
                .or_insert_with(create)
                .clone()
        })
    }
}

/// The facade does not tell whether it has a recorder. Without one it uses a type without data, whose handles do nothing.
///
/// A recorder of an application can have no data either, so the handle decides. It alone is not enough, because a
/// recorder can turn single metrics off.
fn is_recorder_installed() -> bool {
    metrics::with_recorder(|recorder| {
        if size_of_val(recorder) > 0 {
            return true;
        }
        let labels = vec![label(names::HTTP_REQUEST_METHOD, "GET")];
        let key = Key::from_parts(names::ACTIVE_REQUESTS.name, labels);
        let is_converted = Cell::new(false);
        recorder
            .register_gauge(&key, &ORIGIN)
            .increment(ZeroProbe(&is_converted));
        is_converted.get()
    })
}

/// A zero that notes its conversion. A handle that does nothing does not convert its argument.
struct ZeroProbe<'a>(&'a Cell<bool>);

impl IntoF64 for ZeroProbe<'_> {
    fn into_f64(self) -> f64 {
        self.0.set(true);
        0.0
    }
}

/// Tell the recorder the unit and the description of every metric.
fn describe() {
    metrics::with_recorder(|recorder| {
        for metric in names::METRICS {
            let name = KeyName::from_const_str(metric.name);
            let description = SharedString::const_str(metric.description);
            let unit = Some(match metric.unit {
                "s" => Unit::Seconds,
                "By" => Unit::Bytes,
                _ => Unit::Count,
            });
            match metric.kind {
                MetricKind::Counter => recorder.describe_counter(name, unit, description),
                MetricKind::Gauge => recorder.describe_gauge(name, unit, description),
                MetricKind::Histogram => recorder.describe_histogram(name, unit, description),
            }
        }
    });
}

fn label(field: FieldName, value: impl Into<SharedString>) -> Label {
    Label::new(field.name, value)
}

fn counter(metric: MetricName, labels: Vec<Label>) -> Counter {
    let key = Key::from_parts(metric.name, labels);
    metrics::with_recorder(|recorder| recorder.register_counter(&key, &ORIGIN))
}

fn gauge(metric: MetricName, labels: Vec<Label>) -> Gauge {
    let key = Key::from_parts(metric.name, labels);
    metrics::with_recorder(|recorder| recorder.register_gauge(&key, &ORIGIN))
}

fn histogram(metric: MetricName, labels: Vec<Label>) -> Histogram {
    let key = Key::from_parts(metric.name, labels);
    metrics::with_recorder(|recorder| recorder.register_histogram(&key, &ORIGIN))
}

/// A handler can answer with a status above 599, which has no class.
const fn status_class(status: StatusCode) -> &'static str {
    match status.as_u16() / 100 {
        1 => "1xx",
        2 => "2xx",
        3 => "3xx",
        4 => "4xx",
        5 => "5xx",
        _ => "other",
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a body of more than 2^53 bytes does not need every digit"
)]
const fn as_float(bytes: u64) -> f64 {
    bytes as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use metrics::{CounterFn, GaugeFn, HistogramFn, NoopRecorder, Recorder, with_local_recorder};

    /// Has no data, like a recorder that writes to a static or to the log.
    struct Stateless;

    /// Accepts every value and keeps none.
    struct Ignored;

    impl CounterFn for Ignored {
        fn increment(&self, _value: u64) {}
        fn absolute(&self, _value: u64) {}
    }

    impl GaugeFn for Ignored {
        fn increment(&self, _value: f64) {}
        fn decrement(&self, _value: f64) {}
        fn set(&self, _value: f64) {}
    }

    impl HistogramFn for Ignored {
        fn record(&self, _value: f64) {}
    }

    impl Recorder for Stateless {
        fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
        fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
        fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn register_counter(&self, _: &Key, _: &Metadata<'_>) -> Counter {
            Counter::from_arc(Arc::new(Ignored))
        }

        fn register_gauge(&self, _: &Key, _: &Metadata<'_>) -> Gauge {
            Gauge::from_arc(Arc::new(Ignored))
        }

        fn register_histogram(&self, _: &Key, _: &Metadata<'_>) -> Histogram {
            Histogram::from_arc(Arc::new(Ignored))
        }
    }

    /// Adds up the open streams of every kind and route, and does nothing with the other metrics.
    #[derive(Default)]
    struct OpenStreams(Arc<Total>);

    #[derive(Default)]
    struct Total(Mutex<f64>);

    impl Total {
        fn add(&self, value: f64) {
            *self.0.lock().expect("no test panicked") += value;
        }
    }

    impl GaugeFn for Total {
        fn increment(&self, value: f64) {
            self.add(value);
        }
        fn decrement(&self, value: f64) {
            self.add(-value);
        }
        fn set(&self, _value: f64) {}
    }

    impl OpenStreams {
        #[track_caller]
        fn assert(&self, expected: f64) {
            let open = *self.0.0.lock().expect("no test panicked");
            assert!((open - expected).abs() < f64::EPSILON, "{open} is not {expected}");
        }
    }

    impl Recorder for OpenStreams {
        fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
        fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
        fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

        fn register_counter(&self, _: &Key, _: &Metadata<'_>) -> Counter {
            Counter::noop()
        }

        fn register_gauge(&self, key: &Key, _: &Metadata<'_>) -> Gauge {
            if key.name() == names::ACTIVE_STREAMS.name {
                let total = Arc::clone(&self.0);
                Gauge::from_arc(total)
            } else {
                Gauge::noop()
            }
        }

        fn register_histogram(&self, _: &Key, _: &Metadata<'_>) -> Histogram {
            Histogram::noop()
        }
    }

    fn streamed() -> Response {
        Response::new(Body::from_stream(futures::stream::pending::<
            Result<Bytes, std::convert::Infallible>,
        >()))
    }

    #[test]
    fn a_recorder_is_found_also_when_it_has_no_data_or_ignores_some_metrics() {
        assert!(!with_local_recorder(&NoopRecorder, is_recorder_installed));
        assert!(with_local_recorder(&Stateless, is_recorder_installed));
        assert!(with_local_recorder(&OpenStreams::default(), is_recorder_installed));
    }

    #[test]
    fn a_response_without_a_known_length_is_an_open_stream_until_it_is_dropped() {
        let streams = OpenStreams::default();
        with_local_recorder(&streams, || {
            let metrics = HttpMetrics::new(&RouteTable::default()).request(&Method::GET, Some("/export"));

            let sized = metrics.measure_response(Response::new(Body::from("sized")));
            streams.assert(0.0);
            drop(sized);

            let response = metrics.measure_response(streamed());
            streams.assert(1.0);
            drop(response);
            streams.assert(0.0);
        });
    }

    #[test]
    fn a_stream_that_counts_itself_is_not_counted_twice() {
        let streams = OpenStreams::default();
        with_local_recorder(&streams, || {
            let application = Arc::new(HttpMetrics::new(&RouteTable::default()));
            let metrics = application.request(&Method::GET, Some("/events"));
            let mut request = Request::new(Body::empty());
            request.extensions_mut().insert(application);
            let request = metrics.measure_request(request);

            let stream = ActiveStream::open(request.extensions(), "/events", StreamKind::Sse);
            let response = metrics.measure_response(streamed());
            streams.assert(1.0);

            drop(response);
            streams.assert(1.0);
            drop(stream);
            streams.assert(0.0);
        });
    }

    #[test]
    fn every_status_has_a_class() {
        for (status, class) in [
            (101, "1xx"),
            (204, "2xx"),
            (304, "3xx"),
            (422, "4xx"),
            (599, "5xx"),
            (999, "other"),
        ] {
            let status = StatusCode::from_u16(status).expect("a valid status");
            assert_eq!(status_class(status), class);
        }
    }
}
