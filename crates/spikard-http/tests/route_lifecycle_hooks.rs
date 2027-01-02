//! The hooks in `ServerConfig.lifecycle_hooks` run on every route.
//!
//! `Route.lifecycle_hooks` names hooks that the route relies on. A name selects nothing: it is checked against the
//! hooks of the server for the same phase when the router is built, and the hook still runs once.

#[path = "common/problems.rs"]
mod problems;

use axum::http::{HeaderValue, StatusCode};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    Handler, HandlerResult, HttpResponse, LifecycleHookRef, LifecycleHooks, LifecycleHooksConfig, RequestData, Route,
    ServerConfig, response_hook,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

struct OkHandler;

impl Handler for OkHandler {
    fn call(&self, _request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(HttpResponse::text("ok")) })
    }
}

const HOOK_NAME: &str = "add-response-header";

fn registered_hooks() -> Arc<LifecycleHooks> {
    let hook = response_hook(HOOK_NAME, |mut resp| async move {
        resp.headers_mut()
            .append("x-response-hook", HeaderValue::from_static("yes"));
        Ok(resp)
    });
    Arc::new(LifecycleHooks::builder().on_response(hook).build())
}

fn hook_naming_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/with-hook".to_string(),
        handler_name: "ok".to_string(),
        lifecycle_hooks: Some(LifecycleHooksConfig {
            on_response: vec![LifecycleHookRef {
                name: HOOK_NAME.to_string(),
                handler: "run_add_response_header".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn plain_route() -> Route {
    Route {
        method: "GET".parse().unwrap(),
        path: "/without-hook".to_string(),
        handler_name: "ok".to_string(),
        ..Default::default()
    }
}

fn router() -> axum::Router {
    let config = ServerConfig {
        lifecycle_hooks: Some(registered_hooks()),
        ..ServerConfig::default()
    };
    build_router_with_handlers_and_config(
        vec![
            (hook_naming_route(), Arc::new(OkHandler) as Arc<dyn Handler>),
            (plain_route(), Arc::new(OkHandler) as Arc<dyn Handler>),
        ],
        config,
        Vec::new(),
    )
    .expect("router")
}

/// How often the hook ran: it appends one header each time.
async fn runs_of_the_hook(path: &str) -> usize {
    let response = problems::server(router()).get(path).await;

    assert_eq!(response.status_code(), StatusCode::OK);
    response.headers().get_all("x-response-hook").iter().count()
}

#[tokio::test]
async fn server_hook_runs_on_route_naming_no_hooks() {
    assert_eq!(runs_of_the_hook("/without-hook").await, 1);
}

#[tokio::test]
async fn named_server_hook_runs_once() {
    assert_eq!(runs_of_the_hook("/with-hook").await, 1);
}

#[tokio::test]
async fn route_naming_an_unregistered_hook_fails_router_build_loudly() {
    let route = Route {
        method: "GET".parse().unwrap(),
        path: "/broken-hook".to_string(),
        handler_name: "ok".to_string(),
        lifecycle_hooks: Some(LifecycleHooksConfig {
            on_request: vec![LifecycleHookRef {
                name: "does-not-exist".to_string(),
                handler: "run_does_not_exist".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };

    // No hooks registered on the server at all: the route's reference can never resolve.
    let config = ServerConfig::default();
    let result = build_router_with_handlers_and_config(
        vec![(route, Arc::new(OkHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    );

    let err = result.expect_err("a route naming an unregistered lifecycle hook must fail to build, not silently skip");
    assert!(
        err.to_string().contains("does-not-exist"),
        "build error should name the unresolved hook, got: {err}"
    );
}

#[tokio::test]
async fn route_naming_a_hook_registered_for_a_different_phase_fails_router_build() {
    let route = Route {
        method: "GET".parse().unwrap(),
        path: "/wrong-phase".to_string(),
        handler_name: "ok".to_string(),
        lifecycle_hooks: Some(LifecycleHooksConfig {
            // `HOOK_NAME` is registered for `on_response`, not `on_request`.
            on_request: vec![LifecycleHookRef {
                name: HOOK_NAME.to_string(),
                handler: "run_add_response_header".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };

    let config = ServerConfig {
        lifecycle_hooks: Some(registered_hooks()),
        ..ServerConfig::default()
    };
    let result = build_router_with_handlers_and_config(
        vec![(route, Arc::new(OkHandler) as Arc<dyn Handler>)],
        config,
        Vec::new(),
    );

    result.expect_err("a hook registered for one phase must not be resolvable from a different phase");
}
