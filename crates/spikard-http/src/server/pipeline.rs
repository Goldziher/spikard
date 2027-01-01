//! Steps 10 to 13 of the request pipeline, and the entry points for a JSON-RPC call.

use super::body_step::{self, invalid_json};
use super::layers::on_response::ResponseHooksRan;
use super::layers::{Step, StepProbe, auth, rate_limit};
use super::policy::RoutePolicy;
use super::request_extraction::extract_headers;
use super::route_table::template_of;
use crate::connection::ConnectionId;
use crate::di_handler::{call_with_dependencies, handler_span};
use crate::error::{Error, loggable_failures};
use crate::lifecycle::{HookOutcome, RequestHook, ResponseHook, run_request_hooks, run_response_hooks};
use crate::middleware::multipart::MultipartLimits;
use crate::response::into_axum;
use crate::telemetry::metrics::{ActiveStream, StreamKind};
use crate::telemetry::names;
use crate::{
    ByteStream, EventStream, Handler, HandlerCapabilities, HandlerResult, HttpResponse, LifecycleHookPhase,
    LifecycleHooks, MultipartConfig, ProblemCode, RequestData, ResponseValidationMode, Route, SchemaValidator,
    StaticResponseHandler, StreamError,
};
use axum::extract::Request;
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::Stream;
use serde_json::Value;
use spikard_core::di::DependencyContainer;
use spikard_core::{ProblemFieldError, ResponseBody};
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tracing::field::Empty;
use tracing::{Instrument, Span, info_span};

/// Everything that steps 10 to 13 need for one route. Built once, with the router.
#[derive(Clone)]
pub(crate) struct RouteRuntime {
    pub(crate) route: Route,
    /// The path without type hints, for `RequestData::route`
    pub(crate) template: Arc<str>,
    /// The handler of the route, or the one that returns its static response
    pub(crate) handler: Arc<dyn Handler>,
    /// Read once from the handler
    pub(crate) capabilities: HandlerCapabilities,
    pub(crate) policy: Arc<RoutePolicy>,
    /// The keys that the handler needs from `container`. A static response needs none.
    pub(crate) dependencies: Arc<[String]>,
    pub(crate) container: Option<Arc<DependencyContainer>>,
    pub(crate) multipart: MultipartLimits,
    pub(crate) probe: StepProbe,
}

impl RouteRuntime {
    /// Prepare a route. `multipart` holds the limits of the server.
    pub(crate) fn new(
        route: Route,
        handler: Arc<dyn Handler>,
        policy: Arc<RoutePolicy>,
        container: Option<Arc<DependencyContainer>>,
        multipart: &MultipartConfig,
        probe: StepProbe,
    ) -> Self {
        let capabilities = handler.capabilities();
        let (handler, dependencies): (Arc<dyn Handler>, Arc<[String]>) = match &capabilities.static_response {
            Some(response) => (Arc::new(StaticResponseHandler::new(response.clone())), Arc::from([])),
            None => (handler, Arc::from(route.handler_dependencies.as_slice())),
        };
        Self {
            template: Arc::from(template_of(&route.path)),
            capabilities,
            dependencies,
            multipart: MultipartLimits::resolve(multipart, route.multipart.as_ref(), policy.body_limit),
            route,
            handler,
            policy,
            container,
            probe,
        }
    }

    /// The same route for a call whose body holds all of its arguments.
    ///
    /// Such a call has no path, query or cookie parameters, so the parameter schema does not apply to it.
    pub(crate) fn without_parameters(&self) -> Self {
        let mut runtime = self.clone();
        runtime.route.parameter_validator = None;
        runtime
    }

    /// Whether a body that is declared as JSON is parsed before the hooks and the handler run.
    pub(super) fn parses_json(&self) -> bool {
        self.route.expects_json_body
            || self.route.request_validator.is_some()
            || (self.capabilities.parsed_body && self.capabilities.static_response.is_none())
    }
}

