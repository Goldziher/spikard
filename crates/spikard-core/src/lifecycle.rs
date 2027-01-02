//! Lifecycle hooks: code that runs at fixed points of a request.
//!
//! | Phase | Trait | Runs |
//! | --- | --- | --- |
//! | `on_request` | [`RequestHook`] | before authentication; the body has not been read |
//! | `pre_validation` | [`RequestHook`] | after the body has been read, before validation |
//! | `pre_handler` | [`RequestHook`] | after validation, before dependencies and the handler |
//! | `on_response` | [`ResponseHook`] | after the handler or a hook that answered |
//! | `on_error` | [`ErrorHook`] | when a request fails |
//!
//! The hooks of one phase run in the order of their registration. A hook works on [`RequestData`] and
//! [`HttpResponse`], so this module depends on no server.

use crate::problem::ProblemDetails;
use crate::problem_code::ProblemCode;
use crate::request_data::RequestData;
use crate::response::HttpResponse;
use http::StatusCode;
use std::error::Error;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type BoxError = Box<dyn Error + Send + Sync>;

/// What a hook returns: a boxed future that borrows from the hook and its arguments
pub type HookFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, HookError>> + Send + 'a>>;

/// What happens after a [`RequestHook`]
///
/// There are exactly two outcomes, so a `match` needs no wildcard.
#[derive(Debug)]
#[cfg_attr(alef, alef(skip))]
#[expect(
    clippy::large_enum_variant,
    reason = "a request usually continues, so a box would cost every hook call an allocation"
)]
pub enum HookOutcome {
    /// Continue with this request
    Continue(RequestData),
    /// Answer with this response. The later request phases and the handler do not run; the `on_response` hooks do.
    Respond(HttpResponse),
}

/// Why a hook failed
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum HookError {
    /// An unexpected failure. The client receives a 500 without this text.
    #[error("{0}")]
    Failed(#[source] BoxError),
    /// The hook rejects the request with this problem, which the client receives.
    #[error("the hook rejected the request with {}", .0.code)]
    Problem(Box<ProblemDetails>),
}

impl HookError {
    /// Wrap an unexpected failure.
    ///
    /// # Example
    ///
    /// ```
    /// use spikard_core::HookError;
    ///
    /// let error = HookError::new("the audit log is full");
    /// assert_eq!(error.to_string(), "the audit log is full");
    /// ```
    #[must_use]
    pub fn new(error: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self::Failed(error.into())
    }
}

impl From<ProblemDetails> for HookError {
    fn from(problem: ProblemDetails) -> Self {
        Self::Problem(Box::new(problem))
    }
}

/// A hook of the phases `on_request`, `pre_validation` and `pre_handler`
///
/// [`request_hook`] builds one from a closure.
///
/// A hook that handles responses does not fit these phases, so a wrong registration does not compile:
///
/// ```compile_fail,E0308
/// use spikard_core::{LifecycleHooks, response_hook};
///
/// let mut hooks = LifecycleHooks::new();
/// hooks.add_on_request(response_hook("late", |response| async move { Ok(response) }));
/// ```
#[cfg_attr(alef, alef(skip))]
pub trait RequestHook: Send + Sync {
    /// Name of the hook in logs, errors and per-route references
    fn name(&self) -> &str;

    /// Inspect or change the request, or answer it.
    fn call(&self, request: RequestData) -> HookFuture<'_, HookOutcome>;
}

/// A hook of the phase `on_response`
///
/// [`response_hook`] builds one from a closure.
#[cfg_attr(alef, alef(skip))]
pub trait ResponseHook: Send + Sync {
    /// Name of the hook in logs, errors and per-route references
    fn name(&self) -> &str;

    /// Inspect or change the response. `request` is the request as the handler received it.
    fn call<'a>(&'a self, response: HttpResponse, request: &'a RequestData) -> HookFuture<'a, HttpResponse>;
}

/// A hook of the phase `on_error`
///
/// [`error_hook`] builds one from a closure.
#[cfg_attr(alef, alef(skip))]
pub trait ErrorHook: Send + Sync {
    /// Name of the hook in logs, errors and per-route references
    fn name(&self) -> &str;

    /// Inspect the failure and inspect or change the response that reports it.
    fn call<'a>(&'a self, error: &'a ErrorContext<'a>, response: HttpResponse) -> HookFuture<'a, HttpResponse>;
}

