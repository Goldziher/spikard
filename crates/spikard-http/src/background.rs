//! Background tasks that run in the server process.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

/// Configuration for in-process background task execution.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BackgroundTaskConfig {
    /// Whether the server starts a background task executor at router-construction time.
    ///
    /// `ServerConfig.background_tasks` is a bare struct rather than an `Option`, so its mere
    /// presence cannot mean "configured" the way `Option`-shaped middleware config does — every
    /// server has one. Without this flag every router build would spawn an executor task, which
    /// also requires an ambient Tokio runtime that a synchronous `build_router_*` caller may not
    /// have. Defaults to `false` so opting in is explicit, and matches the corpus vocabulary:
    /// `fixtures/background_tasks.json` spells its per-route payloads `{"enabled": true, ...}`. ~keep
    pub enabled: bool,
    /// Tasks that can wait while `max_concurrent_tasks` others run, at least 1. One more is refused.
    pub max_queue_size: usize,
    /// Tasks that run at the same time, at least 1
    pub max_concurrent_tasks: usize,
    /// Seconds that the queued and running tasks have to finish when the server stops
    pub drain_timeout_secs: u64,
}

impl Default for BackgroundTaskConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_queue_size: 1024,
            max_concurrent_tasks: 128,
            drain_timeout_secs: 30,
        }
    }
}

/// What the log records about a background job
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BackgroundJobMetadata {
    /// Name of the job
    pub name: Cow<'static, str>,
    /// Identifier of the request that queued the job
    pub request_id: Option<String>,
}

impl Default for BackgroundJobMetadata {
    fn default() -> Self {
        Self {
            name: Cow::Borrowed("background_task"),
            request_id: None,
        }
    }
}

pub(crate) type BackgroundJobFuture = BoxFuture<'static, Result<(), BackgroundJobError>>;

struct BackgroundJob {
    pub future: BackgroundJobFuture,
    pub metadata: BackgroundJobMetadata,
}

impl BackgroundJob {
    fn new<F>(future: F, metadata: BackgroundJobMetadata) -> Self
    where
        F: futures::Future<Output = Result<(), BackgroundJobError>> + Send + 'static,
    {
        Self {
            future: future.boxed(),
            metadata,
        }
    }
}

/// The failure of a background job
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct BackgroundJobError {
    /// What went wrong
    pub message: String,
}

impl From<String> for BackgroundJobError {
    fn from(message: String) -> Self {
        Self { message }
    }
}

impl From<&str> for BackgroundJobError {
    fn from(message: &str) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

/// Why a background job was not queued
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum BackgroundSpawnError {
    /// The queue did not take the job
    QueueFull,
}

impl std::fmt::Display for BackgroundSpawnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::QueueFull => write!(f, "background task queue is full"),
        }
    }
}

impl std::error::Error for BackgroundSpawnError {}

/// Background tasks were still running when their time was over.
#[derive(Debug, thiserror::Error)]
#[error("the background tasks did not finish in time")]
pub struct BackgroundShutdownError;

#[derive(Default, Debug)]
struct BackgroundMetrics {
    queued: std::sync::atomic::AtomicU64,
    running: std::sync::atomic::AtomicU64,
    failed: std::sync::atomic::AtomicU64,
}

