//! The parts of a gRPC response: the messages, and the status after them.

use crate::grpc::framing::encode_grpc_message;
use crate::grpc::streaming::MessageStream;
use axum::body::Body;
use axum::http::header::{CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, Response, StatusCode};
use bytes::Bytes;
use futures_util::StreamExt;
use http_body::Frame;
use http_body_util::StreamBody;
use std::convert::Infallible;
use tonic::Status;
use tonic::metadata::MetadataMap;

/// The start of the content type of every gRPC request and response.
pub const GRPC_CONTENT_TYPE: &str = "application/grpc";

/// Headers that belong to the protocol, so the metadata of a handler cannot set them.
const RESERVED_HEADERS: [&str; 6] = [
    "content-length",
    "content-type",
    "te",
    "grpc-status",
    "grpc-message",
    "grpc-message-type",
];

/// Whether the content type is the one of gRPC, with or without the format of the messages.
///
/// gRPC-Web is another protocol, although its content type starts with the same text.
#[must_use]
pub fn is_grpc(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.as_bytes().split_at_checked(GRPC_CONTENT_TYPE.len()))
        .is_some_and(|(essence, rest)| {
            essence.eq_ignore_ascii_case(GRPC_CONTENT_TYPE.as_bytes())
                && matches!(rest.trim_ascii_start().first(), None | Some(b'+' | b';'))
        })
}

/// Answer with the metadata as headers, then the messages, then the status as trailers.
///
/// An error of the stream ends the response. The client has the messages before it, and gets its status.
#[must_use]
pub fn message_response(metadata: MetadataMap, messages: MessageStream) -> Response<Body> {
    let mut headers = metadata.into_headers();
    for name in RESERVED_HEADERS {
        headers.remove(name);
    }
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/grpc+proto"));

    let mut response = Response::new(grpc_stream_body(messages));
    *response.headers_mut() = headers;
    response
}

/// Turn `response` into one that has only a status: HTTP 200, no body, and the status in the headers.
///
/// The other headers and the extensions of `response` stay, such as the ID of the request.
#[must_use]
pub fn status_response(status: &Status, response: Response<Body>) -> Response<Body> {
    let (mut parts, _) = response.into_parts();
    parts.status = StatusCode::OK;
    add_status(status, &mut parts.headers);
    parts.headers.remove(CONTENT_LENGTH);
    parts.headers.remove(CONTENT_ENCODING);
    parts
        .headers
        .insert(CONTENT_TYPE, HeaderValue::from_static(GRPC_CONTENT_TYPE));
    Response::from_parts(parts, Body::empty())
}

fn grpc_stream_body(message_stream: MessageStream) -> Body {
    let frame_stream = futures_util::stream::unfold(
        GrpcFrameStreamState {
            stream: message_stream,
            finished: false,
        },
        |mut state| async move {
            if state.finished {
                return None;
            }

            let trailers = match state.stream.next().await {
                Some(message) => match message.and_then(encode_grpc_message) {
                    Ok(framed) => return Some((Ok::<Frame<Bytes>, Infallible>(Frame::data(framed)), state)),
                    Err(status) => grpc_status_trailers(&status),
                },
                None => grpc_success_trailers(),
            };
            state.finished = true;
            Some((Ok(Frame::trailers(trailers)), state))
        },
    );

    Body::new(StreamBody::new(frame_stream))
}

struct GrpcFrameStreamState {
    stream: MessageStream,
    finished: bool,
}

fn grpc_success_trailers() -> HeaderMap {
    let mut trailers = HeaderMap::new();
    trailers.insert("grpc-status", HeaderValue::from_static("0"));
    trailers.insert("grpc-message", HeaderValue::from_static("OK"));
    trailers
}

/// The trailers of a response that ends with `status`.
#[must_use]
pub fn grpc_status_trailers(status: &Status) -> HeaderMap {
    let mut trailers = HeaderMap::new();
    add_status(status, &mut trailers);
    trailers
}

/// Write the code, the percent-encoded message, the details and the metadata of a status.
fn add_status(status: &Status, headers: &mut HeaderMap) {
    // ~keep tonic writes the code before the parts that can be invalid, so the client always gets the code.
    if let Err(error) = status.add_header(headers) {
        tracing::warn!(%error, "a part of a gRPC status cannot be sent");
    }
}

