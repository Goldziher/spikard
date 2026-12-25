//! Compares the app of each binding with the Rust app, on one host in one run.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::Error;
use crate::apps::{AppSet, Language};
use crate::cgroup::Groups;
use crate::host::HostInfo;
use crate::oha::Oha;
use crate::process::RunningApp;
use crate::results::{App, Load, ResultFile, Run, WorkloadResult};
use crate::run::{measure, verify};
use crate::statistics::{NoiseFloor, Ratio, Verdict};
use crate::workload::{Case, Category, WorkloadSuite};

const LOGS: &str = "logs";
const MILLISECONDS_PER_SECOND: f64 = 1_000.0;

/// How to run the comparison.
#[derive(Debug, Clone)]
pub struct Options {
    /// The ids of the workloads to run; all of them if empty.
    pub workloads: Vec<String>,
    pub runs: usize,
    /// How long each run takes.
    pub duration: Duration,
    /// The oha program: a path, or a name to look up in `PATH`.
    pub oha: PathBuf,
    /// An existing directory for the result files. The logs of the apps go to `logs` in it.
    pub output: PathBuf,
}

/// What to do when fewer than five runs of a result were valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncompletePolicy {
    Refuse,
    /// Accept it, unless an app has no complete result at all.
    Accept,
}

/// What every result file records about the run.
#[derive(Debug, Clone)]
pub struct Origin {
    pub run: Run,
    pub host: HostInfo,
    /// Without it, the ratios have no verdict.
    pub noise_floor: Option<NoiseFloor>,
}

/// Run the workloads against every app and write a result file for each.
///
/// Every app is first checked with every workload, and there is no load if one fails. Then the four apps
/// take turns for each workload and number of connections, so that a change of the host affects them
/// alike. An app is started anew each time, so that its memory is that of one workload.
///
/// # Errors
/// [`Error::AppsRejected`] if a response is not the expected one, or if an app or a tool fails. No result
/// file is written then.
pub async fn run(
    apps: &AppSet,
    suite: &WorkloadSuite,
    options: &Options,
    groups: &dyn Groups,
    origin: &Origin,
) -> Result<BTreeMap<Language, ResultFile>, Error> {
    let cases = select(suite, &options.workloads)?;
    let logs = options.output.join(LOGS);
    fs::create_dir_all(&logs).map_err(|source| Error::File {
        path: logs.clone(),
        source,
    })?;
    let mut descriptions = BTreeMap::new();
    for app in apps.iter() {
        descriptions.insert(app.language, app.describe()?);
    }
    check(apps, &cases, groups, &logs).await?;

    let mut results: BTreeMap<Language, Vec<WorkloadResult>> = BTreeMap::new();
    for case in cases {
        for &concurrency in &case.workload.connections {
            let load = Load::ClosedLoop { concurrency };
            for app in apps.iter() {
                let name = format!("{}-{}-{concurrency}", app.language, case.workload.id);
                let log = logs.join(format!("{name}.log"));
                let running = RunningApp::start(app, &[], groups, &name, case, &log).await?;
                let generator = Oha {
                    program: options.oha.clone(),
                    duration: options.duration,
                    group: running.group(),
                };
                let samples = measure(case, running.address(), load, options.runs, &generator).await?;
                let description = App {
                    startup_ms: running.startup().as_secs_f64() * MILLISECONDS_PER_SECOND,
                    ..descriptions[&app.language].clone()
                };
                running.stop().await?;
                results.entry(app.language).or_default().push(WorkloadResult::new(
                    case.workload.id.clone(),
                    case.workload.category,
                    description,
                    load,
                    samples,
                ));
            }
        }
    }

    let files = compare(results, origin)?;
    for (language, file) in &files {
        file.write(&options.output.join(format!("{language}.json")))?;
    }
    Ok(files)
}

/// Results that have no summary, because fewer than five of their runs were valid.
#[must_use]
pub fn incomplete(files: &BTreeMap<Language, ResultFile>) -> Vec<String> {
    let results = files
        .iter()
        .flat_map(|(language, file)| file.results.iter().map(move |result| (language, result)));
    results
        .filter(|(_, result)| result.summary.is_none())
        .map(|(language, result)| {
            let mut unexpected: BTreeMap<&str, u64> = BTreeMap::new();
            for (description, count) in result.samples.iter().flat_map(|sample| &sample.unexpected) {
                *unexpected.entry(description).or_default() += count;
            }
            format!("{language}: {}: {unexpected:?}", result.description())
        })
        .collect()
}

