//! The `on_response` hooks for a response that step 13 did not make.
//!
//! Step 13 belongs to a handler route. Static files, documents, streams, handshakes, the JSON-RPC endpoint, attached
//! routers, gRPC calls and the answers for an unknown route have no such step, so step 7 runs the hooks for them.

use super::hooks::is_failure;
use crate::error::FailureInfo;
use crate::lifecycle::ResponseHook;
use crate::response::into_axum;
use crate::server::pipeline::run_on_response;
use crate::{ByteStream, HttpResponse, RequestData, ResponseBody, StreamError};
use axum::body::{Body, HttpBody};
use axum::http::HeaderMap;
use axum::http::header::{CONTENT_ENCODING, CONTENT_LENGTH};
use axum::response::Response;
use futures::StreamExt;
use http_body::Frame;
use http_body_util::{BodyExt, BodyStream};
use std::future::ready;
use std::sync::{Arc, Mutex, PoisonError};

/// Marks a response that went through the `on_response` hooks in step 13.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ResponseHooksRan;

/// The trailers of a body, from the moment when its last chunk was read. A hook sees only the chunks.
type Trailers = Arc<Mutex<Option<HeaderMap>>>;

/// Run the hooks, unless they ran already or the response reports a failure.
///
/// The hooks receive a body as a stream, whatever its size is. The version, the extensions and the trailers of the
/// response stay. A hook that replaces the body does not have to correct its length and its content coding;
/// one that wraps the stream and changes the data does.
pub(super) async fn run(hooks: &[Arc<dyn ResponseHook>], mut response: Response, request: &RequestData) -> Response {
    let ran = response.extensions_mut().remove::<ResponseHooksRan>().is_some();
    let failed = response
        .extensions()
        .get::<FailureInfo>()
        .is_some_and(|FailureInfo(error)| is_failure(error));
    if hooks.is_empty() || ran || failed {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let has_body = !body.is_end_stream();
    // ~keep The size of a stream is not known, so axum cannot add the length to the response any more.
    if has_body && let Some(length) = body.size_hint().exact() {
        parts.headers.entry(CONTENT_LENGTH).or_insert_with(|| length.into());
    }
    let described = [CONTENT_LENGTH, CONTENT_ENCODING].map(|name| {
        let value = parts.headers.get(&name).cloned();
        (name, value)
    });
    let trailers = Trailers::default();
    let body = if has_body {
        ResponseBody::Stream(chunks_of(body, &trailers))
    } else {
        ResponseBody::Empty
    };
    let mut received = HttpResponse::new(parts.status).with_body(body);
    *received.headers_mut() = parts.headers;

    let mut answered = match run_on_response(hooks, received, request).await {
        Ok(answered) => answered,
        Err(error) => return error.into_axum(),
    };

    // ~keep The stream of the body has the other handle, so a single one means that a hook dropped the body.
    let is_replaced = has_body && Arc::strong_count(&trailers) == 1;
    if is_replaced {
        for (name, value) in described {
            if answered.headers().get(&name) == value.as_ref() {
                answered.headers_mut().remove(&name);
            }
        }
    }

    let mut response = into_axum(answered);
    if has_body && !is_replaced {
        response = response.map(|body| {
            Body::new(body.with_trailers(async move {
                let received = trailers.lock().unwrap_or_else(PoisonError::into_inner).take();
                received.map(Ok)
            }))
        });
    }
    *response.version_mut() = parts.version;
    response.extensions_mut().extend(parts.extensions);
    response
}

/// The data of a body as a stream. Its trailers go to `trailers`.
fn chunks_of(body: Body, trailers: &Trailers) -> ByteStream {
    let trailers = Arc::clone(trailers);
    let chunks = BodyStream::new(body).filter_map(move |frame| {
        ready(match frame.map(Frame::into_data) {
            Ok(Ok(data)) => Some(Ok(data)),
            Ok(Err(frame)) => {
                if let Ok(received) = frame.into_trailers() {
                    *trailers.lock().unwrap_or_else(PoisonError::into_inner) = Some(received);
                }
                None
            }
            Err(error) => Some(Err(StreamError::from_source(error))),
        })
    });
    ByteStream::from_boxed(Box::pin(chunks))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::lifecycle::{HookError, response_hook};
    use axum::http::{HeaderValue, StatusCode, Version};
    use axum::response::IntoResponse;
    use bytes::Bytes;

    /// Marks an extension that must survive the hooks.
    #[derive(Debug, Clone, PartialEq)]
    struct Kept;

    /// Appends the header `x-signed` each time it runs.
    fn sign() -> Arc<dyn ResponseHook> {
        response_hook("sign", |mut response| async move {
            response
                .headers_mut()
                .append("x-signed", HeaderValue::from_static("yes"));
            Ok(response)
        })
    }

    fn signatures(response: &Response) -> usize {
        response.headers().get_all("x-signed").iter().count()
    }

    #[tokio::test]
    async fn the_hooks_run_once_and_not_for_a_failure() {
        let marked = || {
            let mut response = StatusCode::OK.into_response();
            response.extensions_mut().insert(ResponseHooksRan);
            response
        };
        let cases: [(&str, Response, usize); 7] = [
            ("a success", StatusCode::OK.into_response(), 1),
            ("a 5xx of a service", StatusCode::BAD_GATEWAY.into_response(), 1),
            ("an unknown route", Error::RouteNotFound.into_axum(), 1),
            (
                "a refused handshake",
                Error::HandlerStatus(StatusCode::UPGRADE_REQUIRED).into_axum(),
                1,
            ),
            ("a handler route", marked(), 0),
            ("a failure", Error::internal("no database").into_axum(), 0),
            (
                "a refused request",
                Error::Validation { errors: Vec::new() }.into_axum(),
                0,
            ),
        ];

        for (name, response, expected) in cases {
            let status = response.status();

            let response = run(&[sign()], response, &RequestData::default()).await;

            assert_eq!(response.status(), status, "{name}");
            assert_eq!(signatures(&response), expected, "{name}");
            assert!(response.extensions().get::<ResponseHooksRan>().is_none(), "{name}");
        }
    }

    #[tokio::test]
    async fn the_body_stays_a_stream_and_keeps_its_trailers() {
        let (sender, stream) = ByteStream::channel(std::num::NonZeroUsize::MIN);
        let body = Body::from_stream(stream.into_boxed());
        let trailers = HeaderMap::from_iter([("grpc-status".parse().expect("a name"), HeaderValue::from_static("0"))]);
        let body = Body::new(body.with_trailers(ready(Some(Ok(trailers)))));
        let mut response = Response::new(body);
        *response.version_mut() = Version::HTTP_2;
        response.extensions_mut().insert(Kept);

        let response = run(&[sign()], response, &RequestData::default()).await;

        assert_eq!(signatures(&response), 1);
        assert_eq!(response.version(), Version::HTTP_2);
        assert_eq!(response.extensions().get(), Some(&Kept));
        sender
            .send(Bytes::from_static(b"late"))
            .await
            .expect("nothing read the body yet");
        drop(sender);
        let collected = response.into_body().collect().await.expect("the body reads");
        assert_eq!(collected.trailers().expect("the trailers")["grpc-status"], "0");
        assert_eq!(collected.to_bytes(), "late");
    }

    #[tokio::test]
    async fn a_new_body_loses_the_length_and_the_coding_of_the_old_one() {
        let response = || {
            let headers = [("content-length", "4"), ("content-encoding", "gzip"), ("x-other", "1")];
            (headers, "body").into_response()
        };
        let replace = response_hook("replace", |response: HttpResponse| async move {
            Ok(response.with_body(ResponseBody::Text("another body".to_string())))
        });

        let kept = run(&[sign()], response(), &RequestData::default()).await;
        let replaced = run(&[replace], response(), &RequestData::default()).await;
        let measured = run(&[sign()], "body".into_response(), &RequestData::default()).await;

        assert_eq!(measured.headers()[CONTENT_LENGTH], "4");
        assert_eq!(kept.headers()[CONTENT_LENGTH], "4");
        assert_eq!(kept.headers()[CONTENT_ENCODING], "gzip");
        assert!(!replaced.headers().contains_key(CONTENT_LENGTH));
        assert!(!replaced.headers().contains_key(CONTENT_ENCODING));
        assert_eq!(replaced.headers()["x-other"], "1");
        for (response, expected) in [(kept, "body"), (replaced, "another body")] {
            let body = response.into_body().collect().await.expect("the body reads").to_bytes();
            assert_eq!(body, expected);
        }
    }

    #[tokio::test]
    async fn an_empty_body_stays_empty() {
        let mut response = StatusCode::SWITCHING_PROTOCOLS.into_response();
        response
            .headers_mut()
            .insert("upgrade", HeaderValue::from_static("websocket"));
        response.extensions_mut().insert(Kept);
        let is_empty = response_hook("empty", |response: HttpResponse| async move {
            match response.body() {
                ResponseBody::Empty => Ok(response),
                _ => Err(HookError::new("there is a body")),
            }
        });

        let response = run(&[is_empty], response, &RequestData::default()).await;

        assert_eq!(response.status(), StatusCode::SWITCHING_PROTOCOLS);
        assert_eq!(response.headers()["upgrade"], "websocket");
        assert_eq!(response.extensions().get(), Some(&Kept));
        assert!(response.body().is_end_stream());
    }

    #[tokio::test]
    async fn a_failing_hook_is_a_failure() {
        let broken = response_hook("broken", |_response| async { Err(HookError::new("no key")) });

        let response = run(&[broken], "body".into_response(), &RequestData::default()).await;

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(response.extensions().get::<FailureInfo>().is_some());
    }
}
