//! Workloads oha cannot drive: event streams, WebSocket and JSON-RPC, with their own load driver.
//!
//! The driver opens every connection itself and compares every message with the expected one. It records
//! its own CPU time, because it can be what limits a run: such a run is invalid. The app has cores of its own,
//! because a driver that the app deprives of CPU time would look idle.

mod calls;
mod connection;
mod driver;
mod json_rpc;
pub mod metrics;
mod sse;
mod tally;
mod websocket;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::apps::{AppSet, AppSpec, Language};
use crate::cgroup::{Group, Groups};
use crate::cores::Cores;
use crate::overhead::Origin;
use crate::process::RunningApp;
use crate::results::{App, Load, Measurement, NotSupported, ResultFile, Sample, WorkloadResult};
use crate::statistics::{Percentiles, Spread, to_f64};
use crate::workload::{Category, WorkloadSuite};
use metrics::{DriverUsage, Protocol, StreamMetrics};
use tally::percentiles;

pub use tally::Tally;

const LOGS: &str = "logs";
const FILE_NAME: &str = "streams.json";
const MILLISECONDS_PER_SECOND: f64 = 1_000.0;
const BYTES_PER_KIB: f64 = 1_024.0;
/// How often the memory of an app is read during a run.
const MEMORY_INTERVAL: Duration = Duration::from_millis(50);

/// A check before each run sends the same messages over a few connections.
const CHECKED_CONNECTIONS: u32 = 3;
const CHECKED_EVENTS: u64 = 3;
const CHECK_DURATION: Duration = Duration::from_millis(200);

/// The size of a streamed token with its JSON, roughly.
const TOKEN_BYTES: usize = 64;
const TOKEN_INTERVAL: Duration = Duration::from_millis(100);
const TOKENS: u64 = 50;
/// More than a client that left can wait for.
const ENDLESS: u64 = 1_000_000;
const MESSAGE_BYTES: usize = 128;
const BATCH: u32 = 50;

/// One workload of the driver.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamWorkload {
    pub id: &'static str,
    pub kind: Kind,
}

/// What a workload sends and expects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Many clients that each read one stream of events.
    Events(StreamPlan),
    /// WebSocket connections whose messages come back unchanged.
    WebSocketEcho(CallPlan),
    /// A JSON-RPC method that returns its parameters.
    JsonRpcEcho(CallPlan),
    /// `tools/list` of an MCP server. The harness cannot drive it.
    McpToolsList,
    /// `tools/call` of an MCP server. The harness cannot drive it.
    McpToolsCall,
}

/// The streams of a run, which all begin at the same moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamPlan {
    pub connections: u32,
    /// How many events each stream has.
    pub events: u64,
    /// How long the app waits before each event but the first.
    pub interval: Duration,
    /// The length of the text in each event.
    pub event_bytes: usize,
    /// How many of the clients stop reading for `slow_pause` after the first event.
    pub slow_consumers: u32,
    pub slow_pause: Duration,
    /// Each client closes its connection after this many events; it reads the whole stream if `None`.
    pub read_events: Option<u64>,
}

/// Connections that each wait for the answer to a message before they send the next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CallPlan {
    pub connections: u32,
    /// The length of the text in each message.
    pub message_bytes: usize,
    /// Requests per second over all connections; as fast as the answers arrive if `None`.
    pub rate: Option<f64>,
    /// How many JSON-RPC calls are in each request; single calls, not in a batch, if `None`.
    pub batch: Option<u32>,
    pub duration: Duration,
}

/// A message that must come back unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Echo {
    connection: u32,
    number: u64,
    text: String,
}

/// What a run of the driver observed.
#[derive(Debug)]
pub struct Observation {
    pub tally: Tally,
    /// From the moment all connections were open to the end of the last one.
    pub duration: Duration,
    /// How long the app took to end the streams of clients that had left.
    pub cleanup: Option<Duration>,
    pub driver: DriverUsage,
}

