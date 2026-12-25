//! HTTP/2 gRPC frame parsing for client streaming support
//!
//! This module provides parsing of gRPC messages from HTTP/2 request bodies.
//! gRPC frames are structured according to RFC 9109 (gRPC over HTTP/2):
//!
//! ```text
//! +----------+----------+-+-+-+-+-+-+-+-+
//! |Compression|          Length        |
//! | Flags (1) |        (4 bytes)       |
//! +----------+----------+-+-+-+-+-+-+-+-+-+-+
//! |                                     |
//! |      Serialized Message (N bytes)  |
//! |                                     |
//! +-------------------------------------+
//! ```
//!
//! The compression flag indicates whether the message is compressed (1 = compressed, 0 = uncompressed).
//! The length is encoded as a big-endian u32, indicating the size of the message bytes.
//!
//! # Protocol Details
//!
//! - **Compression Flag**: 1 byte, value 0 or 1
//! - **Message Length**: 4 bytes, big-endian u32, maximum 4GB
//! - **Message Data**: N bytes, where N is the length from the header
//!
//! # Stream Processing
//!
//! The parser processes the HTTP/2 body stream by:
//! 1. Reading the 5-byte frame header (compression flag + length)
//! 2. Parsing the length as big-endian u32
//! 3. Validating the length against `max_message_size`
//! 4. Reading the message bytes
//! 5. Yielding the message
//! 6. Repeating for the next message, when the consumer of the stream asks for it
//!
//! # Error Handling
//!
//! The parser returns gRPC status codes according to RFC 9110:
//! - `INTERNAL`: Protocol parsing errors (incomplete frames, read errors)
//! - `RESOURCE_EXHAUSTED`: Message size exceeds limit
//! - `UNIMPLEMENTED`: Unsupported compression algorithm or compression disabled
//!
//! # Example
//!
//! ```ignore
//! use spikard_http::grpc::framing::parse_grpc_client_stream;
//! use axum::body::Body;
//! use bytes::Bytes;
//! use futures_util::StreamExt;
//!
//! let body = Body::from("...");
//! let max_size = 4 * 1024 * 1024; // 4MB
//! let mut stream = parse_grpc_client_stream(body, max_size, None, true).await?;
//!
//! while let Some(result) = stream.next().await {
//!     let message = result?;
//!     assert!(message.len() <= max_size);
//! }
//! ```

use axum::body::BodyDataStream;
use bytes::{Buf, BufMut, Bytes, BytesMut};
use flate2::read::GzDecoder;
use futures_util::{StreamExt, stream};
use http_body_util::LengthLimitError;
use std::error::Error as StdError;
use std::io::Read;
use tonic::Status;

use super::streaming::MessageStream;

/// Size of the gRPC message header in bytes.
///
/// The header consists of:
/// - 1 byte compression flag
/// - 4 bytes big-endian message length
pub const GRPC_MESSAGE_HEADER_LEN: usize = 5;

/// Parses a unary gRPC payload from framed HTTP/2 body bytes.
///
/// Unary and server-streaming requests must carry exactly one framed message.
pub fn parse_unary_grpc_message(
    framed_body: &[u8],
    max_message_size: usize,
    grpc_encoding: Option<&str>,
    compression_enabled: bool,
) -> Result<Bytes, Status> {
    let decoder = FrameDecoder {
        max_message_size,
        grpc_encoding: grpc_encoding.map(str::to_owned),
        compression_enabled,
    };
    let mut buffer = BytesMut::from(framed_body);
    let frame_count = |count: &str| {
        Status::invalid_argument(format!(
            "Unary gRPC request must contain exactly one message frame, got {count}"
        ))
    };

    if buffer.is_empty() {
        return Err(frame_count("none"));
    }
    let message = decoder.decode(&mut buffer)?.ok_or_else(|| incomplete_frame(&buffer))?;
    if buffer.is_empty() {
        Ok(message)
    } else {
        Err(frame_count("more"))
    }
}

