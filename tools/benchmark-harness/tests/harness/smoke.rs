//! The smoke test of the apps, with the reference app and a script for oha as in `overhead`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use benchmark_harness::Error;
use benchmark_harness::apps::{AppSet, Language};
use benchmark_harness::cgroup::Unmeasured;
use benchmark_harness::smoke::{self, Options};
use benchmark_harness::workload::WorkloadSuite;

use crate::overhead::apps;

async fn check(apps: &AppSet, workload: &str, output: &Path, oha: PathBuf) -> Result<usize, Error> {
    let options = Options {
        workload: workload.to_string(),
        duration: Duration::from_secs(1),
        oha,
        output: output.to_path_buf(),
    };
    let suite = WorkloadSuite::bundled().expect("a valid workload file");
    let groups = Unmeasured::new().expect("a temporary directory");
    smoke::run(apps, &suite, &options, &groups).await
}

/// A script in this directory that stands in for oha.
fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/harness").join(name)
}

#[tokio::test]
async fn should_count_the_four_apps_that_answer_correctly() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let apps = apps(directory.path(), None);
    let passed = check(&apps, "json-echo-1kb", directory.path(), script("fake_oha.sh"))
        .await
        .expect("four correct apps");
    assert_eq!(passed, 4);
}

#[tokio::test]
async fn should_reject_a_wrong_response_of_a_workload_that_gets_no_load() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let apps = apps(directory.path(), Some(Language::Python));
    let error = check(&apps, "json-echo-1kb", directory.path(), script("fake_oha.sh"))
        .await
        .expect_err("a wrong app");
    let Error::AppsRejected(failures) = error else {
        panic!("expected rejected apps, got {error:?}");
    };
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].starts_with("python: plain-text: "), "{failures:?}");
    assert!(!directory.path().join("rust-load.log").exists());
}

#[tokio::test]
async fn should_fail_for_one_wrong_response_under_load() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let apps = apps(directory.path(), None);
    let error = check(&apps, "plain-text", directory.path(), script("failing_oha.sh"))
        .await
        .expect_err("a wrong response");
    let Error::LoadFailed(failures) = error else {
        panic!("expected a failed load, got {error:?}");
    };
    assert_eq!(failures.len(), 4, "{failures:?}");
    assert!(failures[0].contains("500"), "{failures:?}");
}

#[tokio::test]
async fn should_not_ignore_an_unknown_workload() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let result = check(
        &apps(directory.path(), None),
        "plain",
        directory.path(),
        script("fake_oha.sh"),
    )
    .await;
    assert!(matches!(result, Err(Error::UnknownWorkload(id)) if id == "plain"));
}
