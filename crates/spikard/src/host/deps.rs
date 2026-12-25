use super::{HostCall, HostFailure, HostRequest};
use crate::RequestData;
use spikard_core::di::{Dependency, DependencyError, ResolvedDependencies};
use std::any::Any;
use std::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio::task::JoinError;

type AnyValue = Arc<dyn Any + Send + Sync>;

/// The dependencies of a factory by name, in the order in which it lists them
type Arguments<V> = Vec<(String, Arc<V>)>;

/// Starts a factory of the host
///
/// The request is `None` for a singleton, whose value outlives every request. A cancelled call loses its value:
/// the host releases it itself when [`Reply::resolve`](super::Reply::resolve) returns `false`.
#[cfg_attr(alef, alef(skip))]
pub type CreateFn<V> = Arc<dyn Fn(Option<HostRequest>, Vec<(String, Arc<V>)>) -> HostCall<Arc<V>> + Send + Sync>;

/// Starts the release of a value that a factory made
#[cfg_attr(alef, alef(skip))]
pub type DisposeFn<V> = Arc<dyn Fn(Arc<V>) -> HostCall<()> + Send + Sync>;

/// How long the value of a factory lives
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(alef, alef(skip))]
pub enum Scope {
    /// One value for the application, made for the first request that needs it
    Singleton,
    /// One value for each request
    Request,
}

enum Source<V> {
    Value(Arc<V>),
    Singleton {
        create: CreateFn<V>,
        dispose: Option<DisposeFn<V>>,
        // ~keep The container has a cache too, but it lets concurrent first requests each make a value.
        value: Arc<Mutex<Option<Arc<V>>>>,
    },
    Request {
        create: CreateFn<V>,
        dispose: Option<DisposeFn<V>>,
    },
}

/// A dependency that the host provides
///
/// `V` is what the binding uses to refer to a host value. The last `Arc<V>` can be dropped on a worker of the runtime,
/// so `Drop` for `V` must not touch the heap of the host.
#[cfg_attr(alef, alef(skip))]
pub struct HostDependency<V> {
    name: String,
    depends_on: Vec<String>,
    source: Source<V>,
}

impl<V: Send + Sync + 'static> HostDependency<V> {
    /// Provide a value that exists already. The host releases it.
    #[must_use]
    pub fn value(name: impl Into<String>, value: Arc<V>) -> Self {
        Self {
            name: name.into(),
            depends_on: Vec::new(),
            source: Source::Value(value),
        }
    }

    /// Provide what a factory makes.
    ///
    /// `create` receives the values of `depends_on`, which other host dependencies with the same `V` provide.
    ///
    /// The value of a request is disposed when its handler has returned, failed or been cancelled. The value of a
    /// singleton is disposed by [`close`](Self::close). A singleton that depends on a dependency of the scope
    /// [`Scope::Request`] would keep a disposed value, so the binding must refuse it at registration.
    #[must_use]
    pub fn factory(
        name: impl Into<String>,
        scope: Scope,
        depends_on: Vec<String>,
        create: CreateFn<V>,
        dispose: Option<DisposeFn<V>>,
    ) -> Self {
        let source = match scope {
            Scope::Singleton => Source::Singleton {
                create,
                dispose,
                value: Arc::default(),
            },
            Scope::Request => Source::Request { create, dispose },
        };
        Self {
            name: name.into(),
            depends_on,
            source,
        }
    }

    /// Dispose the value of a singleton, if there is one. Another source has nothing to close.
    ///
    /// Call it when the server has answered its last request: a container keeps handing out the value that it has.
    pub async fn close(&self) {
        if let Source::Singleton {
            dispose: Some(dispose),
            value,
            ..
        } = &self.source
        {
            let value = value.lock().await.take();
            if let Some(value) = value {
                run_dispose(&self.name, Arc::clone(dispose), value).await;
            }
        }
    }

    fn arguments(&self, resolved: &ResolvedDependencies) -> Result<Arguments<V>, DependencyError> {
        self.depends_on
            .iter()
            .map(|name| {
                let value = resolved
                    .get(name)
                    .ok_or_else(|| DependencyError::TypeMismatch { key: name.clone() })?;
                Ok((name.clone(), value))
            })
            .collect()
    }

    /// The text goes to the log only: the client receives the fixed problem of a dependency.
    fn failure(&self, error: &dyn Error) -> DependencyError {
        DependencyError::ResolutionFailed {
            message: format!("dependency `{}`: {}", self.name, with_cause(error)),
        }
    }
}

