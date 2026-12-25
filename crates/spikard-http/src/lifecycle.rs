//! Lifecycle hooks, and the functions that run the hooks of one phase.

use crate::error::Error;
use spikard_core::{HttpResponse, RequestData, ResponseBody};
use std::sync::Arc;

pub use spikard_core::lifecycle::{
    ErrorContext, ErrorHook, HookError, HookFuture, HookOutcome, LifecycleHookPhase, LifecycleHooks,
    LifecycleHooksBuilder, RequestHook, ResponseHook, error_hook, request_hook, response_hook,
};

/// Find a hook of one phase by its name. `name_of` is the `name` method of the trait of the phase.
pub(crate) fn find_hook<H: ?Sized>(hooks: &[Arc<H>], name_of: fn(&H) -> &str, name: &str) -> Option<Arc<H>> {
    hooks.iter().find(|hook| name_of(hook) == name).cloned()
}

/// Run the hooks of `on_request`, `pre_validation` or `pre_handler` in order, until one answers or fails.
pub(crate) async fn run_request_hooks(
    hooks: &[Arc<dyn RequestHook>],
    mut request: RequestData,
) -> Result<HookOutcome, Error> {
    for hook in hooks {
        match hook.call(request).await {
            Ok(HookOutcome::Continue(next)) => request = next,
            Ok(HookOutcome::Respond(response)) => return Ok(HookOutcome::Respond(response)),
            Err(error) => return Err(hook_failure(hook.name(), error)),
        }
    }
    Ok(HookOutcome::Continue(request))
}

/// Run the hooks of `on_response` in order, until one fails.
pub(crate) async fn run_response_hooks(
    hooks: &[Arc<dyn ResponseHook>],
    mut response: HttpResponse,
    request: &RequestData,
) -> Result<HttpResponse, Error> {
    for hook in hooks {
        response = hook
            .call(response, request)
            .await
            .map_err(|error| hook_failure(hook.name(), error))?;
    }
    Ok(response)
}

/// Run every hook of `on_error` in order.
///
/// A hook that fails is logged and its response is the one that it received. When that response was a stream, which
/// the hook consumed, the problem document of `error` takes its place.
pub(crate) async fn run_error_hooks(
    hooks: &[Arc<dyn ErrorHook>],
    error: &Error,
    mut response: HttpResponse,
    request: &RequestData,
) -> HttpResponse {
    let context = ErrorContext::new(error.code(), error.status(), error.cause(), request);
    for hook in hooks {
        let previous = copy_of(&response);
        response = match hook.call(&context, response).await {
            Ok(response) => response,
            Err(failure) => {
                tracing::error!(hook = hook.name(), error = %failure, "an on_error hook failed");
                previous.unwrap_or_else(|| error.to_response())
            }
        };
    }
    response
}

fn hook_failure(name: &str, error: HookError) -> Error {
    let source: Box<dyn std::error::Error + Send + Sync> = match error {
        HookError::Problem(problem) => return Error::Problem(problem),
        HookError::Failed(source) => source,
        other => Box::new(other),
    };
    Error::Hook {
        name: name.to_string(),
        source,
    }
}

