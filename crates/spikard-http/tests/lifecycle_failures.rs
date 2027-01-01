//! The `on_error` boundary and the changes of `on_request` hooks, through the whole request pipeline.

#[path = "common/problems.rs"]
mod problems;

use axum::Router;
use axum::body::Body;
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderValue, Request, StatusCode};
use problems::read_problem;
use serde_json::{Value, json};
use spikard_core::di::DependencyContainer;
use spikard_http::__private::RouterBuilder;
use spikard_http::{
    ApiKeyConfig, Error, ErrorHook, Handler, HandlerResult, HookError, HookOutcome, HttpResponse, LifecycleHooks,
    LifecycleHooksBuilder, Method, ProblemCode, RateLimitConfig, RequestData, Route, RouteMetadata, SchemaValidator,
    ServerConfig, error_hook, request_hook, response_hook,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use tower::ServiceExt;

/// What the handler does.
#[derive(Clone, Copy)]
enum Answer {
    /// Return the `x-tenant` header
    Tenant,
    Status(StatusCode),
    Fail,
}

impl Handler for Answer {
    fn call(&self, request: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            match *self {
                Self::Tenant => {
                    let tenant = request.header("x-tenant").and_then(|value| value.to_str().ok());
                    Ok(HttpResponse::text(tenant.unwrap_or("absent")))
                }
                Self::Status(status) => Ok(HttpResponse::text("from the handler").with_status(status)),
                Self::Fail => Err(Error::internal("no database")),
            }
        })
    }
}

type Calls = Arc<Mutex<Vec<(ProblemCode, u16)>>>;

fn reporter() -> (Arc<dyn ErrorHook>, Calls) {
    let calls = Calls::default();
    let recorded = Arc::clone(&calls);
    let hook = error_hook("report", move |code: ProblemCode, response: HttpResponse| {
        recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((code, response.status().as_u16()));
        async move { Ok(response) }
    });
    (hook, calls)
}

/// A server with `POST /orders`.
fn app(config: ServerConfig, route: Route, handler: Answer) -> Router {
    let route = Route {
        method: Method::Post,
        path: "/orders".to_string(),
        handler_name: "orders".to_string(),
        ..route
    };
    let mut builder = RouterBuilder::new(config);
    builder
        .route(route, RouteMetadata::default(), Arc::new(handler))
        .expect("a valid path");
    builder.build().expect("a valid application").into_router()
}

fn order(uri: &str) -> Request<Body> {
    let body = r#"{"sku":"a-1"}"#;
    Request::post(uri)
        .header(CONTENT_TYPE, "application/json")
        .header(CONTENT_LENGTH, body.len())
        .body(Body::from(body))
        .expect("a valid request")
}

struct Case {
    name: &'static str,
    config: ServerConfig,
    hooks: LifecycleHooksBuilder,
    route: Route,
    handler: Answer,
    uri: &'static str,
    status: u16,
    /// The code that the hook receives, or `None` when it must not run
    reported: Option<ProblemCode>,
}

impl Case {
    fn new(name: &'static str, status: u16, reported: Option<ProblemCode>) -> Self {
        Self {
            name,
            config: ServerConfig::default(),
            hooks: LifecycleHooks::builder(),
            route: Route::default(),
            handler: Answer::Tenant,
            uri: "/orders",
            status,
            reported,
        }
    }
}

fn failures_inside_the_boundary() -> Vec<Case> {
    let failing = || request_hook("audit", |_request| async { Err(HookError::new("disk full")) });
    let schema = json!({"type": "object", "required": ["quantity"]});
    vec![
        Case {
            hooks: LifecycleHooks::builder().on_request(failing()),
            ..Case::new("on_request hook", 500, Some(ProblemCode::InternalServerError))
        },
        Case {
            hooks: LifecycleHooks::builder().pre_validation(failing()),
            ..Case::new("pre_validation hook", 500, Some(ProblemCode::InternalServerError))
        },
        Case {
            hooks: LifecycleHooks::builder().pre_handler(failing()),
            ..Case::new("pre_handler hook", 500, Some(ProblemCode::InternalServerError))
        },
        Case {
            hooks: LifecycleHooks::builder().on_response(response_hook("sign", |_response| async {
                Err(HookError::new("no key"))
            })),
            ..Case::new("on_response hook", 500, Some(ProblemCode::InternalServerError))
        },
        Case {
            config: ServerConfig {
                api_key_auth: Some(ApiKeyConfig::from_keys(["server-key"])),
                ..ServerConfig::default()
            },
            ..Case::new("authentication", 401, Some(ProblemCode::Unauthorized))
        },
        Case {
            route: Route {
                request_validator: Some(Arc::new(SchemaValidator::new(schema).expect("a valid schema"))),
                expects_json_body: true,
                ..Route::default()
            },
            ..Case::new("validation", 422, Some(ProblemCode::ValidationError))
        },
        Case {
            config: ServerConfig {
                di_container: Some(Arc::new(DependencyContainer::new())),
                ..ServerConfig::default()
            },
            route: Route {
                handler_dependencies: vec!["db".to_string()],
                ..Route::default()
            },
            ..Case::new("dependency", 500, Some(ProblemCode::DependencyError))
        },
        Case {
            handler: Answer::Fail,
            ..Case::new("handler error", 500, Some(ProblemCode::InternalServerError))
        },
        Case {
            handler: Answer::Status(StatusCode::SERVICE_UNAVAILABLE),
            ..Case::new("handler 5xx", 503, Some(ProblemCode::ServiceUnavailable))
        },
    ]
}

