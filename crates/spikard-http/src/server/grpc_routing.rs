//! gRPC request routing and multiplexing
//!
//! This module handles routing gRPC requests to the appropriate handlers
//! and multiplexing between HTTP/1.1 REST and HTTP/2 gRPC traffic.

use crate::error::{BuildError, ConfigError, Error};
use crate::grpc::framing::{GRPC_MESSAGE_HEADER_LEN, encode_grpc_message, parse_unary_grpc_message};
use crate::grpc::{GrpcConfig, GrpcRegistry, GrpcService, Http2Settings, RpcMode, parse_grpc_path};
use axum::body::Body;
use axum::extract::{MatchedPath, State};
use axum::http::{Request, Response, StatusCode};
use axum::middleware::Next;
use spikard_core::ProblemCode;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// `Retry-After` of a call that fails with `ResourceExhausted`, which does not say how long to wait.
const RESOURCE_EXHAUSTED_RETRY_AFTER: Duration = Duration::from_secs(1);

/// The gRPC services of an application, for the layers of `stack.rs`.
#[derive(Clone)]
pub(crate) struct GrpcServices {
    registry: Arc<GrpcRegistry>,
    /// The settings of each service, by its name
    configs: Arc<HashMap<String, Arc<GrpcConfig>>>,
    http2: Http2Settings,
}

impl GrpcServices {
    /// `None` when no service is registered.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::Config`] when a setting is not valid or when two services differ in a setting of the
    /// connection, and [`BuildError::InvalidRoute`] when a service is registered twice.
    pub(crate) fn new(services: Vec<(GrpcService, GrpcConfig)>) -> Result<Option<Self>, BuildError> {
        let mut registry = GrpcRegistry::new();
        let mut configs = HashMap::with_capacity(services.len());
        let mut http2 = None;
        for (service, config) in services {
            let settings = Http2Settings::try_from(&config)?;
            if *http2.get_or_insert(settings) != settings {
                return Err(ConfigError::InvalidValue {
                    field: "grpc".to_string(),
                    reason: format!(
                        "the service {} has another stream limit or keep-alive than a service before it, but all \
                         services share their connections",
                        service.name()
                    ),
                }
                .into());
            }

            let name = service.name().to_string();
            if configs.insert(name.clone(), Arc::new(config)).is_some() {
                return Err(BuildError::InvalidRoute {
                    method: "POST".to_string(),
                    path: format!("/{name}"),
                    reason: "the gRPC service is registered twice".to_string(),
                });
            }
            for (method, answer) in service.into_methods() {
                registry.register(name.as_str(), method, answer.handler, answer.mode);
            }
        }
        Ok(http2.map(|http2| Self {
            registry: Arc::new(registry),
            configs: Arc::new(configs),
            http2,
        }))
    }

    /// The settings for the connections of the server.
    pub(crate) const fn http2(&self) -> Http2Settings {
        self.http2
    }

    /// The settings of the service that a call names. A call to an unknown service fails with every setting.
    fn config_for(&self, path: &str) -> Arc<GrpcConfig> {
        parse_grpc_path(path)
            .ok()
            .and_then(|(service, _)| self.configs.get(&service).cloned())
            .unwrap_or_default()
    }
}

/// Marks a request that [`mark_call`] recognized as a gRPC call.
#[derive(Debug, Clone, Copy)]
struct GrpcCall;

/// Recognize a gRPC call by its content type, before anything looks up the policy of the request.
///
/// The path of a call can also match a route of the application. The call is not a request for that route, so it must
/// not get the policy of the route, which can be public: without the matched path it gets the default policy.
pub(crate) async fn mark_call(mut request: Request<Body>, next: Next) -> Response<Body> {
    if is_grpc_request(&request) {
        let extensions = request.extensions_mut();
        extensions.remove::<MatchedPath>();
        extensions.insert(GrpcCall);
    }
    next.run(request).await
}

/// Answer a request that [`mark_call`] recognized. It runs inside steps 1 to 8, in place of the matched route.
pub(crate) async fn dispatch(
    State(services): State<GrpcServices>,
    request: Request<Body>,
    next: Next,
) -> Response<Body> {
    if request.extensions().get::<GrpcCall>().is_none() {
        return next.run(request).await;
    }
    let config = services.config_for(request.uri().path());
    route_grpc_request(services.registry, &config, request)
        .await
        .unwrap_or_else(|failure| Error::from(failure).into_axum())
}

/// A gRPC call that failed before its response started.
#[derive(Debug)]
pub(crate) struct GrpcFailure {
    status: StatusCode,
    message: String,
}