/// How to run the workloads.
#[derive(Debug, Clone)]
pub struct Options {
    /// The ids of the workloads to run; all of them if empty.
    pub workloads: Vec<String>,
    pub runs: usize,
    /// How long a run of messages and answers takes. That of event streams depends on their events.
    pub duration: Duration,
    /// The apps run on theirs. Call [`Cores::pin_driver`] to keep this process off them.
    pub cores: Cores,
    /// An existing directory for the result file. The logs of the apps go to `logs` in it.
    pub output: PathBuf,
}

impl StreamPlan {
    const fn tokens(connections: u32) -> Self {
        Self {
            connections,
            events: TOKENS,
            interval: TOKEN_INTERVAL,
            event_bytes: TOKEN_BYTES,
            slow_consumers: 0,
            slow_pause: Duration::ZERO,
            read_events: None,
        }
    }

    const fn leaves_early(&self) -> bool {
        self.read_events.is_some()
    }

    fn expected_duration(&self) -> Duration {
        let events = u32::try_from(self.read_events.unwrap_or(self.events)).unwrap_or(u32::MAX);
        self.interval.saturating_mul(events) + self.slow_pause
    }
}

impl CallPlan {
    const fn new(connections: u32, rate: Option<f64>, batch: Option<u32>, duration: Duration) -> Self {
        Self {
            connections,
            message_bytes: MESSAGE_BYTES,
            rate,
            batch,
            duration,
        }
    }
}

impl Echo {
    fn new(connection: u32, number: u64, text_bytes: usize) -> Self {
        Self {
            connection,
            number,
            text: "x".repeat(text_bytes),
        }
    }
}

impl Kind {
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        match self {
            Self::Events(_) => Protocol::Sse,
            Self::WebSocketEcho(_) => Protocol::WebSocket,
            Self::JsonRpcEcho(_) => Protocol::JsonRpc,
            Self::McpToolsList | Self::McpToolsCall => Protocol::Mcp,
        }
    }

    /// The same messages over a few connections, to check an app before the load.
    fn check(self) -> Self {
        let calls = |plan: CallPlan| CallPlan {
            connections: plan.connections.min(CHECKED_CONNECTIONS),
            rate: None,
            duration: CHECK_DURATION,
            ..plan
        };
        match self {
            Self::Events(plan) => Self::Events(StreamPlan {
                connections: plan.connections.min(CHECKED_CONNECTIONS),
                events: if plan.leaves_early() {
                    plan.events
                } else {
                    plan.events.min(CHECKED_EVENTS)
                },
                slow_consumers: 0,
                slow_pause: Duration::ZERO,
                ..plan
            }),
            Self::WebSocketEcho(plan) => Self::WebSocketEcho(calls(plan)),
            Self::JsonRpcEcho(plan) => Self::JsonRpcEcho(calls(plan)),
            Self::McpToolsList | Self::McpToolsCall => self,
        }
    }

    /// The load as a result file records it, or `None` for a workload that cannot be driven.
    fn load(&self) -> Option<Load> {
        match self {
            Self::Events(plan) => Some(Load::EventStreams {
                concurrency: plan.connections,
                events: plan.read_events.unwrap_or(plan.events),
                interval_ms: milliseconds(plan.interval),
                event_bytes: plan.event_bytes as u64,
                slow_consumers: plan.slow_consumers,
                slow_pause_ms: milliseconds(plan.slow_pause),
            }),
            Self::WebSocketEcho(plan) | Self::JsonRpcEcho(plan) => Some(Load::Calls {
                concurrency: plan.connections,
                message_bytes: plan.message_bytes as u64,
                batch: plan.batch,
                rate: plan.rate,
            }),
            Self::McpToolsList | Self::McpToolsCall => None,
        }
    }
}

fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Every workload of the driver. `duration` is that of the runs of messages and answers.
#[must_use]
pub fn workloads(duration: Duration) -> Vec<StreamWorkload> {
    let calls = |connections, rate, batch| CallPlan::new(connections, rate, batch, duration);
    [
        ("sse-100", Kind::Events(StreamPlan::tokens(100))),
        ("sse-1000", Kind::Events(StreamPlan::tokens(1_000))),
        ("sse-10000", Kind::Events(StreamPlan::tokens(10_000))),
        (
            "sse-slow-consumer",
            // The events that wait for a slow client take more than the buffers of its socket hold.
            Kind::Events(StreamPlan {
                events: 500,
                interval: Duration::from_millis(10),
                event_bytes: 16 * 1_024,
                slow_consumers: 10,
                slow_pause: Duration::from_secs(3),
                ..StreamPlan::tokens(100)
            }),
        ),
        (
            "sse-disconnect",
            Kind::Events(StreamPlan {
                events: ENDLESS,
                read_events: Some(5),
                ..StreamPlan::tokens(1_000)
            }),
        ),
        ("websocket-echo-1", Kind::WebSocketEcho(calls(1, None, None))),
        ("websocket-echo-64", Kind::WebSocketEcho(calls(64, None, None))),
        (
            "websocket-echo-1000-paced",
            Kind::WebSocketEcho(calls(1_000, Some(10_000.0), None)),
        ),
        ("json-rpc-64", Kind::JsonRpcEcho(calls(64, None, None))),
        ("json-rpc-batch-64", Kind::JsonRpcEcho(calls(64, None, Some(BATCH)))),
        ("mcp-tools-list", Kind::McpToolsList),
        ("mcp-tools-call", Kind::McpToolsCall),
    ]
    .map(|(id, kind)| StreamWorkload { id, kind })
    .into()
}

/// Send the messages of a workload to an app and check what it answers.
///
/// # Errors
/// If the harness has no driver for the workload. What the app does wrong is not an error but counted.
pub async fn drive(kind: Kind, address: SocketAddr) -> Result<Observation, Error> {
    match kind {
        Kind::Events(plan) => Ok(sse::run(plan, address).await),
        Kind::WebSocketEcho(plan) => Ok(websocket::run(plan, address).await),
        Kind::JsonRpcEcho(plan) => Ok(json_rpc::run(plan, address).await),
        Kind::McpToolsList | Kind::McpToolsCall => Err(no_mcp()),
    }
}

/// Run a workload once against an app that just started, and read what the app and the driver used.
/// `app_cores` is how many cores the app has.
///
/// # Errors
/// [`Error::AssertionFailed`] if the app already answers wrongly over a few connections, or if a run cannot
/// be measured.
pub async fn measure(
    workload: &StreamWorkload,
    address: SocketAddr,
    group: &dyn Group,
    app_cores: usize,
) -> Result<Sample, Error> {
    let check = drive(workload.kind.check(), address).await?;
    if !check.tally.unexpected.is_empty() || check.tally.messages == 0 {
        let mut problems: Vec<String> = check.tally.unexpected.into_keys().collect();
        if problems.is_empty() {
            problems.push("there was no message".to_string());
        }
        return Err(Error::AssertionFailed {
            workload: workload.id.to_string(),
            problems,
        });
    }

    let before = group.usage()?;
    let (observation, highest_memory) = watch_memory(group, drive(workload.kind, address)).await?;
    let after = group.usage()?;

    let observation = observation?;
    let connections = workload.kind.load().map_or(1, |load| load.concurrency());
    let growth = highest_memory.saturating_sub(before.memory_bytes);
    Ok(sample(
        workload.kind.protocol(),
        observation,
        app_cores,
        &Measurement {
            duration: Duration::ZERO,
            request_count: 0,
            unexpected: BTreeMap::new(),
            latency_us: percentiles(Vec::new()),
            cpu_time: after.cpu_time.saturating_sub(before.cpu_time),
            peak_memory_bytes: after.peak_memory_bytes,
        },
        to_f64(growth) / f64::from(connections.max(1)),
    ))
}

