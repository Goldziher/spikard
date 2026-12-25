//! The accept loop, and the order in which a server ends.

use super::idle::{WriteLimit, WriteStall};
use super::shutdown::{Outcome, ServerDrain, ServerHandle, ServerState, Shutdown, StopSignals};
use crate::config::ServerLimits;
use crate::error::ServerError;
#[cfg(feature = "unstable-grpc")]
use crate::grpc::Http2Settings;
use crate::service::{AppResources, AppService};
use axum::Router as AxumRouter;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;
use futures::FutureExt;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::{CancellationToken, WaitForCancellationFutureOwned};
use tokio_util::task::TaskTracker;
use tokio_util::task::task_tracker::TaskTrackerToken;
use tower::ServiceExt;

/// How long the loop waits after an error of the listener, such as too many open files.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_secs(1);

/// How long the handlers of aborted connections have for their last call.
const ABORTED_HANDLER_LIMIT: Duration = Duration::from_secs(1);

/// How long an aborted WebSocket can still use its socket, to send its close frame. This is a part of
/// [`ABORTED_HANDLER_LIMIT`].
const CLOSE_FRAME_LIMIT: Duration = Duration::from_millis(500);

/// Start the server in a task of its own.
///
/// # Errors
///
/// Returns an error when the address is not valid or cannot be bound.
pub(super) async fn start(app: AppService) -> Result<ServerHandle, ServerError> {
    let listening = Listening::bind(app).await?;
    let (ended, outcome) = watch::channel(Outcome::None);
    let handle = ServerHandle::new(listening.local_addr, listening.shutdown.clone(), outcome);
    tokio::spawn(async move {
        let result = listening.serve().await.map_err(Arc::new);
        ended.send_replace(Some(result));
    });
    Ok(handle)
}

/// Serve until the server is told to stop, by a signal if the configuration allows it.
///
/// The connections are aborted when the returned future is dropped.
///
/// # Errors
///
/// Returns an error when the server cannot start, and the one that [`ServerHandle::wait`] describes.
pub(super) async fn run(app: AppService) -> Result<(), ServerError> {
    let signals = if app.settings().handle_signals {
        Some(StopSignals::install().map_err(ServerError::Signal)?)
    } else {
        None
    };
    let listening = Listening::bind(app).await?;
    let shutdown = listening.shutdown.clone();
    let _abort_on_drop = shutdown.aborted().clone().drop_guard();

    tokio::select! {
        result = listening.serve() => result,
        result = stop_on_signals(signals, &shutdown) => result,
    }
}

/// Stop the server on the first signal and abort it on the second one. The future never ends.
async fn stop_on_signals(signals: Option<StopSignals>, shutdown: &Shutdown) -> Result<(), ServerError> {
    if let Some(mut signals) = signals {
        let signal = signals.next().await;
        tracing::info!(signal, "stopping the server");
        shutdown.stop();

        let signal = signals.next().await;
        tracing::warn!(signal, "aborting the open connections");
        shutdown.abort();
    }
    std::future::pending().await
}

/// A server that has its address.
struct Listening {
    listener: TcpListener,
    local_addr: SocketAddr,
    router: AxumRouter,
    resources: Arc<AppResources>,
    limits: ServerLimits,
    shutdown: Shutdown,
    #[cfg(feature = "unstable-grpc")]
    http2: Option<Http2Settings>,
}

impl Listening {
    async fn bind(app: AppService) -> Result<Self, ServerError> {
        let settings = Arc::clone(app.settings());
        let resources = Arc::clone(app.resources());
        let address = socket_address(&settings.host, settings.port)?;
        let listener = TcpListener::bind(address)
            .await
            .map_err(|source| ServerError::Bind { address, source })?;
        let local_addr = listener.local_addr().map_err(ServerError::Serve)?;

        tracing::info!(
            server.address = %local_addr.ip(),
            server.port = local_addr.port(),
            route_count = settings.route_count,
            "server started"
        );
        resources.set_state(ServerState::Ready);
        Ok(Self {
            listener,
            local_addr,
            router: app.into_router(),
            limits: settings.limits,
            shutdown: Shutdown::new(Arc::clone(&resources)),
            resources,
            #[cfg(feature = "unstable-grpc")]
            http2: settings.http2,
        })
    }

