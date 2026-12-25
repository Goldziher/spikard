//! What a benchmark run writes. `schema/result.schema.json` describes it for other readers.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::host::{self, HostInfo};
use crate::statistics::{Comparison, NoiseFloor, Percentiles, Summary, to_f64};
use crate::stream::metrics::StreamMetrics;
use crate::workload::Category;
use crate::{Error, schema};

/// The version of the result schema. Raise it with every change to `schema/result.schema.json`.
pub const SCHEMA_VERSION: u32 = 2;

const DOCUMENT: &str = "the result file";
const SCHEMA: &str = include_str!("../schema/result.schema.json");

/// The results of one app, or of several, from one run on one host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultFile {
    schema_version: u32,
    pub run: Run,
    pub host: HostInfo,
    /// `None` until it was measured on this host. No verdict is given without it.
    pub noise_floor: Option<NoiseFloor>,
    pub results: Vec<WorkloadResult>,
    /// The workloads that were asked for but could not be run.
    pub not_supported: Vec<NotSupported>,
}

/// A workload without a result, because the app or the harness lacks something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotSupported {
    pub workload: String,
    pub language: String,
    pub reason: String,
}

/// Where and when the numbers were produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub id: String,
    /// Seconds since the Unix epoch.
    pub started_at: u64,
    pub spikard_sha: String,
    /// The commit of the comparison suite, if the harness ran from that repository.
    pub suite_sha: Option<String>,
    /// The workflow run that produced the file.
    pub url: Option<String>,
}

/// One workload run against one app under one load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkloadResult {
    pub workload: String,
    pub category: Category,
    pub app: App,
    pub load: Load,
    /// Every run, the invalid ones included.
    pub samples: Vec<Sample>,
    /// `None` if too few runs were valid.
    pub summary: Option<Summary>,
    /// Compared with the Rust app from the same run. `None` for that app, and if either has no summary.
    pub overhead: Option<Comparison>,
}

/// The app under test.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    pub framework: String,
    pub language: String,
    pub workers: u32,
    /// Versions by tool, for example the compiler or interpreter and the framework.
    pub tool_versions: BTreeMap<String, String>,
    /// Digests by image name; empty if the app did not run in a container.
    pub image_digests: BTreeMap<String, String>,
    /// From starting the process to its first response.
    pub startup_ms: f64,
    /// `None` for a language that does not import modules when it starts.
    pub cold_import_ms: Option<f64>,
    pub package_bytes: u64,
    /// `None` if the app did not run in a container.
    pub container_bytes: Option<u64>,
}

/// How requests are sent.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Load {
    /// Each connection sends its next request when it has the response to the last one.
    ClosedLoop { concurrency: u32 },
    /// Requests are sent at a fixed rate, whether or not earlier ones were answered.
    FixedRate { concurrency: u32, rate: f64 },
    /// Each connection reads one stream of events, and all streams begin at the same moment.
    EventStreams {
        concurrency: u32,
        /// How many events each client reads.
        events: u64,
        /// How long the app waits before each event but the first.
        interval_ms: u64,
        /// The length of the text in each event.
        event_bytes: u64,
        /// How many of the clients stop reading for a while after the first event.
        slow_consumers: u32,
        /// How long they stop.
        slow_pause_ms: u64,
    },
    /// Each connection sends a message or a batch, and waits for the answer before it sends the next.
    Calls {
        concurrency: u32,
        /// The length of the text in each message, or in each call of a batch.
        message_bytes: u64,
        /// How many JSON-RPC calls are in each request. `None` if they are not in a batch.
        batch: Option<u32>,
        /// Requests per second over all connections. As fast as the answers arrive if `None`.
        rate: Option<f64>,
    },
}

impl Load {
    /// The number of concurrent connections.
    #[must_use]
    pub const fn concurrency(&self) -> u32 {
        match self {
            Self::ClosedLoop { concurrency }
            | Self::FixedRate { concurrency, .. }
            | Self::EventStreams { concurrency, .. }
            | Self::Calls { concurrency, .. } => *concurrency,
        }
    }
}