/// Answer an HTTP request: steps 10 to 13.
///
/// Takes the `RequestData` that step 7 put in the extensions, reads the body with
/// [`body_step::read`], calls [`execute`] and renders the result. An error keeps its
/// `FailureInfo`, for the boundary in step 7. [`ResponseHooksRan`] marks a response of the `on_response` hooks.
pub(crate) async fn serve(runtime: Arc<RouteRuntime>, request: Request) -> Response {
    match answer(&runtime, request).await {
        Ok(response) => {
            let mut response = into_axum(response);
            if !runtime.policy.hooks.on_response_hooks().is_empty() {
                response.extensions_mut().insert(ResponseHooksRan);
            }
            response
        }
        Err(error) => error.into_axum(),
    }
}

async fn answer(runtime: &RouteRuntime, request: Request) -> Result<HttpResponse, Error> {
    let (mut parts, body) = request.into_parts();
    let Some(mut data) = parts.extensions.remove::<RequestData>() else {
        return Err(Error::internal(
            "the request reached its route without the data of step 7",
        ));
    };
    // ~keep Step 9 removes the headers that describe the compressed body from the request, not from its data.
    if *data.headers() != parts.headers {
        *data.headers_mut() = parts.headers;
    }

    let data = body_step::read(runtime, data, body).await?;
    let response = execute(runtime, data).await?;
    Ok(observe_stream(response, &parts.extensions, &runtime.template))
}

/// Count the body of a response as an open stream if it is one, and give server-sent events the span of a connection.
///
/// `extensions` are those of the request.
fn observe_stream(response: HttpResponse, extensions: &Extensions, route: &str) -> HttpResponse {
    let kind = match response.body() {
        ResponseBody::Stream(_) => StreamKind::Body,
        ResponseBody::Events(_) => StreamKind::Sse,
        _ => return response,
    };
    let active = ActiveStream::open(extensions, route, kind);
    let (status, headers, body) = response.into_parts();
    let body = match body {
        ResponseBody::Stream(chunks) => {
            let chunks = ObservedStream::new(chunks.into_boxed(), Span::none(), active);
            ResponseBody::Stream(ByteStream::from_boxed(Box::pin(chunks)))
        }
        ResponseBody::Events(events) => {
            let events = ObservedStream::new(events.into_boxed(), sse_connection_span(ConnectionId::next()), active);
            ResponseBody::Events(EventStream::from_boxed(Box::pin(events)))
        }
        other => other,
    };
    let mut observed = HttpResponse::new(status).with_body(body);
    *observed.headers_mut() = headers;
    observed
}

/// The span of a stream of server-sent events. Its end is recorded with [`EventsEnd::record`].
pub(crate) fn sse_connection_span(id: ConnectionId) -> Span {
    info_span!(
        names::SSE_CONNECTION_SPAN.name,
        { names::CONNECTION_ID.name } = %id,
        { names::CONNECTION_EVENTS.name } = Empty,
        { names::CONNECTION_END.name } = Empty,
    )
}

/// Why a stream of server-sent events ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EventsEnd {
    /// The producer had no more events
    Completed,
    /// The producer failed or panicked
    HandlerFailed,
    /// The client is gone, or the stream was silent for too long
    Dropped,
    /// The server aborted its connections
    Shutdown,
}

impl EventsEnd {
    /// Record the end of the connection of `span`, and how many events were sent.
    pub(crate) fn record(self, span: &Span, events: u64) {
        let end = match self {
            Self::Completed => "completed",
            Self::HandlerFailed => "handler_failed",
            Self::Dropped => "dropped",
            Self::Shutdown => "shutdown",
        };
        span.record(names::CONNECTION_EVENTS.name, events);
        span.record(names::CONNECTION_END.name, end);
    }
}

/// The items of a response stream. The span and the count of the stream end when it is dropped.
struct ObservedStream<T> {
    items: Pin<Box<dyn Stream<Item = Result<T, StreamError>> + Send>>,
    sent: u64,
    end: EventsEnd,
    span: Span,
    _active: ActiveStream,
}

impl<T> ObservedStream<T> {
    fn new(
        items: Pin<Box<dyn Stream<Item = Result<T, StreamError>> + Send>>,
        span: Span,
        active: ActiveStream,
    ) -> Self {
        Self {
            items,
            sent: 0,
            end: EventsEnd::Dropped,
            span,
            _active: active,
        }
    }
}

