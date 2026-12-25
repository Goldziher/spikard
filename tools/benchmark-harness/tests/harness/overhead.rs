//! A whole comparison: the reference app stands in for all four apps, and a script for oha.
//!
//! Tests may not divide the cgroup they run in, so the use of CPU and memory is made up.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use benchmark_harness::Error;
use benchmark_harness::apps::{AppSet, Language};
use benchmark_harness::cgroup::{Group, Groups, Usage};
use benchmark_harness::host::HostInfo;
use benchmark_harness::overhead::{self, IncompletePolicy, Options, Origin};
use benchmark_harness::process::RunningApp;
use benchmark_harness::results::{ResultFile, Run};
use benchmark_harness::workload::WorkloadSuite;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpStream;

const MEASURED_RUNS: usize = 5;
const PEAK_MEMORY_BYTES: u64 = 1_048_576;

/// Groups that are only directories. Each reading adds a millisecond of CPU time.
struct FakeGroups {
    directory: TempDir,
    created: AtomicU64,
    readings: Arc<AtomicU64>,
}

struct FakeGroup {
    directory: PathBuf,
    readings: Arc<AtomicU64>,
}

impl FakeGroups {
    fn new() -> Self {
        Self {
            directory: tempfile::tempdir().expect("a temporary directory"),
            created: AtomicU64::new(0),
            readings: Arc::default(),
        }
    }

    /// oha is run between two readings, so without any there was no load.
    fn readings(&self) -> u64 {
        self.readings.load(Ordering::Relaxed)
    }

    fn left_over(&self) -> usize {
        std::fs::read_dir(self.directory.path()).expect("the directory").count()
    }
}

impl Groups for FakeGroups {
    fn create(&self, name: &str) -> Result<Box<dyn Group>, Error> {
        self.created.fetch_add(1, Ordering::Relaxed);
        let directory = self.directory.path().join(name);
        std::fs::create_dir(&directory).expect("a new group");
        Ok(Box::new(FakeGroup {
            directory,
            readings: Arc::clone(&self.readings),
        }))
    }
}

impl Group for FakeGroup {
    fn processes_file(&self) -> PathBuf {
        self.directory.join("cgroup.procs")
    }

    fn usage(&self) -> Result<Usage, Error> {
        let process = std::fs::read_to_string(self.processes_file()).expect("the app joined");
        assert!(process.trim().parse::<u32>().is_ok(), "{process:?}");
        Ok(Usage {
            cpu_time: Duration::from_millis(self.readings.fetch_add(1, Ordering::Relaxed)),
            peak_memory_bytes: PEAK_MEMORY_BYTES,
            memory_bytes: PEAK_MEMORY_BYTES,
        })
    }

    fn remove(&self) -> Result<(), Error> {
        std::fs::remove_dir_all(&self.directory).expect("the group exists");
        Ok(())
    }
}

/// Cargo builds the examples of a package before it runs its tests.
fn reference_app() -> PathBuf {
    let test = std::env::current_exe().expect("the path of the test");
    let profile = test.ancestors().nth(2).expect("the directory of the build profile");
    let app = profile.join("examples/reference_app");
    assert!(app.exists(), "{} is not built", app.display());
    app
}

fn app(language: Language, command: &[&str]) -> Value {
    let binding = language != Language::Rust;
    json!({
        "language": language,
        "directory": ".",
        "command": command,
        "workers": 1,
        "package": reference_app(),
        "tool_versions": { "tool": ["echo", "1.2.3"] },
        "cold_import": binding.then_some(["echo", "80.5"])
    })
}

/// The four apps. The one of `wrong` answers one workload wrongly.
pub fn apps(directory: &Path, wrong: Option<Language>) -> AppSet {
    let program = reference_app();
    let program = program.to_str().expect("a path in UTF-8");
    let apps = Language::ALL.map(|language| {
        if wrong == Some(language) {
            app(language, &[program, "wrong-answer"])
        } else {
            app(language, &[program])
        }
    });
    read(directory, &apps)
}

