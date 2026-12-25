use super::response::has_no_content;
use super::{HostBody, HostCall, HostFailure, HostRequest, HostResponse};
use crate::{
    ErrorContext, ErrorHook, HandlerError, HookError, HookFuture, HookOutcome, HttpResponse, RequestData, RequestHook,
    ResponseBody, ResponseHook,
};
use bytes::Bytes;
use spikard_core::HostException;
use std::sync::Arc;

/// Starts a hook of the phases `on_request`, `pre_validation` and `pre_handler`
///
/// The hook may change the request. `None` continues with it, and a response answers it.
#[cfg_attr(alef, alef(skip))]
pub type RequestHookFn = Arc<dyn Fn(HostRequest) -> HostCall<Option<HostResponse>> + Send + Sync>;

/// Starts a hook of the phase `on_response`. `None` keeps the response.
#[cfg_attr(alef, alef(skip))]
pub type ResponseHookFn =
    Arc<dyn Fn(HostRequest, HostResponseView) -> HostCall<Option<HostResponseEdit>> + Send + Sync>;

/// Starts a hook of the phase `on_error`. `None` keeps the response.
#[cfg_attr(alef, alef(skip))]
pub type ErrorHookFn = Arc<dyn Fn(HostError, HostResponseView) -> HostCall<Option<HostResponseEdit>> + Send + Sync>;

/// The response that a hook sees
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(alef, alef(skip))]
pub struct HostResponseView {
    /// The status
    pub status: u16,
    /// The headers. A repeated name is listed several times, and bytes that are not UTF-8 are replaced.
    pub headers: Vec<(String, String)>,
    /// The body. `None` when it is a stream.
    pub body: Option<Bytes>,
}

/// The response that a hook returns
#[cfg_attr(alef, alef(skip))]
pub struct HostResponseEdit {
    /// The status
    pub status: i64,
    /// Every header of the response. A repeated name is sent several times.
    pub headers: Vec<(String, String)>,
    /// The new body. `None` keeps the body that the hook saw, so that a hook can add a header to a stream.
    pub body: Option<HostBody>,
}

/// The failure that a hook of the phase `on_error` sees
#[cfg_attr(alef, alef(skip))]
pub struct HostError {
    /// The registered code that is closest to the failure
    pub code: String,
    /// The status of the response
    pub status: u16,
    /// The exception, when the handler or a hook of the host raised it
    pub exception: Option<HostException>,
    /// The request, as far as the server had processed it
    pub request: HostRequest,
}

impl From<&HttpResponse> for HostResponseView {
    fn from(response: &HttpResponse) -> Self {
        let headers = response.headers().iter().map(|(name, value)| {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            (name.as_str().to_string(), value)
        });
        let body = match response.body() {
            ResponseBody::Empty => Some(Bytes::new()),
            ResponseBody::Json(value) => Some(Bytes::from(value.to_string())),
            ResponseBody::Bytes(bytes) => Some(bytes.clone()),
            ResponseBody::Text(text) => Some(Bytes::from(text.clone())),
            _ => None,
        };
        Self {
            status: response.status().as_u16(),
            headers: headers.collect(),
            body,
        }
    }
}

impl HostResponseEdit {
    fn apply(self, response: HttpResponse) -> Result<HttpResponse, HostFailure> {
        let keeps_body = self.body.is_none();
        let edited = HostResponse {
            status: self.status,
            headers: self.headers,
            body: self.body.unwrap_or(HostBody::Empty),
        }
        .into_http()?;
        if keeps_body && !has_no_content(edited.status()) {
            let (_, _, body) = response.into_parts();
            return Ok(edited.with_body(body));
        }
        Ok(edited)
    }
}

/// Create a hook for the phases `on_request`, `pre_validation` and `pre_handler`.
///
/// The host loses the request when the hook has answered, so a change that comes later has no effect.
#[must_use]
#[cfg_attr(alef, alef(skip))]
pub fn request_hook(name: impl Into<String>, start: RequestHookFn) -> Arc<dyn RequestHook> {
    crate::request_hook(name, move |request| {
        let shared = HostRequest::new(request);
        let call = start(shared.clone());
        async move {
            let answer = call.await;
            let request = shared.take();
            match answer.map_err(hook_error)? {
                Some(response) => response.into_http().map(HookOutcome::Respond).map_err(hook_error),
                None => request
                    .map(HookOutcome::Continue)
                    .ok_or_else(|| HookError::new("the hook took the request and gave no response")),
            }
        }
    })
}

/// Create a hook for the phase `on_response`.
#[must_use]
#[cfg_attr(alef, alef(skip))]
pub fn response_hook(name: impl Into<String>, start: ResponseHookFn) -> Arc<dyn ResponseHook> {
    Arc::new(HostResponseHook {
        name: name.into(),
        start,
    })
}

/// Create a hook for the phase `on_error`.
#[must_use]
#[cfg_attr(alef, alef(skip))]
pub fn error_hook(name: impl Into<String>, start: ErrorHookFn) -> Arc<dyn ErrorHook> {
    Arc::new(HostErrorHook {
        name: name.into(),
        start,
    })
}

struct HostResponseHook {
    name: String,
    start: ResponseHookFn,
}

impl ResponseHook for HostResponseHook {
    fn name(&self) -> &str {
        &self.name
    }

    fn call<'a>(&'a self, response: HttpResponse, request: &'a RequestData) -> HookFuture<'a, HttpResponse> {
        let call = (self.start)(HostRequest::new(request.clone()), HostResponseView::from(&response));
        Box::pin(edited(call, response))
    }
}

struct HostErrorHook {
    name: String,
    start: ErrorHookFn,
}

impl ErrorHook for HostErrorHook {
    fn name(&self) -> &str {
        &self.name
    }

    fn call<'a>(&'a self, error: &'a ErrorContext<'a>, response: HttpResponse) -> HookFuture<'a, HttpResponse> {
        let exception = error.source().and_then(|source| source.downcast_ref::<HostException>());
        let failure = HostError {
            code: error.code().as_str().to_string(),
            status: error.status().as_u16(),
            exception: exception.cloned(),
            request: HostRequest::new(error.request().clone()),
        };
        let call = (self.start)(failure, HostResponseView::from(&response));
        Box::pin(edited(call, response))
    }
}

async fn edited(call: HostCall<Option<HostResponseEdit>>, response: HttpResponse) -> Result<HttpResponse, HookError> {
    match call.await.map_err(hook_error)? {
        Some(edit) => edit.apply(response).map_err(hook_error),
        None => Ok(response),
    }
}

/// A hook fails like a handler: the client receives the problem that the host raised, or a fixed 500 problem.
fn hook_error(failure: HostFailure) -> HookError {
    match HandlerError::from(failure) {
        HandlerError::Problem(problem) => HookError::Problem(problem),
        HandlerError::Internal { source, .. } => HookError::Failed(source),
        error => HookError::from(error.to_problem()),
    }
}