impl<T> Stream for ObservedStream<T> {
    type Item = Result<T, StreamError>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        let polled = this.span.in_scope(|| this.items.as_mut().poll_next(context));
        match &polled {
            Poll::Pending => {}
            Poll::Ready(Some(Ok(_))) => this.sent += 1,
            Poll::Ready(Some(Err(_))) => this.end = EventsEnd::HandlerFailed,
            Poll::Ready(None) if this.end == EventsEnd::Dropped => this.end = EventsEnd::Completed,
            Poll::Ready(None) => {}
        }
        polled
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.items.size_hint()
    }
}

impl<T> Drop for ObservedStream<T> {
    fn drop(&mut self) {
        self.end.record(&self.span, self.sent);
    }
}

/// Run steps 11 to 13. The caller has read the body and applied steps 6 and 8.
///
/// Records [`Step::Validation`], [`Step::Handler`] and [`Step::ResponseValidation`] when it enters them. In order:
///
/// 1. the `pre_validation` hooks, the validation of the body and then of the parameters, the `pre_handler` hooks;
/// 2. the dependencies, then the handler. A static response takes the place of the handler here, and only here;
/// 3. the check of the response with [`check_response`], then the `on_response` hooks, whose changes are not checked.
///
/// A hook that answers skips to the `on_response` hooks, and its response is not checked.
///
/// Each phase with a hook, the validation, the dependencies and the handler have a span each.
///
/// # Errors
///
/// Returns the failure of the step. The `on_response` hooks do not run for it.
pub(crate) async fn execute(runtime: &RouteRuntime, mut request: RequestData) -> Result<HttpResponse, Error> {
    let hooks = runtime.policy.hooks.as_ref();
    request.set_route(Arc::clone(&runtime.template));

    runtime.probe.record(Step::Validation);
    let mut request = match run_phase(
        LifecycleHookPhase::PreValidation,
        hooks.pre_validation_hooks(),
        hooks,
        request,
    )
    .await?
    {
        ControlFlow::Continue(request) => request,
        ControlFlow::Break(response) => return Ok(response),
    };
    validate_in_span(runtime, &mut request)?;
    let request = match run_phase(
        LifecycleHookPhase::PreHandler,
        hooks.pre_handler_hooks(),
        hooks,
        request,
    )
    .await?
    {
        ControlFlow::Continue(request) => request,
        ControlFlow::Break(response) => return Ok(response),
    };

    runtime.probe.record(Step::Handler);
    let seen = (!hooks.on_response_hooks().is_empty()).then(|| request.clone());
    let response = call_handler(runtime, request).await?;

    runtime.probe.record(Step::ResponseValidation);
    check_response(runtime, &response)?;
    match seen {
        Some(seen) => run_on_response(hooks.on_response_hooks(), response, &seen).await,
        None => Ok(response),
    }
}

/// Run the hooks of one request phase. When one answers, run the `on_response` hooks and break with the response.
async fn run_phase(
    phase: LifecycleHookPhase,
    phase_hooks: &[Arc<dyn RequestHook>],
    hooks: &LifecycleHooks,
    request: RequestData,
) -> Result<ControlFlow<HttpResponse, RequestData>, Error> {
    if phase_hooks.is_empty() {
        return Ok(ControlFlow::Continue(request));
    }
    let seen = request.clone();
    let run = run_request_hooks(phase_hooks, request);
    match run.instrument(hook_span(phase)).await? {
        HookOutcome::Continue(request) => Ok(ControlFlow::Continue(request)),
        HookOutcome::Respond(response) => run_on_response(hooks.on_response_hooks(), response, &seen)
            .await
            .map(ControlFlow::Break),
    }
}

/// Run the `on_response` hooks in their span, if there are any.
pub(crate) async fn run_on_response(
    hooks: &[Arc<dyn ResponseHook>],
    response: HttpResponse,
    request: &RequestData,
) -> Result<HttpResponse, Error> {
    if hooks.is_empty() {
        return Ok(response);
    }
    run_response_hooks(hooks, response, request)
        .instrument(hook_span(LifecycleHookPhase::OnResponse))
        .await
}

/// The span around the hooks of one phase. The caller opens it only when the phase has a hook.
pub(crate) fn hook_span(phase: LifecycleHookPhase) -> Span {
    let phase = match phase {
        LifecycleHookPhase::OnRequest => "on_request",
        LifecycleHookPhase::PreValidation => "pre_validation",
        LifecycleHookPhase::PreHandler => "pre_handler",
        LifecycleHookPhase::OnResponse => "on_response",
        LifecycleHookPhase::OnError => "on_error",
    };
    info_span!(names::HOOK_SPAN.name, { names::HOOK_PHASE.name } = phase)
}

