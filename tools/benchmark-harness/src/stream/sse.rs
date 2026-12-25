//! Reads many event streams at once and checks every event of each.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http::{Request, StatusCode, header};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use serde::Deserialize;
use tokio::sync::{Barrier, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout};

use crate::client::TIMEOUT;
use crate::stream::connection::{BoxError, CONNECTING, Connection};
use crate::stream::driver::{Opening, metered};
use crate::stream::tally::{Tally, microseconds};
use crate::stream::{Observation, StreamPlan};

pub(super) const EVENTS_PATH: &str = "/streams/sse";
/// Answers with the number of event streams the app has not ended yet.
pub(super) const OPEN_PATH: &str = "/streams/sse/open";
const CONTENT_TYPE: &str = "text/event-stream";
/// What an app must repeat in the text of each event.
const FILLER: u8 = b'x';
/// How long a stream may take beyond the intervals between its events.
const GRACE: Duration = Duration::from_secs(30);
/// How long an app may take to notice that its clients have gone.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(10);
const CLEANUP_INTERVAL: Duration = Duration::from_millis(2);
/// A slow client lets the app fill a buffer of this size and then stops it.
const SLOW_RECEIVE_BUFFER: u32 = 64 * 1_024;

/// Open the streams at the same moment, read them and compare each event with the one that is due.
pub(super) async fn run(plan: StreamPlan, address: SocketAddr) -> Observation {
    let streams = usize::try_from(plan.connections).unwrap_or(usize::MAX);
    let gates = Arc::new(Gates {
        connecting: Semaphore::new(CONNECTING),
        start: Barrier::new(streams + 1),
        read: Barrier::new(streams + 1),
        leave: Barrier::new(streams + 1),
        opening: Opening::new(plan.connections),
    });
    let mut tasks = JoinSet::new();
    for index in 0..plan.connections {
        tasks.spawn(client(plan, address, index, Arc::clone(&gates)));
    }

    gates.start().await;
    let ((tally, duration, cleanup), mut driver) = metered(follow(plan, address, &gates, tasks)).await;
    if let Some(utilization) = gates.opening.utilization(driver.threads) {
        driver.include_window(utilization);
    }
    Observation {
        tally,
        duration,
        cleanup,
        driver,
    }
}

/// Wait for the clients, and then for the app to notice that they left.
async fn follow(
    plan: StreamPlan,
    address: SocketAddr,
    gates: &Gates,
    mut tasks: JoinSet<Tally>,
) -> (Tally, Duration, Option<Duration>) {
    let started = Instant::now();
    let mut tally = Tally::default();
    let left = if plan.leaves_early() {
        gates.read.wait().await;
        // Shows that the count is real before its end is waited for.
        match open_streams(address).await {
            Ok(open) if open == u64::from(plan.connections) => {}
            Ok(open) => tally.unexpected(format!("{open} streams are open before the clients leave"), 1),
            Err(error) => tally.unexpected(format!("no count of open streams: {error}"), 1),
        }
        gates.leave.wait().await;
        Some(Instant::now())
    } else {
        None
    };
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(client) => tally.merge(client),
            Err(error) => tally.unexpected(format!("a client failed: {error}"), 1),
        }
    }
    let duration = started.elapsed();

    let mut cleanup = None;
    if let Some(left) = left {
        match wait_for_cleanup(address, left).await {
            Ok(time) => cleanup = Some(time),
            Err(problem) => tally.unexpected(problem, 1),
        }
    }
    (tally, duration, cleanup)
}

struct Gates {
    connecting: Semaphore,
    /// All clients are connected.
    start: Barrier,
    /// All clients that will leave have read their events.
    read: Barrier,
    /// The open streams were counted.
    leave: Barrier,
    opening: Opening,
}

impl Gates {
    /// Wait until all clients are connected.
    async fn start(&self) {
        if self.start.wait().await.is_leader() {
            self.opening.begin();
        }
    }
}

async fn client(plan: StreamPlan, address: SocketAddr, index: u32, gates: Arc<Gates>) -> Tally {
    let slow = index < plan.slow_consumers;
    let connection = {
        // The semaphore is never closed, so that this always waits for a turn.
        let _turn = gates.connecting.acquire().await;
        timeout(TIMEOUT, Connection::open(address, slow.then_some(SLOW_RECEIVE_BUFFER))).await
    };
    let mut tally = Tally {
        requests: 1,
        ..Tally::default()
    };
    gates.start().await;

    // It is dropped, which closes the connection, only after the gates.
    let _stream = match connection {
        Ok(Ok(mut connection)) => {
            let mut reader = Reader::new(plan, index, slow);
            let limit = plan.expected_duration() + GRACE;
            let body = match timeout(limit, reader.read(&mut connection, &gates.opening)).await {
                Ok(Ok(body)) => body,
                Ok(Err(error)) => {
                    reader.tally.unexpected(error.to_string(), 1);
                    None
                }
                Err(_) => {
                    reader.tally.unexpected("a stream did not end in time", 1);
                    None
                }
            };
            tally.merge(reader.tally);
            Some((connection, body))
        }
        Ok(Err(error)) => {
            tally.unexpected(format!("cannot connect: {error}"), 1);
            None
        }
        Err(_) => {
            tally.unexpected("cannot connect in time", 1);
            None
        }
    };
    if plan.leaves_early() {
        gates.read.wait().await;
        gates.leave.wait().await;
    }
    tally
}