/// The failure that an [`ErrorHook`] receives
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct ErrorContext<'a> {
    code: ProblemCode,
    status: StatusCode,
    source: Option<&'a (dyn Error + Send + Sync + 'static)>,
    request: &'a RequestData,
}

impl<'a> ErrorContext<'a> {
    /// Create the context. Only a runtime and the tests of a hook do this.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(
        code: ProblemCode,
        status: StatusCode,
        source: Option<&'a (dyn Error + Send + Sync + 'static)>,
        request: &'a RequestData,
    ) -> Self {
        Self {
            code,
            status,
            source,
            request,
        }
    }

    /// The registered code that is closest to the failure
    #[must_use]
    pub const fn code(&self) -> ProblemCode {
        self.code
    }

    /// The status of the response
    #[must_use]
    pub const fn status(&self) -> StatusCode {
        self.status
    }

    /// The cause, when one is known. It is for logs: the server never sends it to the client.
    #[must_use]
    pub const fn source(&self) -> Option<&'a (dyn Error + Send + Sync + 'static)> {
        self.source
    }

    /// The request that failed, as far as the server had processed it
    #[must_use]
    pub const fn request(&self) -> &'a RequestData {
        self.request
    }
}

/// The five lifecycle phases a hook can be registered against.
///
/// Used to resolve a per-route named hook selection (`LifecycleHooksConfig` in
/// `spikard-core::http`) against the hooks actually registered on the server: a name is looked
/// up within one specific phase's registered hooks, not across all five, so a hook registered
/// for `on_response` can never be silently picked up by a route asking for `on_request`. ~keep
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleHookPhase {
    /// When a request arrives
    OnRequest,
    /// Before the request is validated
    PreValidation,
    /// Before the handler runs
    PreHandler,
    /// After the handler returned a response
    OnResponse,
    /// When the request failed
    OnError,
}

/// The hooks of an application, by phase
///
/// A clone shares the hooks with the original.
///
/// # Example
///
/// ```
/// use spikard_core::{HookOutcome, HttpResponse, LifecycleHooks, request_hook};
///
/// let hooks = LifecycleHooks::builder()
///     .on_request(request_hook("maintenance", |request| async move {
///         if request.path() == "/health" {
///             return Ok(HookOutcome::Continue(request));
///         }
///         Ok(HookOutcome::Respond(HttpResponse::text("back soon")))
///     }))
///     .build();
///
/// assert!(!hooks.is_empty());
/// ```
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct LifecycleHooks {
    on_request: Vec<Arc<dyn RequestHook>>,
    pre_validation: Vec<Arc<dyn RequestHook>>,
    pre_handler: Vec<Arc<dyn RequestHook>>,
    on_response: Vec<Arc<dyn ResponseHook>>,
    on_error: Vec<Arc<dyn ErrorHook>>,
}

impl fmt::Debug for LifecycleHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LifecycleHooks")
            .field("on_request_count", &self.on_request.len())
            .field("pre_validation_count", &self.pre_validation.len())
            .field("pre_handler_count", &self.pre_handler.len())
            .field("on_response_count", &self.on_response.len())
            .field("on_error_count", &self.on_error.len())
            .finish()
    }
}

impl LifecycleHooks {
    /// Create a container without hooks.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a container that takes its hooks by value.
    pub fn builder() -> LifecycleHooksBuilder {
        LifecycleHooksBuilder::new()
    }

