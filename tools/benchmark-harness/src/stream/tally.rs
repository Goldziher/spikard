//! What the connections of a run observed.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::statistics::Percentiles;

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
}