/// What a load generator observed in one run.
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    pub duration: Duration,
    /// All requests that were sent, whatever became of them.
    pub request_count: u64,
    /// Everything other than the expected response, counted by a short description such as `status 500`.
    pub unexpected: BTreeMap<String, u64>,
    pub latency_us: Percentiles<f64>,
    pub cpu_time: Duration,
    pub peak_memory_bytes: u64,
}

/// One run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    /// False if any response was not the expected one, or if there was none.
    pub valid: bool,
    pub duration_seconds: f64,
    pub request_count: u64,
    pub error_count: u64,
    /// The errors by description.
    pub unexpected: BTreeMap<String, u64>,
    pub requests_per_second: f64,
    pub latency_us: Percentiles<f64>,
    pub cpu_seconds_per_1000_requests: f64,
    pub peak_memory_bytes: u64,
    /// `None` for the HTTP workloads.
    pub stream: Option<StreamMetrics>,
}

impl Run {
    /// This run, with the link to its workflow run if it is one of GitHub Actions.
    ///
    /// # Errors
    /// As for [`host::commit`], or if the clock is wrong.
    pub fn current(repository: &Path) -> Result<Self, Error> {
        let started_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| Error::Host(format!("its clock is wrong: {error}")))?
            .as_secs();
        let variable = |name| std::env::var(name).ok();
        let workflow = variable("GITHUB_SERVER_URL")
            .zip(variable("GITHUB_REPOSITORY"))
            .zip(variable("GITHUB_RUN_ID"));
        Ok(Self {
            id: workflow.as_ref().map_or_else(
                || format!("local-{started_at}"),
                |(_, run)| format!("github-{run}-{started_at}"),
            ),
            started_at,
            spikard_sha: host::commit(repository)?,
            suite_sha: None,
            url: workflow.map(|((server, repository), run)| format!("{server}/{repository}/actions/runs/{run}")),
        })
    }
}

impl Sample {
    /// Judge a run. A single unexpected response makes it invalid.
    #[must_use]
    pub fn new(measurement: Measurement) -> Self {
        let error_count = measurement.unexpected.values().sum();
        let duration_seconds = measurement.duration.as_secs_f64();
        let requests = to_f64(measurement.request_count);
        let per = |amount: f64, unit: f64| if unit > 0.0 { amount / unit } else { 0.0 };
        Self {
            valid: error_count == 0 && measurement.request_count > 0,
            duration_seconds,
            request_count: measurement.request_count,
            error_count,
            unexpected: measurement.unexpected,
            requests_per_second: per(requests, duration_seconds),
            latency_us: measurement.latency_us,
            cpu_seconds_per_1000_requests: per(measurement.cpu_time.as_secs_f64() * 1_000.0, requests),
            peak_memory_bytes: measurement.peak_memory_bytes,
            stream: None,
        }
    }
}

impl WorkloadResult {
    /// Summarize the valid samples of a workload.
    #[must_use]
    pub fn new(workload: String, category: Category, app: App, load: Load, samples: Vec<Sample>) -> Self {
        let summary = Summary::of(&samples);
        Self {
            workload,
            category,
            app,
            load,
            samples,
            summary,
            overhead: None,
        }
    }

    /// The workload and its load, for messages.
    #[must_use]
    pub fn description(&self) -> String {
        format!("{} with {} connections", self.workload, self.load.concurrency())
    }

    /// Whether both are of the same workload, load and language.
    fn is_counterpart_of(&self, other: &Self) -> bool {
        self.workload == other.workload && self.load == other.load && self.app.language == other.app.language
    }

    /// Compare with the result of the Rust app for the same workload and load, from the same run.
    pub fn compare_with(&mut self, baseline: &Self, noise_floor: Option<&NoiseFloor>) {
        self.overhead = self
            .summary
            .as_ref()
            .zip(baseline.summary.as_ref())
            .map(|(app, baseline)| Comparison::new(app, baseline, noise_floor));
    }
}