    /// Whether no phase has a hook
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.on_request.is_empty()
            && self.pre_validation.is_empty()
            && self.pre_handler.is_empty()
            && self.on_response.is_empty()
            && self.on_error.is_empty()
    }

    /// Register a hook that runs before authentication.
    pub fn add_on_request(&mut self, hook: Arc<dyn RequestHook>) {
        self.on_request.push(hook);
    }

    /// Register a hook that runs after the body has been read, before validation.
    pub fn add_pre_validation(&mut self, hook: Arc<dyn RequestHook>) {
        self.pre_validation.push(hook);
    }

    /// Register a hook that runs after validation, before the handler.
    pub fn add_pre_handler(&mut self, hook: Arc<dyn RequestHook>) {
        self.pre_handler.push(hook);
    }

    /// Register a hook that runs on the response.
    pub fn add_on_response(&mut self, hook: Arc<dyn ResponseHook>) {
        self.on_response.push(hook);
    }

    /// Register a hook that runs when a request fails.
    pub fn add_on_error(&mut self, hook: Arc<dyn ErrorHook>) {
        self.on_error.push(hook);
    }

    /// The hooks of `on_request`, in the order in which they run
    #[doc(hidden)]
    #[must_use]
    pub fn on_request_hooks(&self) -> &[Arc<dyn RequestHook>] {
        &self.on_request
    }

    /// The hooks of `pre_validation`, in the order in which they run
    #[doc(hidden)]
    #[must_use]
    pub fn pre_validation_hooks(&self) -> &[Arc<dyn RequestHook>] {
        &self.pre_validation
    }

    /// The hooks of `pre_handler`, in the order in which they run
    #[doc(hidden)]
    #[must_use]
    pub fn pre_handler_hooks(&self) -> &[Arc<dyn RequestHook>] {
        &self.pre_handler
    }

    /// The hooks of `on_response`, in the order in which they run
    #[doc(hidden)]
    #[must_use]
    pub fn on_response_hooks(&self) -> &[Arc<dyn ResponseHook>] {
        &self.on_response
    }

    /// The hooks of `on_error`, in the order in which they run
    #[doc(hidden)]
    #[must_use]
    pub fn on_error_hooks(&self) -> &[Arc<dyn ErrorHook>] {
        &self.on_error
    }
}

/// Builds [`LifecycleHooks`]
#[derive(Debug, Clone, Default)]
#[must_use = "a builder does nothing until `build` is called"]
#[non_exhaustive]
pub struct LifecycleHooksBuilder {
    hooks: LifecycleHooks,
}

impl LifecycleHooksBuilder {
    /// Create a builder without hooks.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a hook that runs before authentication.
    pub fn on_request(mut self, hook: Arc<dyn RequestHook>) -> Self {
        self.hooks.add_on_request(hook);
        self
    }

    /// Add a hook that runs after the body has been read, before validation.
    pub fn pre_validation(mut self, hook: Arc<dyn RequestHook>) -> Self {
        self.hooks.add_pre_validation(hook);
        self
    }

    /// Add a hook that runs after validation, before the handler.
    pub fn pre_handler(mut self, hook: Arc<dyn RequestHook>) -> Self {
        self.hooks.add_pre_handler(hook);
        self
    }

    /// Add a hook that runs on the response.
    pub fn on_response(mut self, hook: Arc<dyn ResponseHook>) -> Self {
        self.hooks.add_on_response(hook);
        self
    }

    /// Add a hook that runs when a request fails.
    pub fn on_error(mut self, hook: Arc<dyn ErrorHook>) -> Self {
        self.hooks.add_on_error(hook);
        self
    }

    /// Finish the container.
    #[must_use]
    pub fn build(self) -> LifecycleHooks {
        self.hooks
    }
}

struct HookFn<F> {
    name: String,
    func: F,
}

struct RequestHookFn<F>(HookFn<F>);
struct ResponseHookFn<F>(HookFn<F>);
struct ErrorHookFn<F>(HookFn<F>);

impl<F, Fut> RequestHook for RequestHookFn<F>
where
    F: Fn(RequestData) -> Fut + Send + Sync,
    Fut: Future<Output = Result<HookOutcome, HookError>> + Send + 'static,
{
    fn name(&self) -> &str {
        &self.0.name
    }

    fn call(&self, request: RequestData) -> HookFuture<'_, HookOutcome> {
        Box::pin((self.0.func)(request))
    }
}

impl<F, Fut> ResponseHook for ResponseHookFn<F>
where
    F: Fn(HttpResponse) -> Fut + Send + Sync,
    Fut: Future<Output = Result<HttpResponse, HookError>> + Send + 'static,
{
    fn name(&self) -> &str {
        &self.0.name
    }

    fn call<'a>(&'a self, response: HttpResponse, _request: &'a RequestData) -> HookFuture<'a, HttpResponse> {
        Box::pin((self.0.func)(response))
    }
}

