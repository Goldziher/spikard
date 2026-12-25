//! What the driver itself uses while it sends load.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rustix::time::{ClockId, clock_gettime};
use tokio::time::{MissedTickBehavior, interval_at};

use crate::stream::metrics::DriverUsage;

/// The average of a whole run would hide a driver that is busy for only a part of it.
const WINDOW: Duration = Duration::from_millis(50);

/// The CPU time this process had used at a moment.
#[derive(Debug, Clone, Copy)]
struct Reading {
    at: Instant,
    cpu_time: Duration,
}

impl Reading {
    fn now() -> Self {
        let time = clock_gettime(ClockId::ProcessCPUTime);
        Self {
            at: Instant::now(),
            // The kernel reports neither a negative time nor a billion nanoseconds.
            cpu_time: Duration::new(
                u64::try_from(time.tv_sec).unwrap_or_default(),
                u32::try_from(time.tv_nsec).unwrap_or_default(),
            ),
        }
    }

    /// What was used from this moment to a later one.
    fn usage_until(&self, later: Self, threads: usize) -> DriverUsage {
        DriverUsage::new(
            later.cpu_time.saturating_sub(self.cpu_time),
            later.at.saturating_duration_since(self.at),
            threads,
        )
    }
}

/// Adds up windows and remembers the busiest one.
struct Meter {
    threads: usize,
    first: Reading,
    last: Reading,
    peak: f64,
}

impl Meter {
    const fn new(first: Reading, threads: usize) -> Self {
        Self {
            threads,
            first,
            last: first,
            peak: 0.0,
        }
    }

    fn end_window(&mut self, now: Reading) {
        self.peak = self.peak.max(self.last.usage_until(now, self.threads).utilization);
        self.last = now;
    }

    /// The last, shorter window counts only towards the whole: a few microseconds say nothing.
    fn finish(&self, now: Reading) -> DriverUsage {
        let mut usage = self.first.usage_until(now, self.threads);
        usage.include_window(self.peak);
        usage
    }
}

/// Run `load` to its end and measure what this process used meanwhile. Call it once all connections are open,
/// because opening them is not what a run measures.
pub(super) async fn metered<T: Send>(load: impl Future<Output = T> + Send) -> (T, DriverUsage) {
    let workers = tokio::runtime::Handle::current().metrics().num_workers();
    let cores = std::thread::available_parallelism().map_or(workers, std::num::NonZero::get);
    let mut meter = Meter::new(Reading::now(), workers.min(cores));
    let mut load = std::pin::pin!(load);
    let mut windows = interval_at(tokio::time::Instant::now() + WINDOW, WINDOW);
    // A late window is longer, and the next one is not shorter for it.
    windows.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            result = &mut load => return (result, meter.finish(Reading::now())),
            _ = windows.tick() => meter.end_window(Reading::now()),
        }
    }
}

/// The time from the start of all streams to the last of their first events. It can be shorter than a window.
pub(super) struct Opening {
    waiting: AtomicU32,
    start: OnceLock<Reading>,
    end: OnceLock<Reading>,
}

impl Opening {
    pub(super) const fn new(streams: u32) -> Self {
        Self {
            waiting: AtomicU32::new(streams),
            start: OnceLock::new(),
            end: OnceLock::new(),
        }
    }

    pub(super) fn begin(&self) {
        self.start.get_or_init(Reading::now);
    }

    /// Call it once for each stream, at its first event.
    pub(super) fn first_event(&self) {
        if self.waiting.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.end.get_or_init(Reading::now);
        }
    }

    /// How busy the driver was, or `None` if a stream had no event. That makes the run invalid anyway.
    pub(super) fn utilization(&self, threads: usize) -> Option<f64> {
        let (start, end) = self.start.get().zip(self.end.get())?;
        Some(start.usage_until(*end, threads).utilization)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_not_average_a_burst_away() {
        let start = Reading::now();
        let after = |wall: u64, cpu: u64| Reading {
            at: start.at + Duration::from_millis(wall),
            cpu_time: start.cpu_time + Duration::from_millis(cpu),
        };
        // Two threads that are both busy for 50 ms, and then idle for five seconds.
        let mut meter = Meter::new(start, 2);
        meter.end_window(after(50, 100));
        for window in 2..=100 {
            meter.end_window(after(window * 50, 100));
        }
        let usage = meter.finish(after(5_000, 100));
        assert!((usage.utilization - 0.01).abs() < 1e-9, "{usage:?}");
        assert!((usage.peak_utilization - 1.0).abs() < 1e-9, "{usage:?}");
        assert!(usage.is_saturated());
    }

    #[test]
    fn should_not_judge_by_the_rest_of_a_window() {
        let start = Reading::now();
        let after = |wall: u64, cpu: u64| Reading {
            at: start.at + Duration::from_millis(wall),
            cpu_time: start.cpu_time + Duration::from_millis(cpu),
        };
        let mut meter = Meter::new(start, 1);
        meter.end_window(after(50, 10));
        let usage = meter.finish(after(51, 11));
        assert!((usage.peak_utilization - 11.0 / 51.0).abs() < 1e-9, "{usage:?}");
        assert!(!usage.is_saturated());
    }

    #[test]
    fn should_measure_the_opening_only_if_every_stream_had_an_event() {
        let opening = Opening::new(2);
        opening.begin();
        opening.first_event();
        assert_eq!(opening.utilization(1), None);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(5) {
            std::hint::spin_loop();
        }
        opening.first_event();
        assert!(opening.utilization(1).is_some_and(|busy| busy > 0.0));
    }

    #[tokio::test]
    async fn should_notice_its_own_cpu_time() {
        let (value, usage) = metered(async {
            let started = Instant::now();
            let mut value = 0_u64;
            while started.elapsed() < WINDOW * 2 {
                value = std::hint::black_box(value.wrapping_add(1));
            }
            tokio::time::sleep(WINDOW * 2).await;
            value
        })
        .await;
        assert!(value > 0);
        assert_eq!(usage.threads, 1);
        assert!(usage.cpu_seconds > 0.0 && usage.utilization > 0.0, "{usage:?}");
        assert!(usage.peak_utilization >= usage.utilization, "{usage:?}");
    }
}
