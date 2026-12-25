//! What a run over streams or long-lived connections records in addition to every other run.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::statistics::{Percentiles, Spread};

/// Above this part of its CPU time the driver, and not the app, can be what limits a run.
pub const SATURATION: f64 = 0.8;

/// What a workload speaks, and what an app must serve to run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Protocol {
    #[serde(rename = "sse")]
    Sse,
    #[serde(rename = "websocket")]
    WebSocket,
    #[serde(rename = "json_rpc")]
    JsonRpc,
    #[serde(rename = "mcp")]
    Mcp,
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Sse => "SSE",
            Self::WebSocket => "WebSocket",
            Self::JsonRpc => "JSON-RPC",
            Self::Mcp => "MCP",
        })
    }
}

/// The CPU time the load driver itself used from when all connections were open.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriverUsage {
    pub cpu_seconds: f64,
    /// How many threads could send load at the same time.
    pub threads: usize,
    /// The part of the CPU time of those threads that was used, from 0 to 1.
    pub utilization: f64,
    /// The utilization of the busiest 50 ms, or of the time to the last first event of the streams.
    pub peak_utilization: f64,
}

impl DriverUsage {
    /// The usage of one window, which is also the busiest one.
    #[must_use]
    pub fn new(cpu_time: Duration, wall_time: Duration, threads: usize) -> Self {
        // A thread count fits in 32 bits.
        let available = wall_time.as_secs_f64() * f64::from(u32::try_from(threads).unwrap_or(u32::MAX));
        let cpu_seconds = cpu_time.as_secs_f64();
        let utilization = if available > 0.0 { cpu_seconds / available } else { 0.0 };
        Self {
            cpu_seconds,
            threads,
            utilization,
            peak_utilization: utilization,
        }
    }

    /// Take note of how busy the driver was in a part of the run.
    pub(crate) const fn include_window(&mut self, utilization: f64) {
        self.peak_utilization = self.peak_utilization.max(utilization);
    }

    /// Whether the numbers of the run may be those of the driver.
    #[must_use]
    pub const fn is_saturated(&self) -> bool {
        self.peak_utilization >= SATURATION
    }
}

/// The fields of a sample that only a run over streams or long-lived connections has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamMetrics {
    pub protocol: Protocol,
    /// Events, echoes or JSON-RPC calls that arrived as expected.
    pub message_count: u64,
    pub messages_per_second: f64,
    /// How far the time between two events of a stream was from the interval the app was asked for.
    /// `None` for a workload without events.
    pub inter_event_jitter_us: Option<Percentiles<f64>>,
    /// The growth of the memory of the app from before the first connection, for each connection.
    pub memory_per_connection_bytes: f64,
    /// How long the app took to end the streams of clients that had gone. `None` if no client left early.
    pub disconnect_cleanup_ms: Option<f64>,
    /// How many logical cores the app could use. The driver had none of them.
    pub app_cores: usize,
    pub driver: DriverUsage,
}

/// The valid runs of a stream workload taken together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamSummary {
    pub messages_per_second: Spread,
    pub inter_event_jitter_us: Option<Percentiles<Spread>>,
    pub memory_per_connection_bytes: Spread,
    pub disconnect_cleanup_ms: Option<Spread>,
    pub driver_peak_utilization: Spread,
}

impl StreamSummary {
    /// Summarize the runs, or `None` if there are none.
    pub(crate) fn of(runs: &[&StreamMetrics]) -> Option<Self> {
        if runs.is_empty() {
            return None;
        }
        let spread = |value: &dyn Fn(&StreamMetrics) -> f64| Spread::of(runs.iter().map(|run| value(run)).collect());
        let jitter: Option<Vec<Percentiles<f64>>> = runs.iter().map(|run| run.inter_event_jitter_us).collect();
        let cleanup: Option<Vec<f64>> = runs.iter().map(|run| run.disconnect_cleanup_ms).collect();
        Some(Self {
            messages_per_second: spread(&|run| run.messages_per_second),
            inter_event_jitter_us: jitter.map(|runs| {
                let spread =
                    |value: &dyn Fn(&Percentiles<f64>) -> f64| Spread::of(runs.iter().map(value).collect::<Vec<_>>());
                Percentiles {
                    p50: spread(&|run| run.p50),
                    p90: spread(&|run| run.p90),
                    p99: spread(&|run| run.p99),
                    p99_9: spread(&|run| run.p99_9),
                }
            }),
            memory_per_connection_bytes: spread(&|run| run.memory_per_connection_bytes),
            disconnect_cleanup_ms: cleanup.map(Spread::of),
            driver_peak_utilization: spread(&|run| run.driver.peak_utilization),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_relate_the_cpu_time_to_all_threads() {
        let usage = DriverUsage::new(Duration::from_secs(4), Duration::from_secs(2), 4);
        assert_eq!(
            usage,
            DriverUsage {
                cpu_seconds: 4.0,
                threads: 4,
                utilization: 0.5,
                peak_utilization: 0.5
            }
        );
        assert!(!usage.is_saturated());
    }

    #[test]
    fn should_call_a_busy_driver_saturated() {
        assert!(DriverUsage::new(Duration::from_secs(8), Duration::from_secs(2), 4).is_saturated());
        let mut usage = DriverUsage::new(Duration::from_secs(1), Duration::from_secs(2), 4);
        usage.include_window(0.1);
        assert!(!usage.is_saturated());
        usage.include_window(SATURATION);
        assert!(usage.is_saturated());
    }
}
