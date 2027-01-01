//! Testing utilities for Spikard applications.
//!
//! This module provides the [`TestClient`] type for testing HTTP endpoints,
//! WebSocket connections, and Server-Sent Events in Spikard applications
//! without a real network connection.
//!
//! The module needs the Cargo feature `testing`.
//!
//! # Example
//!
//! ```rust,no_run
//! # use spikard::{App, testing::{test_client_from_app, TestClient}};
//! # use spikard_http::testing::SnapshotError;
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let mut app = App::new();
//! // ... register routes ...
//! let client: TestClient = test_client_from_app(app)?;
//! let response = client.get("/", None, None).await?;
//! assert_eq!(response.status, 200);
//! # Ok(())
//! # }
//! ```

use super::{App, AppError};

pub use spikard_http::TestingError;
pub use spikard_http::testing::SseEvent as TestSseEvent;
pub use spikard_http::testing::{
    GraphQLSubscriptionSnapshot, MultipartFilePart, ResponseSnapshot, SnapshotError, SseStream, TestClient,
    WebSocketConnection, WebSocketMessage, build_multipart_body, encode_urlencoded_body,
};

/// Construct a [`TestClient`] from a fully-built [`App`].
///
/// This is the canonical entry point for testing a Spikard application.
/// It converts the application into an Axum router and wraps it in a
/// [`TestClient`] that dispatches requests in-process without a network.
///
/// # Errors
///
/// Returns an error if the application router cannot be built (invalid route
/// configuration) or if the test server cannot be initialized.
pub fn test_client_from_app(app: App) -> Result<TestClient, SnapshotError> {
    let router = app
        .into_router()
        .map_err(|e| SnapshotError::Decompression(format!("Failed to build app router: {e}")))?;
    TestClient::from_router(router).map_err(|e| SnapshotError::Decompression(e.to_string()))
}

/// A test server that takes requests of the `http` crate.
///
/// Tests can build an `App`, convert it into a `TestServer`, and then issue
/// HTTP and WebSocket requests against it.
#[non_exhaustive]
pub struct TestServer {
    client: TestClient,
}

impl TestServer {
    /// Build a test server from an `App`.
    ///
    /// # Errors
    ///
    /// Returns an error if the application router construction fails.
    pub fn from_app(app: App) -> Result<Self, AppError> {
        let router = app.into_router()?;
        Self::from_router(router)
    }

    /// Build a test server from an Axum router.
    ///
    /// # Errors
    ///
    /// Returns an error if test server construction fails.
    pub fn from_router(router: axum::Router) -> Result<Self, AppError> {
        let client = TestClient::from_router(router).map_err(|err| AppError::Server(err.to_string()))?;
        Ok(Self { client })
    }

    /// Execute an HTTP request and return a snapshot of the response.
    ///
    /// # Errors
    ///
    /// Returns an error if the request body cannot be read or the response snapshot fails.
    pub async fn call(
        &self,
        request: axum::http::Request<axum::body::Body>,
    ) -> Result<ResponseSnapshot, SnapshotError> {
        let (parts, body) = request.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX)
            .await
            .map_err(|e| SnapshotError::Decompression(format!("Failed to read the request body: {e}")))?;
        self.client.send(axum::http::Request::from_parts(parts, body)).await
    }

    /// Open a WebSocket connection for the provided path.
    ///
    /// # Panics
    ///
    /// Panics when the WebSocket transport cannot be started or the server refuses the upgrade.
    pub async fn connect_websocket(&self, path: &str) -> WebSocketConnection {
        self.client
            .connect_websocket(path)
            .await
            .expect("failed to start the WebSocket test transport")
    }
}