impl ResultFile {
    /// A result file in the current version of the schema.
    #[must_use]
    pub const fn new(run: Run, host: HostInfo, noise_floor: Option<NoiseFloor>, results: Vec<WorkloadResult>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            run,
            host,
            noise_floor,
            results,
            not_supported: Vec::new(),
        }
    }

    /// Read a result file.
    ///
    /// # Errors
    /// [`Error::UnknownSchemaVersion`] if this harness does not know the version, or if the file is
    /// invalid.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let document: Value = serde_json::from_str(text)?;
        let version = document.get("schema_version").unwrap_or(&Value::Null);
        if version.as_u64() != Some(u64::from(SCHEMA_VERSION)) {
            return Err(Error::UnknownSchemaVersion {
                found: version.to_string(),
            });
        }
        schema::validate(DOCUMENT, SCHEMA, &document)?;
        let file: Self = serde_json::from_value(document)?;
        file.check_noise_floor()?;
        Ok(file)
    }

    /// Write the file. Nothing is written if it does not satisfy the schema.
    ///
    /// # Errors
    /// If the file is invalid or cannot be written.
    pub fn write(&self, path: &Path) -> Result<(), Error> {
        self.check_noise_floor()?;
        let document = serde_json::to_value(self)?;
        schema::validate(DOCUMENT, SCHEMA, &document)?;
        let text = format!("{}\n", serde_json::to_string_pretty(&document)?);
        std::fs::write(path, text).map_err(|source| Error::File {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Remove the results that have no summary in this file or in `other` from both, so that the noise floor can
    /// be measured from the rest. Returns what was removed.
    ///
    /// # Errors
    /// If no result is left in one of the files.
    pub fn remove_incomplete(&mut self, other: &mut Self) -> Result<Vec<String>, Error> {
        let mut incomplete: Vec<WorkloadResult> = Vec::new();
        for result in self.results.iter().chain(&other.results) {
            if result.summary.is_none() && !incomplete.iter().any(|known| known.is_counterpart_of(result)) {
                incomplete.push(result.clone());
            }
        }
        let is_complete = |result: &WorkloadResult| !incomplete.iter().any(|removed| removed.is_counterpart_of(result));
        self.results.retain(is_complete);
        other.results.retain(is_complete);
        if self.results.is_empty() || other.results.is_empty() {
            return Err(Error::NoiseFloor("an app has no result that is complete in both files"));
        }
        Ok(incomplete
            .iter()
            .map(|result| format!("{}: {}", result.app.language, result.description()))
            .collect())
    }

    /// Measure the noise floor from pairs of files that were written by two runs of the same apps on one
    /// host, with nothing changed in between.
    ///
    /// # Errors
    /// If the runs were on different hosts, or a result of one has no counterpart or no summary.
    pub fn noise_floor(pairs: &[(Self, Self)]) -> Result<NoiseFloor, Error> {
        let Some((latest, _)) = pairs.last() else {
            return Err(Error::NoiseFloor("there is no pair of files"));
        };
        let mut summaries = Vec::new();
        for (first, second) in pairs {
            if first.host != latest.host || second.host != latest.host {
                return Err(Error::NoiseFloor("the files are from different hosts"));
            }
            if first.results.len() != second.results.len() {
                return Err(Error::NoiseFloor("two files of a pair have different results"));
            }
            for result in &first.results {
                let counterpart = second.results.iter().find(|other| other.is_counterpart_of(result));
                let counterpart = counterpart.ok_or(Error::NoiseFloor("two files of a pair have different results"))?;
                let pair = result.summary.clone().zip(counterpart.summary.clone());
                summaries.push(pair.ok_or(Error::NoiseFloor("a result has no summary"))?);
            }
        }
        NoiseFloor::measure(latest.run.id.clone(), latest.host.clone(), &summaries)
    }

    /// The results by category. A table shows the results of one category only.
    #[must_use]
    pub fn tables(&self) -> BTreeMap<Category, Vec<&WorkloadResult>> {
        let mut tables: BTreeMap<Category, Vec<&WorkloadResult>> = BTreeMap::new();
        for result in &self.results {
            tables.entry(result.category).or_default().push(result);
        }
        tables
    }

    fn check_noise_floor(&self) -> Result<(), Error> {
        match &self.noise_floor {
            Some(noise_floor) if noise_floor.host != self.host => Err(Error::InvalidDocument {
                document: DOCUMENT.to_string(),
                problems: vec!["the noise floor was measured on another host".to_string()],
            }),
            _ => Ok(()),
        }
    }
}