/// Join what the driver saw with `usage`, which has only the CPU time and the memory of the app.
fn sample(
    protocol: Protocol,
    observation: Observation,
    app_cores: usize,
    usage: &Measurement,
    memory_per_connection_bytes: f64,
) -> Sample {
    let Observation {
        mut tally,
        duration,
        cleanup,
        driver,
    } = observation;
    if driver.is_saturated() {
        tally.unexpected("the load driver was saturated", 1);
    }
    let seconds = duration.as_secs_f64();
    let metrics = StreamMetrics {
        protocol,
        message_count: tally.messages,
        messages_per_second: if seconds > 0.0 {
            to_f64(tally.messages) / seconds
        } else {
            0.0
        },
        inter_event_jitter_us: (protocol == Protocol::Sse).then(|| percentiles(tally.jitter_us)),
        memory_per_connection_bytes,
        disconnect_cleanup_ms: cleanup.map(|time| time.as_secs_f64() * MILLISECONDS_PER_SECOND),
        app_cores,
        driver,
    };
    Sample {
        stream: Some(metrics),
        ..Sample::new(Measurement {
            duration,
            request_count: tally.requests,
            unexpected: tally.unexpected,
            latency_us: percentiles(tally.latencies_us),
            cpu_time: usage.cpu_time,
            peak_memory_bytes: usage.peak_memory_bytes,
        })
    }
}

/// Read the memory of an app until `load` ends, and return the highest value.
async fn watch_memory<T: Send>(group: &dyn Group, load: impl Future<Output = T> + Send) -> Result<(T, u64), Error> {
    let mut load = std::pin::pin!(load);
    let mut ticks = tokio::time::interval(MEMORY_INTERVAL);
    let mut highest = 0;
    loop {
        tokio::select! {
            result = &mut load => return Ok((result, highest)),
            _ = ticks.tick() => highest = highest.max(group.usage()?.memory_bytes),
        }
    }
}

/// Run the workloads against every app that serves them and write one result file for all apps.
///
/// An app is started anew for each run, because an allocator that keeps memory for the next run would hide
/// how much a connection takes. A workload that an app does not serve is listed as not supported.
///
/// # Errors
/// [`Error::AssertionFailed`] if an app answers wrongly before the load, or if an app or a tool fails. No
/// result file is written then.
pub async fn run(apps: &AppSet, options: &Options, groups: &dyn Groups, origin: &Origin) -> Result<ResultFile, Error> {
    let workloads = select(workloads(options.duration), &options.workloads)?;
    let logs = options.output.join(LOGS);
    fs::create_dir_all(&logs).map_err(|source| Error::File {
        path: logs.clone(),
        source,
    })?;
    let mut descriptions = BTreeMap::new();
    for app in apps.iter().filter(|app| !app.protocols.is_empty()) {
        descriptions.insert(app.language, app.describe()?);
    }

    let mut results: Vec<WorkloadResult> = Vec::new();
    let mut not_supported = Vec::new();
    for workload in &workloads {
        let mut baseline: Option<WorkloadResult> = None;
        for language in Language::ALL {
            let (app, load) = match supported(workload.kind, apps.get(language)) {
                Ok(supported) => supported,
                Err(reason) => {
                    not_supported.push(NotSupported {
                        workload: workload.id.to_string(),
                        language: language.to_string(),
                        reason,
                    });
                    continue;
                }
            };
            let mut samples = Vec::with_capacity(options.runs);
            let mut startups = Vec::with_capacity(options.runs);
            for run in 0..options.runs {
                let name = format!("{language}-{}-{run}", workload.id);
                let (sample, startup) = run_once(
                    app,
                    &options.cores,
                    workload,
                    groups,
                    &name,
                    &logs.join(format!("{name}.log")),
                )
                .await?;
                samples.push(sample);
                startups.push(startup.as_secs_f64() * MILLISECONDS_PER_SECOND);
            }
            let description = App {
                startup_ms: if startups.is_empty() {
                    0.0
                } else {
                    Spread::of(startups).median
                },
                ..descriptions[&language].clone()
            };
            let mut result = WorkloadResult::new(workload.id.to_string(), Category::Raw, description, load, samples);
            if let Some(baseline) = &baseline {
                // The noise floor is that of the HTTP workloads, so that it gives no verdict here.
                result.compare_with(baseline, None);
            } else if language == Language::Rust {
                baseline = Some(result.clone());
            }
            results.push(result);
        }
    }

    let Origin { run, host, .. } = origin.clone();
    let mut file = ResultFile::new(run, host, None, results);
    file.not_supported = not_supported;
    file.write(&options.output.join(FILE_NAME))?;
    Ok(file)
}

