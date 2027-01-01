#[path = "common/problems.rs"]
mod problems;

use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, StatusCode};
use bytes::Bytes;
use http_body_util::BodyExt;
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::handler_trait::{Handler, HandlerResult, RequestData};
use spikard_http::{CompressionConfig, HttpResponse, Method, ResponseBody, Route, ServerConfig};
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

struct LargeJsonHandler;

impl Handler for LargeJsonHandler {
    fn call(
        &self,
        _request_data: RequestData,
    ) -> Pin<Box<dyn std::future::Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            let big_value = "x".repeat(2048);
            let body = format!(r#"{{"payload":"{big_value}"}}"#);
            Ok(HttpResponse::new(StatusCode::OK)
                .with_header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .with_body(ResponseBody::Bytes(Bytes::from(body))))
        })
    }
}

fn route(path: &str) -> Route {
    Route {
        path: path.to_string(),
        method: Method::Get,
        handler_name: "large".to_string(),
        ..Default::default()
    }
}

#[tokio::test]
async fn server_applies_request_id_and_gzip_compression_when_configured() {
    let config = ServerConfig {
        compression: Some(CompressionConfig {
            gzip: true,
            brotli: false,
            min_size: 0,
            quality: 6,
        }),
        enable_request_id: true,
        ..Default::default()
    };

    let handler: Arc<dyn Handler> = Arc::new(LargeJsonHandler);
    let app = build_router_with_handlers_and_config(vec![(route("/data"), handler)], config, Vec::new()).unwrap();

    let response = problems::checked(app)
        .oneshot(
            axum::http::Request::builder()
                .method("GET")
                .uri("/data")
                .header("accept-encoding", "gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    let request_id = response
        .headers()
        .get("x-request-id")
        .expect("x-request-id header missing")
        .to_str()
        .unwrap();
    assert!(
        Uuid::parse_str(request_id).is_ok(),
        "x-request-id is not a UUID: {request_id}"
    );

    assert_eq!(
        response
            .headers()
            .get("content-encoding")
            .expect("content-encoding missing")
            .to_str()
            .unwrap(),
        "gzip"
    );

    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert!(!bytes.is_empty());
}
