//! Sends single requests, to check an app before the load.

use std::io::Read;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use bytes::Bytes;
use flate2::read::GzDecoder;
use http::header::{CONTENT_ENCODING, HOST};
use http::{HeaderMap, Request};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

use crate::Error;
use crate::workload::PreparedRequest;

pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

/// A response with its body decompressed. The headers are as they were received.
#[derive(Debug, Clone)]
pub struct ReceivedResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Bytes,
    /// From before connecting to after the last byte.
    pub elapsed: Duration,
}

/// Send one request on a new connection.
///
/// # Errors
/// If there is no complete response within ten seconds.
pub async fn send(address: SocketAddr, request: PreparedRequest) -> Result<ReceivedResponse, Error> {
    let started = Instant::now();
    match tokio::time::timeout(TIMEOUT, exchange(address, request)).await {
        Ok(Ok((status, headers, body))) => Ok(ReceivedResponse {
            status,
            headers,
            body,
            elapsed: started.elapsed(),
        }),
        Ok(Err(error)) => Err(Error::Connection {
            address,
            message: error.to_string(),
        }),
        Err(_) => Err(Error::Connection {
            address,
            message: format!("timed out after {TIMEOUT:?}"),
        }),
    }
}

type ExchangeError = Box<dyn std::error::Error + Send + Sync>;

async fn exchange(address: SocketAddr, prepared: PreparedRequest) -> Result<(u16, HeaderMap, Bytes), ExchangeError> {
    let mut request = Request::new(Full::new(prepared.body));
    *request.method_mut() = prepared.method;
    *request.uri_mut() = prepared.target;
    *request.headers_mut() = prepared.headers;
    request.headers_mut().insert(HOST, address.to_string().parse()?);

    let stream = TcpStream::connect(address).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
    // It ends when `sender` is dropped. An error in it also fails the request below.
    tokio::spawn(connection);

    let (parts, body) = sender.send_request(request).await?.into_parts();
    let body = body.collect().await?.to_bytes();
    let body = decompress(&parts.headers, body)?;
    Ok((parts.status.as_u16(), parts.headers, body))
}

fn decompress(headers: &HeaderMap, body: Bytes) -> std::io::Result<Bytes> {
    if headers.get(CONTENT_ENCODING).is_none_or(|encoding| encoding != "gzip") {
        return Ok(body);
    }
    let mut decoded = Vec::new();
    GzDecoder::new(body.as_ref()).read_to_end(&mut decoded)?;
    Ok(decoded.into())
}