async fn run_once(
    app: &AppSpec,
    cores: &Cores,
    workload: &StreamWorkload,
    groups: &dyn Groups,
    name: &str,
    log: &Path,
) -> Result<(Sample, Duration), Error> {
    // Any answer shows that the app runs, also that there is no such route.
    let suite = WorkloadSuite::bundled()?;
    let probe = suite
        .cases()
        .next()
        .ok_or_else(|| Error::UnknownWorkload("any".to_string()))?;
    let pinned = AppSpec {
        command: cores.pin_app(&app.command),
        ..app.clone()
    };
    let running = RunningApp::start(&pinned, &[], groups, name, probe, log).await?;
    let sample = measure(workload, running.address(), running.group(), cores.app_count()).await?;
    let startup = running.startup();
    running.stop().await?;
    Ok((sample, startup))
}

/// The app and the load, or why the workload is not run.
fn supported(kind: Kind, app: Option<&AppSpec>) -> Result<(&AppSpec, Load), String> {
    let load = kind.load().ok_or_else(|| no_mcp().to_string())?;
    let app = app.ok_or("the list of apps has no app for the language")?;
    let protocol = kind.protocol();
    if app.protocols.contains(&protocol) {
        Ok((app, load))
    } else {
        Err(format!("the app does not serve {protocol}"))
    }
}

const fn no_mcp() -> Error {
    Error::NotSupported("Spikard does not serve MCP, and the harness has no driver for it")
}

fn select(workloads: Vec<StreamWorkload>, ids: &[String]) -> Result<Vec<StreamWorkload>, Error> {
    if let Some(unknown) = ids
        .iter()
        .find(|id| workloads.iter().all(|workload| workload.id != **id))
    {
        return Err(Error::UnknownWorkload(unknown.clone()));
    }
    Ok(workloads
        .into_iter()
        .filter(|workload| ids.is_empty() || ids.iter().any(|id| id == workload.id))
        .collect())
}

/// Results that have no summary, because fewer than five of their runs were valid.
#[must_use]
pub fn incomplete(file: &ResultFile) -> Vec<String> {
    file.results
        .iter()
        .filter(|result| result.summary.is_none())
        .map(|result| {
            let mut unexpected: BTreeMap<&str, u64> = BTreeMap::new();
            for (description, count) in result.samples.iter().flat_map(|sample| &sample.unexpected) {
                *unexpected.entry(description).or_default() += count;
            }
            format!("{}: {}: {unexpected:?}", result.app.language, result.workload)
        })
        .collect()
}

