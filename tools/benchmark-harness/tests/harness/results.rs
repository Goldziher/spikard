//! The result file, its schema and what counts as a valid run.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

use benchmark_harness::Error;
use benchmark_harness::host::HostInfo;
use benchmark_harness::results::{
    App, Load, Measurement, NotSupported, ResultFile, Run, SCHEMA_VERSION, Sample, WorkloadResult,
};
use benchmark_harness::statistics::{NoiseFloor, Percentiles, Ratio, Spread};
use benchmark_harness::stream::metrics::{DriverUsage, Protocol, StreamMetrics};
use benchmark_harness::workload::Category;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const SCHEMA: &str = include_str!("../../schema/result.schema.json");

/// The digest of the schema in each version, ignoring its formatting. When the schema changes, raise
/// `SCHEMA_VERSION` and the `const` in the schema and add a line; never change a line of a version that
/// has been used.
const SCHEMA_DIGESTS: [(u32, &str); 2] = [
    (1, "c240ab57a6d3c44d5fbaaa80a735d9538cc730e226465d1bc48bb82619fe63a4"),
    (2, "51d5d05624821a24f8621140f3c2ad7d205e45645c118ef3ca7088af3770879d"),
];

pub fn sample(requests_per_second: u64, unexpected: &[(&str, u64)]) -> Sample {
    Sample::new(Measurement {
        duration: Duration::from_secs(2),
        request_count: requests_per_second * 2,
        unexpected: unexpected
            .iter()
            .map(|(name, count)| ((*name).to_string(), *count))
            .collect(),
        latency_us: Percentiles {
            p50: 100.0,
            p90: 200.0,
            p99: 400.0,
            p99_9: 800.5,
        },
        cpu_time: Duration::from_secs(1),
        peak_memory_bytes: 33_554_432,
    })
}

pub fn host() -> HostInfo {
    HostInfo {
        cpu_model: "Test CPU".to_string(),
        logical_cores: 8,
        memory_bytes: 17_179_869_184,
        kernel: "6.18.0".to_string(),
    }
}

fn result(category: Category, load: Load, samples: Vec<Sample>) -> WorkloadResult {
    let app = App {
        framework: "spikard".to_string(),
        language: "python".to_string(),
        workers: 1,
        tool_versions: BTreeMap::from([("python".to_string(), "3.15.3".to_string())]),
        image_digests: BTreeMap::from([("app".to_string(), format!("sha256:{}", "0".repeat(64)))]),
        startup_ms: 120.5,
        cold_import_ms: Some(80.25),
        package_bytes: 1_000_000,
        container_bytes: Some(50_000_000),
    };
    WorkloadResult::new("plain-text".to_string(), category, app, load, samples)
}

fn file(results: Vec<WorkloadResult>) -> ResultFile {
    let run = Run {
        id: "local-1".to_string(),
        started_at: 1_798_156_800,
        spikard_sha: "0123456789abcdef0123456789abcdef01234567".to_string(),
        suite_sha: None,
        url: None,
    };
    let noise_floor = NoiseFloor {
        run_id: "a-a-1".to_string(),
        host: host(),
        pairs: 4,
        requests_per_second: 0.02,
        latency_us: Percentiles {
            p50: 0.02,
            p90: 0.03,
            p99: 0.05,
            p99_9: 0.25,
        },
    };
    ResultFile::new(run, host(), Some(noise_floor), results)
}

/// A run over event streams, with every optional field present or absent.
fn stream_sample(complete: bool) -> Sample {
    let percentiles = Percentiles {
        p50: 1.0,
        p90: 2.0,
        p99: 3.0,
        p99_9: 4.5,
    };
    Sample {
        stream: Some(StreamMetrics {
            protocol: Protocol::Sse,
            message_count: 50_000,
            messages_per_second: 10_000.0,
            inter_event_jitter_us: complete.then_some(percentiles),
            memory_per_connection_bytes: 20_480.5,
            disconnect_cleanup_ms: complete.then_some(12.5),
            app_cores: 1,
            driver: DriverUsage::new(Duration::from_secs(1), Duration::from_secs(5), 4),
        }),
        ..sample(1_000, &[])
    }
}

/// Every kind of load, a run without a summary, and optional fields that are absent.
fn complete_file() -> ResultFile {
    let valid = vec![sample(1_000, &[]); 5];
    let mut native = result(
        Category::Validated,
        Load::FixedRate {
            concurrency: 64,
            rate: 500.0,
        },
        vec![sample(1_000, &[("status 500", 1)])],
    );
    native.app.image_digests.clear();
    native.app.cold_import_ms = None;
    native.app.container_bytes = None;
    let mut compared = result(Category::Raw, Load::ClosedLoop { concurrency: 64 }, valid);
    compared.compare_with(&compared.clone(), None);
    assert!(compared.overhead.is_some());
    let load = Load::EventStreams {
        concurrency: 1_000,
        events: 50,
        interval_ms: 100,
        event_bytes: 64,
        slow_consumers: 1,
        slow_pause_ms: 3_000,
    };
    let calls = |optional: bool| Load::Calls {
        concurrency: 64,
        message_bytes: 128,
        batch: optional.then_some(50),
        rate: optional.then_some(10_000.0),
    };
    let streams = [(load, true), (load, false), (calls(true), false), (calls(false), false)]
        .map(|(load, complete)| result(Category::Raw, load, vec![stream_sample(complete); 5]));
    let mut file = file([compared, native].into_iter().chain(streams).collect());
    file.not_supported = vec![not_supported()];
    file
}

