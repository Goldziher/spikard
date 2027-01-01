//! The messages of a gRPC call on the wire.
//!
//! A message has a header of five bytes: a flag that says whether the message is compressed, and its length as a
//! big-endian `u32`. The messages of a request do not have to match the frames of its body.

use bytes::{Buf, BufMut, Bytes, BytesMut};
use flate2::read::GzDecoder;
use futures_util::{StreamExt, stream};
use http_body_util::{BodyExt, LengthLimitError};
use std::io::Read;
use tonic::Status;

use super::streaming::MessageStream;

/// Size of the gRPC message header in bytes.
pub const GRPC_MESSAGE_HEADER_LEN: usize = 5;

/// Read the only message of a unary or server-streaming request.
///
/// # Errors
///
/// Returns the status of [`parse_grpc_client_stream`], and `INVALID_ARGUMENT` for a request with no message or with
/// anything after the first one, which is not read as a message.
pub async fn read_unary_message(
    body: axum::body::Body,
    max_message_size: usize,
    grpc_encoding: Option<&str>,
    compression_enabled: bool,
) -> Result<Bytes, Status> {
    let mut messages = MessageReader::new(body, max_message_size, grpc_encoding, compression_enabled)?;
    let Some(message) = messages.read().await? else {
        return Err(Status::invalid_argument(
            "The request must contain one message, got none",
        ));
    };
    if !messages.is_at_end().await? {
        return Err(Status::invalid_argument(
            "The request must contain exactly one message, got more",
        ));
    }
    Ok(message)
}

/// Encodes a protobuf payload into a single gRPC message frame.
///
/// # Errors
///
/// Returns `RESOURCE_EXHAUSTED` when the payload is longer than a frame can declare.
#[allow(
    clippy::needless_pass_by_value,
    reason = "passed to `and_then` as a function, which gives it the value"
)]
pub fn encode_grpc_message(payload: Bytes) -> Result<Bytes, Status> {
    let message_length = u32::try_from(payload.len())
        .map_err(|_| Status::resource_exhausted("gRPC message exceeds 4GB frame length limit"))?;

    let mut framed = BytesMut::with_capacity(GRPC_MESSAGE_HEADER_LEN + payload.len());
    framed.put_u8(0);
    framed.put_u32(message_length);
    framed.extend_from_slice(&payload);

    Ok(framed.freeze())
}

/// Read the messages of a request one by one, each when the handler asks for it.
///
/// The stream ends after its first error:
///
/// - `RESOURCE_EXHAUSTED` for a message over `max_message_size`, or a body over the limit of the server
/// - `INVALID_ARGUMENT` for an unknown flag, or a compressed message without a coding in `grpc-encoding`
/// - `INTERNAL` for a body that ends inside a message, or a message that cannot be decompressed
/// - `CANCELLED` for a body that cannot be read, because the client is gone
///
/// # Errors
///
/// Returns `UNIMPLEMENTED` when `grpc_encoding`, the value of the header `grpc-encoding`, is not supported.
pub fn parse_grpc_client_stream(
    body: axum::body::Body,
    max_message_size: usize,
    grpc_encoding: Option<&str>,
    compression_enabled: bool,
) -> Result<MessageStream, Status> {
    let messages = MessageReader::new(body, max_message_size, grpc_encoding, compression_enabled)?;
    let messages = stream::unfold(Some(messages), |messages| async move {
        let mut messages = messages?;
        match messages.read().await {
            Ok(Some(message)) => Some((Ok(message), Some(messages))),
            Ok(None) => None,
            Err(status) => Some((Err(status), None)),
        }
    });
    // ~keep An unfold panics when a handler polls it after its end.
    Ok(Box::pin(messages.fuse()))
}

/// What the header `grpc-encoding` says about the compressed messages.
#[derive(Debug, Clone, Copy)]
enum Coding {
    /// There is no header
    Missing,
    Identity,
    Gzip,
}