/// Apply the policy and return the results that have no summary.
///
/// # Errors
/// [`Error::Incomplete`] if the policy does not accept them.
pub fn accept(files: &BTreeMap<Language, ResultFile>, policy: IncompletePolicy) -> Result<Vec<String>, Error> {
    let incomplete = incomplete(files);
    let every_app_has_a_result = files
        .values()
        .all(|file| file.results.iter().any(|result| result.summary.is_some()));
    if incomplete.is_empty() || (policy == IncompletePolicy::Accept && every_app_has_a_result) {
        Ok(incomplete)
    } else {
        Err(Error::Incomplete(incomplete))
    }
}

/// The ratios to the Rust app as Markdown, one table for each category.
#[must_use]
pub fn tables(files: &BTreeMap<Language, ResultFile>) -> String {
    let mut text = String::from(
        "Medians divided by those of the Rust app from the same run. `~` marks a difference within the noise \
         floor, `?` one that was not compared with it.\n",
    );
    for category in [Category::Raw, Category::Validated] {
        let mut rows = String::new();
        for (language, file) in files {
            for result in file.results.iter().filter(|result| result.category == category) {
                let Some(overhead) = &result.overhead else { continue };
                let concurrency = result.load.concurrency();
                let latency = overhead.latency_us;
                let cells = [
                    overhead.requests_per_second,
                    latency.p50,
                    latency.p90,
                    latency.p99,
                    latency.p99_9,
                ]
                .map(cell)
                .join(" | ");
                // Writing to a string does not fail.
                let _ = writeln!(rows, "| {} | {concurrency} | {language} | {cells} |", result.workload);
            }
        }
        if !rows.is_empty() {
            let _ = write!(
                text,
                "\n### {category:?}\n\n\
                 | Workload | Connections | Language | Requests/s | p50 | p90 | p99 | p99.9 |\n\
                 | --- | --- | --- | --- | --- | --- | --- | --- |\n{rows}"
            );
        }
    }
    text
}

fn cell(ratio: Ratio) -> String {
    let mark = match ratio.verdict {
        None => "?",
        Some(Verdict::Tie) => "~",
        Some(Verdict::Higher | Verdict::Lower) => "",
    };
    format!("{:.2}{mark}", ratio.ratio)
}

fn select<'suite>(suite: &'suite WorkloadSuite, ids: &[String]) -> Result<Vec<Case<'suite>>, Error> {
    if ids.is_empty() {
        return Ok(suite.cases().collect());
    }
    ids.iter()
        .map(|id| suite.case(id).ok_or_else(|| Error::UnknownWorkload(id.clone())))
        .collect()
}

/// Check the responses of every app and report all that are wrong, before the first load.
pub(crate) async fn check(apps: &AppSet, cases: &[Case<'_>], groups: &dyn Groups, logs: &Path) -> Result<(), Error> {
    let Some(first) = cases.first() else { return Ok(()) };
    let mut failures = Vec::new();
    for app in apps.iter() {
        let name = format!("{}-check", app.language);
        let running = RunningApp::start(app, &[], groups, &name, *first, &logs.join(format!("{name}.log"))).await?;
        for case in cases {
            match verify(*case, running.address()).await {
                Ok(_) => {}
                Err(Error::AssertionFailed { workload, problems }) => {
                    failures.push(format!("{}: {workload}: {}", app.language, problems.join("; ")));
                }
                Err(Error::Connection { message, .. }) => {
                    failures.push(format!(
                        "{}: {}: no response: {message}",
                        app.language, case.workload.id
                    ));
                }
                Err(error) => return Err(error),
            }
        }
        running.stop().await?;
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(Error::AppsRejected(failures))
    }
}

/// Add the ratios to the results of the bindings and make a file for each app.
fn compare(
    mut results: BTreeMap<Language, Vec<WorkloadResult>>,
    origin: &Origin,
) -> Result<BTreeMap<Language, ResultFile>, Error> {
    let baseline = results.get(&Language::Rust).cloned().unwrap_or_default();
    let expected = baseline.len();
    if let Some(language) = Language::ALL
        .into_iter()
        .find(|language| expected == 0 || results.get(language).map_or(0, Vec::len) != expected)
    {
        return Err(Error::App {
            language,
            message: format!("did not run each of the {expected} loads"),
        });
    }
    for (language, results) in &mut results {
        if *language != Language::Rust {
            // The apps ran the loads in the same order.
            for (result, baseline) in results.iter_mut().zip(&baseline) {
                result.compare_with(baseline, origin.noise_floor.as_ref());
            }
        }
    }
    Ok(results
        .into_iter()
        .map(|(language, results)| {
            let Origin { run, host, noise_floor } = origin.clone();
            let file = ResultFile::new(run, host, noise_floor, results);
            (language, file)
        })
        .collect())
}