/// One event. The names and the text are part of what an app must serve.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Token<'data> {
    stream: u32,
    sequence: u64,
    #[serde(borrow)]
    text: &'data str,
}

struct Reader {
    plan: StreamPlan,
    stream: u32,
    slow: bool,
    tally: Tally,
    next: u64,
    last_arrival: Option<Instant>,
}

impl Reader {
    fn new(plan: StreamPlan, stream: u32, slow: bool) -> Self {
        Self {
            plan,
            stream,
            slow,
            tally: Tally::default(),
            next: 0,
            last_arrival: None,
        }
    }

    /// Read to the end of the stream, or return its body after the events a client reads before it leaves.
    async fn read(&mut self, connection: &mut Connection, opening: &Opening) -> Result<Option<Incoming>, BoxError> {
        let StreamPlan {
            events,
            interval,
            event_bytes,
            ..
        } = self.plan;
        let target = format!(
            "{EVENTS_PATH}?stream={}&events={events}&interval_ms={}&bytes={event_bytes}",
            self.stream,
            interval.as_millis()
        );
        let request = Request::get(target)
            .header(header::ACCEPT, CONTENT_TYPE)
            .body(Full::default())?;
        let sent = Instant::now();
        let response = connection.send(request).await?;
        if response.status() != StatusCode::OK {
            return Err(format!("status {}", response.status().as_u16()).into());
        }
        let content_type = response.headers().get(header::CONTENT_TYPE);
        if !content_type.is_some_and(|value| value.as_bytes().starts_with(CONTENT_TYPE.as_bytes())) {
            return Err(format!("the content type is not {CONTENT_TYPE}").into());
        }

        let mut body = response.into_body();
        let mut parser = EventParser::default();
        let mut slow = self.slow;
        while let Some(frame) = body.frame().await {
            let Ok(chunk) = frame?.into_data() else { continue };
            let arrived = Instant::now();
            let waiting = self.next == 0;
            parser.feed(&chunk, |data| self.event(data, sent, arrived));
            if waiting && self.next > 0 {
                opening.first_event();
            }
            if self.plan.read_events.is_some_and(|events| self.next >= events) {
                return Ok(Some(body));
            }
            if slow && self.next > 0 {
                slow = false;
                tokio::time::sleep(self.plan.slow_pause).await;
            }
        }
        if self.next < events {
            self.tally.unexpected("missing events", events - self.next);
        }
        Ok(None)
    }

    fn event(&mut self, data: &[u8], sent: Instant, arrived: Instant) {
        let Ok(token) = serde_json::from_slice::<Token<'_>>(data) else {
            self.tally.unexpected("an event is not the expected JSON", 1);
            return;
        };
        if token.sequence < self.next {
            self.tally.unexpected("events out of order or repeated", 1);
            return;
        }
        if token.sequence > self.next {
            self.tally.unexpected("missing events", token.sequence - self.next);
        }
        self.next = token.sequence + 1;
        if token.sequence >= self.plan.events
            || token.stream != self.stream
            || token.text.len() != self.plan.event_bytes
            || token.text.bytes().any(|byte| byte != FILLER)
        {
            self.tally.unexpected("an event has the wrong content", 1);
            return;
        }

        self.tally.messages += 1;
        match self.last_arrival.replace(arrived) {
            None => self.tally.latency(arrived - sent),
            // The gaps of a slow client are its own.
            Some(_) if self.slow => {}
            Some(last) => {
                let gap = arrived - last;
                self.tally
                    .jitter_us
                    .push(microseconds(gap.abs_diff(self.plan.interval)));
            }
        }
    }
}

/// Splits a stream into the data of its events, wherever its chunks end.
///
/// The `event`, `id` and `retry` fields and comments are skipped. Lines end with LF or CRLF. The format also
/// allows a lone CR, which no server under test sends.
#[derive(Debug, Default)]
struct EventParser {
    line: Vec<u8>,
    data: Option<Vec<u8>>,
}

impl EventParser {
    fn feed(&mut self, chunk: &[u8], mut on_event: impl FnMut(&[u8])) {
        for piece in chunk.split_inclusive(|byte| *byte == b'\n') {
            self.line.extend_from_slice(piece);
            if piece.ends_with(b"\n") {
                self.end_line(&mut on_event);
                self.line.clear();
            }
        }
    }

