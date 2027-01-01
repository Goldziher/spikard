//! What a WebSocket connection sends and receives, and how it ends.

use crate::error::Error;
use bytes::Bytes;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use spikard_core::{ConnectionClosed, ProblemFieldError};

/// One message, in either direction.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum WebSocketPayload {
    /// A text message
    Text(String),
    /// A binary message
    Binary(Bytes),
}

impl WebSocketPayload {
    /// The message as a Rust type, parsed from JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Error::MalformedBody`] when the message is not JSON, or does not match `T`. The error names the place
    /// in the message, and never repeats the message.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, Error> {
        serde_json::from_slice(self.as_bytes()).map_err(|error| Error::MalformedBody {
            detail: format!(
                "the message is not the expected JSON at line {} column {}",
                error.line(),
                error.column()
            ),
        })
    }

    /// The bytes of the message
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Binary(bytes) => bytes,
        }
    }
}

/// What the server does with a message of a client before the handler gets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum MessageFormat {
    /// The handler gets every message as it arrived
    #[default]
    Raw,
    /// The handler gets text messages with valid JSON only. The client gets a problem document for any other message, and
    /// the connection stays open.
    Json,
}

/// The status of a close: a code and a reason for the other side.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct CloseFrame {
    code: u16,
    reason: String,
}

/// A close code or a reason that RFC 6455 does not let an endpoint send
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum InvalidCloseFrame {
    /// The code is reserved or out of range
    #[error("{0} is not a close code that can be sent; use 1000 to 1003, 1007 to 1014, or 3000 to 4999")]
    Code(u16),
    /// The reason does not fit in the frame
    #[error("the close reason has {0} bytes; use at most 123")]
    ReasonTooLong(usize),
}

impl CloseFrame {
    /// The connection did what it was made for.
    pub const NORMAL: u16 = 1000;

    /// The payload of a control frame has at most 125 bytes, and the code takes two of them.
    const MAX_REASON_BYTES: usize = 123;

    /// Create a frame. Codes from 4000 to 4999 are free for the application.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidCloseFrame`] for a code that must not be sent (below 1000, 1004 to 1006, 1015 to 2999 and above
    /// 4999), and for a reason of more than 123 bytes.
    pub fn new(code: u16, reason: impl Into<String>) -> Result<Self, InvalidCloseFrame> {
        let reason = reason.into();
        if !matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999) {
            return Err(InvalidCloseFrame::Code(code));
        }
        if reason.len() > Self::MAX_REASON_BYTES {
            return Err(InvalidCloseFrame::ReasonTooLong(reason.len()));
        }
        Ok(Self { code, reason })
    }

    /// A frame that needs no check: the protocol implementation has read it, or its values are fixed.
    pub(super) const fn unchecked(code: u16, reason: String) -> Self {
        Self { code, reason }
    }

    /// The close code
    #[must_use]
    pub const fn code(&self) -> u16 {
        self.code
    }

    /// The reason. It can be empty.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// How a connection ended.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum CloseReason {
    /// The client closed the connection. `None` is a close without a code.
    Client(Option<CloseFrame>),
    /// The application closed the connection with [`WebSocketSender::close`](super::WebSocketSender::close)
    Server(CloseFrame),
    /// The connection ended without a close
    Dropped,
    /// Neither side sent a message for `ServerConfig::stream_idle_timeout_ms`. The client gets code 1001.
    IdleTimeout,
    /// A message of the client was over a limit. The client gets code 1009.
    LimitExceeded,
    /// The handler returned an error or panicked. The client gets code 1011 without a reason.
    HandlerFailed,
    /// The server aborted its connections. The client gets code 1001 if there is time for it.
    Shutdown,
}

/// Why a message was not sent
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum WebSocketSendError {
    /// The connection is closed
    #[error(transparent)]
    Closed(#[from] ConnectionClosed),
    /// The value is not JSON, on a route that sends JSON
    #[error("the message could not be encoded as JSON")]
    Encode(#[source] serde_json::Error),
    /// The message does not match the schema of the channel. The failures do not contain the message.
    #[error("the message does not match the schema of the channel: {} error(s)", .0.len())]
    Schema(Vec<ProblemFieldError>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn json_reads_text_and_binary_messages() {
        for message in [
            WebSocketPayload::Text(r#"{"id":7}"#.to_string()),
            WebSocketPayload::Binary(Bytes::from_static(br#"{"id":7}"#)),
        ] {
            assert_eq!(message.json::<Value>().expect("JSON"), json!({"id": 7}));
        }
    }

    #[test]
    fn a_json_failure_is_a_400_without_the_message() {
        let error = WebSocketPayload::Text(r#"{"token": sentinel}"#.to_string())
            .json::<Value>()
            .expect_err("not JSON");

        assert_eq!(error.status().as_u16(), 400);
        assert!(!error.to_string().contains("sentinel"), "{error}");
    }

    #[test]
    fn only_codes_that_may_be_sent_make_a_close_frame() {
        for code in [1000, 1003, 1007, 1014, 3000, 4001, 4999] {
            assert_eq!(CloseFrame::new(code, "").map(|frame| frame.code()), Ok(code));
        }
        for code in [0, 999, 1004, 1005, 1006, 1015, 2999, 5000, u16::MAX] {
            assert_eq!(CloseFrame::new(code, ""), Err(InvalidCloseFrame::Code(code)));
        }
    }

    #[test]
    fn a_close_reason_has_at_most_123_bytes() {
        let longest = "a".repeat(123);
        let frame = CloseFrame::new(CloseFrame::NORMAL, longest.clone()).expect("longest reason");
        assert_eq!(frame.reason(), longest);

        // 62 characters of two bytes ~keep
        let error = CloseFrame::new(CloseFrame::NORMAL, "\u{e9}".repeat(62));
        assert_eq!(error, Err(InvalidCloseFrame::ReasonTooLong(124)));
    }
}
