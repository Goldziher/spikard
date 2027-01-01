//! A handler of an `App` can answer with each body kind, and a stream is not buffered.

use axum::body::{Body, Bytes, HttpBody as _};
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use serde_json::json;
use spikard::{App, ByteStream, EventStream, HttpResponse, RequestContext, SseEvent, get};
use std::future::poll_fn;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;

/// A router whose `GET /body` answers once with `response`. A stream can be sent once only.
fn router_of(response: HttpResponse) -> axum::Router {
    let response = Arc::new(Mutex::new(Some(response)));
    let mut app = App::new();
    app.route(get("/body"), move |_ctx: RequestContext| {
        let response = response.lock().expect("response").take();
        async move { Ok(response.expect("one request")) }
    })
    .expect("route");
    app.into_router().expect("router")
}

async fn answer(response: HttpResponse) -> axum::response::Response {
    let request = Request::get("/body").body(Body::empty()).expect("request");
    router_of(response).oneshot(request).await.expect("response")
}

/// The next chunk of `body`, or `None` at its end. A body that holds its chunks back fails the test.
async fn next_chunk(body: &mut Body) -> Option<Bytes> {
    let frame = poll_fn(|context| Pin::new(&mut *body).poll_frame(context));
    let frame = tokio::time::timeout(Duration::from_secs(5), frame)
        .await
        .expect("the chunk arrives while the producer is still open")?;
    Some(frame.expect("frame").into_data().expect("data frame"))
}

#[tokio::test]
async fn each_body_kind_has_its_status_content_type_and_body() {
    let (chunks, stream) = ByteStream::channel(NonZeroUsize::MIN.saturating_add(1));
    chunks.try_send(Bytes::from_static(b"one,")).expect("room");
    chunks.try_send(Bytes::from_static(b"two")).expect("room");
    drop(chunks);
    let (events, event_stream) = EventStream::channel(NonZeroUsize::MIN);
    events.try_send(SseEvent::new(json!({"count": 1}))).expect("room");
    drop(events);

    let cases = [
        (
            HttpResponse::json(json!({"id": 1})).with_status(StatusCode::CREATED),
            StatusCode::CREATED,
            "application/json",
            "{\"id\":1}",
        ),
        (
            HttpResponse::bytes(&b"raw"[..]),
            StatusCode::OK,
            "application/octet-stream",
            "raw",
        ),
        (
            HttpResponse::text("hi").with_status(StatusCode::ACCEPTED),
            StatusCode::ACCEPTED,
            "text/plain; charset=utf-8",
            "hi",
        ),
        (
            HttpResponse::stream(stream),
            StatusCode::OK,
            "application/octet-stream",
            "one,two",
        ),
        (
            HttpResponse::events(event_stream),
            StatusCode::OK,
            "text/event-stream",
            "data: {\"count\":1}\n\n",
        ),
    ];

    for (response, status, content_type, expected) in cases {
        let response = answer(response).await;

        assert_eq!(response.status(), status, "{content_type}");
        assert_eq!(response.headers()[CONTENT_TYPE], content_type);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(body, expected, "{content_type}");
    }
}

#[tokio::test]
async fn a_byte_stream_sends_its_first_chunk_before_the_producer_finishes() {
    let (chunks, stream) = ByteStream::channel(NonZeroUsize::MIN);
    let mut body = answer(HttpResponse::stream(stream)).await.into_body();

    chunks.send(Bytes::from_static(b"first")).await.expect("open");
    // ~keep The sender is still open here, so a buffered body could not yield anything.
    assert_eq!(next_chunk(&mut body).await.expect("first chunk"), "first");

    chunks.send(Bytes::from_static(b"second")).await.expect("open");
    drop(chunks);
    assert_eq!(next_chunk(&mut body).await.expect("second chunk"), "second");
    assert!(next_chunk(&mut body).await.is_none());
}