impl<V: Send + Sync + 'static> Dependency for HostDependency<V> {
    fn resolve(
        &self,
        request: &RequestData,
        resolved: &ResolvedDependencies,
    ) -> Pin<Box<dyn Future<Output = Result<AnyValue, DependencyError>> + Send + '_>> {
        match &self.source {
            Source::Value(value) => {
                let value = Arc::clone(value);
                Box::pin(async move { Ok(value as AnyValue) })
            }
            Source::Singleton { create, value, .. } => {
                let arguments = self.arguments(resolved);
                Box::pin(async move {
                    let made = singleton(create, value, arguments?).await;
                    let made = made
                        .map_err(|error| self.failure(&error))?
                        .map_err(|error| self.failure(&error))?;
                    Ok(made as AnyValue)
                })
            }
            Source::Request { create, dispose } => {
                let request = HostRequest::new(request.clone());
                let resolved = resolved.clone();
                Box::pin(async move {
                    let made = create(Some(request), self.arguments(&resolved)?)
                        .await
                        .map_err(|error| self.failure(&error))?;
                    if let Some(dispose) = dispose {
                        let (name, dispose, value) = (self.name.clone(), Arc::clone(dispose), Arc::clone(&made));
                        resolved.add_cleanup_task(Box::new(move || {
                            Box::pin(async move { run_dispose(&name, dispose, value).await })
                        }));
                    }
                    Ok(made as AnyValue)
                })
            }
        }
    }

    fn key(&self) -> &str {
        &self.name
    }

    fn depends_on(&self) -> Vec<String> {
        self.depends_on.clone()
    }

    fn cacheable(&self) -> bool {
        true
    }

    fn singleton(&self) -> bool {
        matches!(self.source, Source::Value(_) | Source::Singleton { .. })
    }
}

/// The value of a dependency that the route declares, or `None` when it is not a value of the host.
#[must_use]
#[cfg_attr(alef, alef(skip))]
pub fn resolved<V: Send + Sync + 'static>(request: &RequestData, name: &str) -> Option<Arc<V>> {
    request.dependencies()?.get(name)
}

/// Return the value in `slot`, or make it. The other requests wait meanwhile, and make it themselves after a failure.
async fn singleton<V: Send + Sync + 'static>(
    create: &CreateFn<V>,
    slot: &Arc<Mutex<Option<Arc<V>>>>,
    arguments: Arguments<V>,
) -> Result<Result<Arc<V>, HostFailure>, JoinError> {
    let mut slot = Arc::clone(slot).lock_owned().await;
    if let Some(value) = &*slot {
        return Ok(Ok(Arc::clone(value)));
    }
    let create = Arc::clone(create);
    // ~keep A task: when the first client goes away the value is still made and kept, not lost and made again.
    tokio::spawn(async move {
        let value = create(None, arguments).await?;
        *slot = Some(Arc::clone(&value));
        drop(slot);
        Ok::<_, HostFailure>(value)
    })
    .await
}

/// Release a value, and log a failure: the response no longer depends on it.
async fn run_dispose<V: Send + Sync + 'static>(name: &str, dispose: DisposeFn<V>, value: Arc<V>) {
    // ~keep A task: a client that goes away now must not cancel the release.
    let outcome = tokio::spawn(async move { dispose(value).await }).await;
    let cause = match outcome {
        Ok(Ok(())) => return,
        Ok(Err(failure)) => with_cause(&failure),
        Err(panic) => with_cause(&panic),
    };
    tracing::error!(dependency = name, source = cause, "a dependency could not be disposed");
}

fn with_cause(error: &dyn Error) -> String {
    error
        .source()
        .map_or_else(|| error.to_string(), |cause| format!("{error}: {cause}"))
}
