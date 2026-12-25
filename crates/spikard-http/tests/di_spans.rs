//! The span of a waiting resolution or cleanup is not the current span of another task.

mod common;

use axum::body::Body;
use axum::http::Request;
use common::handlers::SuccessHandler;
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, ResolvedDependencies};
use spikard_http::{DependencyInjectingHandler, Handler, RequestData};
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

type SpanNames = Arc<Mutex<Vec<Option<&'static str>>>>;

fn current_span_name() -> Option<&'static str> {
    tracing::Span::current().metadata().map(tracing::Metadata::name)
}

/// Records the span it resolves in, then waits.
struct WaitingDependency {
    names: SpanNames,
}

impl Dependency for WaitingDependency {
    fn resolve(
        &self,
        _request: &Request<()>,
        _request_data: &spikard_core::RequestData,
        _resolved: &ResolvedDependencies,
    ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
        Box::pin(async move {
            self.names.lock().expect("names").push(current_span_name());
            tokio::task::yield_now().await;
            Ok(Arc::new(()) as Arc<dyn Any + Send + Sync>)
        })
    }

    fn key(&self) -> &'static str {
        "waiting"
    }

    fn depends_on(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Registers a cleanup task that records its span before and after it waits.
struct CleanedUpDependency {
    names: SpanNames,
}

impl Dependency for CleanedUpDependency {
    fn resolve(
        &self,
        _request: &Request<()>,
        _request_data: &spikard_core::RequestData,
        resolved: &ResolvedDependencies,
    ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
        let names = Arc::clone(&self.names);
        resolved.add_cleanup_task(Box::new(move || {
            Box::pin(async move {
                names.lock().expect("names").push(current_span_name());
                tokio::task::yield_now().await;
                names.lock().expect("names").push(current_span_name());
            })
        }));
        Box::pin(async { Ok(Arc::new(()) as Arc<dyn Any + Send + Sync>) })
    }

    fn key(&self) -> &'static str {
        "cleaned_up"
    }

    fn depends_on(&self) -> Vec<String> {
        Vec::new()
    }
}

fn request_data() -> RequestData {
    RequestData {
        path_params: Arc::new(HashMap::new()),
        query_params: Arc::new(serde_json::Value::Null),
        validated_params: None,
        raw_query_params: Arc::new(HashMap::new()),
        body: Arc::new(serde_json::Value::Null),
        raw_body: None,
        headers: Arc::new(HashMap::new()),
        cookies: Arc::new(HashMap::new()),
        method: "GET".to_string(),
        path: "/".to_string(),
        dependencies: None,
    }
}

#[tokio::test]
async fn a_waiting_resolution_leaves_its_span() {
    let _subscriber = tracing::subscriber::set_default(tracing_subscriber::registry());
    let names = SpanNames::default();
    let mut container = DependencyContainer::new();
    container
        .register(
            "waiting".to_string(),
            Arc::new(WaitingDependency {
                names: Arc::clone(&names),
            }),
        )
        .expect("register");
    let handler = DependencyInjectingHandler::new(
        Arc::new(SuccessHandler),
        Arc::new(container),
        vec!["waiting".to_string()],
    );

    let request = Request::builder().body(Body::empty()).expect("request");
    // `join!` polls the second future while the first one waits, on the same thread.
    let (result, other) = tokio::join!(handler.call(request, request_data()), async { current_span_name() });

    assert!(result.is_ok());
    assert_eq!(*names.lock().expect("names"), [Some("resolve_dependencies")]);
    assert_eq!(other, None);
}

#[tokio::test]
async fn a_waiting_cleanup_leaves_its_span() {
    let _subscriber = tracing::subscriber::set_default(tracing_subscriber::registry());
    let names = SpanNames::default();
    let mut container = DependencyContainer::new();
    container
        .register(
            "cleaned_up".to_string(),
            Arc::new(CleanedUpDependency {
                names: Arc::clone(&names),
            }),
        )
        .expect("register");
    let handler = DependencyInjectingHandler::new(
        Arc::new(SuccessHandler),
        Arc::new(container),
        vec!["cleaned_up".to_string()],
    );

    let request = Request::builder().body(Body::empty()).expect("request");
    let (result, (recorded, other)) = tokio::join!(handler.call(request, request_data()), async {
        while names.lock().expect("names").is_empty() {
            tokio::task::yield_now().await;
        }
        (names.lock().expect("names").len(), current_span_name())
    });

    assert!(result.is_ok());
    assert_eq!(recorded, 1, "the cleanup was not waiting");
    assert_eq!(other, None);
    assert_eq!(*names.lock().expect("names"), [Some("cleanup_dependencies"); 2]);
}