/// [`validate`] in its span, if the route has something to check.
fn validate_in_span(runtime: &RouteRuntime, request: &mut RequestData) -> Result<(), Error> {
    let checks_parameters = runtime.route.parameter_validator.is_some() && runtime.capabilities.parameters_validated;
    if runtime.route.request_validator.is_none() && !checks_parameters {
        return Ok(());
    }
    let span = info_span!(
        names::VALIDATION_SPAN.name,
        { names::VALIDATION_ERROR_COUNT.name } = Empty
    );
    let result = span.in_scope(|| validate(runtime, request));
    let count = match &result {
        Ok(()) => 0,
        Err(Error::Validation { errors }) => errors.len(),
        Err(_) => 1,
    };
    span.record(names::VALIDATION_ERROR_COUNT.name, count);
    result
}

/// Check the body and the parameters against the schemas of the route.
fn validate(runtime: &RouteRuntime, request: &mut RequestData) -> Result<(), Error> {
    if let Some(validator) = &runtime.route.request_validator {
        let body = request.json()?;
        // ~keep An empty body is `null` for a handler, but it is not the JSON that a schema describes.
        if body.is_null() && request.body().is_empty() {
            return Err(invalid_json());
        }
        validator.validate(body)?;
    }

    if let Some(validator) = &runtime.route.parameter_validator
        && runtime.capabilities.parameters_validated
    {
        let headers = if validator.requires_headers() {
            extract_headers(request.headers())
        } else {
            HashMap::new()
        };
        let validated = validator.validate_and_extract(
            request.query(),
            request.raw_query(),
            request.path_params(),
            &headers,
            request.cookies(),
        )?;
        request.set_validated_params(validated);
    }
    Ok(())
}

/// Check a response against the response schema of the route, as `ServerConfig::response_validation` says.
///
/// # Errors
///
/// Returns [`Error::ResponseValidation`] for a mismatch when the mode is `Enforce`. The mode `Log` logs it instead.
fn check_response(runtime: &RouteRuntime, response: &HttpResponse) -> Result<(), Error> {
    let enforce = match runtime.policy.response_validation {
        ResponseValidationMode::Off => return Ok(()),
        ResponseValidationMode::Log => false,
        ResponseValidationMode::Enforce => true,
    };
    let Some(validator) = &runtime.route.response_validator else {
        return Ok(());
    };

    let errors = response_failures(validator, response);
    if errors.is_empty() {
        return Ok(());
    }
    if enforce {
        return Err(Error::ResponseValidation { errors });
    }

    tracing::warn!(
        code = ProblemCode::ResponseValidationFailed.as_str(),
        count = errors.len(),
        failures = ?loggable_failures(&errors),
        "the response does not match its schema"
    );
    Ok(())
}

/// What is wrong with the JSON body of a response.
///
/// The list is empty for a response that the schema does not describe: one without a 2xx status or a body, a part of a
/// document, a stream, a body that the handler encoded, and bytes or text whose content type is not JSON.
fn response_failures(validator: &SchemaValidator, response: &HttpResponse) -> Vec<ProblemFieldError> {
    let status = response.status();
    if !status.is_success()
        || matches!(
            status,
            StatusCode::NO_CONTENT | StatusCode::RESET_CONTENT | StatusCode::PARTIAL_CONTENT
        )
    {
        return Vec::new();
    }

    let body: &[u8] = match response.body() {
        ResponseBody::Json(value) => return validator.failures(value),
        ResponseBody::Bytes(bytes) => bytes.as_ref(),
        ResponseBody::Text(text) => text.as_bytes(),
        _ => return Vec::new(),
    };
    let headers = response.headers();
    if body.is_empty() || headers.contains_key(CONTENT_ENCODING) || !declares_json(headers) {
        return Vec::new();
    }
    serde_json::from_slice::<Value>(body).map_or_else(
        |error| {
            vec![ProblemFieldError {
                error_type: "json_parse_error".to_string(),
                loc: vec!["body".to_string()],
                msg: format!("Invalid JSON: {error}"),
                input: None,
                ctx: None,
            }]
        },
        |value| validator.failures(&value),
    )
}

