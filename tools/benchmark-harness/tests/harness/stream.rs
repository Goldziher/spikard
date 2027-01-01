//! The driver of event streams, WebSocket and JSON-RPC against a spikard server.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use benchmark_harness::Error;
use benchmark_harness::apps::AppSet;
use benchmark_harness::cgroup::{Group, Groups, Usage};
use benchmark_harness::cores::Cores;
use benchmark_harness::host::HostInfo;
use benchmark_harness::overhead::Origin;
use benchmark_harness::process;
use benchmark_harness::results::{NotSupported, ResultFile, Run, SCHEMA_VERSION, Sample};
use benchmark_harness::stream::metrics::Protocol;
use benchmark_harness::stream::{self, CallPlan, Kind, Observation, Options, StreamPlan, StreamWorkload};
use serde_json::json;
use tempfile::TempDir;
use tokio::net::TcpListener;

use crate::example;
use crate::streamer::{self, Fault};

const BYTES_PER_KIB: u64 = 1_024;

/// Groups that are directories, and read the resident memory of the app from `/proc`.
struct ProcessGroups {
    directory: TempDir,
    created: AtomicU64,
}

struct ProcessGroup(PathBuf);

impl ProcessGroups {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
            created: AtomicU64::new(0),
        }
    }
}

impl Groups for ProcessGroups {
    fn create(&self, name: &str) -> Result<Box<dyn Group>, Error> {
        self.created.fetch_add(1, Ordering::Relaxed);
        let directory = self.directory.path().join(name);
        std::fs::create_dir(&directory).expect("a new group");
        Ok(Box::new(ProcessGroup(directory)))
    }
}

impl ProcessGroup {
    fn status_kib(status: &str, name: &str) -> u64 {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|value| value.trim().strip_suffix(" kB"))
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("the status has no {name}: {status}"))
    }
}

impl Group for ProcessGroup {
    fn processes_file(&self) -> PathBuf {
        self.0.join("cgroup.procs")
    }

    fn usage(&self) -> Result<Usage, Error> {
        let process = std::fs::read_to_string(self.processes_file()).expect("the app joined");
        let status = std::fs::read_to_string(format!("/proc/{}/status", process.trim())).expect("the app runs");
        Ok(Usage {
            cpu_time: Duration::ZERO,
            peak_memory_bytes: Self::status_kib(&status, "VmHWM:") * BYTES_PER_KIB,
            memory_bytes: Self::status_kib(&status, "VmRSS:") * BYTES_PER_KIB,
        })
    }

    fn remove(&self) -> Result<(), Error> {
        std::fs::remove_dir_all(&self.0).expect("the group exists");
        Ok(())
    }
}

/// Serve the stream endpoints in this process. The server stops with the test's runtime.
async fn start(fault: Fault) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    tokio::spawn(async move { axum::serve(listener, streamer::router(fault)).await });
    address
}

const fn streams(connections: u32) -> StreamPlan {
    StreamPlan {
        connections,
        events: 10,
        interval: Duration::from_millis(5),
        event_bytes: 32,
        slow_consumers: 0,
        slow_pause: Duration::ZERO,
        read_events: None,
    }
}

/// Paced, so that neither the driver nor the server of a test is ever busy.
const fn calls(batch: Option<u32>) -> CallPlan {
    CallPlan {
        connections: 4,
        message_bytes: 32,
        rate: Some(100.0),
        batch,
        duration: Duration::from_millis(400),
    }
}

async fn drive(kind: Kind, fault: Fault) -> Observation {
    let address = start(fault).await;
    stream::drive(kind, address).await.expect("a workload with a driver")
}

