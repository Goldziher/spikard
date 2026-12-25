//! Generates load with [oha](https://github.com/hatoo/oha).
//!
//! oha chooses each request at random from a list it is given, and reports the status codes. It does not
//! look at the bodies, which `run::measure` does before and after each run.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::Bytes;
use serde::Deserialize;

use crate::cgroup::Group;
use crate::process::run_tool;
use crate::results::{Load, Measurement};
use crate::run::{LoadGenerator, NUMBERS_PER_RUN, VerifiedWorkload};
use crate::statistics::Percentiles;
use crate::workload::{Case, PreparedRequest};
use crate::{Error, client};

/// A run has [`NUMBERS_PER_RUN`] different requests, far more than the 256 bodies the server's form cache
/// holds. It has fewer, but at least one, if their bodies would take more memory than this.
const MAX_BODY_BYTES: usize = 64 * 1_024 * 1_024;
/// How much longer than the load oha may take to start, to wait for the last responses and to report.
const GRACE: Duration = Duration::from_secs(60);
const MICROSECONDS_PER_SECOND: f64 = 1_000_000.0;

/// Runs oha against an app and reads what the app used meanwhile.
pub struct Oha<'app> {
    /// A path, or a name to look up in `PATH`.
    pub program: PathBuf,
    pub duration: Duration,
    pub group: &'app dyn Group,
}

impl LoadGenerator for Oha<'_> {
    async fn run(&self, workload: &VerifiedWorkload<'_>, load: Load) -> Result<Measurement, Error> {
        let case = workload.case();
        let first = workload.first_sequence();
        let files = tempfile::tempdir().map_err(|error| Error::Host(format!("no temporary directory: {error}")))?;
        let requests = requests(case, first)?;
        let arguments = arguments(&requests, workload.address(), load, self.duration, files.path())?;

        let before = self.group.usage()?;
        let report = run_tool(&self.program, &arguments, self.duration + GRACE).await?;
        let after = self.group.usage()?;

        let report: Report = serde_json::from_slice(&report)?;
        let mut measurement = report.measurement(case.expected(first)?.status)?;
        measurement.cpu_time = after.cpu_time.saturating_sub(before.cpu_time);
        measurement.peak_memory_bytes = after.peak_memory_bytes;
        Ok(measurement)
    }
}

fn requests(case: Case<'_>, first: u64) -> Result<Vec<PreparedRequest>, Error> {
    let mut requests = Vec::new();
    let mut bytes = 0;
    for sequence in first..first + NUMBERS_PER_RUN {
        let request = case.request(sequence)?;
        bytes += request.body.len();
        let repeated = !is_line(&request.body);
        requests.push(request);
        if repeated || bytes >= MAX_BODY_BYTES {
            break;
        }
    }
    Ok(requests)
}

/// oha reads different bodies from the lines of a text file. It can only repeat a body that is not a line.
fn is_line(body: &[u8]) -> bool {
    !body.iter().any(|byte| matches!(byte, b'\n' | b'\r')) && std::str::from_utf8(body).is_ok()
}

/// Write the requests to files in `directory` and tell oha to use them.
///
/// oha has one set of headers for all requests, so the headers are those of the first. Only the token of
/// the middleware workload differs between requests, and no expected response depends on it.
fn arguments(
    requests: &[PreparedRequest],
    address: SocketAddr,
    load: Load,
    duration: Duration,
    directory: &Path,
) -> Result<Vec<OsString>, Error> {
    let [first, ..] = requests else {
        return Err(Error::Host("there is no request to send".to_string()));
    };
    let mut arguments: Vec<OsString> = ["--no-tui", "--output-format", "json", "--disable-compression", "-w"]
        .map(OsString::from)
        .to_vec();
    let mut option = |name: &str, value: OsString| arguments.extend([OsString::from(name), value]);

    let concurrency = match load {
        Load::ClosedLoop { concurrency } => concurrency,
        Load::FixedRate { concurrency, rate } => {
            option("-q", rate.to_string().into());
            concurrency
        }
        Load::EventStreams { .. } | Load::Calls { .. } => {
            return Err(Error::NotSupported("oha drives only HTTP requests"));
        }
    };
    option("-c", concurrency.to_string().into());
    option("-z", format!("{}ms", duration.as_millis()).into());
    // A request without an answer would otherwise keep oha from ending.
    option("-t", format!("{}s", client::TIMEOUT.as_secs()).into());
    option("-m", first.method.as_str().into());
    for (name, value) in &first.headers {
        let value = String::from_utf8_lossy(value.as_bytes());
        option("-H", format!("{name}: {value}").into());
    }

    if !first.body.is_empty() {
        let bodies: Vec<Bytes> = requests.iter().map(|request| request.body.clone()).collect();
        let (name, content) = if is_line(&first.body) {
            ("-Z", bodies.join(&b'\n'))
        } else {
            ("-D", first.body.to_vec())
        };
        option(name, write(directory.join("bodies"), content)?.into_os_string());
    }

    let urls: Vec<String> = requests
        .iter()
        .map(|request| format!("http://{address}{}", request.target))
        .collect();
    let urls = write(directory.join("urls"), urls.join("\n"))?;
    if matches!(load, Load::FixedRate { .. }) {
        arguments.push("--latency-correction".into());
    }
    arguments.extend([OsString::from("--urls-from-file"), urls.into_os_string()]);
    Ok(arguments)
}

