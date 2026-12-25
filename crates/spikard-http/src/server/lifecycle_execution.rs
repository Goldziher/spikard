//! Runs the lifecycle hooks around a handler that validates its own request.

use crate::LifecycleHooks;
use crate::error::{Error, FailureInfo};
use crate::handler_trait::{Handler, RequestData};
use crate::lifecycle::{HookOutcome, run_error_hooks, run_request_hooks, run_response_hooks};
use crate::response::into_axum;
use axum::body::Body;
use axum::response::Response;
use spikard_core::HttpResponse;
use std::sync::Arc;

/// Execute a handler with lifecycle hooks
///
/// The order is `on_request`, `pre_validation`, `pre_handler`, the handler, `on_response`. A hook that answers skips
/// to `on_response`. A failure of any of them runs `on_error` on the problem response.
///
/// The hooks see every header. The handler sees them, as the hooks leave them, only if it reads headers.
///
/// # Errors
///
/// Returns the error of the handler when there are no hooks. With hooks, a failure is already rendered.
pub async fn execute_with_lifecycle_hooks(
    req: axum::http::Request<Body>,
    mut request_data: RequestData,
    handler: Arc<dyn Handler>,
    hooks: Option<Arc<LifecycleHooks>>,
) -> Result<Response, Error> {
    let Some(hooks) = hooks.filter(|hooks| !hooks.is_empty()) else {
        return handler.call(request_data).await.map(into_axum);
    };

    let (parts, _body) = req.into_parts();
    let handler_headers = (!handler.capabilities().headers).then(|| request_data.headers().clone());
    *request_data.headers_mut() = parts.headers;
    *request_data.extensions_mut() = parts.extensions;

    let mut seen = request_data.clone();
    match run_phases(request_data, handler.as_ref(), handler_headers, &hooks, &mut seen).await {
        Ok(response) => Ok(into_axum(response)),
        Err(error) => {
            error.log_failure();
            let response = run_error_hooks(hooks.on_error_hooks(), &error, error.to_response(), &seen).await;
            let mut response = into_axum(response);
            response.extensions_mut().insert(FailureInfo(Arc::new(error)));
            Ok(response)
        }
    }
}