/// The medians as a Markdown table, and the workloads that were not run.
#[must_use]
pub fn table(file: &ResultFile) -> String {
    let mut text = String::from(
        "Medians. The latency is that of the first event for SSE, and that of a whole answer otherwise.\n\n\
         | Workload | Language | p50 ms | p99 ms | Messages/s | Jitter p99 ms | KiB/connection | Cleanup ms | Driver CPU peak |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
    );
    for result in &file.results {
        let Some((summary, stream)) = result
            .summary
            .as_ref()
            .and_then(|summary| Some((summary, summary.stream.as_ref()?)))
        else {
            continue;
        };
        let milliseconds = |spread: Spread| format!("{:.2}", spread.median / MILLISECONDS_PER_SECOND);
        let jitter = stream
            .inter_event_jitter_us
            .map_or_else(|| "-".to_string(), |Percentiles { p99, .. }| milliseconds(p99));
        let cleanup = stream
            .disconnect_cleanup_ms
            .map_or_else(|| "-".to_string(), |spread| format!("{:.2}", spread.median));
        // Writing to a string does not fail.
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {:.0} | {jitter} | {:.1} | {cleanup} | {:.0}% |",
            result.workload,
            result.app.language,
            milliseconds(summary.latency_us.p50),
            milliseconds(summary.latency_us.p99),
            stream.messages_per_second.median,
            stream.memory_per_connection_bytes.median / BYTES_PER_KIB,
            stream.driver_peak_utilization.median * 100.0,
        );
    }
    if !file.not_supported.is_empty() {
        text.push_str("\nNot supported:\n\n");
        for NotSupported {
            workload,
            language,
            reason,
        } in &file.not_supported
        {
            let _ = writeln!(text, "- {workload}, {language}: {reason}");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation(driver: DriverUsage) -> Observation {
        let mut tally = Tally {
            requests: 1,
            messages: 10,
            ..Tally::default()
        };
        tally.latency(Duration::from_millis(1));
        Observation {
            tally,
            duration: Duration::from_secs(2),
            cleanup: None,
            driver,
        }
    }

    fn sample_with(driver: DriverUsage) -> Sample {
        let usage = Measurement {
            duration: Duration::ZERO,
            request_count: 0,
            unexpected: BTreeMap::new(),
            latency_us: percentiles(Vec::new()),
            cpu_time: Duration::from_secs(1),
            peak_memory_bytes: 1_024,
        };
        sample(Protocol::WebSocket, observation(driver), 1, &usage, 512.0)
    }

    #[test]
    fn should_invalidate_the_run_of_a_saturated_driver() {
        let mut driver = DriverUsage::new(Duration::from_secs(1), Duration::from_secs(2), 2);
        let valid = sample_with(driver);
        assert!(valid.valid);
        let metrics = valid.stream.expect("the metrics of a stream");
        assert!((metrics.driver.cpu_seconds - 1.0).abs() < 1e-9);
        assert!((metrics.messages_per_second - 5.0).abs() < 1e-9);

        // Only for a part of the run.
        driver.include_window(1.0);
        let saturated = sample_with(driver);
        assert!(!saturated.valid);
        assert_eq!(
            saturated.unexpected,
            BTreeMap::from([("the load driver was saturated".to_string(), 1)])
        );
    }

    #[test]
    fn should_have_the_streams_the_issue_asks_for() {
        let workloads = workloads(Duration::from_secs(1));
        let streams: Vec<u32> = workloads
            .iter()
            .filter(|workload| workload.id.trim_start_matches("sse-").parse::<u32>().is_ok())
            .filter_map(|workload| workload.kind.load())
            .map(|load| load.concurrency())
            .collect();
        assert_eq!(streams, [100, 1_000, 10_000]);
        let ids: std::collections::BTreeSet<&str> = workloads.iter().map(|workload| workload.id).collect();
        assert_eq!(ids.len(), workloads.len());
    }

    #[test]
    fn should_record_all_that_defines_the_load() {
        let load = |id: &str| {
            let workload = select(workloads(Duration::ZERO), &[id.to_string()]).expect("a known workload");
            serde_json::to_value(workload[0].kind.load()).expect("JSON")
        };
        assert_eq!(
            load("sse-slow-consumer"),
            serde_json::json!({
                "mode": "event_streams", "concurrency": 100, "events": 500, "interval_ms": 10,
                "event_bytes": 16_384, "slow_consumers": 10, "slow_pause_ms": 3_000
            })
        );
        assert_eq!(
            load("json-rpc-batch-64"),
            serde_json::json!({
                "mode": "calls", "concurrency": 64, "message_bytes": 128, "batch": 50, "rate": null
            })
        );
        assert_eq!(
            load("websocket-echo-1000-paced"),
            serde_json::json!({
                "mode": "calls", "concurrency": 1_000, "message_bytes": 128, "batch": null, "rate": 10_000.0
            })
        );
    }

    #[test]
    fn should_not_ignore_an_unknown_workload() {
        let ids = ["sse-100", "sse"].map(String::from);
        let result = select(workloads(Duration::ZERO), &ids);
        assert!(matches!(result, Err(Error::UnknownWorkload(id)) if id == "sse"));
    }

    #[test]
    fn should_check_a_stream_to_its_end() {
        let Kind::Events(plan) = Kind::Events(StreamPlan::tokens(1_000)).check() else {
            panic!("the check of a stream is one");
        };
        assert_eq!((plan.connections, plan.events), (CHECKED_CONNECTIONS, CHECKED_EVENTS));
    }
}