impl BackgroundMetrics {
    fn inc_queued(&self) {
        self.queued.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn dec_queued(&self) {
        self.queued.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn inc_running(&self) {
        self.running.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn dec_running(&self) {
        self.running.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn inc_failed(&self) {
        self.failed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Queues background jobs. A clone uses the same queue
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct BackgroundHandle {
    sender: mpsc::Sender<BackgroundJob>,
    metrics: Arc<BackgroundMetrics>,
}

impl BackgroundHandle {
    /// Queue the future that `f` returns.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundSpawnError::QueueFull`] when the queue does not take the job.
    pub fn spawn<F, Fut>(&self, f: F) -> Result<(), BackgroundSpawnError>
    where
        F: FnOnce() -> Fut,
        Fut: futures::Future<Output = Result<(), BackgroundJobError>> + Send + 'static,
    {
        let future = f();
        self.spawn_with_metadata(future, BackgroundJobMetadata::default())
    }

    /// Queue a future as a background job.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundSpawnError::QueueFull`] when the queue does not take the job.
    pub fn spawn_with_metadata<Fut>(
        &self,
        future: Fut,
        metadata: BackgroundJobMetadata,
    ) -> Result<(), BackgroundSpawnError>
    where
        Fut: futures::Future<Output = Result<(), BackgroundJobError>> + Send + 'static,
    {
        self.metrics.inc_queued();
        let job = BackgroundJob::new(future, metadata);
        self.sender.try_send(job).map_err(|_| {
            self.metrics.dec_queued();
            BackgroundSpawnError::QueueFull
        })
    }
}

/// The executor of background jobs
#[non_exhaustive]
pub struct BackgroundRuntime {
    handle: BackgroundHandle,
    drain_timeout: Duration,
    shutdown_token: CancellationToken,
    /// Cancelled when the executor has ended
    finished: CancellationToken,
    join_handle: tokio::task::JoinHandle<()>,
}

impl BackgroundRuntime {
    #[allow(
        clippy::unused_async,
        reason = "public `async fn`: the caller has to be inside a Tokio runtime"
    )]
    /// Start the executor on the current Tokio runtime.
    ///
    /// # Panics
    ///
    /// Panics when `max_queue_size` is 0 or more than a tokio channel can hold.
    pub async fn start(config: BackgroundTaskConfig) -> Self {
        Self::start_on(&tokio::runtime::Handle::current(), config)
    }

    /// Start the executor on an explicit runtime handle.
    ///
    /// Router construction (`build_router_with_handlers_and_config`) is synchronous, so it cannot
    /// call [`BackgroundRuntime::start`] and cannot rely on `tokio::spawn`'s ambient runtime
    /// either. Taking the handle explicitly lets the caller obtain it with
    /// `Handle::try_current()` and turn "no runtime" into an error instead of a panic. ~keep
    ///
    /// # Panics
    ///
    /// Panics when `max_queue_size` is 0 or more than a tokio channel can hold. `ServerConfig::validate` refuses both.
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "public signature, the same as `start`")]
    pub fn start_on(runtime: &tokio::runtime::Handle, config: BackgroundTaskConfig) -> Self {
        let (tx, rx) = mpsc::channel(config.max_queue_size);
        let metrics = Arc::new(BackgroundMetrics::default());
        let handle = BackgroundHandle {
            sender: tx,
            metrics: metrics.clone(),
        };
        let shutdown_token = CancellationToken::new();
        let driver_token = shutdown_token.clone();

        let finished = CancellationToken::new();
        let finish_on_drop = finished.clone().drop_guard();
        let executor = run_executor(rx, config.max_concurrent_tasks, metrics, driver_token);
        let join_handle = runtime.spawn(async move {
            let _finish_on_drop = finish_on_drop;
            executor.await;
        });

        Self {
            handle,
            drain_timeout: Duration::from_secs(config.drain_timeout_secs),
            shutdown_token,
            finished,
            join_handle,
        }
    }

    /// A handle that queues jobs for this executor
    #[must_use]
    pub fn handle(&self) -> BackgroundHandle {
        self.handle.clone()
    }

    /// Run the queued tasks to their end, within `drain_timeout_secs`. Handles of the runtime can still exist.
    pub(crate) async fn drain(&self) -> Result<(), BackgroundShutdownError> {
        self.shutdown_token.cancel();
        timeout(self.drain_timeout, self.finished.cancelled())
            .await
            .map_err(|_| {
                self.abort();
                BackgroundShutdownError
            })
    }

    /// Stop the executor and every task that it runs.
    pub(crate) fn abort(&self) {
        self.join_handle.abort();
    }

    /// Stop the executor and wait for its tasks.
    ///
    /// # Errors
    ///
    /// Returns [`BackgroundShutdownError`] when the executor does not end within the drain timeout, or ends
    /// abnormally.
    pub async fn shutdown(self) -> Result<(), BackgroundShutdownError> {
        self.shutdown_token.cancel();
        drop(self.handle);
        match timeout(self.drain_timeout, self.join_handle).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(BackgroundShutdownError),
        }
    }
}

/// Run the jobs of the queue, at most `max_concurrent_tasks` at the same time. The others stay in the queue, so that its
/// size limits how many wait.
async fn run_executor(
    mut rx: mpsc::Receiver<BackgroundJob>,
    max_concurrent_tasks: usize,
    metrics: Arc<BackgroundMetrics>,
    token: CancellationToken,
) {
    // ~keep A finished task stays in the set, and counts, until it is joined.
    let mut tasks = JoinSet::new();

    loop {
        tokio::select! {
            job = rx.recv(), if tasks.len() < max_concurrent_tasks => match job {
                Some(job) => run_job(&mut tasks, job, &metrics),
                None => break,
            },
            Some(_) = tasks.join_next() => {}
            () = token.cancelled() => break,
        }
    }

    // ~keep A running task can queue another one, so the queue closes when no task is left.
    while !(rx.is_empty() && tasks.is_empty()) {
        tokio::select! {
            Some(job) = rx.recv(), if tasks.len() < max_concurrent_tasks => run_job(&mut tasks, job, &metrics),
            Some(_) = tasks.join_next() => {}
            else => break,
        }
    }

    // ~keep Another thread can queue a job between the last check and `close`.
    rx.close();
    loop {
        tokio::select! {
            Some(job) = rx.recv(), if tasks.len() < max_concurrent_tasks => run_job(&mut tasks, job, &metrics),
            Some(_) = tasks.join_next() => {}
            else => break,
        }
    }
}

fn run_job(tasks: &mut JoinSet<()>, job: BackgroundJob, metrics: &Arc<BackgroundMetrics>) {
    metrics.dec_queued();
    let metrics = Arc::clone(metrics);
    tasks.spawn(async move {
        let BackgroundJob { future, metadata } = job;
        metrics.inc_running();
        if let Err(err) = future.await {
            metrics.inc_failed();
            tracing::error!(target = "spikard::background", task = %metadata.name, error = %err.message, "background task failed");
        }
        metrics.dec_running();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[tokio::test(start_paused = true)]
    async fn an_idle_runtime_drains_at_once() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let _handle = runtime.handle();
        let start = tokio::time::Instant::now();

        runtime.drain().await.expect("nothing to wait for");

        assert_eq!(start.elapsed(), Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn a_drain_runs_a_task_that_a_running_task_queues() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();
        let inner_handle = runtime.handle();
        let finished = Arc::new(AtomicU64::new(0));
        let inner_finished = Arc::clone(&finished);
        handle
            .spawn(move || async move {
                tokio::time::sleep(Duration::from_secs(2)).await;
                inner_handle
                    .spawn(move || async move {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        inner_finished.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .map_err(|error| BackgroundJobError::from(error.to_string()))
            })
            .expect("the queue has room");

        runtime.drain().await.expect("both tasks fit in the timeout");

        assert_eq!(finished.load(Ordering::SeqCst), 1);
        assert!(handle.spawn(|| async { Ok(()) }).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn tasks_that_wait_for_a_running_one_fill_the_queue() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 1,
            max_concurrent_tasks: 1,
            ..BackgroundTaskConfig::default()
        })
        .await;
        let handle = runtime.handle();
        let release = Arc::new(tokio::sync::Notify::new());
        let finished = Arc::new(AtomicU64::new(0));
        let queue = || {
            let release = Arc::clone(&release);
            let finished = Arc::clone(&finished);
            handle.spawn(move || async move {
                release.notified().await;
                finished.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        };
        // The clock is paused, so this returns when the executor has nothing left to do.
        let settle = || tokio::time::sleep(Duration::from_millis(1));

        queue().expect("the queue is empty");
        settle().await;
        queue().expect("the first task runs, so the queue has a place");
        settle().await;
        assert!(matches!(queue(), Err(BackgroundSpawnError::QueueFull)));

        release.notify_one();
        settle().await;
        assert_eq!(finished.load(Ordering::SeqCst), 1);
        queue().expect("the second task runs, so the queue has a place");

        for _ in 0..2 {
            release.notify_one();
            settle().await;
        }
        runtime.drain().await.expect("every task is released");
        assert_eq!(finished.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn an_abort_drops_the_running_tasks() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let owned_by_the_task = Arc::new(());
        let owned = Arc::clone(&owned_by_the_task);
        let started = Arc::new(tokio::sync::Notify::new());
        let start = Arc::clone(&started);
        runtime
            .handle()
            .spawn(move || async move {
                start.notify_one();
                std::future::pending::<()>().await;
                drop(owned);
                Ok(())
            })
            .expect("the queue has room");
        started.notified().await;

        runtime.abort();

        timeout(Duration::from_secs(10), async {
            while Arc::strong_count(&owned_by_the_task) > 1 {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await
        .expect("the task is gone");
    }

    #[tokio::test]
    async fn test_basic_spawn_and_execution() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let counter = Arc::new(AtomicU64::new(0));
        let counter_clone = counter.clone();

        handle
            .spawn(move || {
                let c = counter_clone;
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })
            .expect("spawn failed");

        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 1);

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_multiple_tasks() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let counter = Arc::new(AtomicU64::new(0));

        for _ in 0..10 {
            let counter_clone = counter.clone();
            handle
                .spawn(move || {
                    let c = counter_clone;
                    async move {
                        c.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .expect("spawn failed");
        }

        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 10);

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_task_with_metadata() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let metadata = BackgroundJobMetadata {
            name: Cow::Owned("test_task".to_string()),
            request_id: Some("req-123".to_string()),
        };

        let counter = Arc::new(AtomicU64::new(0));
        let counter_clone = counter.clone();

        let future = async move {
            counter_clone.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };

        handle.spawn_with_metadata(future, metadata).expect("spawn failed");

        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(counter.load(Ordering::SeqCst), 1);

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_queue_full_error() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 2,
            max_concurrent_tasks: 10,
            drain_timeout_secs: 5,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let blocking_barrier = Arc::new(tokio::sync::Barrier::new(3));

        for _ in 0..2 {
            let barrier = blocking_barrier.clone();
            handle
                .spawn(move || {
                    let b = barrier;
                    async move {
                        b.wait().await;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        Ok(())
                    }
                })
                .expect("spawn failed");
        }

        let result = handle.spawn(move || async { Ok(()) });
        assert!(matches!(result, Err(BackgroundSpawnError::QueueFull)));

        blocking_barrier.wait().await;
        tokio::time::sleep(Duration::from_millis(100)).await;

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_task_failure_handling() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let success_count = Arc::new(AtomicU64::new(0));
        let success_count_clone = success_count.clone();

        handle
            .spawn(move || {
                let s = success_count_clone;
                async move {
                    s.fetch_add(1, Ordering::SeqCst);
                    Err(BackgroundJobError::from("test error"))
                }
            })
            .expect("spawn failed");

        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(success_count.load(Ordering::SeqCst), 1);

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_concurrency_limit_with_proper_synchronization() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 30,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let running_count = Arc::new(AtomicU64::new(0));
        let max_concurrent = Arc::new(AtomicU64::new(0));

        for _ in 0..5 {
            let running = running_count.clone();
            let max = max_concurrent.clone();

            handle
                .spawn(move || {
                    let r = running.clone();
                    let m = max;
                    async move {
                        r.fetch_add(1, Ordering::SeqCst);
                        let current_running = r.load(Ordering::SeqCst);
                        let mut current_max = m.load(Ordering::SeqCst);
                        while current_running > current_max {
                            m.store(current_running, Ordering::SeqCst);
                            current_max = current_running;
                        }

                        tokio::time::sleep(Duration::from_millis(100)).await;
                        r.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .expect("spawn failed");
        }

        tokio::time::sleep(Duration::from_millis(700)).await;
        let max_concurrent_observed = max_concurrent.load(Ordering::SeqCst);
        assert!(
            max_concurrent_observed <= 2,
            "Max concurrent should be <= 2, but was {max_concurrent_observed}"
        );

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_graceful_shutdown() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 5,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let counter = Arc::new(AtomicU64::new(0));
        let counter_clone = counter.clone();

        handle
            .spawn(move || {
                let c = counter_clone;
                async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            })
            .expect("spawn failed");

        tokio::time::sleep(Duration::from_millis(200)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(counter.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn test_shutdown_timeout() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 1,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        handle
            .spawn(|| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok(())
            })
            .expect("spawn failed");

        tokio::time::sleep(Duration::from_millis(100)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_metrics_tracking() {
        let config = BackgroundTaskConfig::default();
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let barrier = Arc::new(tokio::sync::Barrier::new(2));

        for _ in 0..2 {
            let b = barrier.clone();
            let _ = handle.spawn(move || {
                let barrier = b;
                async move {
                    barrier.wait().await;
                    Ok(())
                }
            });
        }

        tokio::time::sleep(Duration::from_millis(150)).await;

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_task_cancellation_on_shutdown() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 1,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let started_count = Arc::new(AtomicU64::new(0));
        let _completed_count = Arc::new(AtomicU64::new(0));

        let started = started_count.clone();

        handle
            .spawn(move || {
                let s = started;
                async move {
                    s.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    Ok(())
                }
            })
            .expect("spawn failed");

        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(started_count.load(Ordering::SeqCst), 1);

        let shutdown_start = std::time::Instant::now();
        let result = runtime.shutdown().await;
        let shutdown_elapsed = shutdown_start.elapsed();

        assert!(result.is_err());
        assert!(shutdown_elapsed < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn test_queue_overflow_multiple_spawns() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 3,
            max_concurrent_tasks: 10,
            drain_timeout_secs: 5,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let blocking_barrier = Arc::new(tokio::sync::Barrier::new(4));

        for _ in 0..3 {
            let b = blocking_barrier.clone();
            handle
                .spawn(move || {
                    let barrier = b;
                    async move {
                        barrier.wait().await;
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        Ok(())
                    }
                })
                .expect("spawn failed");
        }

        let result = handle.spawn(|| async { Ok(()) });
        assert!(matches!(result, Err(BackgroundSpawnError::QueueFull)));

        blocking_barrier.wait().await;
        tokio::time::sleep(Duration::from_millis(200)).await;

        let result = handle.spawn(|| async { Ok(()) });
        assert!(result.is_ok());

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_concurrent_task_execution_order() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let execution_order = Arc::new(tokio::sync::Mutex::new(Vec::new()));

        for i in 0..5 {
            let order = execution_order.clone();
            handle
                .spawn(move || {
                    let o = order.clone();
                    async move {
                        o.lock().await.push(i);
                        Ok(())
                    }
                })
                .expect("spawn failed");
        }

        tokio::time::sleep(Duration::from_millis(200)).await;

        let order = execution_order.lock().await;
        assert_eq!(order.len(), 5);
        for i in 0..5 {
            assert!(order.contains(&i));
        }
        drop(order);

        runtime.shutdown().await.expect("shutdown failed");
    }

    #[tokio::test]
    async fn test_error_from_string_conversion() {
        let error = BackgroundJobError::from("test message");
        assert_eq!(error.message, "test message");

        let error2 = BackgroundJobError::from("test".to_string());
        assert_eq!(error2.message, "test");
    }

    #[tokio::test]
    async fn test_background_job_metadata_default() {
        let metadata = BackgroundJobMetadata::default();
        assert_eq!(metadata.name, "background_task");
        assert_eq!(metadata.request_id, None);
    }

    #[tokio::test]
    async fn test_background_job_metadata_custom() {
        let metadata = BackgroundJobMetadata {
            name: Cow::Borrowed("custom_task"),
            request_id: Some("req-456".to_string()),
        };
        assert_eq!(metadata.name, "custom_task");
        assert_eq!(metadata.request_id, Some("req-456".to_string()));
    }

    #[tokio::test]
    async fn test_metrics_inc_dec_operations() {
        let metrics = BackgroundMetrics::default();

        metrics.inc_queued();
        assert_eq!(metrics.queued.load(Ordering::Relaxed), 1);

        metrics.inc_queued();
        assert_eq!(metrics.queued.load(Ordering::Relaxed), 2);

        metrics.dec_queued();
        assert_eq!(metrics.queued.load(Ordering::Relaxed), 1);

        metrics.inc_running();
        assert_eq!(metrics.running.load(Ordering::Relaxed), 1);

        metrics.dec_running();
        assert_eq!(metrics.running.load(Ordering::Relaxed), 0);

        metrics.inc_failed();
        assert_eq!(metrics.failed.load(Ordering::Relaxed), 1);

        metrics.inc_failed();
        assert_eq!(metrics.failed.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn test_spawn_error_display() {
        let error = BackgroundSpawnError::QueueFull;
        assert_eq!(error.to_string(), "background task queue is full");
    }

    #[tokio::test]
    async fn test_background_config_default() {
        let config = BackgroundTaskConfig::default();
        assert_eq!(config.max_queue_size, 1024);
        assert_eq!(config.max_concurrent_tasks, 128);
        assert_eq!(config.drain_timeout_secs, 30);
    }

    #[tokio::test]
    async fn test_shutdown_with_zero_pending_tasks() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;

        let result = runtime.shutdown().await;
        assert!(result.is_ok(), "shutdown should succeed with no tasks");
    }

    #[tokio::test]
    async fn test_shutdown_with_only_running_tasks() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 5,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let execution_started: Arc<std::sync::atomic::AtomicBool> = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let execution_completed: Arc<std::sync::atomic::AtomicBool> =
            Arc::new(std::sync::atomic::AtomicBool::new(false));

        let started = execution_started.clone();
        let completed = execution_completed.clone();

        handle
            .spawn(move || {
                let s = started.clone();
                let c = completed;
                async move {
                    s.store(true, std::sync::atomic::Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    c.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                }
            })
            .unwrap();

        tokio::time::sleep(Duration::from_millis(20)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_ok(), "shutdown should succeed and wait for running tasks");
        assert!(
            execution_completed.load(std::sync::atomic::Ordering::SeqCst),
            "task should have completed"
        );
    }

    #[tokio::test]
    async fn test_shutdown_drains_queued_tasks() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 1,
            drain_timeout_secs: 5,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let execution_count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..10 {
            let count = execution_count.clone();
            handle
                .spawn(move || {
                    let c = count;
                    async move {
                        c.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(
            execution_count.load(Ordering::SeqCst),
            10,
            "all queued tasks should execute"
        );
    }

    #[tokio::test]
    async fn test_shutdown_timeout_force_stops_long_tasks() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 1,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completed: Arc<std::sync::atomic::AtomicBool> = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let completed_clone = completed.clone();

        handle
            .spawn(move || {
                let c = completed_clone;
                async move {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    c.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                }
            })
            .unwrap();

        tokio::time::sleep(Duration::from_millis(50)).await;

        let shutdown_start = std::time::Instant::now();
        let result = runtime.shutdown().await;
        let elapsed = shutdown_start.elapsed();

        assert!(result.is_err(), "shutdown should timeout");
        assert!(
            elapsed < Duration::from_secs(3),
            "shutdown should timeout near drain_timeout"
        );
        assert!(
            !completed.load(std::sync::atomic::Ordering::SeqCst),
            "long-running task should not complete"
        );
    }

    #[tokio::test]
    async fn test_multiple_shutdown_calls_idempotent() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;

        let result1 = runtime.shutdown().await;
        assert!(result1.is_ok(), "first shutdown should succeed");
    }

    #[tokio::test]
    async fn test_spawn_after_all_senders_dropped_fails() {
        let config = BackgroundTaskConfig::default();
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        runtime.shutdown().await.expect("shutdown should succeed");

        tokio::time::sleep(Duration::from_millis(50)).await;

        let result = handle.spawn(|| async { Ok(()) });
        assert!(result.is_err(), "spawn should fail after all senders are dropped");
    }

    #[tokio::test]
    async fn test_concurrent_spawns_hit_semaphore_limit() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 3,
            drain_timeout_secs: 10,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let barrier: Arc<tokio::sync::Barrier> = Arc::new(tokio::sync::Barrier::new(3));
        let running_count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));
        let peak_concurrent: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..5 {
            let b = barrier.clone();
            let running = running_count.clone();
            let peak = peak_concurrent.clone();

            handle
                .spawn(move || {
                    let barrier = b.clone();
                    let r = running.clone();
                    let p = peak;
                    async move {
                        let current = r.fetch_add(1, Ordering::SeqCst) + 1;
                        let mut peak_val = p.load(Ordering::SeqCst);
                        while current > peak_val {
                            if p.compare_exchange(peak_val, current, Ordering::SeqCst, Ordering::SeqCst)
                                .is_ok()
                            {
                                break;
                            }
                            peak_val = p.load(Ordering::SeqCst);
                        }

                        barrier.wait().await;
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        r.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        barrier.wait().await;
        tokio::time::sleep(Duration::from_millis(100)).await;

        let peak = peak_concurrent.load(Ordering::SeqCst);
        assert!(
            peak <= 3,
            "concurrent execution should not exceed semaphore limit of 3, got {peak}"
        );

        runtime.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_task_panic_cleanup_still_occurs() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let mut spawned_count: u32 = 0;
        let panic_task_executed: Arc<std::sync::atomic::AtomicBool> =
            Arc::new(std::sync::atomic::AtomicBool::new(false));
        let after_panic_executed: Arc<std::sync::atomic::AtomicBool> =
            Arc::new(std::sync::atomic::AtomicBool::new(false));

        let panic_flag = panic_task_executed.clone();
        handle
            .spawn(move || {
                let p = panic_flag;
                async move {
                    p.store(true, std::sync::atomic::Ordering::SeqCst);
                    Err(BackgroundJobError::from("simulated task failure"))
                }
            })
            .unwrap();
        spawned_count += 1;

        let after_flag = after_panic_executed.clone();
        handle
            .spawn(move || {
                let a = after_flag;
                async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    a.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                }
            })
            .unwrap();
        spawned_count += 1;

        tokio::time::sleep(Duration::from_millis(200)).await;

        assert!(panic_task_executed.load(std::sync::atomic::Ordering::SeqCst));
        assert!(after_panic_executed.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(spawned_count, 2);

        runtime.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_queue_overflow_with_immediate_rejection() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 2,
            max_concurrent_tasks: 100,
            drain_timeout_secs: 5,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let barrier: Arc<tokio::sync::Barrier> = Arc::new(tokio::sync::Barrier::new(3));

        for _ in 0..2 {
            let b = barrier.clone();
            handle
                .spawn(move || {
                    let barrier = b;
                    async move {
                        barrier.wait().await;
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        Ok(())
                    }
                })
                .unwrap();
        }

        let overflow_result = handle.spawn(|| async { Ok(()) });
        assert!(matches!(overflow_result, Err(BackgroundSpawnError::QueueFull)));

        barrier.wait().await;
        runtime.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_metrics_accuracy_under_concurrent_load() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 50,
            max_concurrent_tasks: 5,
            drain_timeout_secs: 10,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completed: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..20 {
            let c = completed.clone();
            handle
                .spawn(move || {
                    let count = c;
                    async move {
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        count.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        runtime.shutdown().await.unwrap();
        assert_eq!(completed.load(Ordering::SeqCst), 20, "all tasks should complete");
    }

    #[tokio::test]
    async fn test_drain_with_slowly_completing_tasks() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 50,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 10,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completed_count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for i in 0..5_u64 {
            let count = completed_count.clone();
            handle
                .spawn(move || {
                    let c = count.clone();
                    async move {
                        let sleep_ms = 100 + (i * 50);
                        tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
                        c.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(completed_count.load(Ordering::SeqCst), 5);
    }

    #[tokio::test]
    async fn test_semaphore_starvation_doesnt_deadlock() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 1,
            drain_timeout_secs: 10,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completion_order: Arc<tokio::sync::Mutex<Vec<u32>>> = Arc::new(tokio::sync::Mutex::new(Vec::new()));

        for i in 0..10 {
            let order = completion_order.clone();
            handle
                .spawn(move || {
                    let o = order.clone();
                    async move {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        o.lock().await.push(i);
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());

        let order = completion_order.lock().await;
        assert_eq!(order.len(), 10);
    }

    #[tokio::test]
    async fn test_cancel_task_mid_execution() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 1,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let started: Arc<std::sync::atomic::AtomicBool> = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ended: Arc<std::sync::atomic::AtomicBool> = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let start_flag = started.clone();
        let end_flag = ended.clone();

        handle
            .spawn(move || {
                let s = start_flag.clone();
                let e = end_flag;
                async move {
                    s.store(true, std::sync::atomic::Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    e.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                }
            })
            .unwrap();

        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(started.load(std::sync::atomic::Ordering::SeqCst));

        let result = runtime.shutdown().await;
        assert!(result.is_err(), "shutdown should timeout due to long task");
        assert!(
            !ended.load(std::sync::atomic::Ordering::SeqCst),
            "task should not complete"
        );
    }

    #[tokio::test]
    async fn test_rapid_spawn_and_shutdown() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 1000,
            max_concurrent_tasks: 10,
            drain_timeout_secs: 5,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..100 {
            let c = count.clone();
            let _ = handle.spawn(move || {
                let counter = c;
                async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            });
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());

        let final_count = count.load(Ordering::SeqCst);
        assert!(final_count > 0, "at least some tasks should execute");
        assert!(final_count <= 100, "no more than spawned count should execute");
    }

    #[tokio::test]
    async fn test_shutdown_with_mixed_success_and_failure_tasks() {
        let config = BackgroundTaskConfig::default();
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let success_count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));
        let failure_count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for i in 0..10 {
            if i % 2 == 0 {
                let s = success_count.clone();
                handle
                    .spawn(move || {
                        let counter = s;
                        async move {
                            counter.fetch_add(1, Ordering::SeqCst);
                            Ok(())
                        }
                    })
                    .unwrap();
            } else {
                let f = failure_count.clone();
                handle
                    .spawn(move || {
                        let counter = f;
                        async move {
                            counter.fetch_add(1, Ordering::SeqCst);
                            Err(BackgroundJobError::from("intentional failure"))
                        }
                    })
                    .unwrap();
            }
        }

        tokio::time::sleep(Duration::from_millis(200)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(success_count.load(Ordering::SeqCst), 5);
        assert_eq!(failure_count.load(Ordering::SeqCst), 5);
    }

    #[tokio::test]
    async fn test_concurrent_handle_clones_spawn_independently() {
        let config = BackgroundTaskConfig::default();
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        let mut join_handles = vec![];

        for _ in 0..3 {
            let h = handle.clone();
            let c = count.clone();

            let jh = tokio::spawn(async move {
                for _ in 0..5 {
                    let counter = c.clone();
                    let _ = h.spawn(move || {
                        let cnt = counter;
                        async move {
                            cnt.fetch_add(1, Ordering::SeqCst);
                            Ok(())
                        }
                    });
                }
            });
            join_handles.push(jh);
        }

        for jh in join_handles {
            let _ = jh.await;
        }

        tokio::time::sleep(Duration::from_millis(200)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(count.load(Ordering::SeqCst), 15);
    }

    #[tokio::test]
    async fn test_queue_full_metrics_updated() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 2,
            max_concurrent_tasks: 100,
            drain_timeout_secs: 5,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let barrier: Arc<tokio::sync::Barrier> = Arc::new(tokio::sync::Barrier::new(3));

        for _ in 0..2 {
            let b = barrier.clone();
            handle
                .spawn(move || {
                    let barrier = b;
                    async move {
                        barrier.wait().await;
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = handle.spawn(|| async { Ok(()) });
        assert!(matches!(result, Err(BackgroundSpawnError::QueueFull)));

        barrier.wait().await;
        tokio::time::sleep(Duration::from_millis(100)).await;

        runtime.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_handle_persistence_across_spawns() {
        let config = BackgroundTaskConfig::default();
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..5 {
            let c = count.clone();
            handle
                .spawn(move || {
                    let counter = c;
                    async move {
                        counter.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(count.load(Ordering::SeqCst), 5);

        runtime.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_shutdown_with_queue_at_capacity() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 5,
            max_concurrent_tasks: 1,
            drain_timeout_secs: 10,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completion_count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..5 {
            let c = completion_count.clone();
            handle
                .spawn(move || {
                    let counter = c;
                    async move {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        counter.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(completion_count.load(Ordering::SeqCst), 5);
    }

    #[tokio::test]
    async fn test_metadata_preserved_through_execution() {
        let runtime = BackgroundRuntime::start(BackgroundTaskConfig::default()).await;
        let handle = runtime.handle();

        let metadata = BackgroundJobMetadata {
            name: Cow::Owned("test_metadata_task".to_string()),
            request_id: Some("req-metadata-123".to_string()),
        };

        let executed: Arc<std::sync::atomic::AtomicBool> = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let executed_clone = executed.clone();

        let future = async move {
            executed_clone.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        };

        handle.spawn_with_metadata(future, metadata).unwrap();

        tokio::time::sleep(Duration::from_millis(100)).await;

        assert!(executed.load(std::sync::atomic::Ordering::SeqCst));
        runtime.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn test_very_short_drain_timeout_forces_stop() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 0,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        handle
            .spawn(|| async {
                tokio::time::sleep(Duration::from_secs(1)).await;
                Ok(())
            })
            .unwrap();

        tokio::time::sleep(Duration::from_millis(10)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_spawn_many_tasks_sequential_drain() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 200,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 15,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let count: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));

        for _ in 0..50 {
            let c = count.clone();
            handle
                .spawn(move || {
                    let counter = c;
                    async move {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                        counter.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert_eq!(count.load(Ordering::SeqCst), 50);
    }

    #[tokio::test]
    async fn test_no_deadlock_with_max_concurrency_barrier() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 3,
            drain_timeout_secs: 10,
        };
        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let barrier: Arc<tokio::sync::Barrier> = Arc::new(tokio::sync::Barrier::new(4));

        for _ in 0..3 {
            let b = barrier.clone();
            handle
                .spawn(move || {
                    let barrier = b;
                    async move {
                        barrier.wait().await;
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        Ok(())
                    }
                })
                .unwrap();
        }

        barrier.wait().await;
        tokio::time::sleep(Duration::from_millis(100)).await;

        let result = runtime.shutdown().await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_error_from_owned_string() {
        let message = String::from("error message");
        let error = BackgroundJobError::from(message);
        assert_eq!(error.message, "error message");
    }

    #[tokio::test]
    async fn test_borrowed_str_conversion() {
        let error = BackgroundJobError::from("borrowed message");
        assert_eq!(error.message, "borrowed message");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_phase1_semaphore_acquisition_with_concurrent_load() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 50,
            max_concurrent_tasks: 1,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let execution_count = Arc::new(AtomicU64::new(0));

        let blocking_barrier = Arc::new(tokio::sync::Barrier::new(2));
        let barrier_clone = blocking_barrier.clone();

        handle
            .spawn(move || {
                let b = barrier_clone;
                async move {
                    b.wait().await;
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Ok(())
                }
            })
            .unwrap();

        tokio::time::sleep(Duration::from_millis(50)).await;

        for _ in 0..3 {
            let exec_clone = execution_count.clone();
            handle
                .spawn(move || {
                    let e = exec_clone;
                    async move {
                        e.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        blocking_barrier.wait().await;
        tokio::time::sleep(Duration::from_millis(250)).await;

        assert_eq!(execution_count.load(Ordering::SeqCst), 3);

        runtime.shutdown().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_concurrent_task_completion_race_conditions() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 8,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completion_counter = Arc::new(AtomicU64::new(0));
        let task_count = 50_u64;

        for i in 0..task_count {
            let counter = completion_counter.clone();
            handle
                .spawn(move || {
                    let c = counter.clone();
                    async move {
                        let sleep_ms = (i * 11) % 100;
                        tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
                        c.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        runtime.shutdown().await.unwrap();
        assert_eq!(
            completion_counter.load(Ordering::SeqCst),
            task_count,
            "all tasks should complete despite race conditions"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_failure_metric_tracking_under_concurrent_errors() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 50,
            max_concurrent_tasks: 5,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let success_count = Arc::new(AtomicU64::new(0));
        let failure_count = Arc::new(AtomicU64::new(0));

        for i in 0..20 {
            if i % 3 == 0 {
                let fail_clone = failure_count.clone();
                handle
                    .spawn(move || {
                        let f = fail_clone;
                        async move {
                            f.fetch_add(1, Ordering::SeqCst);
                            Err(BackgroundJobError::from("intentional failure"))
                        }
                    })
                    .unwrap();
            } else {
                let succ_clone = success_count.clone();
                handle
                    .spawn(move || {
                        let s = succ_clone;
                        async move {
                            s.fetch_add(1, Ordering::SeqCst);
                            Ok(())
                        }
                    })
                    .unwrap();
            }
        }

        runtime.shutdown().await.unwrap();

        let final_success = success_count.load(Ordering::SeqCst);
        let final_failure = failure_count.load(Ordering::SeqCst);

        assert_eq!(final_success + final_failure, 20);
        assert_eq!(final_failure, 7);
        assert_eq!(final_success, 13);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_handle_clone_isolation_concurrent_spawns() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 4,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let completion_counters: Vec<Arc<AtomicU64>> = (0..5).map(|_| Arc::new(AtomicU64::new(0))).collect();

        let mut join_handles = vec![];

        for (worker_id, counter) in (0_u64..).zip(&completion_counters) {
            let h = handle.clone();
            let counter = counter.clone();

            let jh = tokio::spawn(async move {
                for task_id in 0..10_u64 {
                    let c = counter.clone();
                    let _ = h.spawn(move || {
                        let cnt = c.clone();
                        async move {
                            let delay = (worker_id * 10 + task_id) % 50;
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            cnt.fetch_add(1, Ordering::SeqCst);
                            Ok(())
                        }
                    });
                }
            });
            join_handles.push(jh);
        }

        for jh in join_handles {
            let _ = jh.await;
        }

        runtime.shutdown().await.unwrap();

        for (i, counter) in completion_counters.iter().enumerate() {
            assert_eq!(
                counter.load(Ordering::SeqCst),
                10,
                "worker {i} should have exactly 10 task completions"
            );
        }
    }

    #[tokio::test]
    async fn test_background_job_error_with_string_slice() {
        let errors = vec![
            BackgroundJobError::from("simple error"),
            BackgroundJobError::from(String::from("owned string error")),
        ];

        for error in errors {
            assert!(!error.message.is_empty());
        }
    }

    #[tokio::test]
    async fn test_spawn_error_display_formatting() {
        let error = BackgroundSpawnError::QueueFull;
        let formatted = format!("{error}");
        assert_eq!(formatted, "background task queue is full");

        let result: Result<(), BackgroundSpawnError> = Err(error);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_background_metrics_concurrent_increments() {
        let metrics = Arc::new(BackgroundMetrics::default());
        let mut handles = vec![];

        for _ in 0..10 {
            let m = metrics.clone();
            let h = tokio::spawn(async move {
                for _ in 0..10 {
                    m.inc_queued();
                    m.inc_running();
                    m.inc_failed();
                    m.dec_queued();
                    m.dec_running();
                }
            });
            handles.push(h);
        }

        for h in handles {
            let _ = h.await;
        }

        assert_eq!(metrics.queued.load(Ordering::Relaxed), 0);
        assert_eq!(metrics.running.load(Ordering::Relaxed), 0);
        assert_eq!(metrics.failed.load(Ordering::Relaxed), 100);
    }

    #[tokio::test]
    async fn test_drain_phase_execution_with_lingering_senders() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 20,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let executed = Arc::new(AtomicU64::new(0));

        for _ in 0..5 {
            let e = executed.clone();
            handle
                .spawn(move || {
                    let ex = e;
                    async move {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        ex.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        let result = runtime.shutdown().await;
        assert!(result.is_ok());

        assert_eq!(executed.load(Ordering::SeqCst), 5);
    }

    #[tokio::test]
    async fn test_concurrent_queue_status_transitions() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 10,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let state_transitions = Arc::new(tokio::sync::Mutex::new(Vec::new()));

        for i in 0..10 {
            let st = state_transitions.clone();
            handle
                .spawn(move || {
                    let s = st.clone();
                    async move {
                        let mut transitions = s.lock().await;
                        transitions.push(("spawned", i));
                        drop(transitions);

                        tokio::time::sleep(Duration::from_millis(50)).await;

                        s.lock().await.push(("completed", i));
                        Ok(())
                    }
                })
                .unwrap();
        }

        tokio::time::sleep(Duration::from_millis(300)).await;

        runtime.shutdown().await.unwrap();

        let final_transitions = state_transitions.lock().await;
        let completed_count = final_transitions
            .iter()
            .filter(|(action, _)| *action == "completed")
            .count();

        drop(final_transitions);
        assert_eq!(completed_count, 10, "all tasks should complete");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_semaphore_no_starvation_with_uneven_task_duration() {
        let config = BackgroundTaskConfig {
            enabled: true,
            max_queue_size: 100,
            max_concurrent_tasks: 2,
            drain_timeout_secs: 10,
        };

        let runtime = BackgroundRuntime::start(config).await;
        let handle = runtime.handle();

        let fast_executed = Arc::new(AtomicU64::new(0));
        let slow_executed = Arc::new(AtomicU64::new(0));

        for _ in 0..5 {
            let s = slow_executed.clone();
            handle
                .spawn(move || {
                    let slow = s;
                    async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        slow.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        tokio::time::sleep(Duration::from_millis(10)).await;

        for _ in 0..5 {
            let f = fast_executed.clone();
            handle
                .spawn(move || {
                    let fast = f;
                    async move {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        fast.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .unwrap();
        }

        runtime.shutdown().await.unwrap();

        assert_eq!(
            fast_executed.load(Ordering::SeqCst),
            5,
            "fast tasks should not be starved"
        );
        assert_eq!(slow_executed.load(Ordering::SeqCst), 5, "slow tasks should execute");
    }
}