impl GrpcFailure {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl From<tonic::Status> for GrpcFailure {
    fn from(status: tonic::Status) -> Self {
        Self::new(grpc_status_to_http(status.code()), status.message())
    }
}

/// Convert the failure to read the message of a request. A message over the size limit is not a quota: the same
/// request always fails, so the client must not retry it.
fn message_failure(status: tonic::Status) -> GrpcFailure {
    match status.code() {
        tonic::Code::ResourceExhausted => GrpcFailure::new(StatusCode::PAYLOAD_TOO_LARGE, status.message()),
        _ => status.into(),
    }
}

impl From<GrpcFailure> for Error {
    fn from(GrpcFailure { status, message }: GrpcFailure) -> Self {
        match status {
            StatusCode::INTERNAL_SERVER_ERROR => Self::internal(message),
            StatusCode::TOO_MANY_REQUESTS => Self::Rejected {
                code: ProblemCode::RateLimited,
                detail: Some(message),
                retry_after: Some(RESOURCE_EXHAUSTED_RETRY_AFTER),
            },
            // ~keep `Unimplemented` tells the client what it must change, for example the encoding.
            status if status.is_client_error() || status == StatusCode::NOT_IMPLEMENTED => {
                Self::from(Self::HandlerStatus(status).to_problem().with_detail(message))
            }
            status => Self::CallFailed {
                status,
                source: message.into(),
            },
        }
    }
}

/// Convert gRPC status code to HTTP status code
///
/// Maps all gRPC status codes to appropriate HTTP status codes
/// following the gRPC-HTTP status code mapping specification.
fn grpc_status_to_http(code: tonic::Code) -> StatusCode {
    match code {
        tonic::Code::Ok => StatusCode::OK,
        tonic::Code::Cancelled => StatusCode::from_u16(499).unwrap(),
        tonic::Code::Unknown => StatusCode::INTERNAL_SERVER_ERROR,
        tonic::Code::InvalidArgument => StatusCode::BAD_REQUEST,
        tonic::Code::DeadlineExceeded => StatusCode::GATEWAY_TIMEOUT,
        tonic::Code::NotFound => StatusCode::NOT_FOUND,
        tonic::Code::AlreadyExists => StatusCode::CONFLICT,
        tonic::Code::PermissionDenied => StatusCode::FORBIDDEN,
        tonic::Code::ResourceExhausted => StatusCode::TOO_MANY_REQUESTS,
        tonic::Code::FailedPrecondition => StatusCode::BAD_REQUEST,
        tonic::Code::Aborted => StatusCode::CONFLICT,
        tonic::Code::OutOfRange => StatusCode::BAD_REQUEST,
        tonic::Code::Unimplemented => StatusCode::NOT_IMPLEMENTED,
        tonic::Code::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        tonic::Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        tonic::Code::DataLoss => StatusCode::INTERNAL_SERVER_ERROR,
        tonic::Code::Unauthenticated => StatusCode::UNAUTHORIZED,
    }
}

/// Route a gRPC request to the appropriate handler
///
/// Parses the request path to extract service and method names,
/// looks up the handler in the registry, and invokes it.
///
/// # Arguments
///
/// * `registry` - gRPC handler registry
/// * `config` - gRPC configuration with size limits
/// * `request` - The incoming gRPC request
///
/// # Returns
///
/// A future that resolves to a gRPC response or error
pub(crate) async fn route_grpc_request(
    registry: Arc<GrpcRegistry>,
    config: &GrpcConfig,
    request: Request<Body>,
) -> Result<Response<Body>, GrpcFailure> {
    let path = request.uri().path();

    let (service_name, method_name) = match parse_grpc_path(path) {
        Ok(names) => names,
        Err(status) => {
            return Err(GrpcFailure::new(
                StatusCode::BAD_REQUEST,
                format!("Invalid gRPC path: {}", status.message()),
            ));
        }
    };

    let (handler, rpc_mode) = match registry.get(&service_name, &method_name) {
        Some((h, mode)) => (h, mode),
        None => {
            let message = if registry.contains_service(&service_name) {
                format!("Method not found: {service_name}/{method_name}")
            } else {
                format!("Service not found: {service_name}")
            };
            return Err(GrpcFailure::new(StatusCode::NOT_FOUND, message));
        }
    };

    let service = crate::grpc::GenericGrpcService::new(handler);

    match rpc_mode {
        RpcMode::Unary => {
            handle_unary_request(
                service,
                service_name,
                method_name,
                config.max_message_size,
                config.enable_compression,
                request,
            )
            .await
        }
        RpcMode::ServerStreaming => {
            handle_server_streaming_request(
                service,
                service_name,
                method_name,
                config.max_message_size,
                config.enable_compression,
                config.max_stream_response_bytes,
                request,
            )
            .await
        }
        RpcMode::ClientStreaming => {
            handle_client_streaming_request(
                service,
                service_name,
                method_name,
                config.max_message_size,
                config.enable_compression,
                request,
            )
            .await
        }
        RpcMode::BidirectionalStreaming => {
            handle_bidirectional_streaming_request(
                service,
                service_name,
                method_name,
                config.max_message_size,
                config.enable_compression,
                config.max_stream_response_bytes,
                request,
            )
            .await
        }
    }
}

fn unary_message_read_limit(max_message_size: usize) -> usize {
    max_message_size.saturating_add(GRPC_MESSAGE_HEADER_LEN)
}

/// Handle a unary RPC request
async fn handle_unary_request(
    service: crate::grpc::GenericGrpcService,
    service_name: String,
    method_name: String,
    max_message_size: usize,
    compression_enabled: bool,
    request: Request<Body>,
) -> Result<Response<Body>, GrpcFailure> {
    let (parts, body) = request.into_parts();
    let request_encoding = parts.headers.get("grpc-encoding").and_then(|value| value.to_str().ok());
    let body_bytes = match axum::body::to_bytes(body, unary_message_read_limit(max_message_size)).await {
        Ok(bytes) => bytes,
        Err(e) => {
            let error_msg = e.to_string();
            if error_msg.contains("body") || error_msg.contains("size") || error_msg.contains("exceeded") {
                return Err(GrpcFailure::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!("Message exceeds maximum size of {} bytes", max_message_size),
                ));
            }
            return Err(GrpcFailure::new(
                StatusCode::BAD_REQUEST,
                format!("Failed to read request body: {}", e),
            ));
        }
    };