/// Copy a response, unless its body is a stream.
fn copy_of(response: &HttpResponse) -> Option<HttpResponse> {
    let body = match response.body() {
        ResponseBody::Empty => ResponseBody::Empty,
        ResponseBody::Json(value) => ResponseBody::Json(value.clone()),
        ResponseBody::Bytes(bytes) => ResponseBody::Bytes(bytes.clone()),
        ResponseBody::Text(text) => ResponseBody::Text(text.clone()),
        _ => return None,
    };
    let mut copy = HttpResponse::new(response.status()).with_body(body);
    copy.headers_mut().clone_from(response.headers());
    Some(copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, Method, StatusCode, Uri};
    use spikard_core::{ByteStream, ProblemCode, ProblemDetails};
    use std::num::NonZeroUsize;

    fn request() -> RequestData {
        RequestData::builder(Method::GET, Uri::from_static("/orders")).build()
    }

    /// Appends `value` to the header `x-trail`.
    fn mark_request(value: &'static str) -> Arc<dyn RequestHook> {
        request_hook(value, move |mut request| async move {
            request.headers_mut().append("x-trail", HeaderValue::from_static(value));
            Ok(HookOutcome::Continue(request))
        })
    }

    fn mark_response(value: &'static str) -> Arc<dyn ResponseHook> {
        response_hook(value, move |mut response| async move {
            response
                .headers_mut()
                .append("x-trail", HeaderValue::from_static(value));
            Ok(response)
        })
    }

    fn mark_error(value: &'static str) -> Arc<dyn ErrorHook> {
        error_hook(value, move |_code, mut response| async move {
            response
                .headers_mut()
                .append("x-trail", HeaderValue::from_static(value));
            Ok(response)
        })
    }

    fn trail(headers: &axum::http::HeaderMap) -> Vec<&str> {
        headers
            .get_all("x-trail")
            .iter()
            .map(|value| value.to_str().expect("a text header"))
            .collect()
    }

    fn assert_hook_error(error: Error, hook: &str, cause: &str) {
        match error {
            Error::Hook { name, source } => {
                assert_eq!(name, hook);
                assert_eq!(source.to_string(), cause);
            }
            other => panic!("expected a hook error, got {other:?}"),
        }
    }

    #[test]
    fn a_hook_is_found_by_its_name() {
        let hooks = [mark_response("first"), mark_response("second")];

        let found = find_hook(&hooks, |hook| hook.name(), "second").expect("the hook exists");

        assert!(Arc::ptr_eq(&found, &hooks[1]));
        assert!(find_hook(&hooks, |hook| hook.name(), "third").is_none());
    }

    #[tokio::test]
    async fn request_hooks_run_in_order_and_pass_the_request_on() {
        let outcome = run_request_hooks(&[mark_request("first"), mark_request("second")], request())
            .await
            .expect("the hooks succeed");

        match outcome {
            HookOutcome::Continue(request) => assert_eq!(trail(request.headers()), ["first", "second"]),
            HookOutcome::Respond(response) => panic!("a hook answered with {response:?}"),
        }
    }

    #[tokio::test]
    async fn a_hook_that_answers_stops_the_phase() {
        let answer = request_hook("answer", |_request| async {
            Ok(HookOutcome::Respond(HttpResponse::new(StatusCode::IM_A_TEAPOT)))
        });
        let never = request_hook("never", |_request| async {
            Err(HookError::new("this hook must not run"))
        });

        let outcome = run_request_hooks(&[answer, never], request())
            .await
            .expect("a response");

        match outcome {
            HookOutcome::Respond(response) => assert_eq!(response.status(), StatusCode::IM_A_TEAPOT),
            HookOutcome::Continue(request) => panic!("the phase passed on {request:?}"),
        }
    }

    #[tokio::test]
    async fn a_failure_names_the_hook_and_keeps_the_cause() {
        let broken = request_hook("audit", |_request| async { Err(HookError::new("disk full")) });

        let error = run_request_hooks(&[broken], request())
            .await
            .expect_err("the hook fails");

        assert_hook_error(error, "audit", "disk full");
    }

    #[tokio::test]
    async fn a_hook_can_reject_with_a_problem() {
        let reject = request_hook("tenant", |_request| async {
            Err(HookError::from(
                ProblemDetails::from_code(ProblemCode::Forbidden).with_detail("the tenant is closed"),
            ))
        });

        let error = run_request_hooks(&[reject], request())
            .await
            .expect_err("the hook rejects");

        assert_eq!(error.status(), StatusCode::FORBIDDEN);
        assert_eq!(error.to_problem().detail.as_deref(), Some("the tenant is closed"));
    }

    #[tokio::test]
    async fn response_hooks_run_in_order() {
        let hooks = [mark_response("first"), mark_response("second")];

        let response = run_response_hooks(&hooks, HttpResponse::text("ok"), &request())
            .await
            .expect("the hooks succeed");

        assert_eq!(trail(response.headers()), ["first", "second"]);
    }

    #[tokio::test]
    async fn a_failing_response_hook_ends_the_phase() {
        let broken = response_hook("sign", |_response| async { Err(HookError::new("no key")) });

        let error = run_response_hooks(&[broken, mark_response("never")], HttpResponse::text("ok"), &request())
            .await
            .expect_err("the hook fails");

        assert_hook_error(error, "sign", "no key");
    }

    #[tokio::test]
    async fn a_failing_error_hook_keeps_the_response_and_the_next_one_runs() {
        let broken = error_hook("report", |_code, _response| async { Err(HookError::new("no network")) });
        let error = Error::HandlerStatus(StatusCode::BAD_GATEWAY);
        let response = HttpResponse::text("upstream is down").with_status(StatusCode::BAD_GATEWAY);

        let response = run_error_hooks(
            &[mark_error("first"), broken, mark_error("last")],
            &error,
            response,
            &request(),
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(trail(response.headers()), ["first", "last"]);
        match response.body() {
            ResponseBody::Text(text) => assert_eq!(text, "upstream is down"),
            other => panic!("expected the text of the handler, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_stream_that_a_failing_error_hook_consumed_becomes_a_problem() {
        let broken = error_hook("report", |_code, _response| async { Err(HookError::new("no network")) });
        let (_sender, stream) = ByteStream::channel(NonZeroUsize::MIN);
        let error = Error::HandlerStatus(StatusCode::BAD_GATEWAY);
        let response = HttpResponse::stream(stream).with_status(StatusCode::BAD_GATEWAY);

        let response = run_error_hooks(&[broken], &error, response, &request()).await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(response.headers()["content-type"], "application/problem+json");
        assert!(matches!(response.body(), ResponseBody::Bytes(body) if !body.is_empty()));
    }

    #[tokio::test]
    async fn an_error_hook_receives_the_registered_code() {
        let name_code = error_hook("code", |code: ProblemCode, mut response: HttpResponse| async move {
            response
                .headers_mut()
                .insert("x-code", HeaderValue::from_static(code.as_str()));
            Ok(response)
        });
        let error = Error::RateLimited {
            retry_after: std::time::Duration::from_secs(3),
        };

        let response = run_error_hooks(&[name_code], &error, error.to_response(), &request()).await;

        assert_eq!(response.headers()["x-code"], "rate_limited");
        assert_eq!(response.headers()["retry-after"], "3");
    }
}