    /// Accept connections until the server is told to stop, then end in this order: the listener, the connections, the
    /// background tasks. All of it has to fit in the shutdown timeout, except the last call of the handlers whose
    /// connections are aborted.
    async fn serve(self) -> Result<(), ServerError> {
        let Self {
            listener,
            router,
            resources,
            limits,
            shutdown,
            #[cfg(feature = "unstable-grpc")]
            http2,
            ..
        } = self;
        let connections = Connections {
            open: TaskTracker::new(),
            handlers: TaskTracker::new(),
            finish: CancellationToken::new(),
            abort: shutdown.aborted().clone(),
            disconnect: CancellationToken::new(),
            permits: limits.max_connections.map(|connections| {
                let connections = usize::try_from(connections).unwrap_or(usize::MAX);
                Arc::new(Semaphore::new(connections.min(Semaphore::MAX_PERMITS)))
            }),
            header_read_timeout: limits.header_read_timeout,
            stream_idle_timeout: limits.stream_idle_timeout,
            #[cfg(feature = "unstable-grpc")]
            http2,
        };
        // ~keep An upgraded socket is in a task of its own, which goes on when this future is dropped.
        let _disconnect_on_drop = connections.disconnect.clone().drop_guard();
        let expired = shutdown.expired(limits.shutdown_timeout).shared();

        // ~keep The branch that does not finish is dropped, which closes the listener.
        tokio::select! {
            () = connections.accept(listener, router) => {}
            () = shutdown.stop_accepting(limits.stop_accept_window) => {}
            () = expired.clone() => {}
        }

        connections.finish.cancel();
        // ~keep A wait ends only for a closed tracker, which still takes new tasks.
        connections.open.close();
        connections.handlers.close();
        let all_closed = tokio::select! {
            biased;
            () = connections.closed() => true,
            () = expired.clone() => false,
        };
        if !all_closed {
            let aborted_connections = connections.len();
            shutdown.abort();
            resources.abort();
            connections.finish_aborted().await;
            return Err(ServerError::DrainTimeout { aborted_connections });
        }

        tokio::select! {
            biased;
            drained = resources.drain() => drained.map_err(|error| ServerError::Background(Box::new(error))),
            () = expired => {
                resources.abort();
                Err(ServerError::Background("the shutdown timeout ended before the background tasks did".into()))
            }
        }
    }
}

/// The address to listen on. `host` is an IP address, and an IPv6 address may have brackets.
fn socket_address(host: &str, port: u16) -> Result<SocketAddr, ServerError> {
    let address = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    address
        .parse::<IpAddr>()
        .map(|address| SocketAddr::new(address, port))
        .map_err(|_| ServerError::InvalidAddress {
            address: format!("{host}:{port}"),
        })
}

/// The open connections, with those that were upgraded to a WebSocket.
struct Connections {
    /// Has a token for each open socket
    open: TaskTracker,
    /// Has a token for each task that owns a WebSocket or SSE handler, which can outlive the socket
    handlers: TaskTracker,
    /// Cancelled when a connection takes no further request
    finish: CancellationToken,
    /// Cancelled when a connection must end at once. A WebSocket can still send its close frame
    abort: CancellationToken,
    /// Cancelled when no socket can be used any more
    disconnect: CancellationToken,
    /// `None` when the number of connections has no limit
    permits: Option<Arc<Semaphore>>,
    header_read_timeout: Option<Duration>,
    /// How long a write may wait, until step 4 sets the limit of the route
    stream_idle_timeout: Option<Duration>,
    /// `None` when the server speaks HTTP/1 only
    #[cfg(feature = "unstable-grpc")]
    #[allow(dead_code, reason = "the connections do not speak HTTP/2 yet (#192)")]
    http2: Option<Http2Settings>,
}

impl Connections {
    /// Wait until every socket is closed, and then until every handler has finished. Both trackers have to be closed.
    async fn closed(&self) {
        self.open.wait().await;
        self.handlers.wait().await;
    }

    /// Wait for the handlers of aborted connections, for a limited time, and disconnect every socket.
    ///
    /// Without this wait the process can end before `on_close` and `on_disconnect` do.
    async fn finish_aborted(&self) {
        let deadline = Instant::now() + ABORTED_HANDLER_LIMIT;
        let mut handlers = pin!(self.handlers.wait());
        let finished = timeout(CLOSE_FRAME_LIMIT, handlers.as_mut()).await.is_ok();
        self.disconnect.cancel();
        if !finished && timeout_at(deadline, handlers).await.is_err() {
            tracing::warn!("a WebSocket or SSE handler did not finish after its connection was aborted");
        }
    }

    /// The number of connections that are not over
    fn len(&self) -> usize {
        match self.open.len() {
            0 => self.handlers.len(),
            open => open,
        }
    }

    /// Accept connections until the future is dropped.
    async fn accept(&self, listener: TcpListener, router: AxumRouter) {
        loop {
            let permit = match &self.permits {
                // ~keep Nothing closes the semaphore, so there is always a permit.
                Some(permits) => Arc::clone(permits).acquire_owned().await.ok(),
                None => None,
            };
            let (stream, peer) = accept_one(&listener).await;
            let socket = Socket {
                stream,
                write_stall: WriteStall::new(WriteLimit::new(self.stream_idle_timeout)),
                read_disconnected: Box::pin(self.disconnect.clone().cancelled_owned()),
                write_disconnected: Box::pin(self.disconnect.clone().cancelled_owned()),
                _open: self.open.token(),
                _permit: permit,
            };
            tokio::spawn(serve_connection(
                socket,
                peer,
                router.clone(),
                self.header_read_timeout,
                self.finish.clone(),
                ServerDrain {
                    abort: self.abort.clone(),
                    handlers: self.handlers.clone(),
                },
            ));
        }
    }
}