    let payload = match parse_unary_grpc_message(&body_bytes, max_message_size, request_encoding, compression_enabled) {
        Ok(message) => message,
        Err(status) => return Err(message_failure(status)),
    };

    let mut tonic_request = tonic::Request::new(payload);

    for (key, value) in parts.headers.iter() {
        if let Ok(value_str) = value.to_str()
            && let Ok(metadata_value) = value_str.parse::<tonic::metadata::MetadataValue<tonic::metadata::Ascii>>()
            && let Ok(metadata_key) = key
                .as_str()
                .parse::<tonic::metadata::MetadataKey<tonic::metadata::Ascii>>()
        {
            tonic_request.metadata_mut().insert(metadata_key, metadata_value);
        }
    }

    let tonic_response = match service.handle_unary(service_name, method_name, tonic_request).await {
        Ok(resp) => resp,
        Err(status) => return Err(status.into()),
    };

    let payload = tonic_response.get_ref().clone();
    let framed_payload = match encode_grpc_message(payload) {
        Ok(framed) => framed,
        Err(status) => return Err(status.into()),
    };
    let metadata = tonic_response.metadata();

    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/grpc+proto");

    for key_value in metadata.iter() {
        if let tonic::metadata::KeyAndValueRef::Ascii(key, value) = key_value
            && let Ok(header_value) = axum::http::HeaderValue::from_str(value.to_str().unwrap_or(""))
        {
            response = response.header(key.as_str(), header_value);
        }
    }

    response = response.header("grpc-status", "0");

    let response = response.body(Body::from(framed_payload)).map_err(|e| {
        GrpcFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to build response: {}", e),
        )
    })?;

    Ok(response)
}

/// Handle a server streaming RPC request
async fn handle_server_streaming_request(
    service: crate::grpc::GenericGrpcService,
    service_name: String,
    method_name: String,
    max_message_size: usize,
    compression_enabled: bool,
    max_stream_response_bytes: Option<usize>,
    request: Request<Body>,
) -> Result<Response<Body>, GrpcFailure> {
    let (parts, body) = request.into_parts();
    let request_encoding = parts.headers.get("grpc-encoding").and_then(|value| value.to_str().ok());
    let body_bytes = match axum::body::to_bytes(body, unary_message_read_limit(max_message_size)).await {
        Ok(bytes) => bytes,
        Err(e) => {
            let error_msg = e.to_string();
            if error_msg.contains("body") || error_msg.contains("size") || error_msg.contains("exceeded") {
                return Err(GrpcFailure::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!("Message exceeds maximum size of {} bytes", max_message_size),
                ));
            }
            return Err(GrpcFailure::new(
                StatusCode::BAD_REQUEST,
                format!("Failed to read request body: {}", e),
            ));
        }
    };

    let payload = match parse_unary_grpc_message(&body_bytes, max_message_size, request_encoding, compression_enabled) {
        Ok(message) => message,
        Err(status) => return Err(message_failure(status)),
    };

    let mut tonic_request = tonic::Request::new(payload);

    for (key, value) in parts.headers.iter() {
        if let Ok(value_str) = value.to_str()
            && let Ok(metadata_value) = value_str.parse::<tonic::metadata::MetadataValue<tonic::metadata::Ascii>>()
            && let Ok(metadata_key) = key
                .as_str()
                .parse::<tonic::metadata::MetadataKey<tonic::metadata::Ascii>>()
        {
            tonic_request.metadata_mut().insert(metadata_key, metadata_value);
        }
    }

    let tonic_response = match service
        .handle_server_stream(service_name, method_name, tonic_request, max_stream_response_bytes)
        .await
    {
        Ok(resp) => resp,
        Err(status) => return Err(status.into()),
    };

    let body = tonic_response.into_inner();
    let response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/grpc+proto");

    let response = response.body(body).map_err(|e| {
        GrpcFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to build response: {}", e),
        )
    })?;

    Ok(response)
}

/// Handle a client streaming RPC request
async fn handle_client_streaming_request(
    service: crate::grpc::GenericGrpcService,
    service_name: String,
    method_name: String,
    max_message_size: usize,
    compression_enabled: bool,
    request: Request<Body>,
) -> Result<Response<Body>, GrpcFailure> {
    let (parts, body) = request.into_parts();

    let mut tonic_request = tonic::Request::new(body);

    for (key, value) in parts.headers.iter() {
        if let Ok(value_str) = value.to_str()
            && let Ok(metadata_value) = value_str.parse::<tonic::metadata::MetadataValue<tonic::metadata::Ascii>>()
            && let Ok(metadata_key) = key
                .as_str()
                .parse::<tonic::metadata::MetadataKey<tonic::metadata::Ascii>>()
        {
            tonic_request.metadata_mut().insert(metadata_key, metadata_value);
        }
    }

    let tonic_response = match service
        .handle_client_stream(
            service_name,
            method_name,
            tonic_request,
            max_message_size,
            compression_enabled,
        )
        .await
    {
        Ok(resp) => resp,
        Err(status) => return Err(status.into()),
    };

    let payload = tonic_response.get_ref().clone();
    let framed_payload = match encode_grpc_message(payload) {
        Ok(framed) => framed,
        Err(status) => return Err(status.into()),
    };
    let metadata = tonic_response.metadata();

    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/grpc+proto");

    for key_value in metadata.iter() {
        if let tonic::metadata::KeyAndValueRef::Ascii(key, value) = key_value
            && let Ok(header_value) = axum::http::HeaderValue::from_str(value.to_str().unwrap_or(""))
        {
            response = response.header(key.as_str(), header_value);
        }
    }

    response = response.header("grpc-status", "0");

    let response = response.body(Body::from(framed_payload)).map_err(|e| {
        GrpcFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to build response: {}", e),
        )
    })?;

    Ok(response)
}

