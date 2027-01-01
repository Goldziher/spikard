//! What a WebSocket and a server-sent events connection have in common.

use crate::RequestData;
use crate::error::Error;
use crate::server::shutdown::ServerDrain;
use axum::http::Extensions;
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::Semaphore;
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::TaskTracker;

/// Tells a task that its connection is over.
///
/// It fires when the client is gone, when the connection is closed, or when the server aborts its connections at the end
/// of `ServerConfig::shutdown_timeout_ms`. It does not fire when the server is only told to stop. Clones fire together.
#[derive(Clone, Debug)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct Cancellation(CancellationToken);

impl Cancellation {
    /// A cancellation that fires with `abort`, and on its own without an effect on `abort`.
    pub(crate) fn child_of(abort: &CancellationToken) -> Self {
        Self(abort.child_token())
    }

    /// Whether the connection is over
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }

    /// Wait until the connection is over. The future does not borrow, so a spawned task can hold it.
    pub fn cancelled(&self) -> impl Future<Output = ()> + Send + use<> + 'static {
        self.0.clone().cancelled_owned()
    }

    /// Fire when the guard is dropped.
    pub(crate) fn guard(&self) -> DropGuard {
        self.0.clone().drop_guard()
    }
}

/// The number of a connection. No other WebSocket or server-sent events connection of the process has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct ConnectionId(u64);

impl ConnectionId {
    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// A request that asks for a connection, before the factory of its route runs.
pub struct Handshake {
    pub(crate) request: RequestData,
    pub(crate) id: ConnectionId,
    pub(crate) cancellation: Cancellation,
    /// Fires only when the server aborts its connections
    pub(crate) abort: CancellationToken,
    /// Has to track the task of the connection, so that the server lets the handler finish
    pub(crate) handlers: TaskTracker,
}

impl Handshake {
    /// Take the request that step 7 of the pipeline put in the extensions. `template` is the path of the route.
    pub(crate) fn take(extensions: &mut Extensions, template: &Arc<str>) -> Result<Self, Error> {
        let Some(mut request) = extensions.remove::<RequestData>() else {
            return Err(Error::internal(
                "the request reached its route without the data of step 7",
            ));
        };
        request.set_route(Arc::clone(template));
        // Without a server, as in a test client, nobody aborts and nobody waits. ~keep
        let ServerDrain { abort, handlers } = extensions.get().cloned().unwrap_or_else(|| ServerDrain {
            abort: CancellationToken::new(),
            handlers: TaskTracker::new(),
        });
        Ok(Self {
            request,
            id: ConnectionId::next(),
            cancellation: Cancellation::child_of(&abort),
            abort,
            handlers,
        })
    }
}

/// The capacity of a channel for `configured` items. A channel panics above the maximum, which 32-bit targets can reach.
pub fn buffer_size(configured: u32) -> usize {
    usize::try_from(configured).map_or(Semaphore::MAX_PERMITS, |size| size.min(Semaphore::MAX_PERMITS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{Method, Uri};

    fn extensions(abort: Option<&CancellationToken>) -> Extensions {
        let mut extensions = Extensions::new();
        extensions.insert(RequestData::builder(Method::GET, Uri::from_static("/rooms/7")).build());
        if let Some(abort) = abort {
            extensions.insert(ServerDrain {
                abort: abort.clone(),
                handlers: TaskTracker::new(),
            });
        }
        extensions
    }

    fn handshake(abort: Option<&CancellationToken>) -> Handshake {
        Handshake::take(&mut extensions(abort), &Arc::from("/rooms/{id}")).expect("handshake")
    }

    #[test]
    fn a_handshake_has_the_template_and_an_id_of_its_own() {
        let (first, second) = (handshake(None), handshake(None));

        assert_eq!(first.request.route(), Some("/rooms/{id}"));
        assert_eq!(first.request.path(), "/rooms/7");
        assert_ne!(first.id, second.id);
        assert_eq!(first.id.to_string(), first.id.0.to_string());
    }

    #[test]
    fn a_request_without_the_data_of_the_pipeline_is_a_server_error() {
        let error = Handshake::take(&mut Extensions::new(), &Arc::from("/")).err();

        assert_eq!(error.map(|error| error.status().as_u16()), Some(500));
    }

    #[tokio::test]
    async fn an_abort_of_the_server_cancels_the_connection() {
        let abort = CancellationToken::new();
        let handshake = handshake(Some(&abort));
        assert!(!handshake.cancellation.is_cancelled());

        abort.cancel();

        handshake.cancellation.cancelled().await;
        assert!(handshake.abort.is_cancelled());
    }

    #[tokio::test]
    async fn a_dropped_guard_cancels_only_its_connection() {
        let abort = CancellationToken::new();
        let (first, second) = (handshake(Some(&abort)), handshake(Some(&abort)));

        drop(first.cancellation.guard());

        first.cancellation.cancelled().await;
        assert!(!second.cancellation.is_cancelled());
        assert!(!abort.is_cancelled());
    }

    #[tokio::test]
    async fn the_largest_configurable_buffer_does_not_panic() {
        assert_eq!(buffer_size(64), 64);
        let (_sender, _receiver) = tokio::sync::mpsc::channel::<()>(buffer_size(u32::MAX));
    }
}
