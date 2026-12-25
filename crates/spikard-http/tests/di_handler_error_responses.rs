use axum::body::Body;
use axum::http::{Request, StatusCode};
use spikard_core::di::{Dependency, DependencyContainer, DependencyError, ResolvedDependencies};
use spikard_http::Error;
use spikard_http::di_handler::DependencyInjectingHandler;
use spikard_http::handler_trait::{Handler, HandlerResult, RequestData};
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

struct OkHandler;

impl Handler for OkHandler {
    fn call(
        &self,
        _request: Request<Body>,
        _request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move { Ok(axum::http::Response::new(Body::empty())) })
    }
}

fn minimal_request_data() -> RequestData {
    RequestData {
        path_params: Arc::new(HashMap::new()),
        query_params: Arc::new(serde_json::json!({})),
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

/// The error of a handler that needs `keys` from the container.
async fn resolution_error(container: DependencyContainer, keys: &[&str]) -> Error {
    let keys = keys.iter().map(|key| (*key).to_string()).collect();
    let handler = DependencyInjectingHandler::new(Arc::new(OkHandler), Arc::new(container), keys);
    let request = Request::builder().uri("/").body(Body::empty()).unwrap();
    handler
        .call(request, minimal_request_data())
        .await
        .expect_err("the dependency cannot be resolved")
}

/// The client learns that a dependency failed, but not which one or why.
fn assert_dependency_problem(error: &Error) {
    assert_eq!(error.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        serde_json::to_value(error.to_problem()).expect("a problem serializes"),
        serde_json::json!({
            "type": "https://goldziher.github.io/spikard/errors/dependency-error",
            "title": "Dependency Resolution Failed",
            "status": 500,
            "detail": "A dependency of the route could not be resolved",
            "code": "dependency_error"
        })
    );
}

#[tokio::test]
async fn a_missing_dependency_is_a_dependency_error() {
    let error = resolution_error(DependencyContainer::new(), &["missing"]).await;

    assert!(
        matches!(&error, Error::Dependency(DependencyError::NotFound { key }) if key == "missing"),
        "{error:?}"
    );
    assert_dependency_problem(&error);
}

#[tokio::test]
async fn a_dependency_cycle_is_a_dependency_error() {
    struct DependsOn {
        dep_key: String,
        deps: Vec<String>,
    }

    impl Dependency for DependsOn {
        fn resolve(
            &self,
            _request: &axum::http::Request<()>,
            _request_data: &spikard_core::RequestData,
            _resolved: &ResolvedDependencies,
        ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
            Box::pin(async move { Ok(Arc::new(()) as Arc<dyn Any + Send + Sync>) })
        }

        fn key(&self) -> &str {
            &self.dep_key
        }

        fn depends_on(&self) -> Vec<String> {
            self.deps.clone()
        }
    }

    let mut container = DependencyContainer::new();
    container
        .register(
            "a".to_string(),
            Arc::new(DependsOn {
                dep_key: "a".to_string(),
                deps: vec!["b".to_string()],
            }),
        )
        .unwrap();
    container
        .register(
            "b".to_string(),
            Arc::new(DependsOn {
                dep_key: "b".to_string(),
                deps: vec!["a".to_string()],
            }),
        )
        .unwrap();

    let error = resolution_error(container, &["a"]).await;

    assert!(
        matches!(&error, Error::Dependency(DependencyError::CircularDependency { cycle }) if !cycle.is_empty()),
        "{error:?}"
    );
    assert_dependency_problem(&error);
}

#[tokio::test]
async fn a_failed_dependency_is_a_dependency_error() {
    struct FailingDependency;

    impl Dependency for FailingDependency {
        fn resolve(
            &self,
            _request: &axum::http::Request<()>,
            _request_data: &spikard_core::RequestData,
            _resolved: &ResolvedDependencies,
        ) -> Pin<Box<dyn Future<Output = Result<Arc<dyn Any + Send + Sync>, DependencyError>> + Send + '_>> {
            Box::pin(async move {
                Err(DependencyError::ResolutionFailed {
                    message: "boom".to_string(),
                })
            })
        }

        fn key(&self) -> &'static str {
            "failing"
        }

        fn depends_on(&self) -> Vec<String> {
            Vec::new()
        }
    }

    let mut container = DependencyContainer::new();
    container
        .register("failing".to_string(), Arc::new(FailingDependency))
        .unwrap();

    let error = resolution_error(container, &["failing"]).await;

    assert!(
        matches!(&error, Error::Dependency(DependencyError::ResolutionFailed { message }) if message == "boom"),
        "{error:?}"
    );
    assert_dependency_problem(&error);
}