impl Coding {
    fn parse(grpc_encoding: Option<&str>, compression_enabled: bool) -> Result<Self, Status> {
        let Some(encoding) = grpc_encoding else {
            return Ok(Self::Missing);
        };
        match encoding.trim().to_ascii_lowercase().as_str() {
            "identity" => Ok(Self::Identity),
            "gzip" if compression_enabled => Ok(Self::Gzip),
            "gzip" => Err(Status::unimplemented(
                "gRPC message compression is disabled by server configuration",
            )),
            other => Err(Status::unimplemented(format!("Unsupported grpc-encoding '{other}'"))),
        }
    }
}

/// Takes messages out of a request body. It holds no more than one message and the rest of one body frame.
struct MessageReader {
    body: axum::body::Body,
    /// Received, but not yet returned
    buffer: BytesMut,
    max_message_size: usize,
    coding: Coding,
}

impl MessageReader {
    fn new(
        body: axum::body::Body,
        max_message_size: usize,
        grpc_encoding: Option<&str>,
        compression_enabled: bool,
    ) -> Result<Self, Status> {
        Ok(Self {
            body,
            buffer: BytesMut::new(),
            max_message_size,
            coding: Coding::parse(grpc_encoding, compression_enabled)?,
        })
    }

    /// The next message, or `None` at the end of the body.
    async fn read(&mut self) -> Result<Option<Bytes>, Status> {
        loop {
            if let Some(message) = self.take_message()? {
                return Ok(Some(message));
            }
            if !self.fill().await? {
                return if self.buffer.is_empty() {
                    Ok(None)
                } else {
                    Err(Status::internal("The request ended inside a gRPC message"))
                };
            }
        }
    }

    /// Whether nothing follows the messages that were read.
    async fn is_at_end(&mut self) -> Result<bool, Status> {
        while self.buffer.is_empty() {
            if !self.fill().await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Add the next frame of the body to the buffer. `false` at the end of the body.
    async fn fill(&mut self) -> Result<bool, Status> {
        match self.body.frame().await {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    self.buffer.extend_from_slice(&data);
                }
                Ok(true)
            }
            Some(Err(error)) => Err(unreadable(&error)),
            None => Ok(false),
        }
    }

    /// Take a message from the buffer, if all of it is there. Its header is checked before the message is complete.
    fn take_message(&mut self) -> Result<Option<Bytes>, Status> {
        let Some(&[flag, ref length @ ..]) = self.buffer.first_chunk::<GRPC_MESSAGE_HEADER_LEN>() else {
            return Ok(None);
        };
        if flag > 1 {
            return Err(Status::invalid_argument(format!(
                "Invalid gRPC compression flag: {flag}"
            )));
        }
        let length = usize::try_from(u32::from_be_bytes(*length)).unwrap_or(usize::MAX);
        if length > self.max_message_size {
            return Err(Status::resource_exhausted(format!(
                "Message size {length} exceeds maximum allowed size of {}",
                self.max_message_size
            )));
        }
        if self.buffer.len() - GRPC_MESSAGE_HEADER_LEN < length {
            return Ok(None);
        }

        self.buffer.advance(GRPC_MESSAGE_HEADER_LEN);
        let message = self.buffer.split_to(length);
        if flag == 0 {
            // ~keep A part of the buffer would keep all of it in memory for as long as the message lives.
            Ok(Some(Bytes::copy_from_slice(&message)))
        } else {
            self.decompress(&message).map(Some)
        }
    }

    fn decompress(&self, message: &[u8]) -> Result<Bytes, Status> {
        match self.coding {
            Coding::Gzip => {}
            Coding::Identity => {
                return Err(Status::invalid_argument(
                    "Compressed gRPC frame cannot use grpc-encoding=identity",
                ));
            }
            Coding::Missing => {
                return Err(Status::invalid_argument(
                    "Compressed gRPC message missing grpc-encoding header",
                ));
            }
        }

        let limit = u64::try_from(self.max_message_size).unwrap_or(u64::MAX);
        let mut decompressed = Vec::new();
        GzDecoder::new(message)
            .take(limit.saturating_add(1))
            .read_to_end(&mut decompressed)
            .map_err(|error| Status::internal(format!("Failed to decompress gzip gRPC frame: {error}")))?;
        if decompressed.len() > self.max_message_size {
            return Err(Status::resource_exhausted(format!(
                "Decompressed message exceeds maximum allowed size of {}",
                self.max_message_size
            )));
        }
        Ok(decompressed.into())
    }
}

