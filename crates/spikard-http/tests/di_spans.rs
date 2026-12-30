//! The span around a waiting resolution or cleanup is not the current span of another task.

mod common;

use axum::http::{Method, Uri};
use bytes::Bytes;
use common::handlers::SuccessHandler;
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, ResolvedDependencies};
use spikard_http::{DependencyInjectingHandler, Handler, RequestData};
use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tracing::{Instrument, info_span};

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
        _request: &RequestData,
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
        _request: &RequestData,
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
    RequestData::builder(Method::GET, Uri::from_static("/"))
        .body(Bytes::new())
        .build()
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

    // `join!` polls the second future while the first one waits, on the same thread.
    let (result, other) = tokio::join!(handler.call(request_data()), async { current_span_name() });

    assert!(result.is_ok());
    assert_eq!(*names.lock().expect("names"), [Some("spikard.dependencies")]);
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

    let request = handler.call(request_data()).instrument(info_span!("request"));
    let (result, (recorded, other)) = tokio::join!(request, async {
        while names.lock().expect("names").is_empty() {
            tokio::task::yield_now().await;
        }
        (names.lock().expect("names").len(), current_span_name())
    });

    assert!(result.is_ok());
    assert_eq!(recorded, 1, "the cleanup was not waiting");
    assert_eq!(other, None);
    assert_eq!(*names.lock().expect("names"), [Some("request"); 2]);
}