fn read(directory: &Path, apps: &[Value]) -> AppSet {
    let path = directory.join("apps.json");
    std::fs::write(&path, json!({ "apps": apps }).to_string()).expect("a writable directory");
    AppSet::read(&path).expect("a valid list")
}

async fn compare(
    apps: &AppSet,
    workloads: &[&str],
    output: &Path,
    groups: &FakeGroups,
) -> Result<BTreeMap<Language, ResultFile>, Error> {
    let options = Options {
        workloads: workloads.iter().map(ToString::to_string).collect(),
        runs: MEASURED_RUNS,
        duration: Duration::from_secs(1),
        oha: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/harness/fake_oha.sh"),
        output: output.to_path_buf(),
    };
    let run = Run {
        id: "test-1".to_string(),
        started_at: 1_798_156_800,
        spikard_sha: "0123456789abcdef0123456789abcdef01234567".to_string(),
        suite_sha: None,
        url: None,
    };
    let host = HostInfo {
        cpu_model: "Test CPU".to_string(),
        logical_cores: 8,
        memory_bytes: 17_179_869_184,
        kernel: "6.18.0".to_string(),
    };
    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let origin = Origin {
        run,
        host,
        noise_floor: None,
    };
    overhead::run(apps, &suite, &options, groups, &origin).await
}

#[tokio::test]
async fn should_write_a_result_file_for_each_of_the_four_apps() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let groups = FakeGroups::new();
    let apps = apps(directory.path(), None);
    let files = compare(&apps, &["plain-text", "path-int"], directory.path(), &groups)
        .await
        .expect("four correct apps");
    assert_eq!(files.keys().copied().collect::<Vec<_>>(), Language::ALL);
    assert_eq!(overhead::incomplete(&files), Vec::<String>::new());

    for (language, file) in &files {
        let path = directory.path().join(format!("{language}.json"));
        let text = std::fs::read_to_string(&path).expect("a file for each app");
        assert_eq!(&ResultFile::parse(&text).expect("a valid file"), file);

        let workloads: Vec<&str> = file.results.iter().map(|result| result.workload.as_str()).collect();
        assert_eq!(workloads, ["plain-text", "path-int"]);
        for result in &file.results {
            assert_eq!(result.app.language, language.name());
            assert!(result.app.startup_ms > 0.0);
            assert_eq!(result.app.cold_import_ms.is_some(), *language != Language::Rust);
            assert_eq!(result.samples.len(), MEASURED_RUNS);
            assert_eq!(result.samples[0].peak_memory_bytes, PEAK_MEMORY_BYTES);
            // The baseline is not compared with itself.
            assert_eq!(result.overhead.is_some(), *language != Language::Rust);
            for ratio in result.overhead.iter().map(|overhead| overhead.requests_per_second) {
                assert!((ratio.ratio - 1.0).abs() < 1e-9);
                assert_eq!(ratio.verdict, None);
            }
        }
    }

    // Each app is started once for the check and once for each workload, and stopped every time.
    assert_eq!(groups.created.load(Ordering::Relaxed), 4 * 3);
    assert_eq!(groups.left_over(), 0);
    // Two readings for each run, the warm-up included.
    assert_eq!(groups.readings(), 4 * 2 * 6 * 2);

    let tables = overhead::tables(&files);
    assert!(
        tables.contains("| plain-text | 64 | python | 1.00? | 1.00? | 1.00? | 1.00? | 1.00? |"),
        "{tables}"
    );
    let raw = tables.find("### Raw").expect("a table of raw workloads");
    let validated = tables.find("### Validated").expect("a table of validated workloads");
    assert!(raw < tables.find("plain-text").expect("a row") && validated < tables.find("path-int").expect("a row"));
}