/// Split the path of a call, `/<package>.<service>/<method>`, into the service and the method.
///
/// # Errors
///
/// Returns `UNIMPLEMENTED` for any other path, as for a method that does not exist.
pub fn parse_grpc_path(path: &str) -> Result<(String, String), Status> {
    match path.trim_start_matches('/').split_once('/') {
        Some((service, method)) if !service.is_empty() && !method.is_empty() && !method.contains('/') => {
            Ok((service.to_string(), method.to_string()))
        }
        _ => Err(Status::unimplemented(format!("Invalid gRPC path: {path}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grpc::streaming::single_message_stream;
    use http_body_util::BodyExt;

    #[test]
    fn only_the_content_type_of_grpc_is_a_grpc_call() {
        for (value, expected) in [
            ("application/grpc", true),
            ("application/grpc+proto", true),
            ("application/grpc; charset=utf-8", true),
            ("application/grpc ;v=1", true),
            ("Application/GRPC+Proto", true),
            ("application/grpc-web", false),
            ("application/grpc-web+proto", false),
            ("application/grpc-web-text", false),
            ("application/grpcfoo", false),
            ("application/grp", false),
            ("application/json", false),
        ] {
            let headers = HeaderMap::from_iter([(CONTENT_TYPE, HeaderValue::from_static(value))]);

            assert_eq!(is_grpc(&headers), expected, "{value}");
        }
        assert!(!is_grpc(&HeaderMap::new()));
    }

    #[test]
    fn a_path_has_a_service_and_a_method() {
        assert_eq!(
            parse_grpc_path("/shop.v1.Orders/Get").expect("a valid path"),
            ("shop.v1.Orders".to_string(), "Get".to_string())
        );
        for path in [
            "",
            "/",
            "/shop.Orders",
            "/shop.Orders/",
            "//Get",
            "/shop.Orders/Get/All",
        ] {
            let status = parse_grpc_path(path).expect_err(path);
            assert_eq!(status.code(), tonic::Code::Unimplemented, "{path}");
        }
    }

    #[tokio::test]
    async fn the_metadata_of_a_handler_cannot_replace_the_headers_of_the_protocol() {
        let mut headers = HeaderMap::new();
        headers.insert("grpc-status", HeaderValue::from_static("0"));
        headers.insert("content-length", HeaderValue::from_static("1"));
        headers.insert("content-type", HeaderValue::from_static("text/plain"));
        headers.append("x-shard", HeaderValue::from_static("a"));
        headers.append("x-shard", HeaderValue::from_static("b"));

        let response = message_response(
            MetadataMap::from_headers(headers),
            single_message_stream(Bytes::from_static(b"message")),
        );

        assert_eq!(response.headers().len(), 3, "{:?}", response.headers());
        assert_eq!(response.headers()["content-type"], "application/grpc+proto");
        assert_eq!(response.headers().get_all("x-shard").iter().count(), 2);
        let body = response.into_body().collect().await.expect("the body reads");
        assert_eq!(body.trailers().expect("trailers")["grpc-status"], "0");
    }

    #[test]
    fn a_status_is_sent_in_the_headers_with_its_text_encoded() {
        let status = Status::failed_precondition("50% paid\n\u{e9}");
        let mut refused = Response::new(Body::from("{}"));
        *refused.status_mut() = StatusCode::BAD_REQUEST;
        for (name, value) in [
            ("content-length", "2"),
            ("content-encoding", "gzip"),
            ("content-type", "text/plain"),
            ("x-id", "7"),
        ] {
            refused.headers_mut().insert(name, HeaderValue::from_static(value));
        }

        let response = status_response(&status, refused);

        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(headers.len(), 4, "{headers:?}");
        assert_eq!(headers["content-type"], "application/grpc");
        assert_eq!(headers["grpc-status"], "9");
        assert_eq!(headers["grpc-message"], "50%25%20paid%0A%C3%A9");
        assert_eq!(headers["x-id"], "7");
        assert!(http_body::Body::is_end_stream(response.body()));
    }
}
