//! gRPC calls beside the routes of an application.
//!
//! A call that fails is a problem response for the steps of the pipeline, so that their logs and hooks see it like any
//! other failure. [`mark_call`] turns it into a gRPC status when it leaves the pipeline.

use super::grpc_status_body::StatusBody;
use crate::error::{BuildError, ConfigError, Error, FailureInfo};
use crate::grpc::framing::{parse_grpc_client_stream, read_unary_message};
use crate::grpc::service::{is_grpc, message_response, parse_grpc_path, status_response};
use crate::grpc::streaming::{limit_message_stream, single_message_stream};
use crate::grpc::{GrpcConfig, GrpcRegistry, GrpcRequestData, GrpcService, Http2Settings, RpcMode, StreamingRequest};
use crate::telemetry::names;
use axum::body::Body;
use axum::extract::{MatchedPath, State};
use axum::http::{Request, Response, StatusCode};
use axum::middleware::Next;
use http_body_util::BodyExt;
use spikard_core::ProblemCode;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tonic::metadata::MetadataMap;
use tonic::{Code, Status};
use tracing::field::Empty;
use tracing::{Instrument, Span, info_span};

/// `Retry-After` of a call that fails with `ResourceExhausted`, which does not say how long to wait.
const RESOURCE_EXHAUSTED_RETRY_AFTER: Duration = Duration::from_secs(1);