/// Encodes a protobuf payload into a single gRPC message frame.
pub fn encode_grpc_message(payload: Bytes) -> Result<Bytes, Status> {
    let message_length = u32::try_from(payload.len())
        .map_err(|_| Status::resource_exhausted("gRPC message exceeds 4GB frame length limit"))?;

    let mut framed = BytesMut::with_capacity(GRPC_MESSAGE_HEADER_LEN + payload.len());
    framed.put_u8(0);
    framed.put_u32(message_length);
    framed.extend_from_slice(&payload);

    Ok(framed.freeze())
}

/// Parses an HTTP/2 gRPC request body as a stream of messages
///
/// Reads the gRPC frame format from the body stream, validating each frame
/// and yielding individual message bytes. The body is read as the messages are
/// taken: the parser holds the message that it reads and what follows it in the
/// last chunk of the body. Each yielded message is a copy of its own.
/// This function waits for the first message.
///
/// # Arguments
///
/// * `body` - The HTTP/2 request body stream
/// * `max_message_size` - Maximum allowed message size in bytes (validated per message)
/// * `grpc_encoding` - Value of the request `grpc-encoding` header, if present
/// * `compression_enabled` - Whether compressed gRPC payloads are allowed
///
/// # Returns
///
/// A `MessageStream` yielding:
/// - `Ok(Bytes)`: A complete parsed message
/// - `Err(Status)`: A gRPC protocol error, which ends the stream
///
/// # Errors
///
/// The function returns the error of the first message, and the stream yields the error of a later one:
/// - Incomplete frame (EOF before 5-byte header): `INTERNAL`
/// - Incomplete message (EOF before all message bytes): `INTERNAL`
/// - Message size > max_message_size, or a body over the body limit: `RESOURCE_EXHAUSTED`
/// - Compression flag set without valid `grpc-encoding`: `INVALID_ARGUMENT`
/// - Unsupported or disabled compression: `UNIMPLEMENTED`
/// - Read errors from the body stream: `INTERNAL`
///
/// # Example
///
/// ```ignore
/// let body = Body::from(vec![
///     0x00,                      // compression: no
///     0x00, 0x00, 0x00, 0x05,   // length: 5 bytes
///     b'h', b'e', b'l', b'l', b'o',  // message
/// ]);
///
/// let stream = parse_grpc_client_stream(body, 1024, None, true).await?;
/// ```
pub async fn parse_grpc_client_stream(
    body: axum::body::Body,
    max_message_size: usize,
    grpc_encoding: Option<&str>,
    compression_enabled: bool,
) -> Result<MessageStream, Status> {
    let mut reader = FrameReader {
        body: body.into_data_stream(),
        buffer: BytesMut::new(),
        decoder: FrameDecoder {
            max_message_size,
            grpc_encoding: grpc_encoding.map(str::to_owned),
            compression_enabled,
        },
    };
    let Some(first) = reader.next_message().await? else {
        return Ok(Box::pin(stream::empty()));
    };

    let rest = stream::unfold(Some(reader), |reader| async move {
        let mut reader = reader?;
        match reader.next_message().await {
            Ok(Some(message)) => Some((Ok(message), Some(reader))),
            Ok(None) => None,
            Err(status) => Some((Err(status), None)),
        }
    });
    Ok(Box::pin(stream::iter([Ok(first)]).chain(rest).fuse()))
}

/// Reads the messages of a request body one at a time.
struct FrameReader {
    body: BodyDataStream,
    /// What was read and is not part of a returned message yet
    buffer: BytesMut,
    decoder: FrameDecoder,
}

impl FrameReader {
    /// Returns `None` at the end of the body.
    async fn next_message(&mut self) -> Result<Option<Bytes>, Status> {
        loop {
            if let Some(message) = self.decoder.decode(&mut self.buffer)? {
                return Ok(Some(message));
            }
            match self.body.next().await {
                Some(Ok(chunk)) => self.buffer.extend_from_slice(&chunk),
                Some(Err(error)) => return Err(read_failure(&error)),
                None if self.buffer.is_empty() => return Ok(None),
                None => return Err(incomplete_frame(&self.buffer)),
            }
        }
    }
}