fn not_supported() -> NotSupported {
    NotSupported {
        workload: "mcp-tools-call".to_string(),
        language: "rust".to_string(),
        reason: "there is no MCP server".to_string(),
    }
}

#[test]
fn should_write_files_that_satisfy_the_schema() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("result.json");
    let written = complete_file();
    written.write(&path).expect("a valid file");

    let text = std::fs::read_to_string(&path).expect("the written file");
    let schema: Value = serde_json::from_str(SCHEMA).expect("JSON");
    let document: Value = serde_json::from_str(&text).expect("JSON");
    // With the crate itself, so that the test does not depend on the check in `write`.
    let validator = jsonschema::validator_for(&schema).expect("a valid schema");
    let errors: Vec<String> = validator
        .iter_errors(&document)
        .map(|error| error.to_string())
        .collect();
    assert_eq!(errors, Vec::<String>::new());

    assert_eq!(ResultFile::parse(&text).expect("a valid file"), written);
}

#[test]
fn should_not_write_an_invalid_file() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("result.json");

    let mut unknown_commit = complete_file();
    unknown_commit.run.spikard_sha = "main".to_string();
    assert!(matches!(
        unknown_commit.write(&path),
        Err(Error::InvalidDocument { .. })
    ));

    let mut other_host = complete_file();
    other_host.host.kernel = "7.0.0".to_string();
    assert!(matches!(other_host.write(&path), Err(Error::InvalidDocument { .. })));

    assert!(!path.exists());
}

#[test]
fn should_invalidate_a_run_with_one_unexpected_response_and_leave_it_out() {
    let invalid = sample(9_000, &[("status 500", 1)]);
    assert!(!invalid.valid);
    assert_eq!(invalid.error_count, 1);

    let mut samples: Vec<Sample> = [100, 200, 300, 400, 500].map(|rate| sample(rate, &[])).to_vec();
    samples.push(invalid);
    let result = result(Category::Raw, Load::ClosedLoop { concurrency: 1 }, samples);

    assert_eq!(result.samples.len(), 6);
    let summary = result.summary.expect("five valid runs");
    assert_eq!(summary.runs, 5);
    assert_eq!(
        summary.requests_per_second,
        Spread {
            median: 300.0,
            min: 100.0,
            max: 500.0
        }
    );
}

#[test]
fn should_not_summarize_fewer_than_five_valid_runs() {
    let mut samples = vec![sample(100, &[]); 4];
    samples.push(sample(100, &[("timeout", 1)]));
    let result = result(Category::Raw, Load::ClosedLoop { concurrency: 1 }, samples);
    assert_eq!(result.summary, None);
}

#[test]
fn should_invalidate_a_run_without_requests() {
    assert!(!sample(0, &[]).valid);
}

#[test]
fn should_reject_a_file_that_calls_a_run_with_an_error_valid() {
    let mut document = serde_json::to_value(complete_file()).expect("JSON");
    document["results"][1]["samples"][0]["valid"] = json!(true);
    let error = ResultFile::parse(&document.to_string()).expect_err("an invalid file");
    assert!(error.to_string().contains("/results/1/samples/0"), "{error}");
}

#[test]
fn should_reject_unknown_schema_versions() {
    let mut document = serde_json::to_value(complete_file()).expect("JSON");
    for version in [json!(SCHEMA_VERSION + 1), json!(0), json!("1"), Value::Null] {
        document["schema_version"] = version.clone();
        match ResultFile::parse(&document.to_string()) {
            Err(Error::UnknownSchemaVersion { found }) => assert_eq!(found, version.to_string()),
            other => panic!("version {version} was not refused: {other:?}"),
        }
    }
}

#[test]
fn should_measure_the_noise_floor_from_two_runs() {
    let run = |requests_per_second| {
        let samples = vec![sample(requests_per_second, &[]); 5];
        file(vec![result(
            Category::Raw,
            Load::ClosedLoop { concurrency: 64 },
            samples,
        )])
    };
    let floor = ResultFile::noise_floor(&[(run(1_000), run(1_000)), (run(1_000), run(1_250))]).expect("two pairs");
    assert_eq!(floor.host, host());
    assert_eq!(floor.pairs, 2);
    assert!((floor.requests_per_second - 0.25).abs() < 1e-9);

    let mut other_host = run(1_000);
    other_host.host.kernel = "7.0.0".to_string();
    assert!(matches!(
        ResultFile::noise_floor(&[(run(1_000), other_host)]),
        Err(Error::NoiseFloor(_))
    ));
    assert!(matches!(
        ResultFile::noise_floor(&[(run(1_000), complete_file())]),
        Err(Error::NoiseFloor(_))
    ));
}