/// `seen` follows the request, so that the `on_error` hooks receive it as the last hook left it.
async fn run_phases(
    mut request: RequestData,
    handler: &dyn Handler,
    handler_headers: Option<axum::http::HeaderMap>,
    hooks: &LifecycleHooks,
    seen: &mut RequestData,
) -> Result<HttpResponse, Error> {
    let phases = [
        hooks.on_request_hooks(),
        hooks.pre_validation_hooks(),
        hooks.pre_handler_hooks(),
    ];
    for phase in phases {
        match run_request_hooks(phase, request).await? {
            HookOutcome::Continue(next) => {
                *seen = next.clone();
                request = next;
            }
            HookOutcome::Respond(response) => {
                return run_response_hooks(hooks.on_response_hooks(), response, seen).await;
            }
        }
    }

    if let Some(headers) = handler_headers {
        *request.headers_mut() = headers;
    }
    let response = handler.call(request).await?;
    run_response_hooks(hooks.on_response_hooks(), response, seen).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handler_trait::HandlerCapabilities;
    use crate::lifecycle::{HookError, error_hook, request_hook, response_hook};
    use axum::body::Bytes;
    use axum::http::{Method, Request, StatusCode, Uri};
    use http_body_util::BodyExt;

    struct OkHandler;

    impl Handler for OkHandler {
        fn call(
            &self,
            _request_data: crate::handler_trait::RequestData,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::handler_trait::HandlerResult> + Send + '_>>
        {
            Box::pin(async move { Ok(HttpResponse::text("ok")) })
        }
    }

    struct ErrHandler;

    impl Handler for ErrHandler {
        fn call(
            &self,
            _request_data: crate::handler_trait::RequestData,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::handler_trait::HandlerResult> + Send + '_>>
        {
            Box::pin(async move {
                Err(crate::Error::BadRequest {
                    detail: "bad".to_string(),
                })
            })
        }
    }

    /// The hook and the cause of a failure, which the client does not receive.
    async fn assert_hook_failure(response: Response, hook: &str, cause: &str) {
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let FailureInfo(error) = response
            .extensions()
            .get::<FailureInfo>()
            .expect("a failed request keeps its error")
            .clone();
        match error.as_ref() {
            Error::Hook { name, source } => {
                assert_eq!(name, hook);
                assert_eq!(source.to_string(), cause);
            }
            other => panic!("expected a hook error, got {other:?}"),
        }

        let body = response.into_body().collect().await.unwrap().to_bytes();
        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["code"], "internal_server_error");
        assert!(!problem.to_string().contains(cause), "{problem}");
    }

    fn empty_request_data() -> crate::handler_trait::RequestData {
        RequestData::builder(Method::GET, Uri::from_static("/"))
            .body(Bytes::new())
            .build()
    }

    /// Echoes a header that a hook may set.
    struct HeaderEchoHandler {
        capabilities: HandlerCapabilities,
    }

    impl Handler for HeaderEchoHandler {
        fn call(
            &self,
            request: RequestData,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::handler_trait::HandlerResult> + Send + '_>>
        {
            Box::pin(async move {
                let value = request.header("x-hook").and_then(|value| value.to_str().ok());
                Ok(HttpResponse::text(value.unwrap_or("absent")))
            })
        }

        fn capabilities(&self) -> HandlerCapabilities {
            self.capabilities.clone()
        }
    }

    #[tokio::test]
    async fn a_header_that_a_hook_sets_reaches_a_handler_that_reads_headers() {
        for (reads_headers, expected) in [(true, "from-hook"), (false, "absent")] {
            let mut hooks = LifecycleHooks::new();
            hooks.add_on_request(request_hook("set-header", |mut req| async move {
                req.headers_mut()
                    .insert("x-hook", axum::http::HeaderValue::from_static("from-hook"));
                Ok(HookOutcome::Continue(req))
            }));
            let handler = HeaderEchoHandler {
                capabilities: HandlerCapabilities::builder().headers(reads_headers).build(),
            };

            let req = Request::builder().uri("/").body(Body::empty()).unwrap();
            let resp =
                execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(handler), Some(Arc::new(hooks)))
                    .await
                    .unwrap();

            let body = resp.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(body, expected);
        }
    }

    #[tokio::test]
    async fn a_failing_on_error_hook_keeps_the_problem_of_the_first_failure() {
        let mut hooks = LifecycleHooks::new();
        hooks.add_pre_validation(request_hook("first", |_req| async { Err(HookError::new("boom")) }));
        hooks.add_on_error(error_hook("fail-on-error", |_code, _resp| async {
            Err(HookError::new("on-error-marker"))
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let response =
            execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(OkHandler), Some(Arc::new(hooks)))
                .await
                .unwrap();

        assert_hook_failure(response, "first", "boom").await;
    }

    #[tokio::test]
    async fn a_failing_on_error_hook_keeps_the_problem_of_the_handler() {
        let mut hooks = LifecycleHooks::new();
        hooks.add_on_error(error_hook("fail-on-error", |_code, _resp| async {
            Err(HookError::new("boom"))
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let response =
            execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(ErrHandler), Some(Arc::new(hooks)))
                .await
                .unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(problem["detail"], "bad");
    }

    #[tokio::test]
    async fn a_failing_on_response_hook_runs_on_error() {
        let mut hooks = LifecycleHooks::new();
        hooks.add_on_response(response_hook("fail-on-response", |_resp| async {
            Err(HookError::new("boom"))
        }));
        hooks.add_on_error(error_hook("mark", |_code, mut resp| async move {
            resp.headers_mut()
                .insert("x-on-error", axum::http::HeaderValue::from_static("ran"));
            Ok(resp)
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let response =
            execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(OkHandler), Some(Arc::new(hooks)))
                .await
                .unwrap();

        assert_eq!(response.headers()["x-on-error"], "ran");
        assert_hook_failure(response, "fail-on-response", "boom").await;
    }

    #[tokio::test]
    async fn a_failing_request_hook_answers_with_a_problem_that_hides_the_cause() {
        type AddHook = fn(&mut LifecycleHooks);
        let phases: [AddHook; 3] = [
            |hooks| {
                hooks.add_on_request(request_hook("boom", |_req| async move {
                    Err(HookError::new("hook-marker"))
                }))
            },
            |hooks| {
                hooks.add_pre_validation(request_hook("boom", |_req| async move {
                    Err(HookError::new("hook-marker"))
                }))
            },
            |hooks| {
                hooks.add_pre_handler(request_hook("boom", |_req| async move {
                    Err(HookError::new("hook-marker"))
                }))
            },
        ];

        for add_hook in phases {
            let mut hooks = LifecycleHooks::new();
            add_hook(&mut hooks);
            let req = Request::builder().uri("/").body(Body::empty()).unwrap();
            let resp =
                execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(OkHandler), Some(Arc::new(hooks)))
                    .await
                    .unwrap();

            assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(
                resp.headers()["content-type"],
                spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
            );
            let body = resp.into_body().collect().await.unwrap().to_bytes();
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(problem["code"], "internal_server_error");
            assert_eq!(problem["detail"], "The server failed to process the request");
        }
    }

    #[tokio::test]
    async fn pre_validation_short_circuit_skips_handler_and_returns_response() {
        let mut hooks = LifecycleHooks::new();
        hooks.add_pre_validation(request_hook("short-circuit", |_req| async move {
            Ok(HookOutcome::Respond(
                HttpResponse::text("nope").with_status(StatusCode::UNAUTHORIZED),
            ))
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let resp = execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(ErrHandler), Some(Arc::new(hooks)))
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(body.as_ref(), b"nope");
    }
}
