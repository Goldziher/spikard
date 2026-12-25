//! Medians over repeated runs, and which differences between them are more than noise.

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::host::HostInfo;
use crate::results::Sample;
use crate::stream::metrics::{StreamMetrics, StreamSummary};

/// The fewest valid runs a result is computed from.
pub const MIN_RUNS: usize = 5;

/// One value for each reported percentile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Percentiles<T> {
    pub p50: T,
    pub p90: T,
    pub p99: T,
    pub p99_9: T,
}

impl<T> Percentiles<T> {
    fn zip<U>(self, other: Percentiles<U>) -> Percentiles<(T, U)> {
        Percentiles {
            p50: (self.p50, other.p50),
            p90: (self.p90, other.p90),
            p99: (self.p99, other.p99),
            p99_9: (self.p99_9, other.p99_9),
        }
    }

    fn map<U>(self, convert: impl Fn(T) -> U) -> Percentiles<U> {
        Percentiles {
            p50: convert(self.p50),
            p90: convert(self.p90),
            p99: convert(self.p99),
            p99_9: convert(self.p99_9),
        }
    }
}

/// The median of the runs and how far they lie apart.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spread {
    pub median: f64,
    pub min: f64,
    pub max: f64,
}

/// What is reported for a workload: the valid runs taken together.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    /// The number of valid runs.
    pub runs: usize,
    pub requests_per_second: Spread,
    pub latency_us: Percentiles<Spread>,
    pub cpu_seconds_per_1000_requests: Spread,
    pub peak_memory_bytes: Spread,
    /// `None` for the HTTP workloads.
    pub stream: Option<StreamSummary>,
}

/// The largest relative differences between two sets of runs of the same app on one host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseFloor {
    /// The run that measured it.
    pub run_id: String,
    pub host: HostInfo,
    /// How many pairs of sets were compared.
    pub pairs: usize,
    pub requests_per_second: f64,
    pub latency_us: Percentiles<f64>,
}

/// How a median compares with the baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The difference is not larger than the noise floor.
    Tie,
    Higher,
    Lower,
}

/// A median divided by that of the baseline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ratio {
    pub ratio: f64,
    /// `None` without a noise floor: the ratio is then a number, not a finding.
    pub verdict: Option<Verdict>,
}

/// One app compared with the baseline from the same host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub requests_per_second: Ratio,
    pub latency_us: Percentiles<Ratio>,
}

impl Summary {
    /// Summarize the valid runs, or `None` if there are fewer than [`MIN_RUNS`].
    #[must_use]
    pub fn of(samples: &[Sample]) -> Option<Self> {
        let valid: Vec<&Sample> = samples.iter().filter(|sample| sample.valid).collect();
        if valid.len() < MIN_RUNS {
            return None;
        }
        let streams: Vec<&StreamMetrics> = valid.iter().filter_map(|sample| sample.stream.as_ref()).collect();
        let spread = |value: &dyn Fn(&Sample) -> f64| Spread::of(valid.iter().map(|sample| value(sample)).collect());
        Some(Self {
            runs: valid.len(),
            requests_per_second: spread(&|sample| sample.requests_per_second),
            latency_us: Percentiles {
                p50: spread(&|sample| sample.latency_us.p50),
                p90: spread(&|sample| sample.latency_us.p90),
                p99: spread(&|sample| sample.latency_us.p99),
                p99_9: spread(&|sample| sample.latency_us.p99_9),
            },
            cpu_seconds_per_1000_requests: spread(&|sample| sample.cpu_seconds_per_1000_requests),
            peak_memory_bytes: spread(&|sample| to_f64(sample.peak_memory_bytes)),
            stream: StreamSummary::of(&streams),
        })
    }
}

impl Spread {
    /// `values` must not be empty.
    pub(crate) fn of(mut values: Vec<f64>) -> Self {
        values.sort_by(f64::total_cmp);
        let upper = values.len() / 2;
        let median = if values.len().is_multiple_of(2) {
            f64::midpoint(values[upper - 1], values[upper])
        } else {
            values[upper]
        };
        Self {
            median,
            min: values[0],
            max: values[values.len() - 1],
        }
    }
}

impl NoiseFloor {
    /// Measure the noise from pairs of summaries. Both of a pair must come from the same app and workload.
    ///
    /// # Errors
    /// If there is no pair or a median is not positive.
    pub fn measure(run_id: String, host: HostInfo, pairs: &[(Summary, Summary)]) -> Result<Self, Error> {
        if pairs.is_empty() {
            return Err(Error::NoiseFloor("there is no pair of runs to compare"));
        }
        let largest = |median: &dyn Fn(&Summary) -> f64| {
            let difference = pairs
                .iter()
                .map(|(first, second)| relative_difference(median(first), median(second)))
                .fold(0.0, f64::max);
            if difference.is_finite() {
                Ok(difference)
            } else {
                Err(Error::NoiseFloor("a median is not positive"))
            }
        };
        Ok(Self {
            run_id,
            host,
            pairs: pairs.len(),
            requests_per_second: largest(&|summary| summary.requests_per_second.median)?,
            latency_us: Percentiles {
                p50: largest(&|summary| summary.latency_us.p50.median)?,
                p90: largest(&|summary| summary.latency_us.p90.median)?,
                p99: largest(&|summary| summary.latency_us.p99.median)?,
                p99_9: largest(&|summary| summary.latency_us.p99_9.median)?,
            },
        })
    }
}