/// Handle a bidirectional streaming RPC request
///
/// Bidirectional streaming allows both client and server to send multiple messages.
/// This function:
/// 1. Keeps the request body as a stream (not converting to bytes)
/// 2. Copies HTTP headers to gRPC metadata
/// 3. Passes the streaming body to the service for frame parsing
/// 4. Returns the response stream from the handler
///
/// # Arguments
///
/// * `service` - The GenericGrpcService containing the handler
/// * `service_name` - Fully qualified service name (e.g., "mypackage.ChatService")
/// * `method_name` - Method name (e.g., "Chat")
/// * `max_message_size` - Maximum size per message in bytes
/// * `compression_enabled` - Whether compressed gRPC request frames are accepted
/// * `max_stream_response_bytes` - Optional cumulative byte cap for the entire response stream
/// * `request` - Axum HTTP request with streaming body
///
/// # Returns
///
/// Response with streaming body containing response messages, or error with status code
async fn handle_bidirectional_streaming_request(
    service: crate::grpc::GenericGrpcService,
    service_name: String,
    method_name: String,
    max_message_size: usize,
    compression_enabled: bool,
    max_stream_response_bytes: Option<usize>,
    request: Request<Body>,
) -> Result<Response<Body>, GrpcFailure> {
    let (parts, body) = request.into_parts();

    let mut tonic_request = tonic::Request::new(body);

    for (key, value) in parts.headers.iter() {
        if let Ok(value_str) = value.to_str()
            && let Ok(metadata_value) = value_str.parse::<tonic::metadata::MetadataValue<tonic::metadata::Ascii>>()
            && let Ok(metadata_key) = key
                .as_str()
                .parse::<tonic::metadata::MetadataKey<tonic::metadata::Ascii>>()
        {
            tonic_request.metadata_mut().insert(metadata_key, metadata_value);
        }
    }

    let tonic_response = match service
        .handle_bidi_stream(
            service_name,
            method_name,
            tonic_request,
            max_message_size,
            compression_enabled,
            max_stream_response_bytes,
        )
        .await
    {
        Ok(response) => response,
        Err(status) => return Err(status.into()),
    };

    let body = tonic_response.into_inner();
    let response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/grpc+proto");

    let response = response.body(body).map_err(|e| {
        GrpcFailure::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to build response: {}", e),
        )
    })?;

    Ok(response)
}