fn write(path: PathBuf, content: impl AsRef<[u8]>) -> Result<PathBuf, Error> {
    match fs::write(&path, content) {
        Ok(()) => Ok(path),
        Err(source) => Err(Error::File { path, source }),
    }
}

/// The parts of oha's JSON output that are used.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    summary: ReportSummary,
    /// In seconds; `null` if there was no response.
    latency_percentiles: BTreeMap<String, Option<f64>>,
    status_code_distribution: BTreeMap<String, u64>,
    error_distribution: BTreeMap<String, u64>,
}

#[derive(Debug, Deserialize)]
struct ReportSummary {
    /// The time all requests took, in seconds.
    total: f64,
}

impl Report {
    /// The CPU time and the memory are not in the report and are left at zero.
    fn measurement(self, expected_status: u16) -> Result<Measurement, Error> {
        let invalid = |message: String| Error::Tool {
            tool: "oha".to_string(),
            message,
        };
        let latency = |name: &str| {
            self.latency_percentiles
                .get(name)
                .map(|seconds| seconds.unwrap_or(0.0) * MICROSECONDS_PER_SECOND)
                .ok_or_else(|| invalid(format!("its report has no latency {name}")))
        };
        let latency_us = Percentiles {
            p50: latency("p50")?,
            p90: latency("p90")?,
            p99: latency("p99")?,
            p99_9: latency("p99.9")?,
        };

        let mut request_count = 0;
        let mut unexpected = BTreeMap::new();
        for (status, count) in self.status_code_distribution {
            request_count += count;
            if status != expected_status.to_string() {
                unexpected.insert(format!("status {status}"), count);
            }
        }
        for (error, count) in self.error_distribution {
            request_count += count;
            unexpected.insert(error, count);
        }
        Ok(Measurement {
            duration: Duration::try_from_secs_f64(self.summary.total)
                .map_err(|error| invalid(format!("its report has no valid duration: {error}")))?,
            request_count,
            unexpected,
            latency_us,
            cpu_time: Duration::ZERO,
            peak_memory_bytes: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workload::WorkloadSuite;
    use serde_json::json;
    use std::collections::HashSet;

    const LOAD: Load = Load::ClosedLoop { concurrency: 64 };

    /// The arguments for a workload, and the files they name.
    fn arguments_for(id: &str, load: Load) -> (Vec<String>, tempfile::TempDir) {
        let suite = WorkloadSuite::bundled().expect("a valid workload file");
        let requests = requests(suite.case(id).expect(id), 3).expect("valid requests");
        let directory = tempfile::tempdir().expect("a temporary directory");
        let address = SocketAddr::from(([127, 0, 0, 1], 8_000));
        let arguments = arguments(&requests, address, load, Duration::from_millis(1_500), directory.path())
            .expect("a writable directory")
            .into_iter()
            .map(|argument| argument.into_string().expect("UTF-8"))
            .collect();
        (arguments, directory)
    }

    fn option<'text>(arguments: &'text [String], name: &str) -> Option<&'text str> {
        let position = arguments.iter().position(|argument| argument == name)?;
        arguments.get(position + 1).map(String::as_str)
    }

    fn report(statuses: &serde_json::Value, errors: &serde_json::Value) -> Report {
        serde_json::from_value(json!({
            "summary": { "successRate": 1.0, "total": 2.0, "requestsPerSec": 500.0 },
            "latencyPercentiles": {
                "p10": 0.0005, "p50": 0.001, "p90": 0.002, "p99": 0.004, "p99.9": 0.008, "p99.99": 0.009
            },
            "statusCodeDistribution": statuses,
            "errorDistribution": errors
        }))
        .expect("a report")
    }

    #[test]
    fn should_send_different_urls() {
        let (arguments, directory) = arguments_for("plain-text", LOAD);
        assert_eq!(option(&arguments, "-c"), Some("64"));
        assert_eq!(option(&arguments, "-z"), Some("1500ms"));
        assert_eq!(option(&arguments, "-m"), Some("GET"));
        assert_eq!(option(&arguments, "-Z"), None);
        assert_eq!(option(&arguments, "-D"), None);

        let path = option(&arguments, "--urls-from-file").expect("a list of URLs");
        assert_eq!(arguments.last().map(String::as_str), Some(path));
        let urls = fs::read_to_string(directory.path().join("urls")).expect("the list");
        assert_eq!(urls.lines().next(), Some("http://127.0.0.1:8000/plain-text?n=3"));
        assert_eq!(urls.lines().collect::<HashSet<_>>().len(), 10_000);
    }

    #[test]
    fn should_send_different_json_bodies() {
        let (arguments, directory) = arguments_for("json-echo-1kb", LOAD);
        assert_eq!(option(&arguments, "-H"), Some("content-type: application/json"));
        assert!(option(&arguments, "-Z").is_some());
        let bodies = fs::read_to_string(directory.path().join("bodies")).expect("the list");
        assert_eq!(bodies.lines().collect::<HashSet<_>>().len(), 10_000);
        for body in bodies.lines().take(3) {
            assert!(serde_json::from_str::<serde_json::Value>(body).is_ok());
        }
    }

    #[test]
    fn should_limit_the_memory_of_large_bodies() {
        let (_, directory) = arguments_for("json-echo-100kb", LOAD);
        let size = fs::metadata(directory.path().join("bodies")).expect("the list").len();
        assert!((60_000_000..70_000_000).contains(&size), "{size} bytes");
    }

    #[test]
    fn should_send_a_binary_body_as_it_is() {
        let suite = WorkloadSuite::bundled().expect("a valid workload file");
        for id in ["upload-1mb", "multipart-1kb"] {
            let (arguments, directory) = arguments_for(id, LOAD);
            assert!(option(&arguments, "-D").is_some(), "{id}");
            let body = fs::read(directory.path().join("bodies")).expect("the body");
            let request = suite.case(id).expect(id).request(3).expect("a valid request");
            assert!(body == request.body, "{id}");
        }
    }

    #[test]
    fn should_send_at_a_fixed_rate() {
        let load = Load::FixedRate {
            concurrency: 8,
            rate: 500.0,
        };
        let (arguments, _directory) = arguments_for("plain-text", load);
        assert_eq!(option(&arguments, "-q"), Some("500"));
        assert_eq!(option(&arguments, "-c"), Some("8"));
        assert!(arguments.contains(&"--latency-correction".to_string()));
    }

    #[test]
    fn should_read_a_report() {
        let measurement = report(&json!({ "200": 1_000 }), &json!({}))
            .measurement(200)
            .expect("a complete report");
        assert_eq!(measurement.duration, Duration::from_secs(2));
        assert_eq!(measurement.request_count, 1_000);
        assert_eq!(measurement.unexpected, BTreeMap::new());
        assert_eq!(
            measurement.latency_us,
            Percentiles {
                p50: 1_000.0,
                p90: 2_000.0,
                p99: 4_000.0,
                p99_9: 8_000.0
            }
        );
    }

    #[test]
    fn should_count_other_statuses_and_errors() {
        let measurement = report(&json!({ "200": 3, "422": 990 }), &json!({ "timeout": 7 }))
            .measurement(422)
            .expect("a complete report");
        assert_eq!(measurement.request_count, 1_000);
        assert_eq!(
            measurement.unexpected,
            BTreeMap::from([("status 200".to_string(), 3), ("timeout".to_string(), 7)])
        );
    }

    #[test]
    fn should_not_read_a_report_without_a_percentile() {
        let mut report = report(&json!({ "200": 1 }), &json!({}));
        report.latency_percentiles.remove("p99.9");
        assert!(matches!(report.measurement(200), Err(Error::Tool { .. })));
    }
}