#[tokio::test]
async fn should_accept_incomplete_results_only_when_asked_and_if_every_app_has_a_complete_one() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let groups = FakeGroups::new();
    let apps = apps(directory.path(), None);
    let mut files = compare(&apps, &["plain-text", "path-int"], directory.path(), &groups)
        .await
        .expect("four correct apps");
    let none: Vec<String> = Vec::new();
    assert_eq!(
        overhead::accept(&files, IncompletePolicy::Refuse).expect("all are complete"),
        none
    );

    let expected = ["ruby: plain-text with 64 connections: {}"];
    files.get_mut(&Language::Ruby).expect("the Ruby app").results[0].summary = None;
    match overhead::accept(&files, IncompletePolicy::Refuse) {
        Err(Error::Incomplete(results)) => assert_eq!(results, expected),
        other => panic!("expected incomplete results, got {other:?}"),
    }
    assert_eq!(
        overhead::accept(&files, IncompletePolicy::Accept).expect("one result of the app is complete"),
        expected
    );

    files.get_mut(&Language::Ruby).expect("the Ruby app").results[1].summary = None;
    match overhead::accept(&files, IncompletePolicy::Accept) {
        Err(Error::Incomplete(results)) => assert_eq!(results.len(), 2, "{results:?}"),
        other => panic!("expected an app without a result, got {other:?}"),
    }
}

#[tokio::test]
async fn should_not_start_load_on_any_app_when_one_answers_wrongly() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let groups = FakeGroups::new();
    let apps = apps(directory.path(), Some(Language::Ruby));
    let error = compare(&apps, &["plain-text", "path-int"], directory.path(), &groups)
        .await
        .expect_err("a wrong app");
    let Error::AppsRejected(failures) = error else {
        panic!("expected rejected apps, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(
        failures[0].starts_with("ruby: plain-text: request 0: body is \"Bye, 0\", expected \"Hello, 0\""),
        "{failures:?}"
    );
    assert_eq!(groups.readings(), 0);
    assert!(!directory.path().join("rust.json").exists());
    assert_eq!(groups.left_over(), 0);
}

#[tokio::test]
async fn should_not_ignore_an_unknown_workload() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let groups = FakeGroups::new();
    let result = compare(&apps(directory.path(), None), &["plain"], directory.path(), &groups).await;
    assert!(matches!(result, Err(Error::UnknownWorkload(id)) if id == "plain"));
    assert_eq!(groups.created.load(Ordering::Relaxed), 0);
}

async fn start(command: &[&str], directory: &Path, groups: &FakeGroups) -> Result<RunningApp, Error> {
    let apps = read(directory, &Language::ALL.map(|language| app(language, command)));
    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let probe = suite.case("plain-text").expect("plain-text");
    let spec = apps.get(Language::Rust).expect("the Rust app");
    RunningApp::start(spec, &[], groups, "app", probe, &directory.join("app.log")).await
}

/// The kernel may take a moment to end a killed process.
async fn stops_listening(address: SocketAddr) -> bool {
    for _ in 0..500 {
        if TcpStream::connect(address).await.is_err() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test]
async fn should_report_the_log_of_an_app_that_does_not_start() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let groups = FakeGroups::new();
    let command = ["sh", "-c", "echo 'no such module' >&2; exit 3"];
    match start(&command, directory.path(), &groups).await.err() {
        Some(Error::App { language, message }) => {
            assert_eq!(language, Language::Rust);
            assert!(
                message.contains("exit status: 3") && message.contains("no such module"),
                "{message}"
            );
        }
        other => panic!("expected a failed app, got {other:?}"),
    }
    assert_eq!(groups.left_over(), 0);
}

#[tokio::test]
async fn should_stop_an_app_with_all_its_processes() {
    let program = reference_app();
    let command = ["sh", "-c", "\"$0\" & wait", program.to_str().expect("a path in UTF-8")];
    let directory = tempfile::tempdir().expect("a temporary directory");
    let groups = FakeGroups::new();

    let app = start(&command, directory.path(), &groups).await.expect("a correct app");
    let address = app.address();
    assert!(TcpStream::connect(address).await.is_ok());
    app.stop().await.expect("the app was running");
    assert!(stops_listening(address).await);

    let app = start(&command, directory.path(), &groups).await.expect("a correct app");
    let address = app.address();
    drop(app);
    assert!(stops_listening(address).await);
    assert_eq!(groups.left_over(), 0);
}