fn unreadable(error: &axum::Error) -> Status {
    let is_too_large = std::iter::successors(std::error::Error::source(error), |&cause| cause.source())
        .any(<(dyn std::error::Error + 'static)>::is::<LengthLimitError>);
    if is_too_large {
        Status::resource_exhausted("The request body is larger than the limit of the server")
    } else {
        Status::cancelled("The request body could not be read to its end")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    /// The first item of the stream, or the error that prevents one.
    async fn first_message(
        body: Body,
        max_message_size: usize,
        grpc_encoding: Option<&str>,
        compression_enabled: bool,
    ) -> Result<Bytes, Status> {
        let mut messages = parse_grpc_client_stream(body, max_message_size, grpc_encoding, compression_enabled)?;
        messages.next().await.expect("the body is not empty")
    }

    #[tokio::test]
    async fn test_single_frame_parsing() {
        let frame = vec![0x00, 0x00, 0x00, 0x00, 0x05, b'h', b'e', b'l', b'l', b'o'];

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).unwrap();
        let msg = stream.next().await;

        assert!(msg.is_some());
        assert!(msg.unwrap().is_ok());
        let result = stream.next().await;
        assert!(result.is_none());
    }

    #[test]
    fn test_encode_grpc_message_adds_framing_header() {
        let framed = encode_grpc_message(Bytes::from_static(b"hello")).unwrap();

        assert_eq!(framed[0], 0x00);
        assert_eq!(&framed[1..5], &[0x00, 0x00, 0x00, 0x05]);
        assert_eq!(&framed[5..], b"hello");
    }

    #[tokio::test]
    async fn a_unary_request_has_exactly_one_message() {
        const MESSAGE: &[u8] = &[0x00, 0x00, 0x00, 0x00, 0x01, b'a'];

        let message = read_unary_message(Body::from(MESSAGE), 1024, None, true).await;
        assert_eq!(message.unwrap(), "a");

        for body in [Vec::new(), [MESSAGE, MESSAGE].concat()] {
            let err = read_unary_message(Body::from(body), 1024, None, true)
                .await
                .unwrap_err();
            assert_eq!(err.code(), tonic::Code::InvalidArgument);
        }
    }

    /// The second message cannot be decoded, so the status shows that nobody tried to.
    #[tokio::test]
    async fn a_unary_request_is_refused_at_its_second_message() {
        const BODY: &[u8] = &[0x00, 0x00, 0x00, 0x00, 0x01, b'a', 0x01, 0x00, 0x00, 0x00, 0x01, b'b'];
        let whole = Body::from(BODY);
        let split = Body::from_stream(stream::iter([
            Ok::<_, std::io::Error>(Bytes::from_static(&BODY[..6])),
            Ok(Bytes::from_static(&BODY[6..])),
        ]));

        for body in [whole, split] {
            let err = read_unary_message(body, 1024, Some("gzip"), true).await.unwrap_err();

            assert_eq!(err.code(), tonic::Code::InvalidArgument);
            assert!(err.message().contains("exactly one message"), "{}", err.message());
        }
    }

    #[tokio::test]
    async fn a_message_does_not_share_the_read_buffer() {
        const BODY: &[u8] = &[0x00, 0x00, 0x00, 0x00, 0x01, b'a', 0x00];
        let mut reader = MessageReader::new(Body::from(BODY), 1024, None, true).unwrap();

        let message = reader.read().await.unwrap().unwrap();

        assert_eq!(message, "a");
        assert!(message.is_unique());
        assert_eq!(reader.buffer, [0x00][..]);
    }

    fn gzip(payload: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(payload).unwrap();
        encoder.finish().unwrap()
    }

    /// The input ends before the end of the gzip data, so only a decoder that stops at the limit reports the size.
    #[test]
    fn decompression_stops_at_the_message_limit() {
        const LIMIT: usize = 1024;
        let compressed = gzip(&vec![b'x'; 1024 * LIMIT]);
        let truncated = &compressed[..compressed.len() - 8];
        let reader = MessageReader::new(Body::empty(), LIMIT, Some("gzip"), true).unwrap();

        let err = reader.decompress(truncated).unwrap_err();

        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
    }

    #[tokio::test]
    async fn a_compressed_message_can_have_the_size_of_the_limit() {
        let mut frame = encode_grpc_message(gzip(&[b'x'; 100]).into()).unwrap().to_vec();
        frame[0] = 1;

        let message = read_unary_message(Body::from(frame.clone()), 100, Some("gzip"), true).await;
        assert_eq!(message.unwrap().len(), 100);
        let err = read_unary_message(Body::from(frame), 99, Some("gzip"), true)
            .await
            .unwrap_err();
        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
    }

    #[tokio::test]
    async fn a_message_can_span_frames_and_a_frame_can_have_many_messages() {
        let body = Bytes::from(
            [
                encode_grpc_message(Bytes::from_static(b"first")).unwrap(),
                encode_grpc_message(Bytes::new()).unwrap(),
                encode_grpc_message(Bytes::from_static(b"last")).unwrap(),
            ]
            .concat(),
        );

        for size in 1..=body.len() {
            let whole = body.clone();
            let chunks = (0..whole.len())
                .step_by(size)
                .map(move |start| whole.slice(start..whole.len().min(start + size)));
            let body = Body::from_stream(stream::iter(chunks.map(Ok::<_, std::io::Error>)));
            let messages: Vec<_> = parse_grpc_client_stream(body, 1024, None, true)
                .unwrap()
                .collect()
                .await;
            let messages: Vec<_> = messages.into_iter().map(Result::unwrap).collect();

            assert_eq!(messages, ["first", "", "last"], "chunks of {size} bytes");
        }
    }

    #[tokio::test]
    async fn a_message_arrives_while_the_client_still_sends() {
        let (sender, chunks) = futures::channel::mpsc::unbounded::<Result<Bytes, std::io::Error>>();
        let mut messages = parse_grpc_client_stream(Body::from_stream(chunks), 1024, None, true).unwrap();
        assert!(futures_util::FutureExt::now_or_never(messages.next()).is_none());

        sender
            .unbounded_send(Ok(encode_grpc_message(Bytes::from_static(b"first")).unwrap()))
            .expect("the body is still read");

        assert_eq!(messages.next().await.unwrap().unwrap(), "first");
    }

    #[tokio::test]
    async fn a_stream_ends_after_its_first_error() {
        let mut body = encode_grpc_message(Bytes::from_static(b"first")).unwrap().to_vec();
        body.extend_from_slice(&[0x02, 0x00, 0x00, 0x00, 0x00]);
        body.extend_from_slice(&encode_grpc_message(Bytes::from_static(b"last")).unwrap());

        let mut messages = parse_grpc_client_stream(Body::from(body), 1024, None, true).unwrap();

        assert_eq!(messages.next().await.unwrap().unwrap(), "first");
        let err = messages.next().await.unwrap().unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
        assert!(messages.next().await.is_none());
        assert!(messages.next().await.is_none(), "a second poll after the end");
    }

    #[tokio::test]
    async fn an_invalid_later_message_ends_the_stream_with_its_error() {
        let mut body = encode_grpc_message(Bytes::from_static(b"ok")).unwrap().to_vec();
        body.extend_from_slice(&encode_grpc_message(Bytes::from_static(b"too long")).unwrap());
        body.extend_from_slice(&encode_grpc_message(Bytes::from_static(b"ok")).unwrap());

        let mut messages = parse_grpc_client_stream(Body::from(body), 4, None, true).unwrap();

        assert_eq!(messages.next().await.unwrap().unwrap(), "ok");
        let err = messages.next().await.unwrap().unwrap_err();
        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
        assert!(messages.next().await.is_none());
    }

    #[tokio::test]
    async fn the_end_of_a_stream_can_be_read_again() {
        let one_message = [0x00, 0x00, 0x00, 0x00, 0x01, b'a'];
        let invalid_second = [&one_message[..], &[0x02, 0x00, 0x00, 0x00, 0x00]].concat();
        for (body, count) in [(Vec::new(), 0), (one_message.to_vec(), 1), (invalid_second, 2)] {
            let mut stream = parse_grpc_client_stream(Body::from(body), 1024, None, true).unwrap();
            for _ in 0..count {
                assert!(stream.next().await.is_some());
            }
            assert!(stream.next().await.is_none());
            assert!(stream.next().await.is_none());
        }
    }

    #[tokio::test]
    async fn the_header_of_a_large_message_is_enough_to_refuse_it() {
        let header = Bytes::from_static(&[0x00, 0x00, 0x00, 0x04, 0x01]);
        let endless = stream::iter([Ok::<_, std::io::Error>(header)]).chain(stream::pending());

        let result = first_message(Body::from_stream(endless), 1024, None, true).await;

        assert_eq!(result.unwrap_err().code(), tonic::Code::ResourceExhausted);
    }

    #[tokio::test]
    async fn the_cause_of_an_unreadable_body_decides_the_status() {
        let limited = Body::new(http_body_util::Limited::new(Body::from(vec![0_u8; 64]), 8));
        let broken = Body::from_stream(stream::iter([Err::<Bytes, _>(std::io::Error::other("reset"))]));

        for (body, code) in [
            (limited, tonic::Code::ResourceExhausted),
            (broken, tonic::Code::Cancelled),
        ] {
            let status = first_message(body, 1024, None, true).await.unwrap_err();

            assert_eq!(status.code(), code, "{status:?}");
        }
    }

    #[tokio::test]
    async fn test_multiple_frames() {
        let mut frame = Vec::new();

        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x05]);
        frame.extend_from_slice(b"hello");

        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x05]);
        frame.extend_from_slice(b"world");

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).unwrap();

        let msg1 = stream.next().await;
        assert!(msg1.is_some());
        assert_eq!(msg1.unwrap().unwrap(), b"hello"[..]);

        let msg2 = stream.next().await;
        assert!(msg2.is_some());
        assert_eq!(msg2.unwrap().unwrap(), b"world"[..]);

        let msg3 = stream.next().await;
        assert!(msg3.is_none());
    }

    #[tokio::test]
    async fn test_empty_body() {
        let body = axum::body::Body::from(Vec::<u8>::new());
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).unwrap();

        let result = stream.next().await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_frame_size_at_limit() {
        let max_size = 10;
        let message = b"0123456789";

        let mut frame = Vec::new();
        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x0a]);
        frame.extend_from_slice(message);

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, max_size, None, true).unwrap();

        let msg = stream.next().await;
        assert!(msg.is_some());
        assert_eq!(msg.unwrap().unwrap(), message[..]);
    }

    #[tokio::test]
    async fn test_frame_exceeds_limit() {
        let max_size = 5;
        let message = b"toolong";

        let mut frame = Vec::new();
        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x07]);
        frame.extend_from_slice(message);

        let body = axum::body::Body::from(frame);
        let result = first_message(body, max_size, None, true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::ResourceExhausted);
        }
    }

    #[tokio::test]
    async fn test_incomplete_frame_header() {
        let frame = vec![0x00, 0x00, 0x00];

        let body = axum::body::Body::from(frame);
        let result = first_message(body, 1024, None, true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::Internal);
        }
    }

    #[tokio::test]
    async fn test_incomplete_frame_body() {
        let mut frame = Vec::new();
        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x0a]);
        frame.extend_from_slice(b"short");

        let body = axum::body::Body::from(frame);
        let result = first_message(body, 1024, None, true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::Internal);
        }
    }

    #[tokio::test]
    async fn test_compression_flag_set_with_missing_encoding_header() {
        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x05]);
        frame.extend_from_slice(b"hello");

        let body = axum::body::Body::from(frame);
        let result = first_message(body, 1024, None, true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::InvalidArgument);
        }
    }

    #[tokio::test]
    async fn test_compression_flag_set_with_unsupported_encoding() {
        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x05]);
        frame.extend_from_slice(b"hello");

        let body = axum::body::Body::from(frame);
        let result = first_message(body, 1024, Some("br"), true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::Unimplemented);
            assert!(status.message().contains("Unsupported grpc-encoding"));
        }
    }

    #[tokio::test]
    async fn test_compression_flag_set_when_compression_disabled() {
        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x05]);
        frame.extend_from_slice(b"hello");

        let body = axum::body::Body::from(frame);
        let result = first_message(body, 1024, Some("gzip"), false).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::Unimplemented);
            assert!(status.message().contains("disabled"));
        }
    }

    #[tokio::test]
    async fn test_compression_flag_set_with_gzip_encoding_decompresses_message() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"hello").unwrap();
        let compressed = encoder.finish().unwrap();

        let mut frame = Vec::new();
        frame.push(0x01);
        frame.extend_from_slice(&u32::try_from(compressed.len()).expect("a short frame").to_be_bytes());
        frame.extend_from_slice(&compressed);

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, Some("gzip"), true).unwrap();

        let msg = stream.next().await.unwrap().unwrap();
        assert_eq!(msg, Bytes::from_static(b"hello"));
        assert!(stream.next().await.is_none());
    }

    #[tokio::test]
    async fn test_large_message_length() {
        let message = b"x".repeat(1000);
        let mut frame = Vec::new();
        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x03, 0xe8]);
        frame.extend_from_slice(&message);

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 2000, None, true).unwrap();

        let msg = stream.next().await;
        assert!(msg.is_some());
        assert_eq!(msg.unwrap().unwrap().len(), 1000);
    }

    #[tokio::test]
    async fn test_zero_length_message() {
        let mut frame = Vec::new();
        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).unwrap();

        let msg = stream.next().await;
        assert!(msg.is_some());
        assert_eq!(msg.unwrap().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn test_multiple_frames_with_mixed_sizes() {
        let mut frame = Vec::new();

        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x03]);
        frame.extend_from_slice(b"abc");

        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x07]);
        frame.extend_from_slice(b"defghij");

        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);

        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
        frame.extend_from_slice(b"x");

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).unwrap();

        let msg1 = stream.next().await.unwrap().unwrap();
        assert_eq!(msg1, b"abc"[..]);

        let msg2 = stream.next().await.unwrap().unwrap();
        assert_eq!(msg2, b"defghij"[..]);

        let msg3 = stream.next().await.unwrap().unwrap();
        assert_eq!(msg3.len(), 0);

        let msg4 = stream.next().await.unwrap().unwrap();
        assert_eq!(msg4, b"x"[..]);

        let msg5 = stream.next().await;
        assert!(msg5.is_none());
    }

    #[test]
    fn test_big_endian_length_parsing() {
        let buffer = BytesMut::from(&[0x00, 0x00, 0x00, 0x01, 0x00][..]);

        let length_bytes = &buffer[1..5];
        let length = u32::from_be_bytes([length_bytes[0], length_bytes[1], length_bytes[2], length_bytes[3]]);

        assert_eq!(length, 256);
    }

    #[test]
    fn test_big_endian_max_value() {
        let buffer = BytesMut::from(&[0x00, 0xff, 0xff, 0xff, 0xff][..]);

        let length_bytes = &buffer[1..5];
        let length = u32::from_be_bytes([length_bytes[0], length_bytes[1], length_bytes[2], length_bytes[3]]);

        assert_eq!(length, u32::MAX);
    }

    #[tokio::test]
    async fn test_error_message_includes_size_info() {
        let max_size = 100;
        let message = b"x".repeat(150);

        let mut frame = Vec::new();
        frame.push(0x00);
        frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x96]);
        frame.extend_from_slice(&message);

        let body = axum::body::Body::from(frame);
        let result = first_message(body, max_size, None, true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert!(status.message().contains("150"));
            assert!(status.message().contains("100"));
        }
    }

    #[tokio::test]
    async fn test_stream_collects_all_messages() {
        let mut frame = Vec::new();

        for i in 0..10 {
            frame.push(0x00);
            frame.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
            frame.push(b'0' + u8::try_from(i).expect("a small index"));
        }

        let body = axum::body::Body::from(frame);
        let stream = parse_grpc_client_stream(body, 1024, None, true).unwrap();
        let messages: Vec<_> = futures_util::StreamExt::collect(stream).await;

        assert_eq!(messages.len(), 10);
        for (i, msg) in messages.iter().enumerate() {
            assert_eq!(msg.as_ref().unwrap()[0], b'0' + u8::try_from(i).expect("a small index"));
        }
    }
}