impl Comparison {
    /// Compare an app with the baseline. There is no verdict without a measured noise floor.
    #[must_use]
    pub fn new(app: &Summary, baseline: &Summary, noise_floor: Option<&NoiseFloor>) -> Self {
        let latency_noise = noise_floor.map_or(
            Percentiles {
                p50: None,
                p90: None,
                p99: None,
                p99_9: None,
            },
            |noise_floor| noise_floor.latency_us.map(Some),
        );
        Self {
            requests_per_second: Ratio::new(
                app.requests_per_second.median,
                baseline.requests_per_second.median,
                noise_floor.map(|noise_floor| noise_floor.requests_per_second),
            ),
            latency_us: app
                .latency_us
                .zip(baseline.latency_us)
                .zip(latency_noise)
                .map(|((app, baseline), noise_floor)| Ratio::new(app.median, baseline.median, noise_floor)),
        }
    }
}

impl Ratio {
    fn new(value: f64, baseline: f64, noise_floor: Option<f64>) -> Self {
        let verdict = noise_floor.map(|noise_floor| {
            if relative_difference(value, baseline) <= noise_floor {
                Verdict::Tie
            } else if value > baseline {
                Verdict::Higher
            } else {
                Verdict::Lower
            }
        });
        Self {
            ratio: value / baseline,
            verdict,
        }
    }
}

/// The difference relative to the smaller value, so that the order of the two does not matter. Infinite
/// if one of them is not positive.
fn relative_difference(first: f64, second: f64) -> f64 {
    let smaller = first.min(second);
    if smaller > 0.0 {
        (first - second).abs() / smaller
    } else {
        f64::INFINITY
    }
}

/// Exact up to 2^53, which no count or size in a result reaches.
#[expect(clippy::cast_precision_loss, reason = "exact up to 2^53")]
pub(crate) const fn to_f64(value: u64) -> f64 {
    value as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spread(median: f64) -> Spread {
        Spread {
            median,
            min: median / 2.0,
            max: median * 2.0,
        }
    }

    fn summary(requests_per_second: f64, latency: f64) -> Summary {
        Summary {
            runs: MIN_RUNS,
            requests_per_second: spread(requests_per_second),
            latency_us: Percentiles {
                p50: spread(latency),
                p90: spread(latency * 2.0),
                p99: spread(latency * 4.0),
                p99_9: spread(latency * 8.0),
            },
            cpu_seconds_per_1000_requests: spread(1.0),
            peak_memory_bytes: spread(1.0),
            stream: None,
        }
    }

    fn host() -> HostInfo {
        HostInfo {
            cpu_model: "test".to_string(),
            logical_cores: 1,
            memory_bytes: 1,
            kernel: "test".to_string(),
        }
    }

    #[test]
    fn should_take_the_median_of_odd_and_even_counts() {
        let expected = Spread {
            median: 3.0,
            min: 1.0,
            max: 9.0,
        };
        assert_eq!(Spread::of(vec![9.0, 1.0, 3.0]), expected);
        assert_eq!(Spread::of(vec![9.0, 4.0, 1.0, 2.0]), expected);
    }

    #[test]
    fn should_report_the_largest_difference_as_the_noise_floor() {
        let pairs = [
            (summary(100.0, 10.0), summary(100.0, 10.0)),
            (summary(125.0, 10.0), summary(100.0, 15.0)),
        ];
        let floor = NoiseFloor::measure("a-a".to_string(), host(), &pairs).expect("positive medians");
        assert_eq!(
            floor,
            NoiseFloor {
                run_id: "a-a".to_string(),
                host: host(),
                pairs: 2,
                requests_per_second: 0.25,
                latency_us: Percentiles {
                    p50: 0.5,
                    p90: 0.5,
                    p99: 0.5,
                    p99_9: 0.5,
                },
            }
        );
    }

    #[test]
    fn should_not_invent_a_noise_floor() {
        assert!(NoiseFloor::measure("a-a".to_string(), host(), &[]).is_err());
        let pairs = [(summary(0.0, 10.0), summary(100.0, 10.0))];
        assert!(NoiseFloor::measure("a-a".to_string(), host(), &pairs).is_err());
    }

    #[test]
    fn should_report_a_difference_within_the_noise_floor_as_a_tie() {
        let pairs = [(summary(125.0, 10.0), summary(100.0, 15.0))];
        let floor = NoiseFloor::measure("a-a".to_string(), host(), &pairs).expect("positive medians");
        let baseline = summary(100.0, 10.0);

        let tie = Comparison::new(&summary(125.0, 12.5), &baseline, Some(&floor));
        assert_eq!(
            tie.requests_per_second,
            Ratio {
                ratio: 1.25,
                verdict: Some(Verdict::Tie)
            }
        );
        assert_eq!(tie.latency_us.p99_9.verdict, Some(Verdict::Tie));

        let different = Comparison::new(&summary(50.0, 20.0), &baseline, Some(&floor));
        assert_eq!(
            different.requests_per_second,
            Ratio {
                ratio: 0.5,
                verdict: Some(Verdict::Lower)
            }
        );
        assert_eq!(
            different.latency_us.p50,
            Ratio {
                ratio: 2.0,
                verdict: Some(Verdict::Higher)
            }
        );
    }
    #[test]
    fn should_give_a_ratio_but_no_verdict_without_a_noise_floor() {
        let comparison = Comparison::new(&summary(50.0, 20.0), &summary(100.0, 10.0), None);
        let half = Ratio {
            ratio: 0.5,
            verdict: None,
        };
        let double = Ratio {
            ratio: 2.0,
            verdict: None,
        };
        assert_eq!(
            comparison,
            Comparison {
                requests_per_second: half,
                latency_us: Percentiles {
                    p50: double,
                    p90: double,
                    p99: double,
                    p99_9: double,
                },
            }
        );
    }
}
