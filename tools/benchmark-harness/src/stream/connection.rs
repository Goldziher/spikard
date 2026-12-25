//! HTTP connections that stay open, and when to send on them.

use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use http::Request;
use http::header::HOST;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::client::conn::http1::{self, SendRequest};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpSocket, TcpStream};
use tokio::task::JoinHandle;
use tokio::time::Instant;

pub(super) type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// How many connections are opened at a time. More would overflow the queue of a listening socket, and a
/// connection that was not accepted is tried again only after a second.
pub(super) const CONNECTING: usize = 256;

/// Connect, with a receive buffer of a fixed size if there is one.
pub(super) async fn connect(address: SocketAddr, receive_buffer: Option<u32>) -> std::io::Result<TcpStream> {
    let socket = if address.is_ipv4() {
        TcpSocket::new_v4()?
    } else {
        TcpSocket::new_v6()?
    };
    if let Some(bytes) = receive_buffer {
        socket.set_recv_buffer_size(bytes)?;
    }
    let stream = socket.connect(address).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// A connection that is closed when this is dropped.
pub(super) struct Connection {
    address: SocketAddr,
    sender: SendRequest<Full<Bytes>>,
    driver: JoinHandle<hyper::Result<()>>,
}

impl Connection {
    pub(super) async fn open(address: SocketAddr, receive_buffer: Option<u32>) -> Result<Self, BoxError> {
        let stream = connect(address, receive_buffer).await?;
        let (sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
        Ok(Self {
            address,
            sender,
            driver: tokio::spawn(connection),
        })
    }

    /// Send a request once the response to the last one was read.
    pub(super) async fn send(
        &mut self,
        mut request: Request<Full<Bytes>>,
    ) -> Result<http::Response<Incoming>, BoxError> {
        request.headers_mut().insert(HOST, self.address.to_string().parse()?);
        self.sender.ready().await?;
        Ok(self.sender.send_request(request).await?)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.driver.abort();
    }
}

/// When one connection sends: right after each answer, or at a fixed rate.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pace {
    first: Instant,
    end: Instant,
    interval: Option<Duration>,
}

impl Pace {
    /// The pace of connection `index` of `connections` that together send `rate` messages per second.
    pub(super) fn new(start: Instant, duration: Duration, rate: Option<f64>, index: u32, connections: u32) -> Self {
        let interval = rate.map(|rate| Duration::from_secs_f64(f64::from(connections) / rate));
        // Spread over the interval, so that the connections do not all send at once.
        let offset = interval.map_or(Duration::ZERO, |interval| {
            interval.mul_f64(f64::from(index) / f64::from(connections))
        });
        Self {
            first: start + offset,
            end: start + duration,
            interval,
        }
    }

    /// Wait until message `number` is due and return when its latency starts, or `None` at the end of the run.
    ///
    /// That is now, or the time it was due if the last answer came later, so that a slow answer also counts
    /// against the messages it holds up. A timer wakes up to a millisecond late, which is longer than an echo
    /// takes, so no other message counts from when it was due, and without a rate there is no timer.
    pub(super) async fn wait_for(&self, number: u32) -> Option<Instant> {
        let now = Instant::now();
        let due = self.interval.map_or(now, |interval| self.first + interval * number);
        if due >= self.end {
            return None;
        }
        if due <= now {
            return Some(due);
        }
        tokio::time::sleep_until(due).await;
        Some(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn should_keep_the_schedule_when_an_answer_is_late() {
        let start = Instant::now();
        // Two connections that send 20 messages per second: each one every 100 ms, the second 50 ms later.
        let pace = Pace::new(start, Duration::from_millis(300), Some(20.0), 1, 2);
        assert_eq!(pace.wait_for(0).await, Some(Instant::now()));
        assert!(Instant::now() >= start + Duration::from_millis(50));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert_eq!(pace.wait_for(1).await, Some(start + Duration::from_millis(150)));
        assert!(Instant::now() > start + Duration::from_millis(150));
        assert_eq!(pace.wait_for(2).await, Some(Instant::now()));
        assert!(Instant::now() >= start + Duration::from_millis(250));
        assert_eq!(pace.wait_for(3).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn should_send_at_once_without_a_rate() {
        // A timer waits for the next whole millisecond, which must not be now.
        tokio::time::advance(Duration::from_micros(300)).await;
        let start = Instant::now();
        let pace = Pace::new(start, Duration::from_millis(100), None, 0, 1);
        for number in 0..3 {
            assert_eq!(pace.wait_for(number).await, Some(start));
            assert_eq!(Instant::now(), start);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(pace.wait_for(3).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn should_not_charge_a_late_timer_to_the_app() {
        tokio::time::advance(Duration::from_micros(300)).await;
        let start = Instant::now();
        let pace = Pace::new(start, Duration::from_millis(100), Some(100.0), 0, 1);
        let counted_from = pace.wait_for(1).await.expect("the run is not over");
        assert_eq!(counted_from, Instant::now());
        // Or the timer was exact, and this shows nothing.
        assert!(counted_from > start + Duration::from_millis(10));
    }
}
