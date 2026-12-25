//! Checks that the apps answer correctly, also under load. It records no numbers.

use std::path::PathBuf;
use std::time::Duration;

use crate::Error;
use crate::apps::AppSet;
use crate::cgroup::Groups;
use crate::oha::Oha;
use crate::overhead::check;
use crate::process::RunningApp;
use crate::results::Load;
use crate::run::measure;
use crate::workload::{Case, WorkloadSuite};

/// How to run the smoke test.
#[derive(Debug, Clone)]
pub struct Options {
    /// The id of the workload to put load on. The responses of all of them are checked before.
    pub workload: String,
    /// How long the warm-up and the run take, each.
    pub duration: Duration,
    /// The oha program: a path, or a name to look up in `PATH`.
    pub oha: PathBuf,
    /// An existing directory for the logs of the apps.
    pub output: PathBuf,
}

/// Check every workload against every app, put load on each app and return how many apps passed.
///
/// # Errors
/// [`Error::AppsRejected`] before any load if a response is not the expected one, [`Error::LoadFailed`] if
/// that happens during the load, or if an app is not built, does not start or crashes.
pub async fn run(apps: &AppSet, suite: &WorkloadSuite, options: &Options, groups: &dyn Groups) -> Result<usize, Error> {
    let case = suite
        .case(&options.workload)
        .ok_or_else(|| Error::UnknownWorkload(options.workload.clone()))?;
    for app in apps.iter() {
        app.describe()?;
    }
    let cases: Vec<Case<'_>> = suite.cases().collect();
    check(apps, &cases, groups, &options.output).await?;

    let load = Load::ClosedLoop {
        concurrency: case.workload.connections.first().copied().unwrap_or(1),
    };
    let mut passed = 0;
    let mut failures = Vec::new();
    for app in apps.iter() {
        let name = format!("{}-load", app.language);
        let log = options.output.join(format!("{name}.log"));
        let running = RunningApp::start(app, &[], groups, &name, case, &log).await?;
        let generator = Oha {
            program: options.oha.clone(),
            duration: options.duration,
            group: running.group(),
        };
        let samples = measure(case, running.address(), load, 1, &generator).await?;
        running.stop().await?;
        if samples.iter().all(|sample| sample.valid) {
            passed += 1;
        }
        failures.extend(samples.iter().filter(|sample| !sample.valid).map(|sample| {
            format!(
                "{}: {}: {:?} in {} requests",
                app.language, options.workload, sample.unexpected, sample.request_count
            )
        }));
    }
    if failures.is_empty() {
        Ok(passed)
    } else {
        Err(Error::LoadFailed(failures))
    }
}
