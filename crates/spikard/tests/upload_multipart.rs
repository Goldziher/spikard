//! A multipart upload must reach the handler byte for byte.

use axum::body::Body;
use axum::http::StatusCode;
use serde::Deserialize;
use spikard::testing::{MultipartFilePart, test_client_from_app};
use spikard::{App, RequestContext, RouteBuilder, UploadFile, post};

/// Larger than the 8 KiB above which binary content used to be replaced by a marker.
const LARGE_FILE_LEN: usize = 20_000;

#[derive(Deserialize)]
struct UploadRequest {
    file: UploadFile,
}

/// Upload `content` to `route` and return the bytes the handler saw.
async fn received_content(route: RouteBuilder, content: Vec<u8>, content_type: &str) -> Vec<u8> {
    let mut app = App::new();
    app.route(route, |ctx: RequestContext| async move {
        let body: UploadRequest = ctx.json()?;
        let bytes = serde_json::json!(body.file.as_bytes().to_vec());
        Ok(axum::http::Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "application/json")
            .body(Body::from(bytes.to_string()))
            .unwrap())
    })
    .expect("route registration");

    let part = MultipartFilePart {
        field_name: "file".to_string(),
        filename: "upload.bin".to_string(),
        content_type: Some(content_type.to_string()),
        content,
    };
    let snapshot = test_client_from_app(app)
        .expect("test client")
        .post("/upload", None, None, Some((vec![], vec![part])), None, None)
        .await
        .expect("POST /upload");

    assert_eq!(snapshot.status, 200);
    serde_json::from_value(snapshot.json().expect("json body")).expect("byte array")
}

/// Check text, small binary and large binary files on `route`.
async fn assert_uploads_are_lossless(route: fn() -> RouteBuilder) {
    let png = [0x89, b'P', b'N', b'G', 0x00, 0xFF];
    let large: Vec<u8> = png.iter().copied().cycle().take(LARGE_FILE_LEN).collect();

    for (content, content_type) in [
        (b"SGVsbG8=".to_vec(), "text/plain"),
        (png.to_vec(), "image/png"),
        (large, "image/png"),
    ] {
        let received = received_content(route(), content.clone(), content_type).await;
        assert!(
            received == content,
            "{content_type} upload of {} bytes changed",
            content.len()
        );
    }
}

#[tokio::test]
async fn upload_is_lossless_without_a_request_schema() {
    assert_uploads_are_lossless(|| post("/upload")).await;
}

/// A route with a schema parses the body in the content-type middleware instead of the handler wrapper.
#[tokio::test]
async fn upload_is_lossless_with_a_request_schema() {
    assert_uploads_are_lossless(|| {
        post("/upload").request_schema_json(serde_json::json!({ "type": "object", "required": ["file"] }))
    })
    .await;
}