fn read_failure(error: &axum::Error) -> Status {
    let mut cause: Option<&(dyn StdError + 'static)> = Some(error);
    while let Some(current) = cause {
        if current.is::<LengthLimitError>() {
            return Status::resource_exhausted("The request body exceeds the body limit");
        }
        cause = current.source();
    }
    Status::internal(format!("Failed to read body: {error}"))
}

/// The error for a body that ends inside the frame at the start of `buffer`.
fn incomplete_frame(buffer: &BytesMut) -> Status {
    if buffer.len() < GRPC_MESSAGE_HEADER_LEN {
        Status::internal("Incomplete gRPC frame header: expected 5 bytes, got less")
    } else {
        Status::internal("Incomplete gRPC message: expected more bytes than available")
    }
}

/// What a frame has to meet, and how its message is compressed.
struct FrameDecoder {
    max_message_size: usize,
    grpc_encoding: Option<String>,
    compression_enabled: bool,
}

impl FrameDecoder {
    /// Takes the first frame off `buffer` and returns its message, or `None` if `buffer` does not hold all of it.
    ///
    /// The header is checked as soon as it is there, so the message of a frame that is too large is never read.
    fn decode(&self, buffer: &mut BytesMut) -> Result<Option<Bytes>, Status> {
        let Some((&[compression_flag, a, b, c, d], message)) = buffer.split_first_chunk::<GRPC_MESSAGE_HEADER_LEN>()
        else {
            return Ok(None);
        };
        if compression_flag > 1 {
            return Err(Status::invalid_argument(format!(
                "Invalid gRPC compression flag: {}",
                compression_flag
            )));
        }

        let message_length = u32::from_be_bytes([a, b, c, d]) as usize;
        if message_length > self.max_message_size {
            return Err(Status::resource_exhausted(format!(
                "Message size {} exceeds maximum allowed size of {}",
                message_length, self.max_message_size
            )));
        }
        if message.len() < message_length {
            return Ok(None);
        }

        buffer.advance(GRPC_MESSAGE_HEADER_LEN);
        let message = buffer.split_to(message_length);
        if compression_flag == 0 {
            // A part of `buffer` would keep all of it in memory for as long as the message lives. ~keep
            Ok(Some(Bytes::copy_from_slice(&message)))
        } else {
            decompress_message(
                &message,
                self.grpc_encoding.as_deref(),
                self.compression_enabled,
                self.max_message_size,
            )
            .map(Some)
        }
    }
}

fn decompress_message(
    message_bytes: &[u8],
    grpc_encoding: Option<&str>,
    compression_enabled: bool,
    max_message_size: usize,
) -> Result<Bytes, Status> {
    if !compression_enabled {
        return Err(Status::unimplemented(
            "gRPC message compression is disabled by server configuration",
        ));
    }

    let encoding = grpc_encoding
        .map(|value| value.trim().to_ascii_lowercase())
        .ok_or_else(|| Status::invalid_argument("Compressed gRPC message missing grpc-encoding header"))?;

    let decompressed = match encoding.as_str() {
        "gzip" => {
            // One byte more than the limit is enough to tell that the message is too large. ~keep
            let read_limit = u64::try_from(max_message_size).unwrap_or(u64::MAX).saturating_add(1);
            let mut out = Vec::new();
            GzDecoder::new(message_bytes)
                .take(read_limit)
                .read_to_end(&mut out)
                .map_err(|e| Status::internal(format!("Failed to decompress gzip gRPC frame: {}", e)))?;
            out
        }
        "identity" => {
            return Err(Status::invalid_argument(
                "Compressed gRPC frame cannot use grpc-encoding=identity",
            ));
        }
        other => {
            return Err(Status::unimplemented(format!("Unsupported grpc-encoding '{}'", other)));
        }
    };

    if decompressed.len() > max_message_size {
        return Err(Status::resource_exhausted(format!(
            "Decompressed message exceeds maximum allowed size of {max_message_size}"
        )));
    }

    Ok(Bytes::from(decompressed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use futures_util::StreamExt;
    use std::io::Write;

    #[tokio::test]
    async fn test_single_frame_parsing() {
        let frame = vec![0x00, 0x00, 0x00, 0x00, 0x05, b'h', b'e', b'l', b'l', b'o'];

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();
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

    #[test]
    fn test_parse_unary_grpc_message_requires_exactly_one_frame() {
        let mut body = Vec::new();
        body.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x01, b'a']);
        body.extend_from_slice(&[0x00, 0x00, 0x00, 0x00, 0x01, b'b']);

        let err = parse_unary_grpc_message(&body, 1024, None, true).unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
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
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();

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
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();

        let result = stream.next().await;
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn the_end_of_a_stream_can_be_read_again() {
        let one_message = [0x00, 0x00, 0x00, 0x00, 0x01, b'a'];
        let invalid_second = [&one_message[..], &[0x02, 0x00, 0x00, 0x00, 0x00]].concat();
        for (body, count) in [(Vec::new(), 0), (one_message.to_vec(), 1), (invalid_second, 2)] {
            let body = axum::body::Body::from(body);
            let mut stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();
            for _ in 0..count {
                assert!(stream.next().await.is_some());
            }
            assert!(stream.next().await.is_none());
            assert!(stream.next().await.is_none());
        }
    }

    #[test]
    fn a_message_does_not_share_the_read_buffer() {
        let decoder = FrameDecoder {
            max_message_size: 1024,
            grpc_encoding: None,
            compression_enabled: true,
        };
        let mut buffer = BytesMut::from(&[0x00, 0x00, 0x00, 0x00, 0x01, b'a', 0x00][..]);
        let message = decoder.decode(&mut buffer).unwrap().unwrap();

        assert_eq!(message, b"a"[..]);
        assert!(message.is_unique());
        assert_eq!(buffer, [0x00][..]);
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
        let mut stream = parse_grpc_client_stream(body, max_size, None, true).await.unwrap();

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
        let result = parse_grpc_client_stream(body, max_size, None, true).await;

        assert!(result.is_err());
        if let Err(status) = result {
            assert_eq!(status.code(), tonic::Code::ResourceExhausted);
        }
    }

    #[tokio::test]
    async fn test_incomplete_frame_header() {
        let frame = vec![0x00, 0x00, 0x00];

        let body = axum::body::Body::from(frame);
        let result = parse_grpc_client_stream(body, 1024, None, true).await;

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
        let result = parse_grpc_client_stream(body, 1024, None, true).await;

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
        let result = parse_grpc_client_stream(body, 1024, None, true).await;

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
        let result = parse_grpc_client_stream(body, 1024, Some("br"), true).await;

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
        let result = parse_grpc_client_stream(body, 1024, Some("gzip"), false).await;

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
        frame.extend_from_slice(&(compressed.len() as u32).to_be_bytes());
        frame.extend_from_slice(&compressed);

        let body = axum::body::Body::from(frame);
        let mut stream = parse_grpc_client_stream(body, 1024, Some("gzip"), true).await.unwrap();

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
        let mut stream = parse_grpc_client_stream(body, 2000, None, true).await.unwrap();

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
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();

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
        let mut stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();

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
        let result = parse_grpc_client_stream(body, max_size, None, true).await;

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
            frame.push(b'0' + i as u8);
        }

        let body = axum::body::Body::from(frame);
        let stream = parse_grpc_client_stream(body, 1024, None, true).await.unwrap();
        let messages: Vec<_> = futures_util::StreamExt::collect(stream).await;

        assert_eq!(messages.len(), 10);
        for (i, msg) in messages.iter().enumerate() {
            assert_eq!(msg.as_ref().unwrap()[0], b'0' + i as u8);
        }
    }

    fn gzip_frame(payload: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(payload).unwrap();
        let compressed = encoder.finish().unwrap();
        let mut frame = encode_grpc_message(Bytes::from(compressed)).unwrap().to_vec();
        frame[0] = 1;
        frame
    }

    /// The input ends before the end of the gzip data, so only a decoder that stops at the limit reports the size.
    #[test]
    fn decompression_stops_at_the_message_limit() {
        const LIMIT: usize = 1024;
        let frame = gzip_frame(&vec![b'x'; 1024 * LIMIT]);
        let compressed = &frame[GRPC_MESSAGE_HEADER_LEN..];
        let truncated = &compressed[..compressed.len() - 8];

        let err = decompress_message(truncated, Some("gzip"), true, LIMIT).unwrap_err();
        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
    }

    #[test]
    fn a_compressed_message_can_have_the_size_of_the_limit() {
        let frame = gzip_frame(&[b'x'; 100]);

        let message = parse_unary_grpc_message(&frame, 100, Some("gzip"), true).unwrap();
        assert_eq!(message.len(), 100);
        let err = parse_unary_grpc_message(&frame, 99, Some("gzip"), true).unwrap_err();
        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
    }

    /// The second frame cannot be decoded, so the error shows that nobody tried to.
    #[test]
    fn a_unary_body_is_rejected_at_its_second_frame() {
        let mut body = encode_grpc_message(Bytes::from_static(b"a")).unwrap().to_vec();
        body.extend_from_slice(&[0x01, 0x00, 0x00, 0x00, 0x01, b'b']);

        let err = parse_unary_grpc_message(&body, 1024, Some("gzip"), true).unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
        assert!(err.message().contains("exactly one message frame"), "{}", err.message());

        let err = parse_unary_grpc_message(&[], 1024, None, true).unwrap_err();
        assert_eq!(err.code(), tonic::Code::InvalidArgument);
    }

    /// A body that never ends: reading all of it before the first message would never return.
    #[tokio::test]
    async fn messages_arrive_while_the_body_is_still_open() {
        let frame = encode_grpc_message(Bytes::from_static(b"hello")).unwrap();
        let chunks = stream::iter([
            Ok::<_, std::io::Error>(frame.slice(..3)),
            Ok(frame.slice(3..7)),
            Ok(frame.slice(7..)),
            Ok(frame.clone()),
        ])
        .chain(stream::pending());

        let mut messages = parse_grpc_client_stream(axum::body::Body::from_stream(chunks), 1024, None, true)
            .await
            .unwrap();
        for _ in 0..2 {
            assert_eq!(messages.next().await.unwrap().unwrap(), "hello");
        }
    }

    #[tokio::test]
    async fn an_invalid_later_message_ends_the_stream_with_its_error() {
        let mut body = encode_grpc_message(Bytes::from_static(b"ok")).unwrap().to_vec();
        body.extend_from_slice(&encode_grpc_message(Bytes::from_static(b"too long")).unwrap());
        body.extend_from_slice(&encode_grpc_message(Bytes::from_static(b"ok")).unwrap());

        let mut messages = parse_grpc_client_stream(axum::body::Body::from(body), 4, None, true)
            .await
            .unwrap();
        assert_eq!(messages.next().await.unwrap().unwrap(), "ok");
        let err = messages.next().await.unwrap().unwrap_err();
        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
        assert!(messages.next().await.is_none());
    }

    #[tokio::test]
    async fn a_body_over_the_body_limit_exhausts_the_resource() {
        let frame = encode_grpc_message(Bytes::from_static(b"hello")).unwrap();
        let body = axum::body::Body::new(http_body_util::Limited::new(axum::body::Body::from(frame), 5));

        let err = parse_grpc_client_stream(body, 1024, None, true)
            .await
            .map(|_| ())
            .unwrap_err();
        assert_eq!(err.code(), tonic::Code::ResourceExhausted);
    }
}
