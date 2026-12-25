//! What the connections of a run observed, and what the driver used meanwhile.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use rustix::time::{ClockId, clock_gettime};

use crate::statistics::Percentiles;
use crate::stream::metrics::DriverUsage;

const MICROSECONDS_PER_SECOND: f64 = 1_000_000.0;
/// How far a percentile is into the sorted values, in thousandths.
const P50: usize = 500;
const P90: usize = 900;
const P99: usize = 990;
const P99_9: usize = 999;
const THOUSANDTHS: usize = 1_000;

/// The observations of one connection, or of all of them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    /// Streams, echoes or JSON-RPC requests that were started.
    pub requests: u64,
    /// Events, echoes or JSON-RPC calls that arrived as expected.
    pub messages: u64,
    /// To the first event of a stream, or to the whole answer to anything else.
    pub latencies_us: Vec<f64>,
    pub jitter_us: Vec<f64>,
    pub unexpected: BTreeMap<String, u64>,
}

impl Tally {
    pub(crate) fn unexpected(&mut self, description: impl Into<String>, count: u64) {
        *self.unexpected.entry(description.into()).or_default() += count;
    }

    pub(crate) fn latency(&mut self, latency: Duration) {
        self.latencies_us.push(microseconds(latency));
    }

    pub(crate) fn merge(&mut self, other: Self) {
        self.requests += other.requests;
        self.messages += other.messages;
        self.latencies_us.extend(other.latencies_us);
        self.jitter_us.extend(other.jitter_us);
        for (description, count) in other.unexpected {
            self.unexpected(description, count);
        }
    }
}

pub(super) fn microseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * MICROSECONDS_PER_SECOND
}

/// The nearest-rank percentiles, or zeros if there are no values.
pub(super) fn percentiles(mut values: Vec<f64>) -> Percentiles<f64> {
    values.sort_by(f64::total_cmp);
    let at = |thousandths: usize| {
        let rank = (values.len() * thousandths).div_ceil(THOUSANDTHS);
        values.get(rank.saturating_sub(1)).copied().unwrap_or(0.0)
    };
    Percentiles {
        p50: at(P50),
        p90: at(P90),
        p99: at(P99),
        p99_9: at(P99_9),
    }
}

/// Measures the CPU time of this process from its creation on.
pub(super) struct DriverClock {
    started: Instant,
    cpu_time: Duration,
}

impl DriverClock {
    pub(super) fn start() -> Self {
        Self {
            started: Instant::now(),
            cpu_time: process_cpu_time(),
        }
    }

    /// Call it in the runtime that drives the load.
    pub(super) fn stop(&self) -> DriverUsage {
        let workers = tokio::runtime::Handle::current().metrics().num_workers();
        let cores = std::thread::available_parallelism().map_or(workers, std::num::NonZero::get);
        DriverUsage::new(
            process_cpu_time().saturating_sub(self.cpu_time),
            self.started.elapsed(),
            workers.min(cores),
        )
    }
}

fn process_cpu_time() -> Duration {
    let time = clock_gettime(ClockId::ProcessCPUTime);
    // The kernel reports neither a negative time nor a billion nanoseconds.
    Duration::new(
        u64::try_from(time.tv_sec).unwrap_or_default(),
        u32::try_from(time.tv_nsec).unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_take_the_nearest_rank() {
        let values = (1..=1_000).rev().map(f64::from).collect();
        assert_eq!(
            percentiles(values),
            Percentiles {
                p50: 500.0,
                p90: 900.0,
                p99: 990.0,
                p99_9: 999.0
            }
        );
        assert_eq!(
            percentiles(vec![7.0]),
            Percentiles {
                p50: 7.0,
                p90: 7.0,
                p99: 7.0,
                p99_9: 7.0
            }
        );
    }

    #[test]
    fn should_add_up_what_the_connections_saw() {
        let mut total = Tally::default();
        for _ in 0..2 {
            let mut connection = Tally {
                requests: 1,
                messages: 3,
                ..Tally::default()
            };
            connection.latency(Duration::from_millis(2));
            connection.unexpected("missing events", 2);
            total.merge(connection);
        }
        assert_eq!((total.requests, total.messages), (2, 6));
        assert_eq!(total.latencies_us, [2_000.0, 2_000.0]);
        assert_eq!(total.unexpected, BTreeMap::from([("missing events".to_string(), 4)]));
    }

    #[tokio::test]
    async fn should_notice_its_own_cpu_time() {
        let clock = DriverClock::start();
        let started = Instant::now();
        let mut value = 0_u64;
        while started.elapsed() < Duration::from_millis(50) {
            value = std::hint::black_box(value.wrapping_add(1));
        }
        let usage = clock.stop();
        assert_eq!(usage.threads, 1);
        assert!(usage.cpu_seconds > 0.0 && usage.utilization > 0.0, "{usage:?}");
    }
}