    fn end_line(&mut self, on_event: &mut impl FnMut(&[u8])) {
        let line = self.line.strip_suffix(b"\n").unwrap_or(&self.line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            if let Some(data) = self.data.take() {
                on_event(&data);
            }
        } else if let Some(value) = line.strip_prefix(b"data:") {
            let value = value.strip_prefix(b" ").unwrap_or(value);
            match &mut self.data {
                None => self.data = Some(value.to_vec()),
                Some(data) => {
                    data.push(b'\n');
                    data.extend_from_slice(value);
                }
            }
        }
    }
}

async fn wait_for_cleanup(address: SocketAddr, left: Instant) -> Result<Duration, String> {
    loop {
        let open = open_streams(address)
            .await
            .map_err(|error| format!("no count of open streams: {error}"))?;
        let elapsed = left.elapsed();
        if open == 0 {
            return Ok(elapsed);
        }
        if elapsed > CLEANUP_TIMEOUT {
            return Err(format!(
                "{open} streams are open {CLEANUP_TIMEOUT:?} after their clients left"
            ));
        }
        tokio::time::sleep(CLEANUP_INTERVAL).await;
    }
}

/// On a new connection each time. It is a few in each run.
async fn open_streams(address: SocketAddr) -> Result<u64, BoxError> {
    timeout(TIMEOUT, async {
        let mut connection = Connection::open(address, None).await?;
        let response = connection
            .send(Request::get(OPEN_PATH).body(Full::<Bytes>::default())?)
            .await?;
        let body = response.into_body().collect().await?.to_bytes();
        Ok::<u64, BoxError>(serde_json::from_slice(&body)?)
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(chunks: &[&str]) -> Vec<String> {
        let mut parser = EventParser::default();
        let mut events = Vec::new();
        for chunk in chunks {
            parser.feed(chunk.as_bytes(), |data| {
                events.push(String::from_utf8(data.to_vec()).expect("text"));
            });
        }
        events
    }

    #[test]
    fn should_find_events_across_chunks() {
        assert_eq!(
            events(&["data: a\n\nda", "ta: b", "\n", "\ndata:c\n\n"]),
            ["a", "b", "c"]
        );
    }

    #[test]
    fn should_skip_other_fields_and_comments() {
        assert_eq!(
            events(&[": keep-alive\n\nevent: token\nid: 1\ndata: a\r\ndata: b\r\n\r\nretry: 5\n\n"]),
            ["a\nb"]
        );
    }

    #[test]
    fn should_not_report_an_event_that_was_cut_off() {
        assert_eq!(events(&["data: a\n\n", "data: b\n"]), ["a"]);
    }

    fn plan() -> StreamPlan {
        StreamPlan {
            connections: 1,
            events: 4,
            interval: Duration::from_millis(10),
            event_bytes: 2,
            slow_consumers: 0,
            slow_pause: Duration::ZERO,
            read_events: None,
        }
    }

    /// What is wrong with a stream in which each event arrives 12 ms after the last one.
    fn read(sequences: &[u64]) -> Tally {
        let mut reader = Reader::new(plan(), 0, false);
        let sent = Instant::now();
        for (index, sequence) in (1..).zip(sequences) {
            let data = format!(r#"{{"stream":0,"sequence":{sequence},"text":"xx"}}"#);
            reader.event(data.as_bytes(), sent, sent + Duration::from_millis(12) * index);
        }
        reader.tally
    }

    fn problems(sequences: &[u64]) -> Vec<(String, u64)> {
        read(sequences).unexpected.into_iter().collect()
    }

    #[test]
    fn should_measure_the_first_event_and_the_jitter() {
        let tally = read(&[0, 1, 2, 3]);
        assert_eq!(tally.messages, 4);
        assert_eq!(tally.latencies_us, [12_000.0]);
        assert_eq!(tally.jitter_us.len(), 3);
        assert!(tally.jitter_us.iter().all(|jitter| (jitter - 2_000.0).abs() < 1e-6));
        assert!(tally.unexpected.is_empty());
    }

    #[test]
    fn should_notice_missing_and_misplaced_events() {
        assert_eq!(problems(&[0, 3]), [("missing events".to_string(), 2)]);
        assert_eq!(
            problems(&[0, 2, 1, 3]),
            [
                ("events out of order or repeated".to_string(), 1),
                ("missing events".to_string(), 1)
            ]
        );
        assert_eq!(
            problems(&[0, 1, 2, 3, 4]),
            [("an event has the wrong content".to_string(), 1)]
        );
    }

    #[test]
    fn should_notice_the_event_of_another_stream() {
        let mut reader = Reader::new(plan(), 0, false);
        let now = Instant::now();
        for data in [
            r#"{"stream":1,"sequence":0,"text":"xx"}"#,
            r#"{"stream":0,"sequence":1,"text":"xy"}"#,
            r#"{"stream":0,"sequence":2}"#,
        ] {
            reader.event(data.as_bytes(), now, now);
        }
        assert_eq!(reader.tally.messages, 0);
        assert_eq!(
            reader.tally.unexpected.into_iter().collect::<Vec<_>>(),
            [
                ("an event has the wrong content".to_string(), 2),
                ("an event is not the expected JSON".to_string(), 1)
            ]
        );
    }
}