impl<F, Fut> ErrorHook for ErrorHookFn<F>
where
    F: Fn(ProblemCode, HttpResponse) -> Fut + Send + Sync,
    Fut: Future<Output = Result<HttpResponse, HookError>> + Send + 'static,
{
    fn name(&self) -> &str {
        &self.0.name
    }

    fn call<'a>(&'a self, error: &'a ErrorContext<'a>, response: HttpResponse) -> HookFuture<'a, HttpResponse> {
        Box::pin((self.0.func)(error.code(), response))
    }
}

/// Create a [`RequestHook`] from a closure that returns a future.
///
/// # Example
///
/// ```
/// use http::HeaderValue;
/// use spikard_core::{HookOutcome, request_hook};
///
/// let hook = request_hook("tag", |mut request| async move {
///     request.headers_mut().insert("x-tag", HeaderValue::from_static("1"));
///     Ok(HookOutcome::Continue(request))
/// });
///
/// assert_eq!(hook.name(), "tag");
/// ```
#[cfg_attr(alef, alef(skip))]
pub fn request_hook<F, Fut>(name: impl Into<String>, func: F) -> Arc<dyn RequestHook>
where
    F: Fn(RequestData) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<HookOutcome, HookError>> + Send + 'static,
{
    Arc::new(RequestHookFn(HookFn {
        name: name.into(),
        func,
    }))
}

/// Create a [`ResponseHook`] from a closure that returns a future.
///
/// The closure does not receive the request. Implement [`ResponseHook`] for a hook that needs it.
///
/// # Example
///
/// ```
/// use http::HeaderValue;
/// use spikard_core::response_hook;
///
/// let hook = response_hook("frame-options", |mut response| async move {
///     response.headers_mut().insert("x-frame-options", HeaderValue::from_static("DENY"));
///     Ok(response)
/// });
///
/// assert_eq!(hook.name(), "frame-options");
/// ```
#[cfg_attr(alef, alef(skip))]
pub fn response_hook<F, Fut>(name: impl Into<String>, func: F) -> Arc<dyn ResponseHook>
where
    F: Fn(HttpResponse) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<HttpResponse, HookError>> + Send + 'static,
{
    Arc::new(ResponseHookFn(HookFn {
        name: name.into(),
        func,
    }))
}

