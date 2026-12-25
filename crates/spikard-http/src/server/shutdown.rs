//! How a running server is stopped: by its handle, or by a signal.

use crate::error::ServerError;
use crate::service::AppResources;
use axum::http::Extensions;
use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// Where a server is between its start and its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum ServerState {
    /// The server does not accept connections yet
    Starting,
    /// The server accepts connections
    Ready,
    /// The server was told to stop. It finishes the requests that it has
    Stopping,
}

/// How a server ended. `None` while it runs.
pub(super) type Outcome = Option<Result<(), Arc<ServerError>>>;

/// A running server, returned by [`Server::start`](crate::Server::start).
///
/// Clones control the same server. The server goes on when every handle is dropped.
#[derive(Clone)]
#[cfg_attr(alef, alef(skip))]
pub struct ServerHandle {
    local_addr: SocketAddr,
    shutdown: Shutdown,
    outcome: watch::Receiver<Outcome>,
}

impl ServerHandle {
    pub(super) const fn new(local_addr: SocketAddr, shutdown: Shutdown, outcome: watch::Receiver<Outcome>) -> Self {
        Self {
            local_addr,
            shutdown,
            outcome,
        }
    }

    /// The address that the server listens on. For the port 0 it has the port that the system chose.
    #[must_use]
    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Whether the server accepts connections or is about to end.
    #[must_use]
    pub fn state(&self) -> ServerState {
        self.shutdown.resources.state()
    }

    /// Tell the server to stop, and return at once. A second call does nothing.
    ///
    /// The server accepts connections for `stop_accept_window_ms` more, finishes the requests and the background tasks
    /// that it has, and ends after `shutdown_timeout_ms` at the latest. Use [`wait`](Self::wait) to see the end.
    pub fn stop(&self) {
        self.shutdown.stop();
    }

    /// Wait until the server has ended.
    ///
    /// # Errors
    ///
    /// Returns [`ServerError::DrainTimeout`] when connections were still open after `shutdown_timeout_ms`, and
    /// [`ServerError::Background`] when background tasks were still running.
    pub async fn wait(&self) -> Result<(), Arc<ServerError>> {
        let mut outcome = self.outcome.clone();
        match outcome.wait_for(Option::is_some).await {
            Ok(ended) => (*ended).clone().unwrap_or(Ok(())),
            Err(_) => Err(Arc::new(ServerError::Serve(io::Error::other(
                "the task of the server ended before the server did",
            )))),
        }
    }

    /// [`stop`](Self::stop) the server and [`wait`](Self::wait) until it has ended.
    ///
    /// # Errors
    ///
    /// Returns the error of [`wait`](Self::wait).
    pub async fn shutdown(&self) -> Result<(), Arc<ServerError>> {
        self.stop();
        self.wait().await
    }
}

impl fmt::Debug for ServerHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerHandle")
            .field("local_addr", &self.local_addr)
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

/// The two ways to end a server: `stop` lets it finish its work, `abort` does not.
#[derive(Clone)]
pub(super) struct Shutdown {
    resources: Arc<AppResources>,
    stop: CancellationToken,
    abort: CancellationToken,
}

impl Shutdown {
    pub(super) fn new(resources: Arc<AppResources>) -> Self {
        Self {
            resources,
            stop: CancellationToken::new(),
            abort: CancellationToken::new(),
        }
    }

    pub(super) fn stop(&self) {
        if !self.stop.is_cancelled() {
            self.resources.set_state(ServerState::Stopping);
            self.stop.cancel();
        }
    }

    pub(super) fn abort(&self) {
        self.stop();
        self.abort.cancel();
    }

    /// Cancelled when the open connections must end at once.
    pub(super) const fn aborted(&self) -> &CancellationToken {
        &self.abort
    }

    /// Ends `window` after the server was told to stop.
    pub(super) async fn stop_accepting(&self, window: Duration) {
        self.stop.cancelled().await;
        tokio::time::sleep(window).await;
    }

    /// Ends `timeout` after the server was told to stop, or when it is aborted.
    pub(super) async fn expired(&self, timeout: Option<Duration>) {
        let timed_out = async {
            self.stop.cancelled().await;
            match timeout {
                Some(timeout) => tokio::time::sleep(timeout).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = timed_out => {}
            () = self.abort.cancelled() => {}
        }
    }
}

/// What a task that leaves its connection, such as that of a WebSocket, needs to end with the server.
///
/// It is in the extensions of each request.
#[derive(Debug, Clone)]
pub(crate) struct ServerDrain {
    /// Cancelled when the server aborts its connections
    pub(crate) abort: CancellationToken,
    /// The server waits for these tasks after the sockets are closed, for a limited time
    pub(crate) handlers: TaskTracker,
}

/// The state of the server that a request came through. It is in the extensions of the request.
#[derive(Debug, Clone)]
pub(crate) struct ServingState(watch::Receiver<ServerState>);

impl ServingState {
    pub(super) fn new(resources: &AppResources) -> Self {
        Self(resources.watch_state())
    }

    /// The state at this moment. A request that came through no server of this crate, as in a test client, finds a server
    /// that is ready.
    #[allow(dead_code, reason = "the readiness endpoint does not answer yet")]
    pub(crate) fn of(extensions: &Extensions) -> ServerState {
        extensions
            .get::<Self>()
            .map_or(ServerState::Ready, |Self(state)| *state.borrow())
    }
}

/// The signals that stop a server: SIGINT and SIGTERM, or Ctrl+C on Windows.
///
/// From its creation on, these signals no longer end the process by themselves.
pub(super) struct StopSignals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
    #[cfg(windows)]
    interrupt: tokio::signal::windows::CtrlC,
}

impl StopSignals {
    /// # Errors
    ///
    /// Returns the error of the operating system when a handler cannot be installed.
    #[cfg(unix)]
    pub(super) fn install() -> io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};

        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// # Errors
    ///
    /// Returns the error of the operating system when the handler cannot be installed.
    #[cfg(windows)]
    pub(super) fn install() -> io::Result<Self> {
        Ok(Self {
            interrupt: tokio::signal::windows::ctrl_c()?,
        })
    }

    /// Wait for the next signal and return its name.
    pub(super) async fn next(&mut self) -> &'static str {
        #[cfg(unix)]
        {
            tokio::select! {
                _ = self.interrupt.recv() => "SIGINT",
                _ = self.terminate.recv() => "SIGTERM",
            }
        }
        #[cfg(windows)]
        {
            self.interrupt.recv().await;
            "Ctrl+C"
        }
    }
}