async fn accept_one(listener: &TcpListener) -> (TcpStream, SocketAddr) {
    loop {
        match listener.accept().await {
            Ok(accepted) => return accepted,
            Err(error) if is_error_of_the_client(&error) => {
                tracing::debug!(%error, "a client closed its connection before the server accepted it");
            }
            Err(error) => {
                tracing::error!(%error, "the server cannot accept a connection");
                tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
            }
        }
    }
}

fn is_error_of_the_client(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset
    )
}

/// Serve the requests of one connection over HTTP/1.
///
/// `finish` lets the request in progress end and closes an idle connection. `drain.abort` closes the connection at once.
async fn serve_connection(
    socket: Socket,
    peer: SocketAddr,
    router: AxumRouter,
    header_read_timeout: Option<Duration>,
    finish: CancellationToken,
    drain: ServerDrain,
) {
    let write_limit = socket.write_stall.limit.clone();
    let abort = drain.abort.clone();
    let service = ServiceExt::<Request<Body>>::map_request(router, move |request: Request<Incoming>| {
        let mut request = request.map(Body::new);
        let extensions = request.extensions_mut();
        extensions.insert(ConnectInfo(peer));
        extensions.insert(write_limit.clone());
        extensions.insert(drain.clone());
        request
    });
    // ~keep The builder of hyper-util that detects the protocol ignores `http1_only` for a connection with upgrades, and
    // has no timeout for the first bytes.
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(header_read_timeout);
    let connection = builder
        .serve_connection(TokioIo::new(socket), TowerToHyperService::new(service))
        .with_upgrades();
    let mut connection = pin!(connection);

    let mut is_finishing = false;
    loop {
        tokio::select! {
            result = connection.as_mut() => {
                if let Err(error) = result {
                    tracing::debug!(%peer, %error, "the connection ended with an error");
                }
                return;
            }
            () = finish.cancelled(), if !is_finishing => {
                is_finishing = true;
                connection.as_mut().graceful_shutdown();
            }
            () = abort.cancelled() => return,
        }
    }
}

/// The socket of a client.
///
/// hyper hands it to the WebSocket after an upgrade, so what belongs to an open connection is in here and not in the
/// task of the connection.
struct Socket {
    stream: TcpStream,
    write_stall: WriteStall,
    // ~keep One for each direction, because a future wakes only the task that polled it last.
    read_disconnected: Pin<Box<WaitForCancellationFutureOwned>>,
    write_disconnected: Pin<Box<WaitForCancellationFutureOwned>>,
    _open: TaskTrackerToken,
    _permit: Option<OwnedSemaphorePermit>,
}

impl Socket {
    /// The stream for a write, unless the server disconnected the socket.
    fn writer(&mut self, context: &mut Context<'_>) -> io::Result<Pin<&mut TcpStream>> {
        check_open(&mut self.write_disconnected, context)?;
        Ok(Pin::new(&mut self.stream))
    }
}

fn check_open(
    disconnected: &mut Pin<Box<WaitForCancellationFutureOwned>>,
    context: &mut Context<'_>,
) -> io::Result<()> {
    if disconnected.as_mut().poll(context).is_ready() {
        return Err(io::ErrorKind::ConnectionAborted.into());
    }
    Ok(())
}

impl AsyncRead for Socket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        check_open(&mut self.read_disconnected, context)?;
        Pin::new(&mut self.stream).poll_read(context, buffer)
    }
}

impl AsyncWrite for Socket {
    fn poll_write(mut self: Pin<&mut Self>, context: &mut Context<'_>, data: &[u8]) -> Poll<io::Result<usize>> {
        let written = self.writer(context)?.poll_write(context, data);
        self.write_stall.check(context, written)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        data: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let written = self.writer(context)?.poll_write_vectored(context, data);
        self.write_stall.check(context, written)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.writer(context)?.poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.writer(context)?.poll_shutdown(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_an_ip_address_of_either_family() {
        for (host, address) in [
            ("127.0.0.1", "127.0.0.1:80"),
            ("0.0.0.0", "0.0.0.0:80"),
            ("::1", "[::1]:80"),
            ("[::1]", "[::1]:80"),
        ] {
            let parsed = socket_address(host, 80).expect(host);

            assert_eq!(parsed.to_string(), address);
        }
    }

    #[test]
    fn a_host_that_is_not_an_address_is_an_error() {
        for host in ["localhost", "", "127.0.0.1:80", "[::1"] {
            let error = socket_address(host, 80).expect_err(host);

            assert!(
                matches!(&error, ServerError::InvalidAddress { address } if *address == format!("{host}:80")),
                "{error}"
            );
        }
    }
}