/// Create an [`ErrorHook`] from a closure that returns a future.
///
/// The closure receives the code of the failure. Implement [`ErrorHook`] for a hook that needs the cause or the
/// request.
///
/// # Example
///
/// ```
/// use http::HeaderValue;
/// use spikard_core::error_hook;
///
/// let hook = error_hook("name-the-code", |code, mut response| async move {
///     response.headers_mut().insert("x-code", HeaderValue::from_static(code.as_str()));
///     Ok(response)
/// });
///
/// assert_eq!(hook.name(), "name-the-code");
/// ```
#[cfg_attr(alef, alef(skip))]
pub fn error_hook<F, Fut>(name: impl Into<String>, func: F) -> Arc<dyn ErrorHook>
where
    F: Fn(ProblemCode, HttpResponse) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<HttpResponse, HookError>> + Send + 'static,
{
    Arc::new(ErrorHookFn(HookFn {
        name: name.into(),
        func,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::{HeaderValue, Method, Uri};
    use tokio_test::block_on;

    fn request() -> RequestData {
        RequestData::builder(Method::GET, Uri::from_static("/orders")).build()
    }

    fn passes(name: &str) -> Arc<dyn RequestHook> {
        request_hook(name, |request| async move { Ok(HookOutcome::Continue(request)) })
    }

    fn names<'a>(hooks: impl Iterator<Item = &'a str>) -> Vec<String> {
        hooks.map(ToString::to_string).collect()
    }

    /// Reads the request, which the closure form does not receive.
    struct TagWithPath {
        name: String,
    }

    impl ResponseHook for TagWithPath {
        fn name(&self) -> &str {
            &self.name
        }

        fn call<'a>(&'a self, mut response: HttpResponse, request: &'a RequestData) -> HookFuture<'a, HttpResponse> {
            Box::pin(async move {
                let path = HeaderValue::from_str(request.path()).map_err(HookError::new)?;
                response.headers_mut().insert("x-path", path);
                Ok(response)
            })
        }
    }

    /// Reports what the context holds in headers of the response.
    struct ReportContext {
        name: String,
    }

    impl ErrorHook for ReportContext {
        fn name(&self) -> &str {
            &self.name
        }

        fn call<'a>(&'a self, error: &'a ErrorContext<'a>, mut response: HttpResponse) -> HookFuture<'a, HttpResponse> {
            Box::pin(async move {
                let source = error.source().map_or_default(ToString::to_string);
                let source = HeaderValue::from_str(&source).map_err(HookError::new)?;
                let path = HeaderValue::from_str(error.request().path()).map_err(HookError::new)?;
                let headers = response.headers_mut();
                headers.insert("x-code", HeaderValue::from_static(error.code().as_str()));
                headers.insert("x-status", HeaderValue::from(error.status().as_u16()));
                headers.insert("x-source", source);
                headers.insert("x-path", path);
                Ok(response)
            })
        }
    }

    #[test]
    fn a_new_container_has_no_hooks() {
        assert!(LifecycleHooks::new().is_empty());
        assert!(LifecycleHooks::default().is_empty());
        assert!(LifecycleHooks::builder().build().is_empty());
    }

    #[test]
    fn a_hook_in_any_phase_makes_the_container_not_empty() {
        let response = || response_hook("hook", |response| async move { Ok(response) });
        let error = || error_hook("hook", |_code, response| async move { Ok(response) });
        let containers = [
            LifecycleHooks::builder().on_request(passes("hook")).build(),
            LifecycleHooks::builder().pre_validation(passes("hook")).build(),
            LifecycleHooks::builder().pre_handler(passes("hook")).build(),
            LifecycleHooks::builder().on_response(response()).build(),
            LifecycleHooks::builder().on_error(error()).build(),
        ];

        for hooks in containers {
            assert!(!hooks.is_empty(), "{hooks:?}");
        }
    }

    #[test]
    fn every_phase_keeps_its_own_hooks_in_registration_order() {
        let mut hooks = LifecycleHooks::new();
        for suffix in ["first", "second"] {
            hooks.add_on_request(passes(&format!("on-request-{suffix}")));
            hooks.add_pre_validation(passes(&format!("pre-validation-{suffix}")));
            hooks.add_pre_handler(passes(&format!("pre-handler-{suffix}")));
            hooks.add_on_response(response_hook(format!("on-response-{suffix}"), |response| async move {
                Ok(response)
            }));
            hooks.add_on_error(error_hook(format!("on-error-{suffix}"), |_code, response| async move {
                Ok(response)
            }));
        }

        assert_eq!(
            names(hooks.on_request_hooks().iter().map(|hook| hook.name())),
            ["on-request-first", "on-request-second"]
        );
        assert_eq!(
            names(hooks.pre_validation_hooks().iter().map(|hook| hook.name())),
            ["pre-validation-first", "pre-validation-second"]
        );
        assert_eq!(
            names(hooks.pre_handler_hooks().iter().map(|hook| hook.name())),
            ["pre-handler-first", "pre-handler-second"]
        );
        assert_eq!(
            names(hooks.on_response_hooks().iter().map(|hook| hook.name())),
            ["on-response-first", "on-response-second"]
        );
        assert_eq!(
            names(hooks.on_error_hooks().iter().map(|hook| hook.name())),
            ["on-error-first", "on-error-second"]
        );
    }

    #[test]
    fn a_clone_shares_the_hooks_and_grows_on_its_own() {
        let original = LifecycleHooks::builder().on_request(passes("shared")).build();
        let mut copy = original.clone();
        copy.add_on_request(passes("extra"));

        assert_eq!(original.on_request_hooks().len(), 1);
        assert_eq!(copy.on_request_hooks().len(), 2);
        assert!(Arc::ptr_eq(
            &original.on_request_hooks()[0],
            &copy.on_request_hooks()[0]
        ));
    }

    #[test]
    fn debug_shows_the_number_of_hooks_in_each_phase() {
        let hooks = LifecycleHooks::builder()
            .on_request(passes("a"))
            .on_request(passes("b"))
            .pre_handler(passes("c"))
            .build();

        let text = format!("{hooks:?}");

        assert!(text.contains("on_request_count: 2"), "{text}");
        assert!(text.contains("pre_validation_count: 0"), "{text}");
        assert!(text.contains("pre_handler_count: 1"), "{text}");
    }

    #[test]
    fn a_request_hook_changes_the_request() {
        let hook = request_hook("tag", |mut request: RequestData| async move {
            request.headers_mut().insert("x-tag", HeaderValue::from_static("set"));
            Ok(HookOutcome::Continue(request))
        });

        match block_on(hook.call(request())).unwrap() {
            HookOutcome::Continue(request) => assert_eq!(request.headers()["x-tag"], "set"),
            HookOutcome::Respond(response) => panic!("the hook answered with {response:?}"),
        }
    }

    #[test]
    fn a_request_hook_answers_the_request() {
        let hook = request_hook("closed", |_request| async {
            Ok(HookOutcome::Respond(HttpResponse::new(StatusCode::SERVICE_UNAVAILABLE)))
        });

        match block_on(hook.call(request())).unwrap() {
            HookOutcome::Respond(response) => assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE),
            HookOutcome::Continue(request) => panic!("the hook passed on {request:?}"),
        }
    }

    #[test]
    fn a_response_hook_changes_the_response() {
        let hook = response_hook("tag", |mut response: HttpResponse| async move {
            response.headers_mut().insert("x-tag", HeaderValue::from_static("set"));
            Ok(response)
        });

        let response = block_on(hook.call(HttpResponse::text("ok"), &request())).unwrap();

        assert_eq!(response.headers()["x-tag"], "set");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn a_response_hook_can_read_the_request() {
        let hook: Arc<dyn ResponseHook> = Arc::new(TagWithPath {
            name: "path".to_string(),
        });

        let response = block_on(hook.call(HttpResponse::text("ok"), &request())).unwrap();

        assert_eq!(response.headers()["x-path"], "/orders");
    }

    #[test]
    fn an_error_hook_reads_the_whole_context() {
        let hook: Arc<dyn ErrorHook> = Arc::new(ReportContext {
            name: "report".to_string(),
        });
        let cause = std::io::Error::other("disk full");
        let request = request();
        let context = ErrorContext::new(
            ProblemCode::InternalServerError,
            StatusCode::BAD_GATEWAY,
            Some(&cause),
            &request,
        );

        let response = block_on(hook.call(&context, HttpResponse::new(StatusCode::BAD_GATEWAY))).unwrap();

        assert_eq!(response.headers()["x-code"], "internal_server_error");
        assert_eq!(response.headers()["x-status"], "502");
        assert_eq!(response.headers()["x-source"], "disk full");
        assert_eq!(response.headers()["x-path"], "/orders");
    }

    #[test]
    fn an_error_closure_receives_the_code() {
        let hook = error_hook("code", |code: ProblemCode, response: HttpResponse| async move {
            assert_eq!(code, ProblemCode::Unauthorized);
            Ok(response.with_status(StatusCode::NOT_FOUND))
        });
        let request = request();
        let context = ErrorContext::new(ProblemCode::Unauthorized, StatusCode::UNAUTHORIZED, None, &request);

        let response = block_on(hook.call(&context, HttpResponse::new(StatusCode::UNAUTHORIZED))).unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn a_failure_keeps_its_cause() {
        let hook = request_hook("broken", |_request| async {
            Err(HookError::new(std::io::Error::other("disk full")))
        });

        let error = block_on(hook.call(request())).unwrap_err();

        assert_eq!(error.to_string(), "disk full");
        assert!(matches!(error, HookError::Failed(_)));
        assert!(
            error
                .source()
                .is_some_and(<dyn std::error::Error + 'static>::is::<std::io::Error>)
        );
    }

    #[test]
    fn a_problem_becomes_a_rejection() {
        let error = HookError::from(ProblemDetails::from_code(ProblemCode::Forbidden));

        assert_eq!(error.to_string(), "the hook rejected the request with forbidden");
        match error {
            HookError::Problem(problem) => assert_eq!(problem.status, 403),
            HookError::Failed(cause) => panic!("expected a problem, got {cause}"),
        }
    }
}
