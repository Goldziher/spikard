//! The functions of [`testing`](super) that name axum types.
//!
//! They are public only with the feature `unstable-axum`. The `spikard` facade reaches the ones that it needs through
//! `__private`.

use super::{ResponseSnapshot, SnapshotError, WebSocketConnection, decode_body};
use axum::body::Body;
use axum::http::Request as AxumRequest;
use axum_test::{TestResponse as AxumTestResponse, TestServer};
use http_body_util::BodyExt;
use std::collections::HashMap;

/// Execute an HTTP request against an Axum [`TestServer`] by rehydrating it
/// into the server's own [`axum_test::TestRequest`] builder.
///
/// # Panics
///
/// Panics when the body of `request` cannot be read.
pub async fn call_test_server(server: &TestServer, request: AxumRequest<Body>) -> AxumTestResponse {
    let (parts, body) = request.into_parts();

    let mut path = parts.uri.path().to_string();
    if let Some(query) = parts.uri.query()
        && !query.is_empty()
    {
        path.push('?');
        path.push_str(query);
    }

    let mut test_request = server.method(parts.method.clone(), &path);

    for (name, value) in &parts.headers {
        test_request = test_request.add_header(name.clone(), value.clone());
    }

    let collected = body
        .collect()
        .await
        .expect("failed to read request body for test dispatch");
    let bytes = collected.to_bytes();
    if !bytes.is_empty() {
        test_request = test_request.bytes(bytes);
    }

    test_request.await
}

/// Convert an `AxumTestResponse` into a reusable [`ResponseSnapshot`].
///
/// # Errors
///
/// Returns [`SnapshotError`] when a header value is not text or the body cannot be decoded.
pub async fn snapshot_response(response: AxumTestResponse) -> Result<ResponseSnapshot, SnapshotError> {
    let status = response.status_code().as_u16();

    let mut headers = HashMap::new();
    for (name, value) in response.headers() {
        let header_value = value
            .to_str()
            .map_err(|e| SnapshotError::InvalidHeader(e.to_string()))?;
        headers.insert(name.to_string().to_ascii_lowercase(), header_value.to_string());
    }

    let body = response.into_bytes();
    let decoded_body = decode_body(&headers, body.to_vec())?;

    Ok(ResponseSnapshot {
        status,
        headers,
        body: decoded_body,
    })
}

/// Convert an Axum response into a reusable [`ResponseSnapshot`].
///
/// # Errors
///
/// Returns [`SnapshotError`] when a header value is not text, or the body cannot be read or decoded.
#[cfg(feature = "unstable-axum")]
pub async fn snapshot_http_response(
    response: axum::response::Response<Body>,
) -> Result<ResponseSnapshot, SnapshotError> {
    let (parts, body) = response.into_parts();
    let status = parts.status.as_u16();

    let mut headers = HashMap::new();
    for (name, value) in &parts.headers {
        let header_value = value
            .to_str()
            .map_err(|e| SnapshotError::InvalidHeader(e.to_string()))?;
        headers.insert(name.to_string().to_ascii_lowercase(), header_value.to_string());
    }

    let collected = body
        .collect()
        .await
        .map_err(|e| SnapshotError::Decompression(e.to_string()))?;
    let bytes = collected.to_bytes();
    let decoded_body = decode_body(&headers, bytes.to_vec())?;

    Ok(ResponseSnapshot {
        status,
        headers,
        body: decoded_body,
    })
}

/// Convert an Axum response into a reusable [`ResponseSnapshot`], allowing body stream errors.
///
/// This is useful for streaming responses where a producer might abort mid-stream (for example,
/// a JavaScript async generator throwing). In those cases, collecting the whole body can fail
/// with a "Stream error". This helper returns the bytes read up to the first stream error.
///
/// # Errors
///
/// Returns [`SnapshotError`] when a header value is not text or the body cannot be decoded.
#[cfg(feature = "unstable-axum")]
pub async fn snapshot_http_response_allow_body_errors(
    response: axum::response::Response<Body>,
) -> Result<ResponseSnapshot, SnapshotError> {
    let (parts, mut body) = response.into_parts();
    let status = parts.status.as_u16();

    let mut headers = HashMap::new();
    for (name, value) in &parts.headers {
        let header_value = value
            .to_str()
            .map_err(|e| SnapshotError::InvalidHeader(e.to_string()))?;
        headers.insert(name.to_string().to_ascii_lowercase(), header_value.to_string());
    }

    let mut bytes = Vec::<u8>::new();
    while let Some(frame_result) = body.frame().await {
        match frame_result {
            Ok(frame) => {
                if let Ok(data) = frame.into_data() {
                    bytes.extend_from_slice(&data);
                }
            }
            Err(_) => break,
        }
    }

    let decoded_body = decode_body(&headers, bytes)?;

    Ok(ResponseSnapshot {
        status,
        headers,
        body: decoded_body,
    })
}

/// Connect to a WebSocket endpoint on the test server.
pub async fn connect_websocket(server: &TestServer, path: &str) -> WebSocketConnection {
    let ws = server.get_websocket(path).await.into_websocket().await;
    WebSocketConnection::wrap(ws)
}