/// The gRPC services of an application, for the layers of `stack.rs`.
#[derive(Clone)]
pub struct GrpcServices {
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
            if config.request_timeout == Some(0) {
                return Err(ConfigError::InvalidValue {
                    field: "grpc.request_timeout".to_string(),
                    reason: "it must be greater than 0".to_string(),
                }
                .into());
            }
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

/// The status of a call that failed, in the extensions of its problem response.
#[derive(Clone)]
struct CallStatus(Status);

/// Recognize a gRPC call by its content type, before anything looks up the policy of the request.
///
/// The path of a call can also match a route of the application. The call is not a request for that route, so it must
/// not get the policy of the route, which can be public: without the matched path it gets the default policy.
///
/// Whatever a later step answers, the client receives a gRPC response. A failure has HTTP 200 and only a status. One that
/// comes after the headers, such as a stream that falls silent, has its status in the trailers.
pub async fn mark_call(mut request: Request<Body>, next: Next) -> Response<Body> {
    if !is_grpc(request.headers()) {
        return next.run(request).await;
    }
    let extensions = request.extensions_mut();
    extensions.remove::<MatchedPath>();
    extensions.insert(GrpcCall);

    let mut response = next.run(request).await;
    let status = match response.extensions_mut().remove::<CallStatus>() {
        Some(CallStatus(status)) => status,
        None if is_grpc(response.headers()) => return response.map(|body| Body::new(StatusBody::new(body))),
        None => status_of_answer(&response),
    };
    status_response(&status, response)
}

/// The status for a response that did not come from the method, such as the refusal of a step or the answer of a hook.
fn status_of_answer(response: &Response<Body>) -> Status {
    let status = response.status();
    let message = match response.extensions().get::<FailureInfo>() {
        Some(FailureInfo(error)) => {
            let problem = error.to_problem();
            problem.detail.unwrap_or(problem.title)
        }
        None if status.is_success() => "The call was answered without a gRPC message".to_string(),
        None => status.canonical_reason().unwrap_or_default().to_string(),
    };
    Status::new(http_status_to_grpc(status), message)
}

/// The code for an HTTP status that this server answered with.
///
/// The table of the gRPC specification is for a client that does not know who answered, so it does not apply here.
fn http_status_to_grpc(status: StatusCode) -> Code {
    match status {
        StatusCode::BAD_REQUEST | StatusCode::UNSUPPORTED_MEDIA_TYPE | StatusCode::UNPROCESSABLE_ENTITY => {
            Code::InvalidArgument
        }
        StatusCode::UNAUTHORIZED => Code::Unauthenticated,
        StatusCode::FORBIDDEN => Code::PermissionDenied,
        StatusCode::NOT_FOUND => Code::NotFound,
        StatusCode::REQUEST_TIMEOUT | StatusCode::GATEWAY_TIMEOUT => Code::DeadlineExceeded,
        StatusCode::CONFLICT => Code::Aborted,
        StatusCode::PRECONDITION_FAILED => Code::FailedPrecondition,
        StatusCode::PAYLOAD_TOO_LARGE | StatusCode::TOO_MANY_REQUESTS => Code::ResourceExhausted,
        StatusCode::INTERNAL_SERVER_ERROR => Code::Internal,
        StatusCode::NOT_IMPLEMENTED => Code::Unimplemented,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE => Code::Unavailable,
        _ => Code::Unknown,
    }
}

/// The span of a call. The client can send any path, so a method that is not registered is [`names::OTHER_METHOD`].
fn call_span(registry: &GrpcRegistry, path: &str) -> Span {
    let known = parse_grpc_path(path)
        .ok()
        .filter(|(service, method)| registry.get(service, method).is_some());
    let (service, method) = known.as_ref().map_or((None, names::OTHER_METHOD), |(service, method)| {
        (Some(service.as_str()), method.as_str())
    });
    info_span!(
        names::GRPC_CALL_SPAN.name,
        { names::RPC_SYSTEM.name } = "grpc",
        { names::RPC_SERVICE.name } = service,
        { names::RPC_METHOD.name } = method,
        { names::GRPC_STATUS_CODE.name } = Empty,
    )
}

/// Record the status in the trailers of a response. The span stays open until the response is sent or dropped.
fn record_trailers(response: Response<Body>, span: Span) -> Response<Body> {
    response.map(|body| {
        Body::new(body.map_frame(move |frame| {
            let code = frame
                .trailers_ref()
                .and_then(|trailers| trailers.get("grpc-status"))
                .and_then(|code| code.to_str().ok())
                .and_then(|code| code.parse::<i32>().ok());
            if let Some(code) = code {
                span.record(names::GRPC_STATUS_CODE.name, code);
            }
            frame
        }))
    })
}

/// Answer a request that [`mark_call`] recognized. It runs inside steps 1 to 8, in place of the matched route.
pub async fn dispatch(State(services): State<GrpcServices>, request: Request<Body>, next: Next) -> Response<Body> {
    if request.extensions().get::<GrpcCall>().is_none() {
        return next.run(request).await;
    }
    let config = services.config_for(request.uri().path());
    let span = call_span(&services.registry, request.uri().path());
    let call = route_grpc_request(services.registry, &config, request);
    let limited = async {
        match config.request_timeout {
            Some(seconds) => tokio::time::timeout(Duration::from_secs(seconds), call)
                .await
                .unwrap_or_else(|_| {
                    let message = format!("The method did not answer within {seconds} s");
                    Err(Status::deadline_exceeded(message).into())
                }),
            None => call.await,
        }
    };
    match limited.instrument(span.clone()).await {
        Ok(response) => record_trailers(response, span),
        Err(failure) => {
            span.record(names::GRPC_STATUS_CODE.name, i32::from(failure.status.code()));
            let status = CallStatus(failure.status.clone());
            let mut response = span.in_scope(|| Error::from(failure).into_axum());
            response.extensions_mut().insert(status);
            response
        }
    }
}

/// A gRPC call that failed before its response started.
#[derive(Debug)]
pub struct GrpcFailure {
    /// What the hooks and the logs of the server see
    http: StatusCode,
    /// What the client receives
    status: Status,
}

impl From<Status> for GrpcFailure {
    fn from(status: Status) -> Self {
        Self {
            http: grpc_status_to_http(status.code()),
            status,
        }
    }
}

/// Convert the failure to read the message of a request. A message over the size limit is not a quota: the same
/// request always fails, so its problem does not say when to retry.
fn message_failure(status: Status) -> GrpcFailure {
    match status.code() {
        Code::ResourceExhausted => GrpcFailure {
            http: StatusCode::PAYLOAD_TOO_LARGE,
            status,
        },
        _ => status.into(),
    }
}

impl From<GrpcFailure> for Error {
    fn from(GrpcFailure { http, status }: GrpcFailure) -> Self {
        let message = status.message().to_string();
        match http {
            StatusCode::INTERNAL_SERVER_ERROR => Self::internal(message),
            StatusCode::TOO_MANY_REQUESTS => Self::Rejected {
                code: ProblemCode::RateLimited,
                detail: Some(message),
                retry_after: Some(RESOURCE_EXHAUSTED_RETRY_AFTER),
            },
            // ~keep `Unimplemented` tells the client what it must change, for example the encoding.
            http if http.is_client_error() || http == StatusCode::NOT_IMPLEMENTED => {
                Self::from(Self::HandlerStatus(http).to_problem().with_detail(message))
            }
            http => Self::CallFailed {
                status: http,
                source: message.into(),
            },
        }
    }
}

/// The HTTP status that describes a gRPC status to the hooks and the logs.
fn grpc_status_to_http(code: Code) -> StatusCode {
    match code {
        Code::Ok => StatusCode::OK,
        // ~keep 499 has no name, but every number from 100 to 999 is a valid status.
        Code::Cancelled => StatusCode::from_u16(499).unwrap_or(StatusCode::BAD_REQUEST),
        Code::InvalidArgument | Code::FailedPrecondition | Code::OutOfRange => StatusCode::BAD_REQUEST,
        Code::DeadlineExceeded => StatusCode::GATEWAY_TIMEOUT,
        Code::NotFound => StatusCode::NOT_FOUND,
        Code::AlreadyExists | Code::Aborted => StatusCode::CONFLICT,
        Code::PermissionDenied => StatusCode::FORBIDDEN,
        Code::ResourceExhausted => StatusCode::TOO_MANY_REQUESTS,
        Code::Unimplemented => StatusCode::NOT_IMPLEMENTED,
        Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        Code::Unauthenticated => StatusCode::UNAUTHORIZED,
        Code::Unknown | Code::Internal | Code::DataLoss => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// Answer a call with the method that its path names.
///
/// The messages of a client stream are read when the handler asks for them, and those of a response are sent as the
/// handler yields them.
///
/// # Errors
///
/// Returns the failure of a call whose response has not started. A later one is in the trailers of the response.
pub async fn route_grpc_request(
    registry: Arc<GrpcRegistry>,
    config: &GrpcConfig,
    request: Request<Body>,
) -> Result<Response<Body>, GrpcFailure> {
    // ~keep To the hooks, a call that names no method is a mistake of the client and not a failure of the server.
    let no_method = |http, message: String| GrpcFailure {
        http,
        status: Status::unimplemented(message),
    };
    let (service_name, method_name) = parse_grpc_path(request.uri().path())
        .map_err(|status| no_method(StatusCode::BAD_REQUEST, status.message().to_string()))?;
    let Some((handler, mode)) = registry.get(&service_name, &method_name) else {
        let message = if registry.contains_service(&service_name) {
            format!("Method not found: {service_name}/{method_name}")
        } else {
            format!("Service not found: {service_name}")
        };
        return Err(no_method(StatusCode::NOT_FOUND, message));
    };

    let (parts, body) = request.into_parts();
    let encoding = parts
        .headers
        .get("grpc-encoding")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let call = Call {
        service_name,
        method_name,
        metadata: MetadataMap::from_headers(parts.headers),
        body,
        encoding,
    };

    let (metadata, messages) = match mode {
        RpcMode::Unary => {
            let response = handler.call(call.into_message(config).await?).await?;
            (response.metadata, single_message_stream(response.payload))
        }
        RpcMode::ClientStreaming => {
            let response = handler.call_client_stream(call.into_stream(config)?).await?;
            (response.metadata, single_message_stream(response.payload))
        }
        RpcMode::ServerStreaming => {
            let messages = handler.call_server_stream(call.into_message(config).await?).await?;
            let messages = limit_message_stream(messages, config.max_stream_response_bytes);
            (MetadataMap::new(), messages)
        }
        RpcMode::BidirectionalStreaming => {
            let messages = handler.call_bidi_stream(call.into_stream(config)?).await?;
            let messages = limit_message_stream(messages, config.max_stream_response_bytes);
            (MetadataMap::new(), messages)
        }
    };
    Ok(message_response(metadata, messages))
}

/// A call whose request body is not read yet.
struct Call {
    service_name: String,
    method_name: String,
    metadata: MetadataMap,
    body: Body,
    /// The header `grpc-encoding`
    encoding: Option<String>,
}

impl Call {
    /// Read a request that has one message.
    async fn into_message(self, config: &GrpcConfig) -> Result<GrpcRequestData, GrpcFailure> {
        let payload = read_unary_message(
            self.body,
            config.max_message_size,
            self.encoding.as_deref(),
            config.enable_compression,
        )
        .await
        .map_err(message_failure)?;
        Ok(GrpcRequestData {
            service_name: self.service_name,
            method_name: self.method_name,
            payload,
            metadata: self.metadata,
        })
    }

    /// Let the handler read the messages of the request.
    fn into_stream(self, config: &GrpcConfig) -> Result<StreamingRequest, GrpcFailure> {
        let message_stream = parse_grpc_client_stream(
            self.body,
            config.max_message_size,
            self.encoding.as_deref(),
            config.enable_compression,
        )?;
        Ok(StreamingRequest {
            service_name: self.service_name,
            method_name: self.method_name,
            message_stream,
            metadata: self.metadata,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grpc::framing::{encode_grpc_message, read_unary_message};
    use crate::grpc::handler::{GrpcHandler, GrpcHandlerResult, GrpcResponseData};
    use crate::grpc::streaming::MessageStream;
    use bytes::Bytes;
    use flate2::{Compression, write::GzEncoder};
    use futures_util::StreamExt;
    use http_body_util::BodyExt;
    use std::future::Future;
    use std::io::Write;
    use std::pin::Pin;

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
            let error = Error::from(GrpcFailure {
                http: status,
                status: Status::unknown("what to change"),
            });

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

    #[test]
    fn a_request_timeout_of_zero_is_an_error() {
        let config = GrpcConfig {
            request_timeout: Some(0),
            ..GrpcConfig::default()
        };

        let error = GrpcServices::new(vec![(service("shop.Orders"), config)])
            .err()
            .expect("every call would fail");

        assert_eq!(error.to_string(), "grpc.request_timeout: it must be greater than 0");
    }

    #[test]
    fn an_answer_of_the_server_has_the_code_of_its_status() {
        for (error, code, message) in [
            (
                Error::Timeout {
                    after: Duration::from_secs(1),
                },
                Code::DeadlineExceeded,
                "The request did not complete within the time limit",
            ),
            (
                Error::Forbidden {
                    detail: "not your order".to_string(),
                },
                Code::PermissionDenied,
                "not your order",
            ),
            (
                Error::PayloadTooLarge { limit: 8 },
                Code::ResourceExhausted,
                "The request body exceeds the limit of 8 bytes",
            ),
        ] {
            let status = status_of_answer(&error.into_axum());

            assert_eq!((status.code(), status.message()), (code, message));
        }

        let status = status_of_answer(&Error::internal("secret-marker").into_axum());
        assert_eq!(status.code(), Code::Internal);
        assert!(!status.message().contains("secret-marker"), "{status:?}");
    }

    #[test]
    fn an_answer_of_a_hook_has_the_code_of_its_status() {
        for (http, code) in [
            (StatusCode::OK, Code::Unknown),
            (StatusCode::UNAUTHORIZED, Code::Unauthenticated),
            (StatusCode::REQUEST_TIMEOUT, Code::DeadlineExceeded),
            (StatusCode::GATEWAY_TIMEOUT, Code::DeadlineExceeded),
            (StatusCode::TOO_MANY_REQUESTS, Code::ResourceExhausted),
            (StatusCode::SERVICE_UNAVAILABLE, Code::Unavailable),
            (StatusCode::IM_A_TEAPOT, Code::Unknown),
        ] {
            let mut response = Response::new(Body::empty());
            *response.status_mut() = http;

            let status = status_of_answer(&response);

            assert_eq!(status.code(), code, "{http}");
            assert!(!status.message().is_empty(), "{http}");
        }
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

        fn service_name(&self) -> &'static str {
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

            fn service_name(&self) -> &'static str {
                "test.MixedService"
            }
        }

        struct MixedStreamHandler;

        impl GrpcHandler for MixedStreamHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use server streaming")) })
            }

            fn service_name(&self) -> &'static str {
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
        assert!(unary_response.headers().get("grpc-status").is_none());
        let unary_body = unary_response.into_body().collect().await.unwrap();
        assert_eq!(unary_body.trailers().expect("grpc trailers")["grpc-status"], "0");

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

        let GrpcFailure { http, status } = result.unwrap_err();
        assert_eq!(http, StatusCode::NOT_FOUND);
        assert_eq!(status.code(), Code::Unimplemented);
        assert!(status.message().contains("Service not found"));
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

        let GrpcFailure { http, status } = result.unwrap_err();
        assert_eq!(http, StatusCode::NOT_FOUND);
        assert_eq!(status.code(), Code::Unimplemented);
        assert!(status.message().contains("Method not found"));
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

        let GrpcFailure { http, status } = result.unwrap_err();
        assert_eq!(http, StatusCode::BAD_REQUEST);
        assert_eq!(status.code(), Code::Unimplemented);
    }

    #[test]
    fn test_is_grpc_request_true() {
        let request = Request::builder()
            .header("content-type", "application/grpc")
            .body(Body::empty())
            .unwrap();

        assert!(is_grpc(request.headers()));
    }

    #[test]
    fn test_is_grpc_request_with_subtype() {
        let request = Request::builder()
            .header("content-type", "application/grpc+proto")
            .body(Body::empty())
            .unwrap();

        assert!(is_grpc(request.headers()));
    }

    #[test]
    fn test_is_grpc_request_false() {
        let request = Request::builder()
            .header("content-type", "application/json")
            .body(Body::empty())
            .unwrap();

        assert!(!is_grpc(request.headers()));
    }

    #[test]
    fn test_is_grpc_request_no_content_type() {
        let request = Request::builder().body(Body::empty()).unwrap();

        assert!(!is_grpc(request.headers()));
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

        let config = GrpcConfig {
            max_message_size: 100,
            ..GrpcConfig::default()
        };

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

        let config = GrpcConfig {
            max_message_size: 10,
            ..GrpcConfig::default()
        };

        let large_payload = vec![b'x'; 1000];
        let framed_payload = encode_grpc_message(Bytes::from(large_payload)).unwrap();
        let request = Request::builder()
            .uri("/test.EchoService/Echo")
            .header("content-type", "application/grpc")
            .body(Body::from(framed_payload))
            .unwrap();

        let result = route_grpc_request(registry, &config, request).await;
        assert!(result.is_err());

        let GrpcFailure { http, status } = result.unwrap_err();
        assert_eq!(http, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(status.code(), Code::ResourceExhausted);
        assert!(status.message().contains("Message size 1000 exceeds"));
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
                assert!(failure.status.message().contains(cause), "{:?}", failure.status);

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

            fn service_name(&self) -> &'static str {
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

            fn service_name(&self) -> &'static str {
                "test.ClientStreamService"
            }

            fn call_client_stream(
                &self,
                mut request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async move {
                    assert!(request.metadata.get("x-request-id").is_some());

                    let mut first = None;
                    if let Some(item) = request.message_stream.next().await {
                        first = Some(item?);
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
        assert!(
            response.headers().get("grpc-status").is_none(),
            "a client takes a response with this header for one without a message"
        );
        assert_eq!(response.headers().get("x-response-id").unwrap(), "resp-123");

        let body = response.into_body().collect().await.unwrap();
        assert_eq!(body.trailers().expect("grpc trailers")["grpc-status"], "0");
        let body = body.to_bytes();
        let payload = read_unary_message(Body::from(body), 1024, None, true).await.unwrap();
        assert_eq!(payload, Bytes::from_static(b"hello"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_bidi_streaming_success() {
        struct BidiHandler;

        impl GrpcHandler for BidiHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use bidi streaming")) })
            }

            fn service_name(&self) -> &'static str {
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

            fn service_name(&self) -> &'static str {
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
        assert_eq!(err.http, StatusCode::NOT_IMPLEMENTED);
        assert!(err.status.message().contains("Unsupported grpc-encoding"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_missing_encoding_header_maps_to_400() {
        struct ReadingHandler;

        impl GrpcHandler for ReadingHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("not used")) })
            }

            fn service_name(&self) -> &'static str {
                "test.BadClientStreamService"
            }

            fn call_client_stream(
                &self,
                mut request: StreamingRequest,
            ) -> Pin<Box<dyn Future<Output = Result<GrpcResponseData, tonic::Status>> + Send>> {
                Box::pin(async move {
                    let payload = request.message_stream.next().await.expect("a message")?;
                    Ok(GrpcResponseData {
                        payload,
                        metadata: MetadataMap::new(),
                    })
                })
            }
        }

        let mut registry = GrpcRegistry::new();
        registry.register_service(
            "test.BadClientStreamService",
            Arc::new(ReadingHandler),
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
        assert_eq!(err.http, StatusCode::BAD_REQUEST);
        assert!(err.status.message().contains("missing grpc-encoding"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_gzip_success() {
        struct ClientStreamHandler;

        impl GrpcHandler for ClientStreamHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("Use client streaming")) })
            }

            fn service_name(&self) -> &'static str {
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
        frame.extend_from_slice(
            &u32::try_from(compressed_payload.len())
                .expect("a short frame")
                .to_be_bytes(),
        );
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
        let payload = read_unary_message(Body::from(body), 1024, None, true).await.unwrap();
        assert_eq!(payload, Bytes::from_static(b"hello"));
    }

    #[tokio::test]
    async fn test_route_grpc_request_client_streaming_gzip_when_compression_disabled_maps_to_501() {
        struct NeverCalledHandler;

        impl GrpcHandler for NeverCalledHandler {
            fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send>> {
                Box::pin(async { Err(tonic::Status::unimplemented("not used")) })
            }

            fn service_name(&self) -> &'static str {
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
        let config = GrpcConfig {
            enable_compression: false,
            ..GrpcConfig::default()
        };

        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"hello").unwrap();
        let compressed_payload = encoder.finish().unwrap();

        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(
            &u32::try_from(compressed_payload.len())
                .expect("a short frame")
                .to_be_bytes(),
        );
        frame.extend_from_slice(&compressed_payload);

        let request = Request::builder()
            .uri("/test.DisabledCompressionService/ClientStream")
            .header("content-type", "application/grpc")
            .header("grpc-encoding", "gzip")
            .body(Body::from(frame))
            .unwrap();

        let err = route_grpc_request(registry, &config, request).await.unwrap_err();
        assert_eq!(err.http, StatusCode::NOT_IMPLEMENTED);
        assert!(err.status.message().contains("disabled"));
    }
}
