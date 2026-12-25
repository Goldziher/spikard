//! A maximum number of open connections, for WebSocket and SSE routes.

use crate::error::Error;
use spikard_core::ProblemCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The maximum for one route when the configuration does not set one.
pub(crate) const DEFAULT_MAX_CONNECTIONS: u32 = 10_000;

/// `Retry-After` of a refused connection. The server cannot know when a connection ends.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// Counts open connections. Clones share the count.
#[derive(Debug, Clone)]
pub(crate) struct ConnectionLimit(Option<Arc<Semaphore>>);

/// The place of one open connection. Dropping it makes the place free, so the task or the stream that
/// serves the connection has to own it.
#[derive(Debug)]
#[must_use = "the connection stops counting when the permit is dropped"]
pub(crate) struct ConnectionPermit {
    _permit: Option<OwnedSemaphorePermit>,
}

impl ConnectionLimit {
    /// `None` is the default maximum and `Some(0)` is no maximum.
    pub(crate) fn new(max_connections: Option<u32>) -> Self {
        let max = max_connections.unwrap_or(DEFAULT_MAX_CONNECTIONS);
        if max == 0 {
            return Self(None);
        }
        let permits = usize::try_from(max).map_or(Semaphore::MAX_PERMITS, |max| max.min(Semaphore::MAX_PERMITS));
        Self(Some(Arc::new(Semaphore::new(permits))))
    }

    /// Take a place, or fail at once with 503 `too_many_connections`.
    pub(crate) fn try_acquire(&self) -> Result<ConnectionPermit, Error> {
        let Some(semaphore) = &self.0 else {
            return Ok(ConnectionPermit { _permit: None });
        };
        Arc::clone(semaphore)
            .try_acquire_owned()
            .map(|permit| ConnectionPermit { _permit: Some(permit) })
            .map_err(|_| Error::Rejected {
                code: ProblemCode::TooManyConnections,
                detail: None,
                retry_after: Some(RETRY_AFTER),
            })
    }
}

impl Default for ConnectionLimit {
    fn default() -> Self {
        Self::new(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, StatusCode, header};

    #[test]
    fn a_connection_over_the_limit_gets_503_with_retry_after() {
        let limit = ConnectionLimit::new(Some(2));
        let _first = limit.try_acquire().expect("first connection");
        let _second = limit.try_acquire().expect("second connection");

        let error = limit.try_acquire().expect_err("third connection");

        assert_eq!(error.code(), ProblemCode::TooManyConnections);
        let response = error.into_axum();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers().get(header::RETRY_AFTER).map(HeaderValue::as_bytes),
            Some(b"5".as_slice())
        );
    }

    #[test]
    fn a_dropped_permit_makes_its_place_free() {
        let limit = ConnectionLimit::new(Some(1));
        let permit = limit.try_acquire().expect("first connection");
        assert!(limit.try_acquire().is_err());

        drop(permit);

        assert!(limit.try_acquire().is_ok());
    }

    #[test]
    fn clones_share_one_count() {
        let limit = ConnectionLimit::new(Some(1));
        let clone = limit.clone();
        let _permit = limit.try_acquire().expect("first connection");

        assert!(clone.try_acquire().is_err());
    }

    #[test]
    fn an_unset_maximum_is_ten_thousand_and_zero_is_none() {
        let count_permits = |limit: &ConnectionLimit| limit.0.as_ref().map(|semaphore| semaphore.available_permits());

        assert_eq!(count_permits(&ConnectionLimit::new(None)), Some(10_000));
        assert_eq!(count_permits(&ConnectionLimit::default()), Some(10_000));
        assert_eq!(count_permits(&ConnectionLimit::new(Some(0))), None);
        assert!(ConnectionLimit::new(Some(0)).try_acquire().is_ok());
    }

    #[test]
    fn the_largest_configurable_maximum_does_not_panic() {
        assert!(ConnectionLimit::new(Some(u32::MAX)).try_acquire().is_ok());
    }
}