/// Whether the content type is `application/json` or ends with `+json`. A gRPC or gRPC-Web body is framed messages,
/// so it is not JSON, also with `+json`.
fn declares_json(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|media_type| media_type.trim().to_ascii_lowercase())
        .is_some_and(|media_type| {
            media_type == "application/json"
                || (media_type.ends_with("+json") && !media_type.starts_with("application/grpc"))
        })
}

async fn call_handler(runtime: &RouteRuntime, mut request: RequestData) -> HandlerResult {
    let handler = runtime.handler.as_ref();
    let name = Some(runtime.route.handler_name.as_str()).filter(|name| !name.is_empty());
    match &runtime.container {
        Some(container) if !runtime.dependencies.is_empty() => {
            call_with_dependencies(
                handler,
                &runtime.capabilities,
                container,
                &runtime.dependencies,
                name,
                request,
            )
            .await
        }
        _ => {
            runtime.capabilities.restrict(&mut request);
            async move { handler.call(request).await }
                .instrument(handler_span(name))
                .await
        }
    }
}

/// Run steps 6 and 8 for a call that did not arrive as an HTTP request of its own, and set its claims.
///
/// Uses [`rate_limit::check_call`] with the extensions of the request, then [`auth::authenticate`].
///
/// # Errors
///
/// Returns [`Error::RateLimited`], [`Error::Unauthorized`] or [`Error::Forbidden`].
pub(crate) async fn admit(policy: &RoutePolicy, request: &mut RequestData) -> Result<(), Error> {
    rate_limit::check_call(policy, request.extensions())?;

    match auth::authenticate(policy, request.headers(), request.uri()).await? {
        Some(claims) => request.set_claims(claims),
        // ~keep The claims of the carrying request belong to its own policy.
        None => request.clear_claims(),
    }
    Ok(())
}