fn unexpected(problems: &[(&str, u64)]) -> BTreeMap<String, u64> {
    problems
        .iter()
        .map(|(problem, count)| ((*problem).to_string(), *count))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn should_read_every_event_of_every_stream() {
    let Observation {
        tally,
        duration,
        cleanup,
        driver,
    } = drive(Kind::Events(streams(20)), Fault::None).await;
    assert_eq!(tally.unexpected, BTreeMap::new());
    assert_eq!((tally.requests, tally.messages), (20, 200));
    assert_eq!(tally.latencies_us.len(), 20);
    // Between ten events are nine gaps.
    assert_eq!(tally.jitter_us.len(), 180);
    assert!(duration >= Duration::from_millis(45), "{duration:?}");
    assert_eq!(cleanup, None);
    assert!(
        driver.utilization > 0.0 && driver.peak_utilization >= driver.utilization,
        "{driver:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn should_notice_a_server_that_drops_or_swaps_events() {
    // The app ends a stream after event 9, so that only the event it left out is missing.
    let dropped = drive(Kind::Events(streams(3)), Fault::DropEvent).await.tally;
    assert_eq!(dropped.unexpected, unexpected(&[("missing events", 3)]));
    assert_eq!(dropped.messages, 27);

    let swapped = drive(Kind::Events(streams(3)), Fault::SwapEvents).await.tally;
    assert_eq!(
        swapped.unexpected,
        unexpected(&[("events out of order or repeated", 3), ("missing events", 3)])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn should_give_a_slow_client_all_its_events() {
    let plan = StreamPlan {
        events: 200,
        interval: Duration::from_millis(1),
        event_bytes: 16_384,
        slow_consumers: 2,
        slow_pause: Duration::from_millis(500),
        ..streams(4)
    };
    let observation = drive(Kind::Events(plan), Fault::None).await;
    assert_eq!(observation.tally.unexpected, BTreeMap::new());
    assert_eq!(observation.tally.messages, 800);
    // The pauses of the slow clients are not jitter of the server.
    assert_eq!(observation.tally.jitter_us.len(), 2 * 199);
    assert!(observation.duration >= plan.slow_pause);
}

const fn leaving() -> Kind {
    Kind::Events(StreamPlan {
        events: 1_000_000,
        read_events: Some(3),
        ..streams(10)
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn should_time_the_end_of_streams_whose_clients_left() {
    let observation = drive(leaving(), Fault::None).await;
    assert_eq!(observation.tally.unexpected, BTreeMap::new());
    assert!(observation.tally.messages >= 30);
    assert!(observation.cleanup.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn should_notice_streams_that_are_never_ended() {
    let observation = drive(leaving(), Fault::LeakStreams).await;
    assert_eq!(
        observation.tally.unexpected,
        unexpected(&[("10 streams are open 10s after their clients left", 1)])
    );
    assert_eq!(observation.cleanup, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn should_compare_each_echo() {
    for kind in [
        Kind::WebSocketEcho(calls(None)),
        Kind::JsonRpcEcho(calls(None)),
        Kind::JsonRpcEcho(calls(Some(5))),
    ] {
        // Four connections that each send 25 requests per second for 400 ms.
        let calls_per_request = if matches!(kind, Kind::JsonRpcEcho(CallPlan { batch: Some(_), .. })) {
            5
        } else {
            1
        };
        let tally = drive(kind, Fault::None).await.tally;
        assert_eq!(tally.unexpected, BTreeMap::new(), "{kind:?}");
        assert_eq!(
            (tally.requests, tally.messages),
            (40, 40 * calls_per_request),
            "{kind:?}"
        );
        assert_eq!(tally.latencies_us.len(), 40, "{kind:?}");

        let tally = drive(kind, Fault::WrongEcho).await.tally;
        assert_eq!(tally.messages, 0, "{kind:?}");
        assert_eq!(
            tally.unexpected.values().sum::<u64>(),
            40 * calls_per_request,
            "{kind:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn should_count_connections_that_are_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let address = listener.local_addr().expect("a bound address");
    drop(listener);
    for kind in [
        Kind::Events(streams(2)),
        Kind::WebSocketEcho(calls(None)),
        Kind::JsonRpcEcho(calls(None)),
    ] {
        let tally = stream::drive(kind, address).await.expect("a driver").tally;
        assert_eq!(tally.messages, 0);
        assert!(
            tally
                .unexpected
                .keys()
                .all(|problem| problem.starts_with("cannot connect: ")),
            "{:?}",
            tally.unexpected
        );
        assert!(!tally.unexpected.is_empty());
    }
}

/// The Rust app, and one for Python that serves only the HTTP workloads.
fn apps(directory: &Path, arguments: &[&str]) -> AppSet {
    let app = |language: &str, protocols: &[&str]| {
        let program = example::path("stream_app");
        let command: Vec<&str> = std::iter::once(program.to_str().expect("a path in UTF-8"))
            .chain(arguments.iter().copied())
            .collect();
        json!({
            "language": language,
            "directory": ".",
            "command": command,
            "workers": 1,
            "package": program,
            "tool_versions": { "tool": ["echo", "1.2.3"] },
            "cold_import": null,
            "protocols": protocols
        })
    };
    let path = directory.join("apps.json");
    let apps = [app("rust", &["sse", "websocket", "json_rpc"]), app("python", &[])];
    std::fs::write(&path, json!({ "apps": apps }).to_string()).expect("a writable directory");
    AppSet::read_available(&path).expect("a valid list")
}

/// The cores of this host, or `None` on a system other than Linux once it has refused to list them. The
/// workloads cannot run there, because [`Options`] needs the cores.
fn cores() -> Option<Cores> {
    match Cores::detect() {
        Ok(cores) if cfg!(target_os = "linux") => Some(cores),
        Err(Error::Host(message)) if !cfg!(target_os = "linux") => {
            assert!(message.contains("only on Linux"), "{message}");
            None
        }
        other => panic!("expected cores on Linux and a refusal elsewhere, got {other:?}"),
    }
}

async fn run(cores: &Cores, arguments: &[&str], workloads: &[&str], output: &Path) -> Result<ResultFile, Error> {
    // Every test of this process shares its limit with the connections of this one.
    process::raise_open_file_limit().expect("a limit that can be raised");
    let groups = ProcessGroups::new();
    let options = Options {
        workloads: workloads.iter().map(ToString::to_string).collect(),
        runs: 1,
        duration: Duration::from_secs(1),
        cores: cores.clone(),
        output: output.to_path_buf(),
    };
    let origin = Origin {
        run: Run {
            id: "test-1".to_string(),
            started_at: 1_798_156_800,
            spikard_sha: "0123456789abcdef0123456789abcdef01234567".to_string(),
            suite_sha: None,
            url: None,
        },
        host: HostInfo {
            cpu_model: "Test CPU".to_string(),
            logical_cores: 8,
            memory_bytes: 17_179_869_184,
            kernel: "6.18.0".to_string(),
        },
        noise_floor: None,
    };
    let file = stream::run(&apps(output, arguments), &options, &groups, &origin).await;
    assert_eq!(
        std::fs::read_dir(groups.directory.path())
            .expect("the directory")
            .count(),
        0
    );
    file
}

/// A machine that is busy with other tests may lack the CPU time for the driver, but every event arrives.
fn assert_correct_app(sample: &Sample) {
    assert!(
        sample
            .unexpected
            .keys()
            .all(|problem| problem == "the load driver was saturated"),
        "{:?}",
        sample.unexpected
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn should_report_the_first_event_and_the_memory_of_1000_streams() {
    let Some(cores) = cores() else {
        return;
    };
    let directory = tempfile::tempdir().expect("a temporary directory");
    let file = run(&cores, &[], &["sse-1000"], directory.path())
        .await
        .expect("a correct app");

    let text = std::fs::read_to_string(directory.path().join("streams.json")).expect("the result file");
    assert_eq!(ResultFile::parse(&text).expect("a valid file"), file);
    let document: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(document["schema_version"], SCHEMA_VERSION);

    assert_eq!(file.results.len(), 1);
    let result = &file.results[0];
    assert_eq!(result.load.concurrency(), 1_000);
    assert!(result.app.startup_ms > 0.0);
    let sample = &result.samples[0];
    assert_correct_app(sample);
    assert_eq!(sample.request_count, 1_000);
    assert!(sample.latency_us.p50 > 0.0 && sample.latency_us.p99 >= sample.latency_us.p50);
    let stream = sample.stream.as_ref().expect("the metrics of a stream");
    assert_eq!((stream.protocol, stream.message_count), (Protocol::Sse, 50_000));
    assert!(stream.memory_per_connection_bytes > 0.0);
    assert!(stream.app_cores > 0);
    assert!(stream.driver.cpu_seconds > 0.0 && stream.driver.utilization > 0.0);
    assert!(stream.inter_event_jitter_us.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn should_invalidate_the_run_of_an_app_that_drops_events() {
    let Some(cores) = cores() else {
        return;
    };
    let directory = tempfile::tempdir().expect("a temporary directory");
    let file = run(&cores, &["drop-event"], &["sse-100"], directory.path())
        .await
        .expect("an app that is correct for a few events");
    let sample = &file.results[0].samples[0];
    assert!(!sample.valid);
    assert_eq!(sample.unexpected.get("missing events"), Some(&100));
    assert_eq!(stream::incomplete(&file).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn should_list_what_is_not_supported() {
    let Some(cores) = cores() else {
        return;
    };
    let directory = tempfile::tempdir().expect("a temporary directory");
    let file = run(&cores, &[], &["mcp-tools-call"], directory.path())
        .await
        .expect("a file that says why there are no results");
    assert!(file.results.is_empty());
    let languages: Vec<&str> = file.not_supported.iter().map(|entry| entry.language.as_str()).collect();
    assert_eq!(languages, ["rust", "python", "typescript", "ruby"]);
    assert!(
        file.not_supported
            .iter()
            .all(|entry| entry.reason.contains("does not serve MCP"))
    );

    let file = run(&cores, &[], &["sse-disconnect"], directory.path())
        .await
        .expect("a correct app");
    assert_correct_app(&file.results[0].samples[0]);
    let entry = |language: &str, reason: &str| NotSupported {
        workload: "sse-disconnect".to_string(),
        language: language.to_string(),
        reason: reason.to_string(),
    };
    assert_eq!(
        file.not_supported,
        [
            entry("python", "the app does not serve SSE"),
            entry("typescript", "the list of apps has no app for the language"),
            entry("ruby", "the list of apps has no app for the language"),
        ]
    );
    assert!(stream::table(&file).contains("- sse-disconnect, python: the app does not serve SSE"));
}

#[tokio::test(flavor = "multi_thread")]
async fn should_not_put_load_on_an_app_that_answers_wrongly() {
    let groups = ProcessGroups::new();
    let address = start(Fault::WrongEcho).await;
    let workload = StreamWorkload {
        id: "echo",
        kind: Kind::WebSocketEcho(calls(None)),
    };
    let group = groups.create("unused").expect("a group");
    match stream::measure(&workload, address, group.as_ref(), 1).await {
        // The usage of the group was not read: it has no process, which would be a panic.
        Err(Error::AssertionFailed { workload, problems }) => {
            assert_eq!(workload, "echo");
            assert_eq!(problems, ["an echo is not what was sent"]);
        }
        other => panic!("expected a failed assertion, got {other:?}"),
    }
}
