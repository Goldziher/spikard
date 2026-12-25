//! Lifecycle hooks execution logic

use crate::LifecycleHooks;
use crate::error::Error;
use crate::handler_trait::Handler;
use crate::lifecycle::HookResult;
use crate::response::into_axum;
use axum::body::Body;
use axum::response::Response;
use std::sync::Arc;

/// The hooks report a failure as text without the name of the hook, so the error names the phase.
fn hook_error(phase: &str, message: String) -> Error {
    Error::Hook {
        name: phase.to_string(),
        source: message.into(),
    }
}

/// Render `error` and pass the response through the `on_error` hooks.
async fn answer_with_error(hooks: &LifecycleHooks, error: Error) -> Result<Response, Error> {
    hooks
        .execute_on_error(error.into_axum())
        .await
        .map_err(|message| hook_error("on_error", message))
}

/// Execute a handler with lifecycle hooks
///
/// This wraps the handler execution with lifecycle hooks at appropriate points:
/// 1. preValidation hooks (before handler, which does validation)
/// 2. preHandler hooks (after validation, before handler)
/// 3. Handler execution
/// 4. onResponse hooks (after successful handler execution)
/// 5. onError hooks (if handler or any hook fails)
///
/// The handler sees the headers and the extensions as the hooks leave them. A method, URI or body that a hook
/// replaces does not reach it.
///
/// # Errors
///
/// Returns [`Error::Hook`] when an `onResponse` or an `onError` hook fails.
pub async fn execute_with_lifecycle_hooks(
    req: axum::http::Request<Body>,
    mut request_data: crate::handler_trait::RequestData,
    handler: Arc<dyn Handler>,
    hooks: Option<Arc<LifecycleHooks>>,
) -> Result<Response, Error> {
    let Some(hooks) = hooks else {
        return handler.call(request_data).await.map(into_axum);
    };

    if hooks.is_empty() {
        return handler.call(request_data).await.map(into_axum);
    }

    let req = match hooks.execute_on_request(req).await {
        Ok(HookResult::Continue(r)) => r,
        Ok(HookResult::ShortCircuit(response)) => return Ok(response),
        Err(message) => return answer_with_error(&hooks, hook_error("on_request", message)).await,
    };

    let req = match hooks.execute_pre_validation(req).await {
        Ok(HookResult::Continue(r)) => r,
        Ok(HookResult::ShortCircuit(response)) => return Ok(response),
        Err(message) => return answer_with_error(&hooks, hook_error("pre_validation", message)).await,
    };

    let req = match hooks.execute_pre_handler(req).await {
        Ok(HookResult::Continue(r)) => r,
        Ok(HookResult::ShortCircuit(response)) => return Ok(response),
        Err(message) => return answer_with_error(&hooks, hook_error("pre_handler", message)).await,
    };

    let (parts, _body) = req.into_parts();
    if handler.capabilities().headers {
        *request_data.headers_mut() = parts.headers;
    }
    *request_data.extensions_mut() = parts.extensions;

    let response = match handler.call(request_data).await {
        Ok(response) => into_axum(response),
        Err(error) => return answer_with_error(&hooks, error).await,
    };

    hooks
        .execute_on_response(response)
        .await
        .map_err(|message| hook_error("on_response", message))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handler_trait::HandlerCapabilities;
    use crate::lifecycle::{request_hook, response_hook};
    use axum::body::Bytes;
    use axum::http::{Method, Request, StatusCode, Uri};
    use http_body_util::BodyExt;
    use spikard_core::{HttpResponse, RequestData};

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

    /// The phase and the cause of a hook failure, which the client does not receive.
    fn assert_hook_error(error: Error, phase: &str, cause: &str) {
        let problem = error.to_problem();
        assert_eq!(problem.status, 500);
        assert_eq!(problem.code, "internal_server_error");
        let body = problem.to_json().expect("a problem serializes");
        assert!(!body.contains(cause), "{body}");

        match error {
            Error::Hook { name, source } => {
                assert_eq!(name, phase);
                assert_eq!(source.to_string(), cause);
            }
            other => panic!("expected a hook error, got {other:?}"),
        }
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
            let mut hooks = crate::LifecycleHooks::new();
            hooks.add_on_request(request_hook("set-header", |mut req| async move {
                req.headers_mut()
                    .insert("x-hook", axum::http::HeaderValue::from_static("from-hook"));
                Ok(HookResult::Continue(req))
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
    async fn pre_validation_error_with_failing_on_error_hook_returns_the_on_error_failure() {
        let mut hooks = crate::LifecycleHooks::new();
        hooks.add_pre_validation(request_hook("boom", |_req| async move { Err("boom".to_string()) }));
        hooks.add_on_error(response_hook("fail-on-error", |_resp| async move {
            Err("on-error-marker".to_string())
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let error = execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(OkHandler), Some(Arc::new(hooks)))
            .await
            .unwrap_err();

        assert_hook_error(error, "on_error", "on-error-marker");
    }

    #[tokio::test]
    async fn handler_error_with_failing_on_error_hook_returns_a_hook_error() {
        let mut hooks = crate::LifecycleHooks::new();
        hooks.add_on_error(response_hook("fail-on-error", |_resp| async move {
            Err("boom".to_string())
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let error =
            execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(ErrHandler), Some(Arc::new(hooks)))
                .await
                .unwrap_err();

        assert_hook_error(error, "on_error", "boom");
    }

    #[tokio::test]
    async fn failing_on_response_hook_returns_a_hook_error() {
        let mut hooks = crate::LifecycleHooks::new();
        hooks.add_on_response(response_hook("fail-on-response", |_resp| async move {
            Err("boom".to_string())
        }));

        let req = Request::builder().uri("/").body(Body::empty()).unwrap();
        let error = execute_with_lifecycle_hooks(req, empty_request_data(), Arc::new(OkHandler), Some(Arc::new(hooks)))
            .await
            .unwrap_err();

        assert_hook_error(error, "on_response", "boom");
    }

    #[tokio::test]
    async fn a_failing_request_hook_answers_with_a_problem_that_hides_the_cause() {
        type AddHook = fn(&mut LifecycleHooks);
        let phases: [AddHook; 3] = [
            |hooks| {
                hooks.add_on_request(request_hook(
                    "boom",
                    |_req| async move { Err("hook-marker".to_string()) },
                ))
            },
            |hooks| {
                hooks.add_pre_validation(request_hook(
                    "boom",
                    |_req| async move { Err("hook-marker".to_string()) },
                ))
            },
            |hooks| {
                hooks.add_pre_handler(request_hook(
                    "boom",
                    |_req| async move { Err("hook-marker".to_string()) },
                ))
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
        let mut hooks = crate::LifecycleHooks::new();
        hooks.add_pre_validation(request_hook("short-circuit", |_req| async move {
            Ok(HookResult::ShortCircuit(
                Response::builder()
                    .status(StatusCode::UNAUTHORIZED)
                    .body(Body::from("nope"))
                    .unwrap(),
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