/// Check if an incoming request is a gRPC request
///
/// Returns true if the request has a content-type starting with "application/grpc"
fn is_grpc_request(request: &Request<Body>) -> bool {
    request
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.starts_with("application/grpc"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grpc::framing::{encode_grpc_message, parse_unary_grpc_message};
    use crate::grpc::handler::{GrpcHandler, GrpcHandlerResult, GrpcRequestData, GrpcResponseData, RpcMode};
    use crate::grpc::streaming::{MessageStream, StreamingRequest};
    use bytes::Bytes;
    use flate2::{Compression, write::GzEncoder};
    use futures_util::StreamExt;
    use http_body_util::BodyExt;
    use std::future::Future;
    use std::io::Write;
    use std::pin::Pin;
    use tonic::metadata::MetadataMap;

    fn framed_message(payload: &[u8]) -> Bytes {
        encode_grpc_message(Bytes::copy_from_slice(payload)).expect("test payload should frame")
    }

    fn service(name: &str) -> GrpcService {
        GrpcService::new(name)
            .and_then(|service| service.method("Echo", RpcMode::Unary, Arc::new(EchoHandler)))
            .expect("valid names")
    }

    #[test]
    fn an_application_without_services_has_no_grpc() {
        assert!(GrpcServices::new(Vec::new()).expect("nothing to reject").is_none());
    }

    #[test]
    fn each_service_has_its_own_message_limit() {
        let small = GrpcConfig {
            max_message_size: 10,
            ..GrpcConfig::default()
        };

        let services = GrpcServices::new(vec![
            (service("shop.Small"), small),
            (service("shop.Large"), GrpcConfig::default()),
        ])
        .expect("valid services")
        .expect("two services");

        assert_eq!(services.config_for("/shop.Small/Echo").max_message_size, 10);
        assert_eq!(
            services.config_for("/shop.Large/Echo").max_message_size,
            4 * 1024 * 1024
        );
        assert_eq!(services.http2().max_concurrent_streams, 100);
    }

    #[test]
    fn services_cannot_differ_in_a_setting_of_the_connection() {
        let other = GrpcConfig {
            max_concurrent_streams: 5,
            ..GrpcConfig::default()
        };

        let result = GrpcServices::new(vec![
            (service("shop.First"), GrpcConfig::default()),
            (service("shop.Second"), other),
        ]);

        let error = result.err().expect("the stream limits differ");
        assert!(
            matches!(&error, BuildError::Config(ConfigError::InvalidValue { field, reason })
                if field == "grpc" && reason.contains("shop.Second")),
            "{error}"
        );
    }

    #[test]
    fn a_service_is_registered_once() {
        let result = GrpcServices::new(vec![
            (service("shop.Orders"), GrpcConfig::default()),
            (service("shop.Orders"), GrpcConfig::default()),
        ]);

        let error = result.err().expect("the service is there already");
        assert_eq!(
            error.to_string(),
            "the route POST /shop.Orders is not valid: the gRPC service is registered twice"
        );
    }

    #[test]
    fn a_client_failure_becomes_a_problem_with_its_message() {
        for (status, code) in [
            (StatusCode::BAD_REQUEST, "bad_request"),
            (StatusCode::NOT_FOUND, "not_found"),
            (StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large"),
            (StatusCode::NOT_IMPLEMENTED, "internal_server_error"),
        ] {
            let error = Error::from(GrpcFailure::new(status, "what to change"));

            assert_eq!(error.status(), status);
            assert_eq!(error.code().as_str(), code);
            let problem = error.to_problem();
            assert_eq!(problem.status, status.as_u16());
            assert_eq!(problem.code, code);
            assert_eq!(problem.detail.as_deref(), Some("what to change"));
        }
    }

    #[test]
    fn a_server_failure_does_not_send_its_message() {
        for code in [
            tonic::Code::Internal,
            tonic::Code::Unavailable,
            tonic::Code::DeadlineExceeded,
        ] {
            let status = grpc_status_to_http(code);
            let error = Error::from(GrpcFailure::from(tonic::Status::new(code, "secret-marker")));

            assert_eq!(error.status(), status);
            let body = error.to_problem().to_json().expect("a problem serializes");
            assert!(!body.contains("secret-marker"), "{body}");
        }
    }

    #[test]
    fn an_exhausted_resource_tells_the_client_when_to_retry() {
        let failure = GrpcFailure::from(tonic::Status::resource_exhausted("quota used"));
        let response = Error::from(failure).into_axum();

        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response.headers()["retry-after"], "1");
        assert_eq!(
            response.headers()["content-type"],
            spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
        );
    }

    struct EchoHandler;

    impl GrpcHandler for EchoHandler {
        fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
            Box::pin(async move {
                Ok(GrpcResponseData {
                    payload: request.payload,
                    metadata: tonic::metadata::MetadataMap::new(),
                })
            })
        }

        fn service_name(&self) -> &str {
            "test.EchoService"
        }
    }

    #[tokio::test]
    async fn test_route_grpc_request_success() {
        let mut registry = GrpcRegistry::new();
        registry.register_service("test.EchoService", Arc::new(EchoHandler), RpcMode::Unary);
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let request = Request::builder()
            .uri("/test.EchoService/Echo")
            .header("content-type", "application/grpc")
            .body(Body::from(framed_message(b"test payload")))
            .unwrap();

        let result = route_grpc_request(registry, &config, request).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_route_grpc_request_supports_mixed_rpc_modes_per_service() {
        struct MixedUnaryHandler;

        impl GrpcHandler for MixedUnaryHandler {
            fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async move {
                    Ok(GrpcResponseData {
                        payload: request.payload,
                        metadata: tonic::metadata::MetadataMap::new(),
                    })
                })
            }

            fn service_name(&self) -> &str {
                "test.MixedService"
            }
        }

        struct MixedStreamHandler;

        impl GrpcHandler for MixedStreamHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use server streaming")) })
            }

            fn service_name(&self) -> &str {
                "test.MixedService"
            }

            fn call_server_stream(
                &self,
                _request: GrpcRequestData,
            ) -> Pin<Box<dyn Future<Output = Result<MessageStream, tonic::Status>> + Send>> {
                Box::pin(async {
                    Ok(Box::pin(futures_util::stream::iter(
                        vec![Bytes::from_static(b"streamed")]
                            .into_iter()
                            .map(Ok::<Bytes, tonic::Status>),
                    )) as MessageStream)
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register(
            "test.MixedService",
            "GetUser",
            Arc::new(MixedUnaryHandler),
            RpcMode::Unary,
        );
        registry.register(
            "test.MixedService",
            "ListUsers",
            Arc::new(MixedStreamHandler),
            RpcMode::ServerStreaming,
        );
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let unary_response = route_grpc_request(
            Arc::clone(&registry),
            &config,
            Request::builder()
                .uri("/test.MixedService/GetUser")
                .header("content-type", "application/grpc")
                .body(Body::from(framed_message(b"user")))
                .unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(unary_response.headers().get("grpc-status").unwrap(), "0");

        let streaming_response = route_grpc_request(
            registry,
            &config,
            Request::builder()
                .uri("/test.MixedService/ListUsers")
                .header("content-type", "application/grpc")
                .body(Body::from(framed_message(b"ignored")))
                .unwrap(),
        )
        .await
        .unwrap();
        assert!(streaming_response.headers().get("grpc-status").is_none());
    }

    #[tokio::test]
    async fn test_route_grpc_request_service_not_found() {
        let registry = Arc::new(GrpcRegistry::new());
        let config = GrpcConfig::default();

        let request = Request::builder()
            .uri("/nonexistent.Service/Method")
            .header("content-type", "application/grpc")
            .body(Body::from(Bytes::new()))
            .unwrap();

        let result = route_grpc_request(registry, &config, request).await;
        assert!(result.is_err());

        let GrpcFailure { status, message } = result.unwrap_err();
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(message.contains("Service not found"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_method_not_found() {
        let mut registry = GrpcRegistry::new();
        registry.register("test.EchoService", "Echo", Arc::new(EchoHandler), RpcMode::Unary);
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let request = Request::builder()
            .uri("/test.EchoService/Missing")
            .header("content-type", "application/grpc")
            .body(Body::from(Bytes::new()))
            .unwrap();

        let result = route_grpc_request(registry, &config, request).await;
        assert!(result.is_err());

        let GrpcFailure { status, message } = result.unwrap_err();
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(message.contains("Method not found"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_invalid_path() {
        let registry = Arc::new(GrpcRegistry::new());
        let config = GrpcConfig::default();

        let request = Request::builder()
            .uri("/invalid")
            .header("content-type", "application/grpc")
            .body(Body::from(Bytes::new()))
            .unwrap();

        let result = route_grpc_request(registry, &config, request).await;
        assert!(result.is_err());

        let GrpcFailure { status, .. } = result.unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn test_is_grpc_request_true() {
        let request = Request::builder()
            .header("content-type", "application/grpc")
            .body(Body::empty())
            .unwrap();

        assert!(is_grpc_request(&request));
    }

    #[test]
    fn test_is_grpc_request_with_subtype() {
        let request = Request::builder()
            .header("content-type", "application/grpc+proto")
            .body(Body::empty())
            .unwrap();

        assert!(is_grpc_request(&request));
    }

    #[test]
    fn test_is_grpc_request_false() {
        let request = Request::builder()
            .header("content-type", "application/json")
            .body(Body::empty())
            .unwrap();

        assert!(!is_grpc_request(&request));
    }

    #[test]
    fn test_is_grpc_request_no_content_type() {
        let request = Request::builder().body(Body::empty()).unwrap();

        assert!(!is_grpc_request(&request));
    }

    #[test]
    fn test_grpc_status_to_http_mappings() {
        assert_eq!(grpc_status_to_http(tonic::Code::Ok), StatusCode::OK);
        assert_eq!(
            grpc_status_to_http(tonic::Code::Cancelled),
            StatusCode::from_u16(499).unwrap()
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::Unknown),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::InvalidArgument),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::DeadlineExceeded),
            StatusCode::GATEWAY_TIMEOUT
        );
        assert_eq!(grpc_status_to_http(tonic::Code::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(grpc_status_to_http(tonic::Code::AlreadyExists), StatusCode::CONFLICT);
        assert_eq!(
            grpc_status_to_http(tonic::Code::PermissionDenied),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::ResourceExhausted),
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::FailedPrecondition),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(grpc_status_to_http(tonic::Code::Aborted), StatusCode::CONFLICT);
        assert_eq!(grpc_status_to_http(tonic::Code::OutOfRange), StatusCode::BAD_REQUEST);
        assert_eq!(
            grpc_status_to_http(tonic::Code::Unimplemented),
            StatusCode::NOT_IMPLEMENTED
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::Internal),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::DataLoss),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            grpc_status_to_http(tonic::Code::Unauthenticated),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn test_route_grpc_request_with_custom_max_message_size() {
        let mut registry = GrpcRegistry::new();
        registry.register_service("test.EchoService", Arc::new(EchoHandler), RpcMode::Unary);
        let registry = Arc::new(registry);

        let mut config = GrpcConfig::default();
        config.max_message_size = 100;

        let request = Request::builder()
            .uri("/test.EchoService/Echo")
            .header("content-type", "application/grpc")
            .body(Body::from(framed_message(b"test payload")))
            .unwrap();

        let result = route_grpc_request(registry.clone(), &config, request).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_route_grpc_request_exceeds_max_message_size() {
        let mut registry = GrpcRegistry::new();
        registry.register_service("test.EchoService", Arc::new(EchoHandler), RpcMode::Unary);
        let registry = Arc::new(registry);

        let mut config = GrpcConfig::default();
        config.max_message_size = 10;

        let large_payload = vec![b'x'; 1000];
        let framed_payload = encode_grpc_message(Bytes::from(large_payload)).unwrap();
        let request = Request::builder()
            .uri("/test.EchoService/Echo")
            .header("content-type", "application/grpc")
            .body(Body::from(framed_payload))
            .unwrap();

        let result = route_grpc_request(registry, &config, request).await;
        assert!(result.is_err());

        let GrpcFailure { status, message } = result.unwrap_err();
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(message.contains("Message exceeds maximum size"));
    }

    #[tokio::test]
    async fn a_frame_over_the_message_limit_is_too_large_and_not_retryable() {
        const LIMIT: usize = 100;
        let declared_length = Bytes::from_static(&[0, 0, 0, 4, 0]);

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&[b'x'; 1000]).expect("the payload compresses");
        let compressed = encoder.finish().expect("the payload compresses");
        assert!(compressed.len() < LIMIT, "the read limit of the body must not apply");
        let mut inflated = encode_grpc_message(Bytes::from(compressed))
            .expect("the payload frames")
            .to_vec();
        inflated[0] = 1;

        for rpc_mode in [RpcMode::Unary, RpcMode::ServerStreaming] {
            for (body, cause) in [
                (declared_length.clone(), "exceeds maximum allowed size"),
                (
                    Bytes::from(inflated.clone()),
                    "Decompressed message exceeds maximum allowed size of 100",
                ),
            ] {
                let mut registry = GrpcRegistry::new();
                registry.register_service("test.EchoService", Arc::new(EchoHandler), rpc_mode);
                let config = GrpcConfig {
                    max_message_size: LIMIT,
                    enable_compression: true,
                    ..GrpcConfig::default()
                };
                let request = Request::builder()
                    .uri("/test.EchoService/Echo")
                    .header("content-type", "application/grpc")
                    .header("grpc-encoding", "gzip")
                    .body(Body::from(body))
                    .expect("a valid request");

                let failure = route_grpc_request(Arc::new(registry), &config, request)
                    .await
                    .expect_err("the message is over the limit");
                assert!(failure.message.contains(cause), "{}", failure.message);

                let response = Error::from(failure).into_axum();
                assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
                assert!(!response.headers().contains_key("retry-after"));
            }
        }
    }

    #[tokio::test]
    async fn test_route_grpc_request_server_streaming_success() {
        struct StreamHandler;

        impl GrpcHandler for StreamHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use server streaming")) })
            }

            fn service_name(&self) -> &str {
                "test.StreamService"
            }

            fn call_server_stream(
                &self,
                _request: GrpcRequestData,
            ) -> Pin<Box<dyn Future<Output = Result<MessageStream, tonic::Status>> + Send>> {
                Box::pin(async {
                    let messages = vec![Bytes::from("m1"), Bytes::from("m2")];
                    Ok(Box::pin(futures_util::stream::iter(
                        messages.into_iter().map(Ok::<Bytes, tonic::Status>),
                    )) as MessageStream)
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service("test.StreamService", Arc::new(StreamHandler), RpcMode::ServerStreaming);
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let request = Request::builder()
            .uri("/test.StreamService/Stream")
            .header("content-type", "application/grpc")
            .body(Body::from(framed_message(b"ignored")))
            .unwrap();

        let response = route_grpc_request(registry, &config, request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "application/grpc+proto"
        );
        assert!(
            response.headers().get("grpc-status").is_none(),
            "server-streaming responses must not predeclare grpc-status"
        );

        let collected = response.into_body().collect().await.unwrap();
        let trailers = collected.trailers().expect("grpc trailers");
        let grpc_status = trailers.get("grpc-status").unwrap().to_str().unwrap().to_string();
        let grpc_message = trailers.get("grpc-message").unwrap().to_str().unwrap().to_string();
        let body = collected.to_bytes();
        assert!(!body.is_empty());
        assert_eq!(grpc_status, "0");
        assert_eq!(grpc_message, "OK");
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_success_and_response_metadata() {
        struct ClientStreamHandler;

        impl GrpcHandler for ClientStreamHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use client streaming")) })
            }

            fn service_name(&self) -> &str {
                "test.ClientStreamService"
            }

            fn call_client_stream(
                &self,
                mut request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async move {
                    assert!(request.metadata.get("x-request-id").is_some());

                    let mut first = None;
                    while let Some(item) = request.message_stream.next().await {
                        first = Some(item?);
                        break;
                    }

                    let payload = first.unwrap_or_else(Bytes::new);
                    let mut metadata = MetadataMap::new();
                    metadata.insert("x-response-id", "resp-123".parse().unwrap());

                    Ok(GrpcResponseData { payload, metadata })
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.ClientStreamService",
            Arc::new(ClientStreamHandler),
            RpcMode::ClientStreaming,
        );
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let frame = vec![0x00, 0x00, 0x00, 0x00, 0x05, b'h', b'e', b'l', b'l', b'o'];

        let request = Request::builder()
            .uri("/test.ClientStreamService/ClientStream")
            .header("content-type", "application/grpc")
            .header("x-request-id", "req-123")
            .body(Body::from(frame))
            .unwrap();

        let response = route_grpc_request(registry, &config, request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers().get("grpc-status").unwrap(), "0");
        assert_eq!(response.headers().get("x-response-id").unwrap(), "resp-123");

        let body = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
        let payload = parse_unary_grpc_message(&body, 1024, None, true).unwrap();
        assert_eq!(payload, Bytes::from_static(b"hello"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_bidi_streaming_success() {
        struct BidiHandler;

        impl GrpcHandler for BidiHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use bidi streaming")) })
            }

            fn service_name(&self) -> &str {
                "test.BidiService"
            }

            fn call_bidi_stream(
                &self,
                _request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<MessageStream, tonic::Status>> + Send>> {
                Box::pin(async {
                    let messages = vec![Bytes::from("r1")];
                    Ok(Box::pin(futures_util::stream::iter(
                        messages.into_iter().map(Ok::<Bytes, tonic::Status>),
                    )) as MessageStream)
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.BidiService",
            Arc::new(BidiHandler),
            RpcMode::BidirectionalStreaming,
        );
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let frame = vec![0x00, 0x00, 0x00, 0x00, 0x01, b'x'];

        let request = Request::builder()
            .uri("/test.BidiService/Chat")
            .header("content-type", "application/grpc")
            .body(Body::from(frame))
            .unwrap();

        let response = route_grpc_request(registry, &config, request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.headers().get("grpc-status").is_none(),
            "bidi-streaming responses must not predeclare grpc-status"
        );

        let collected = response.into_body().collect().await.unwrap();
        let trailers = collected.trailers().expect("grpc trailers");
        let grpc_status = trailers.get("grpc-status").unwrap().to_str().unwrap().to_string();
        let grpc_message = trailers.get("grpc-message").unwrap().to_str().unwrap().to_string();
        let body = collected.to_bytes();
        assert!(!body.is_empty());
        assert_eq!(grpc_status, "0");
        assert_eq!(grpc_message, "OK");
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_unsupported_encoding_maps_to_501() {
        struct NeverCalledHandler;

        impl GrpcHandler for NeverCalledHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("not used")) })
            }

            fn service_name(&self) -> &str {
                "test.BadClientStreamService"
            }

            fn call_client_stream(
                &self,
                _request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async {
                    Ok(GrpcResponseData {
                        payload: Bytes::from_static(b"ok"),
                        metadata: MetadataMap::new(),
                    })
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.BadClientStreamService",
            Arc::new(NeverCalledHandler),
            RpcMode::ClientStreaming,
        );
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let frame = vec![0x01, 0x00, 0x00, 0x00, 0x01, b'x'];

        let request = Request::builder()
            .uri("/test.BadClientStreamService/ClientStream")
            .header("content-type", "application/grpc")
            .header("grpc-encoding", "br")
            .body(Body::from(frame))
            .unwrap();

        let err = route_grpc_request(registry, &config, request).await.unwrap_err();
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert!(err.message.contains("Unsupported grpc-encoding"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_missing_encoding_header_maps_to_400() {
        struct NeverCalledHandler;

        impl GrpcHandler for NeverCalledHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("not used")) })
            }

            fn service_name(&self) -> &str {
                "test.BadClientStreamService"
            }

            fn call_client_stream(
                &self,
                _request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async {
                    Ok(GrpcResponseData {
                        payload: Bytes::from_static(b"ok"),
                        metadata: MetadataMap::new(),
                    })
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.BadClientStreamService",
            Arc::new(NeverCalledHandler),
            RpcMode::ClientStreaming,
        );
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let frame = vec![0x01, 0x00, 0x00, 0x00, 0x01, b'x'];

        let request = Request::builder()
            .uri("/test.BadClientStreamService/ClientStream")
            .header("content-type", "application/grpc")
            .body(Body::from(frame))
            .unwrap();

        let err = route_grpc_request(registry, &config, request).await.unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        assert!(err.message.contains("missing grpc-encoding"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_gzip_success() {
        struct ClientStreamHandler;

        impl GrpcHandler for ClientStreamHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use client streaming")) })
            }

            fn service_name(&self) -> &str {
                "test.CompressedClientStreamService"
            }

            fn call_client_stream(
                &self,
                mut request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async move {
                    let payload = request
                        .message_stream
                        .next()
                        .await
                        .transpose()?
                        .unwrap_or_else(Bytes::new);
                    Ok(GrpcResponseData {
                        payload,
                        metadata: MetadataMap::new(),
                    })
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.CompressedClientStreamService",
            Arc::new(ClientStreamHandler),
            RpcMode::ClientStreaming,
        );
        let registry = Arc::new(registry);
        let config = GrpcConfig::default();

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"hello").unwrap();
        let compressed_payload = encoder.finish().unwrap();

        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(&(compressed_payload.len() as u32).to_be_bytes());
        frame.extend_from_slice(&compressed_payload);

        let request = Request::builder()
            .uri("/test.CompressedClientStreamService/ClientStream")
            .header("content-type", "application/grpc")
            .header("grpc-encoding", "gzip")
            .body(Body::from(frame))
            .unwrap();

        let response = route_grpc_request(registry, &config, request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1024).await.unwrap();
        let payload = parse_unary_grpc_message(&body, 1024, None, true).unwrap();
        assert_eq!(payload, Bytes::from_static(b"hello"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_gzip_when_compression_disabled_maps_to_501() {
        struct NeverCalledHandler;

        impl GrpcHandler for NeverCalledHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("not used")) })
            }

            fn service_name(&self) -> &str {
                "test.DisabledCompressionService"
            }

            fn call_client_stream(
                &self,
                _request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async {
                    Ok(GrpcResponseData {
                        payload: Bytes::from_static(b"ok"),
                        metadata: MetadataMap::new(),
                    })
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.DisabledCompressionService",
            Arc::new(NeverCalledHandler),
            RpcMode::ClientStreaming,
        );
        let registry = Arc::new(registry);
        let mut config = GrpcConfig::default();
        config.enable_compression = false;

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"hello").unwrap();
        let compressed_payload = encoder.finish().unwrap();

        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(&(compressed_payload.len() as u32).to_be_bytes());
        frame.extend_from_slice(&compressed_payload);

        let request = Request::builder()
            .uri("/test.DisabledCompressionService/ClientStream")
            .header("content-type", "application/grpc")
            .header("grpc-encoding", "gzip")
            .body(Body::from(frame))
            .unwrap();

        let err = route_grpc_request(registry, &config, request).await.unwrap_err();
        assert_eq!(err.status, StatusCode::NOT_IMPLEMENTED);
        assert!(err.message.contains("disabled"));
    }
}