/// Routes for the tests of the inner steps.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::server::route_table::RouteFamily;
    use serde_json::json;
    use std::future::Future;
    use std::pin::Pin;

    /// A policy without any setting.
    pub(crate) fn policy() -> RoutePolicy {
        RoutePolicy {
            family: RouteFamily::User,
            public: false,
            cors: None,
            request_id: false,
            timeout: None,
            stream_idle_timeout: None,
            body_limit: None,
            rate_limit: None,
            jwt: None,
            api_key: None,
            authorization: None,
            compression: None,
            hooks: Arc::default(),
            response_validation: crate::ResponseValidationMode::Off,
            expose_error_details: false,
        }
    }

    pub(crate) fn runtime(route: Route, handler: Arc<dyn Handler>) -> RouteRuntime {
        runtime_with(route, handler, policy(), StepProbe::default())
    }

    pub(crate) fn runtime_with(
        route: Route,
        handler: Arc<dyn Handler>,
        policy: RoutePolicy,
        probe: StepProbe,
    ) -> RouteRuntime {
        RouteRuntime::new(
            route,
            handler,
            Arc::new(policy),
            None,
            &MultipartConfig::default(),
            probe,
        )
    }

    /// Answers with what it receives.
    #[derive(Default)]
    pub(crate) struct Echo {
        pub(crate) capabilities: HandlerCapabilities,
    }

    impl Handler for Echo {
        fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                let header = request.header("x-hook").and_then(|value| value.to_str().ok());
                Ok(HttpResponse::json(json!({
                    "body": request.json()?,
                    "header": header,
                    "path_params": request.path_params(),
                    "validated_params": request.validated_params(),
                    "route": request.route(),
                })))
            })
        }

        fn capabilities(&self) -> HandlerCapabilities {
            self.capabilities.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Echo, policy, runtime, runtime_with};
    use super::*;
    use crate::error::FailureInfo;
    use crate::lifecycle::{HookError, request_hook, response_hook};
    use crate::rate_limiter::RateLimiter;
    use crate::{Claims, ParameterValidator, ProblemCode, RateLimitConfig, SchemaValidator, StaticResponse};
    use axum::body::Body;
    use axum::http::header::CONTENT_TYPE;
    use axum::http::{HeaderValue, Method, StatusCode};
    use bytes::Bytes;
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use spikard_core::ResponseBody;
    use spikard_core::di::ValueDependency;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<&'static str>>>;

    /// A handler that no test may reach.
    struct Unreachable;

    impl Handler for Unreachable {
        fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async { panic!("the handler must not run") })
        }
    }

    /// Answers with the text of the dependency `greeting`.
    struct Greet;

    impl Handler for Greet {
        fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
            Box::pin(async move {
                let greeting = request
                    .dependencies()
                    .and_then(|resolved| resolved.get::<String>("greeting"))
                    .ok_or_else(|| Error::internal("there is no greeting"))?;
                Ok(HttpResponse::text(greeting.as_str()))
            })
        }
    }

    fn log_request(log: &Log, name: &'static str) -> Arc<dyn RequestHook> {
        let log = Arc::clone(log);
        request_hook(name, move |request| {
            log.lock().expect("the log").push(name);
            async move { Ok(HookOutcome::Continue(request)) }
        })
    }

    fn entries(log: &Log) -> Vec<&'static str> {
        log.lock().expect("the log").clone()
    }

    fn with_hooks(route: Route, handler: Arc<dyn Handler>, hooks: LifecycleHooks) -> RouteRuntime {
        let policy = RoutePolicy {
            hooks: Arc::new(hooks),
            ..policy()
        };
        runtime_with(route, handler, policy, StepProbe::default())
    }

    /// A route whose body needs the property `name`.
    fn named() -> Route {
        let schema = json!({"type": "object", "required": ["name"]});
        Route {
            method: crate::Method::Post,
            request_validator: Some(Arc::new(SchemaValidator::new(schema).expect("a valid schema"))),
            ..Route::default()
        }
    }

    /// Send a request through [`serve`], with the data that step 7 leaves behind.
    async fn send(runtime: RouteRuntime, mut request: Request) -> Response {
        let data = RequestData::builder(request.method().clone(), request.uri().clone())
            .headers(request.headers().clone())
            .build();
        assert!(!data.is_body_read());
        request.extensions_mut().insert(data);
        serve(Arc::new(runtime), request).await
    }

    fn post_json(body: &'static str) -> Request {
        Request::post("/")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .expect("a valid request")
    }

    async fn json_of(response: Response) -> Value {
        let body = response.into_body().collect().await.expect("the body reads").to_bytes();
        serde_json::from_slice(&body).unwrap_or_else(|error| panic!("{error}: {body:?}"))
    }

    #[test]
    fn a_grpc_body_is_not_validated_as_json() {
        let declares = |content_type: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(CONTENT_TYPE, axum::http::HeaderValue::from_static(content_type));
            declares_json(&headers)
        };
        assert!(declares("application/problem+json"));
        for content_type in ["application/grpc+json", "Application/gRPC-Web+JSON; charset=utf-8"] {
            assert!(!declares(content_type), "{content_type}");
        }
    }

    #[tokio::test]
    async fn invalid_body_runs_pre_validation_only() {
        let log = Log::default();
        let hooks = LifecycleHooks::builder()
            .pre_validation(log_request(&log, "pre_validation"))
            .pre_handler(log_request(&log, "pre_handler"))
            .build();

        let response = send(with_hooks(named(), Arc::new(Unreachable), hooks), post_json("{}")).await;

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(response.extensions().get::<FailureInfo>().is_some());
        assert_eq!(json_of(response).await["code"], "validation_error");
        assert_eq!(entries(&log), ["pre_validation"]);
    }

    #[tokio::test]
    async fn an_empty_body_is_refused_even_if_the_schema_accepts_null() {
        for method in [Method::GET, Method::DELETE, Method::POST] {
            let nullable = SchemaValidator::new(json!({"type": ["object", "null"]})).expect("a valid schema");
            let route = Route {
                request_validator: Some(Arc::new(nullable)),
                ..Route::default()
            };
            let runtime = with_hooks(route, Arc::new(Unreachable), LifecycleHooks::default());
            let request = Request::builder()
                .method(method.clone())
                .uri("/")
                .body(Body::empty())
                .expect("a valid request");

            let response = send(runtime, request).await;

            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{method}");
            let problem = json_of(response).await;
            assert_eq!(problem["detail"], "Invalid JSON in request body", "{method}");
        }
    }

    #[tokio::test]
    async fn pre_handler_reads_json_body() {
        let read = Arc::new(Mutex::new(Value::Null));
        let hook = {
            let read = Arc::clone(&read);
            request_hook("read", move |request: RequestData| {
                let body = request.json().cloned();
                if let Ok(body) = body {
                    *read.lock().expect("the value") = body;
                }
                async move { Ok(HookOutcome::Continue(request)) }
            })
        };
        let hooks = LifecycleHooks::builder().pre_handler(hook).build();

        let response = send(
            with_hooks(named(), Arc::new(Echo::default()), hooks),
            post_json(r#"{"name":"Ada"}"#),
        )
        .await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*read.lock().expect("the value"), json!({"name": "Ada"}));
    }

    #[tokio::test]
    async fn pre_validation_body_change_is_validated() {
        let replace = |body: Value| {
            request_hook("replace", move |mut request: RequestData| {
                request.set_json(body.clone());
                async move { Ok(HookOutcome::Continue(request)) }
            })
        };
        let cases = [
            (json!({"name": "Ada"}), "{}", StatusCode::OK),
            (json!({}), r#"{"name":"Ada"}"#, StatusCode::UNPROCESSABLE_ENTITY),
        ];
        for (replacement, sent, expected) in cases {
            let hooks = LifecycleHooks::builder().pre_validation(replace(replacement)).build();

            let response = send(with_hooks(named(), Arc::new(Echo::default()), hooks), post_json(sent)).await;

            assert_eq!(response.status(), expected, "{sent}");
        }
    }

    #[tokio::test]
    async fn pre_handler_changes_reach_the_handler() {
        let hook = request_hook("change", |mut request: RequestData| async move {
            request.set_json(json!({"name": "Grace"}));
            request
                .headers_mut()
                .insert("x-hook", HeaderValue::from_static("from-hook"));
            Ok(HookOutcome::Continue(request))
        });
        let hooks = LifecycleHooks::builder().pre_handler(hook).build();

        let response = send(
            with_hooks(named(), Arc::new(Echo::default()), hooks),
            post_json(r#"{"name":"Ada"}"#),
        )
        .await;

        let echo = json_of(response).await;
        assert_eq!(echo["body"], json!({"name": "Grace"}));
        assert_eq!(echo["header"], "from-hook");
    }

    #[tokio::test]
    async fn a_hook_that_answers_skips_to_the_on_response_hooks() {
        let log = Log::default();
        let answer = request_hook("answer", |_request| async {
            Ok(HookOutcome::Respond(HttpResponse::new(StatusCode::IM_A_TEAPOT)))
        });
        let mark = response_hook("mark", |mut response: HttpResponse| async move {
            response.headers_mut().insert("x-mark", HeaderValue::from_static("yes"));
            Ok(response)
        });
        let hooks = LifecycleHooks::builder()
            .pre_validation(answer)
            .pre_handler(log_request(&log, "pre_handler"))
            .on_response(mark)
            .build();

        let response = send(with_hooks(named(), Arc::new(Unreachable), hooks), post_json("{}")).await;

        assert_eq!(response.status(), StatusCode::IM_A_TEAPOT);
        assert_eq!(response.headers()["x-mark"], "yes");
        assert!(entries(&log).is_empty());
    }

    #[tokio::test]
    async fn a_failing_hook_ends_the_request() {
        let broken = request_hook("audit", |_request| async { Err(HookError::new("disk full")) });
        let hooks = LifecycleHooks::builder().pre_handler(broken).build();

        let error = execute(
            &with_hooks(Route::default(), Arc::new(Unreachable), hooks),
            RequestData::default(),
        )
        .await
        .expect_err("the hook fails");

        assert!(
            matches!(&error, Error::Hook { name, .. } if name == "audit"),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn the_handler_gets_the_parameters_and_the_template_of_the_route() {
        let schema = json!({
            "type": "object",
            "properties": {"id": {"type": "integer", "source": "path"}},
            "required": ["id"]
        });
        let route = || Route {
            path: "/items/{id:int}".to_string(),
            parameter_validator: Some(ParameterValidator::new(schema.clone()).expect("a valid schema")),
            ..Route::default()
        };
        let with_id = |id: &str| {
            let mut request = RequestData::default();
            request.mark_body_read(Bytes::new());
            request.set_path_params(HashMap::from([("id".to_string(), id.to_string())]));
            request
        };

        let found = execute(&runtime(route(), Arc::new(Echo::default())), with_id("7"))
            .await
            .expect("the ID is an integer");
        let error = execute(&runtime(route(), Arc::new(Unreachable)), with_id("x"))
            .await
            .expect_err("the ID is not an integer");

        let echo = json_of(into_axum(found)).await;
        assert_eq!(echo["path_params"], json!({"id": "7"}));
        assert_eq!(echo["validated_params"], json!({"id": 7}));
        assert_eq!(echo["route"], "/items/{id}");
        assert_eq!(error.code(), ProblemCode::ValidationError);
    }

    #[tokio::test]
    async fn the_dependencies_reach_the_handler() {
        let mut container = DependencyContainer::new();
        container
            .register(
                "greeting".to_string(),
                Arc::new(ValueDependency::new("greeting", "hello".to_string())),
            )
            .expect("a new key");
        let container = Arc::new(container);
        let runtime = |key: &str| {
            RouteRuntime::new(
                Route {
                    handler_dependencies: vec![key.to_string()],
                    ..Route::default()
                },
                Arc::new(Greet),
                Arc::new(policy()),
                Some(Arc::clone(&container)),
                &MultipartConfig::default(),
                StepProbe::default(),
            )
        };

        let response = execute(&runtime("greeting"), RequestData::default())
            .await
            .expect("the dependency resolves");
        let error = execute(&runtime("missing"), RequestData::default())
            .await
            .expect_err("the key is unknown");

        assert!(matches!(response.body(), ResponseBody::Text(text) if text == "hello"));
        assert_eq!(error.code(), ProblemCode::DependencyError);
    }

    #[tokio::test]
    async fn a_static_response_replaces_the_handler_only() {
        /// Declares a response and panics when it is called.
        struct Declares;

        impl Handler for Declares {
            fn call(&self, _request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
                Box::pin(async { panic!("the handler must not run") })
            }

            fn capabilities(&self) -> HandlerCapabilities {
                HandlerCapabilities::builder()
                    .static_response(StaticResponse {
                        body: Bytes::from_static(b"pong"),
                        ..StaticResponse::default()
                    })
                    .build()
            }
        }

        let log = Log::default();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let hooks = LifecycleHooks::builder()
            .pre_validation(log_request(&log, "pre_validation"))
            .pre_handler(log_request(&log, "pre_handler"))
            .build();
        let policy = RoutePolicy {
            hooks: Arc::new(hooks),
            ..policy()
        };
        let route = Route {
            handler_dependencies: vec!["unused".to_string()],
            ..Route::default()
        };
        let runtime = runtime_with(route, Arc::new(Declares), policy, StepProbe::new(Arc::clone(&steps)));

        let response = send(runtime, Request::get("/").body(Body::empty()).expect("a valid request")).await;

        let body = response.into_body().collect().await.expect("the body reads").to_bytes();
        assert_eq!(body, "pong");
        assert_eq!(entries(&log), ["pre_validation", "pre_handler"]);
        assert_eq!(
            *steps.lock().expect("the steps"),
            [
                Step::BodyRead,
                Step::Validation,
                Step::Handler,
                Step::ResponseValidation
            ]
        );
    }

    #[tokio::test]
    async fn a_request_that_skipped_step_7_is_refused() {
        let runtime = Arc::new(runtime(Route::default(), Arc::new(Unreachable)));

        let response = serve(runtime, Request::new(Body::empty())).await;

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn each_call_takes_a_token_and_loses_the_claims_of_the_carrier() {
        let config = RateLimitConfig {
            requests: 1,
            ..RateLimitConfig::default()
        };
        let limiter = Arc::new(RateLimiter::from_config("rate_limit", &config).expect("a valid limit"));
        let policy = RoutePolicy {
            rate_limit: Some(limiter),
            ..policy()
        };
        let mut request = RequestData::default();
        request.set_claims(Arc::new(Claims::new("carrier", 0)));

        admit(&policy, &mut request).await.expect("there is one token");
        assert!(request.claims().is_none());
        let error = admit(&policy, &mut request)
            .await
            .expect_err("the second call finds no token");

        assert_eq!(error.code(), ProblemCode::RateLimited);
    }
}