fn responses_that_are_no_failure() -> Vec<Case> {
    vec![
        Case::new("success", 200, None),
        Case {
            handler: Answer::Status(StatusCode::CONFLICT),
            ..Case::new("handler 4xx", 409, None)
        },
        Case {
            uri: "/unknown",
            ..Case::new("unknown route", 404, None)
        },
        Case {
            config: ServerConfig {
                max_body_size: Some(4),
                ..ServerConfig::default()
            },
            ..Case::new("body limit", 413, None)
        },
    ]
}

#[tokio::test]
async fn on_error_fires_for() {
    for case in failures_inside_the_boundary()
        .into_iter()
        .chain(responses_that_are_no_failure())
    {
        let (hook, calls) = reporter();
        let config = ServerConfig {
            lifecycle_hooks: Some(Arc::new(case.hooks.on_error(hook).build())),
            ..case.config
        };

        // ~keep A handler may answer with any body, so only what the server makes has to be a problem.
        let from_server = case.status >= 400 && !matches!(case.handler, Answer::Status(_));
        let response = app(config, case.route, case.handler)
            .oneshot(order(case.uri))
            .await
            .expect("the router is infallible");

        assert_eq!(response.status().as_u16(), case.status, "{}", case.name);
        let calls = calls.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let expected: Vec<_> = case.reported.into_iter().map(|code| (code, case.status)).collect();
        assert_eq!(calls, expected, "{}", case.name);
        if from_server {
            read_problem(response).await;
        }
    }
}

#[tokio::test]
async fn on_error_does_not_fire_for_the_rate_limit() {
    let (hook, calls) = reporter();
    let config = ServerConfig {
        rate_limit: Some(RateLimitConfig {
            requests: 1,
            period_ms: 60_000,
            ..RateLimitConfig::default()
        }),
        lifecycle_hooks: Some(Arc::new(LifecycleHooks::builder().on_error(hook).build())),
        ..ServerConfig::default()
    };
    let router = problems::checked(app(config, Route::default(), Answer::Tenant));

    let mut statuses = Vec::new();
    for _ in 0..2 {
        let response = router.clone().oneshot(order("/orders")).await;
        statuses.push(response.expect("the router is infallible").status().as_u16());
    }

    assert_eq!(statuses, [200, 429]);
    assert!(calls.lock().unwrap_or_else(PoisonError::into_inner).is_empty());
}

#[tokio::test]
async fn a_header_change_of_an_on_request_hook_reaches_the_handler() {
    let hook = request_hook("tenant", |mut request| async move {
        request
            .headers_mut()
            .insert("x-tenant", HeaderValue::from_static("acme"));
        Ok(HookOutcome::Continue(request))
    });
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(LifecycleHooks::builder().on_request(hook).build())),
        ..ServerConfig::default()
    };

    let response = app(config, Route::default(), Answer::Tenant)
        .oneshot(order("/orders"))
        .await
        .expect("the router is infallible");

    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("a body");
    assert_eq!(body, "acme");
}

#[tokio::test]
async fn a_hook_failure_with_quotes_is_a_problem() {
    let hook = request_hook("audit", |_request| async { Err(HookError::new(r#"disk "a" is full"#)) });
    let config = ServerConfig {
        lifecycle_hooks: Some(Arc::new(LifecycleHooks::builder().pre_handler(hook).build())),
        ..ServerConfig::default()
    };

    let response = app(config, Route::default(), Answer::Tenant)
        .oneshot(order("/orders"))
        .await
        .expect("the router is infallible");

    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let problem: Value = serde_json::to_value(read_problem(response).await).expect("a problem serializes");
    assert_eq!(problem["code"], "internal_server_error");
    assert!(!problem.to_string().contains("disk"), "{problem}");
}