#[test]
fn should_measure_the_noise_floor_without_incomplete_results_only_when_they_are_removed() {
    let run = |requests_per_second, unexpected: &[(&str, u64)]| {
        file(vec![
            result(
                Category::Raw,
                Load::ClosedLoop { concurrency: 64 },
                vec![sample(requests_per_second, &[]); 5],
            ),
            result(
                Category::Raw,
                Load::ClosedLoop { concurrency: 4_096 },
                vec![sample(1_000, unexpected); 5],
            ),
        ])
    };
    let failed: &[(&str, u64)] = &[("timeout", 1)];
    let removed = ["python: plain-text with 4096 connections"];
    // Incomplete in the second run, in the first one, and in both.
    for (first, second) in [(&[][..], failed), (failed, &[][..]), (failed, failed)] {
        let (mut first, mut second) = (run(1_000, first), run(1_250, second));
        assert!(matches!(
            ResultFile::noise_floor(&[(first.clone(), second.clone())]),
            Err(Error::NoiseFloor("a result has no summary"))
        ));
        assert_eq!(first.remove_incomplete(&mut second).expect("one is left"), removed);
        let floor = ResultFile::noise_floor(&[(first, second)]).expect("one pair");
        assert_eq!(floor.pairs, 1);
        assert!((floor.requests_per_second - 0.25).abs() < 1e-9);
    }

    let (mut first, mut second) = (run(1_000, &[]), run(1_000, failed));
    first.results.remove(0);
    second.results.remove(0);
    assert!(matches!(
        first.remove_incomplete(&mut second),
        Err(Error::NoiseFloor(_))
    ));
}

#[test]
fn should_compare_with_the_rust_app_of_the_same_run() {
    let load = Load::ClosedLoop { concurrency: 64 };
    let baseline = result(Category::Raw, load, vec![sample(1_000, &[]); 5]);
    let mut binding = result(Category::Raw, load, vec![sample(500, &[]); 5]);
    binding.compare_with(&baseline, None);
    let overhead = binding.overhead.clone().expect("both have a summary");
    assert_eq!(
        overhead.requests_per_second,
        Ratio {
            ratio: 0.5,
            verdict: None
        }
    );
    assert!((overhead.latency_us.p99.ratio - 1.0).abs() < 1e-9);

    let invalid = result(Category::Raw, load, vec![sample(1_000, &[("status 500", 1)]); 5]);
    binding.compare_with(&invalid, None);
    assert_eq!(binding.overhead, None);
}

#[test]
fn should_summarize_what_only_streams_have() {
    let file = complete_file();
    let summary = |index: usize| file.results[index].summary.as_ref().expect("five valid runs");
    assert_eq!(summary(0).stream, None);
    let stream = summary(2).stream.as_ref().expect("a summary of streams");
    assert!((stream.memory_per_connection_bytes.median - 20_480.5).abs() < 1e-9);
    assert!((stream.driver_peak_utilization.median - 0.05).abs() < 1e-9);
    assert_eq!(stream.disconnect_cleanup_ms.map(|spread| spread.max), Some(12.5));
    let stream = summary(3).stream.as_ref().expect("a summary of streams");
    assert_eq!(
        (stream.disconnect_cleanup_ms, stream.inter_event_jitter_us),
        (None, None)
    );
}

#[test]
fn should_accept_a_file_without_results_only_if_it_says_why() {
    let mut empty = file(Vec::new());
    assert!(ResultFile::parse(&serde_json::to_string(&empty).expect("JSON")).is_err());
    empty.not_supported = vec![not_supported()];
    assert!(ResultFile::parse(&serde_json::to_string(&empty).expect("JSON")).is_ok());
}

#[test]
fn should_not_mix_categories_in_a_table() {
    let mut file = complete_file();
    file.results.truncate(2);
    let tables = file.tables();
    assert_eq!(
        tables.keys().copied().collect::<Vec<_>>(),
        [Category::Raw, Category::Validated]
    );
    for (category, results) in tables {
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].category, category);
    }
}

#[test]
fn should_raise_the_version_with_every_schema_change() {
    let schema: Value = serde_json::from_str(SCHEMA).expect("JSON");
    assert_eq!(schema["properties"]["schema_version"]["const"], json!(SCHEMA_VERSION));

    let digest = Sha256::digest(canonical(&schema).as_bytes())
        .iter()
        .fold(String::new(), |mut text, byte| {
            write!(text, "{byte:02x}").expect("writing to a string");
            text
        });
    assert_eq!(SCHEMA_DIGESTS.last(), Some(&(SCHEMA_VERSION, digest.as_str())));
}

/// JSON without whitespace and with sorted names, whether or not `serde_json` keeps their order.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<_, _> = fields.iter().collect();
            let fields: Vec<String> = sorted
                .into_iter()
                .map(|(name, value)| format!("{}:{}", json!(name), canonical(value)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(canonical).collect();
            format!("[{}]", items.join(","))
        }
        other => other.to_string(),
    }
}
