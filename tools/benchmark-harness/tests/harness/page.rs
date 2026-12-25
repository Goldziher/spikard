//! The results page: what is rendered from published result files, and what is refused.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use benchmark_harness::Error;
use benchmark_harness::apps::Language;
use benchmark_harness::page::{self, Built, OUTPUT, Publication, check_sources, render};
use benchmark_harness::results::{App, Load, ResultFile, Run, SCHEMA_VERSION, Sample, WorkloadResult};
use benchmark_harness::statistics::{NoiseFloor, Percentiles};
use benchmark_harness::workload::Category;
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::results::{host, sample};

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const WORKFLOW_RUN: &str = "https://github.com/Goldziher/spikard/actions/runs/123";
const LOAD: Load = Load::ClosedLoop { concurrency: 64 };

fn result(language: Language, workload: &str, category: Category, samples: Vec<Sample>) -> WorkloadResult {
    let app = App {
        framework: "spikard".to_string(),
        language: language.to_string(),
        workers: 1,
        tool_versions: BTreeMap::from([("tool".to_string(), format!("1.2.3 for|{language}"))]),
        image_digests: BTreeMap::new(),
        startup_ms: 120.5,
        cold_import_ms: None,
        package_bytes: 1_000_000,
        container_bytes: None,
    };
    WorkloadResult::new(workload.to_string(), category, app, LOAD, samples)
}

fn results(language: Language) -> Vec<WorkloadResult> {
    // Python is slower than Rust, TypeScript is within the noise floor, and Ruby fails one workload.
    let requests_per_second = match language {
        Language::Rust => 1_000,
        Language::Python => 500,
        Language::TypeScript => 990,
        Language::Ruby => 250,
    };
    let failed = [("status 500", 1)];
    let unexpected: &[_] = if language == Language::Ruby { &failed } else { &[] };
    vec![
        result(
            language,
            "raw-workload",
            Category::Raw,
            vec![sample(requests_per_second, &[]); 5],
        ),
        result(
            language,
            "validated-workload",
            Category::Validated,
            vec![sample(requests_per_second, unexpected); 5],
        ),
    ]
}

fn files() -> BTreeMap<Language, Value> {
    let run = Run {
        id: "github-123-1798156800".to_string(),
        started_at: 1_798_156_800,
        spikard_sha: COMMIT.to_string(),
        suite_sha: None,
        url: Some(WORKFLOW_RUN.to_string()),
    };
    let noise_floor = NoiseFloor {
        run_id: "a-a-1".to_string(),
        host: host(),
        pairs: 4,
        requests_per_second: 0.025,
        latency_us: Percentiles {
            p50: 0.02,
            p90: 0.03,
            p99: 0.05,
            p99_9: 0.25,
        },
    };
    let baseline = results(Language::Rust);
    Language::ALL
        .into_iter()
        .map(|language| {
            let mut results = results(language);
            if language != Language::Rust {
                for (result, baseline) in results.iter_mut().zip(&baseline) {
                    result.compare_with(baseline, Some(&noise_floor));
                }
            }
            let file = ResultFile::new(run.clone(), host(), Some(noise_floor.clone()), results);
            (language, serde_json::to_value(file).expect("JSON"))
        })
        .collect()
}

/// A directory with the files as a publication and a README, as the one in the repository.
fn publish(files: &BTreeMap<Language, Value>) -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    write(directory.path(), "README.md", "How to publish");
    for (language, file) in files {
        write(directory.path(), &format!("{language}.json"), &file.to_string());
    }
    directory
}

fn docs(text: &str) -> TempDir {
    let directory = tempfile::tempdir().expect("a temporary directory");
    write(
        directory.path(),
        "benchmarks.md",
        &format!("# Benchmarks\n\n{text}\n\n--8<-- \"{OUTPUT}\"\n"),
    );
    directory
}

fn write(directory: &Path, name: &str, text: &str) {
    fs::write(directory.join(name), text).expect("a writable directory");
}

fn rendered() -> String {
    let directory = publish(&files());
    let publication = Publication::read(directory.path()).expect("valid files");
    render(Some(&publication.expect("a publication")))
}

/// The one problem of the files, after a change that makes them unfit.
fn problem(change: impl FnOnce(&mut BTreeMap<Language, Value>)) -> String {
    let mut files = files();
    change(&mut files);
    match Publication::read(publish(&files).path()) {
        Err(Error::InvalidDocument { problems, .. }) => {
            assert_eq!(problems.len(), 1, "{problems:?}");
            problems[0].clone()
        }
        other => panic!("expected an invalid publication, got {other:?}"),
    }
}

fn file(files: &mut BTreeMap<Language, Value>, language: Language) -> &mut Value {
    files.get_mut(&language).expect("a file for each language")
}

#[test]
fn should_show_the_origin_of_every_table() {
    let page = rendered();
    let tables = page.matches("| Workload | Load | App |").count();
    assert_eq!(tables, 4, "{page}");
    for origin in [
        "- Host: Test CPU, 8 logical cores, 16.0 GiB of memory, Linux 6.18.0\n",
        "- Versions: Rust: tool 1.2.3 for&#124;rust; Python: tool 1.2.3 for&#124;python; ",
        "- Server processes for each app: 1\n",
        "- Date: 2026-12-25\n",
        &format!("- Commit: [`0123456789ab`](https://github.com/Goldziher/spikard/commit/{COMMIT})\n"),
        &format!("- Run: [github-123-1798156800]({WORKFLOW_RUN})\n"),
    ] {
        assert_eq!(page.matches(origin).count(), tables, "{origin}\n{page}");
    }
}

#[test]
fn should_keep_raw_and_validated_workloads_apart() {
    let page = rendered();
    let (raw, validated) = page.split_once("### Validated\n").expect("two sections");
    // Three bindings and then all four apps.
    assert_eq!(raw.matches("| raw-workload |").count(), 7);
    assert_eq!(validated.matches("| validated-workload |").count(), 7);
    assert!(!raw.contains("validated-workload") && !validated.contains("raw-workload"));
}

#[test]
fn should_show_ratios_ties_and_missing_results() {
    let page = rendered();
    for row in [
        "| raw-workload | closed loop, 64 connections | Python | 0.50 | tie | tie | tie | tie |\n",
        "| raw-workload | closed loop, 64 connections | TypeScript | tie | tie | tie | tie | tie |\n",
        "| validated-workload | closed loop, 64 connections | Ruby | no result | no result | no result | no result | \
         no result |\n",
        "| raw-workload | closed loop, 64 connections | Rust | 5 of 5 | 1000 (1000 to 1000) | 100 (100 to 100) | \
         400 (400 to 400) | 0.500 (0.500 to 0.500) | 32.0 (32.0 to 32.0) |\n",
    ] {
        assert_eq!(page.matches(row).count(), 1, "{row}\n{page}");
    }
    assert!(page.contains("the noise floor is 2.5 % for requests/s, and 2.0 %, 3.0 %, 5.0 % and 25.0 % for"));
}

#[test]
fn should_have_an_empty_state() {
    let directory = publish(&BTreeMap::new());
    assert_eq!(Publication::read(directory.path()).expect("only a README"), None);
    let page = render(None);
    assert!(page.starts_with("No benchmark results are published yet."), "{page}");
    assert!(!page.contains('|'));
}

#[test]
fn should_not_take_a_missing_directory_for_the_empty_state() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let missing = directory.path().join("results");
    assert!(matches!(Publication::read(&missing), Err(Error::File { .. })));
}

#[test]
fn should_refuse_invalid_files_and_unknown_versions() {
    let mut invalid = files();
    file(&mut invalid, Language::Python)["host"]["logical_cores"] = json!(0);
    let mut unknown = files();
    file(&mut unknown, Language::Python)["schema_version"] = json!(SCHEMA_VERSION + 1);

    for (files, expected) in [
        (invalid, "/host/logical_cores"),
        (unknown, "unknown result schema_version"),
    ] {
        let error = Publication::read(publish(&files).path()).expect_err("an invalid file");
        assert!(matches!(error, Error::ResultFile { .. }), "{error}");
        let message = error.to_string();
        assert!(
            message.contains("python.json") && message.contains(expected),
            "{message}"
        );
    }
}

#[test]
fn should_refuse_an_incomplete_or_mixed_publication() {
    assert_eq!(
        problem(|files| drop(files.remove(&Language::Ruby))),
        "ruby.json is missing"
    );
    assert_eq!(
        problem(|files| drop(files.remove(&Language::Rust))),
        "rust.json is missing"
    );
    assert_eq!(
        problem(|files| file(files, Language::Ruby)["run"]["id"] = json!("github-1-1")),
        "ruby.json is from another run than rust.json"
    );
    assert_eq!(
        problem(|files| file(files, Language::Ruby)["results"][0]["load"]["concurrency"] = json!(512)),
        "ruby.json has other loads than rust.json"
    );
}

#[test]
fn should_refuse_files_that_do_not_belong_there() {
    let directory = publish(&files());
    write(directory.path(), "chart.svg", "<svg/>");
    let error = Publication::read(directory.path()).expect_err("a chart");
    assert!(
        error
            .to_string()
            .contains("'chart.svg' is not the result file of an app"),
        "{error}"
    );
}

#[test]
fn should_refuse_a_run_without_a_workflow_link() {
    for url in [
        Value::Null,
        json!("https://example.com/actions/runs/123"),
        json!("https://github.com/Goldziher/spikard/pull/123"),
    ] {
        let found = problem(|files| {
            for file in files.values_mut() {
                file["run"]["url"] = url.clone();
            }
        });
        assert!(found.contains("no link to a workflow run"), "{found}");
    }
}

#[test]
fn should_refuse_ratios_without_a_noise_floor() {
    let mut files = files();
    for file in files.values_mut() {
        file["noise_floor"] = Value::Null;
    }
    let error = Publication::read(publish(&files).path()).expect_err("no noise floor");
    assert!(
        error
            .to_string()
            .contains("the noise floor of the host was not measured")
    );
}

#[test]
fn should_refuse_a_comparison_with_another_framework() {
    let found = problem(|files| file(files, Language::Python)["results"][0]["app"]["framework"] = json!("fastapi"));
    assert_eq!(
        found,
        "python.json, raw-workload: a comparison with another framework is not published here"
    );
}

#[test]
fn should_refuse_stream_workloads_and_workloads_that_were_not_run() {
    let mut files = files();
    for file in files.values_mut() {
        file["results"][0]["load"] =
            json!({ "mode": "calls", "concurrency": 64, "message_bytes": 32, "batch": null, "rate": null });
    }
    match Publication::read(publish(&files).path()) {
        Err(Error::InvalidDocument { problems, .. }) => assert_eq!(
            problems,
            ["rust", "python", "typescript", "ruby"]
                .map(|language| format!("{language}.json, raw-workload: the page has no table for stream workloads"))
        ),
        other => panic!("expected an invalid publication, got {other:?}"),
    }

    let skipped = json!([{ "workload": "sse-1000", "language": "ruby", "reason": "no event streams" }]);
    assert_eq!(
        problem(|files| file(files, Language::Ruby)["not_supported"] = skipped),
        "ruby.json has workloads that were not run"
    );
}

#[test]
fn should_refuse_edited_numbers() {
    let edits: [fn(&mut Value); 3] = [
        |file| file["results"][0]["summary"]["latency_us"]["p99"]["median"] = json!(300.0),
        |file| file["results"][0]["overhead"]["requests_per_second"]["ratio"] = json!(0.9),
        |file| file["results"][0]["overhead"]["requests_per_second"]["verdict"] = json!("tie"),
    ];
    for edit in edits {
        assert_eq!(
            problem(|files| edit(file(files, Language::Python))),
            "python.json, raw-workload: the summary or a ratio does not follow from the samples"
        );
    }
}

#[test]
fn should_refuse_results_typed_into_the_page() {
    let docs = docs("Spikard answers 12,345 req/s.");
    write(docs.path(), "benchmarks-methodology.md", "The p99 is 1.5 ms.\n");
    write(
        docs.path(),
        "benchmarks-table.md",
        "| App | p50 (ms) |\n| --- | --- |\n| Python | 1.5 |\n",
    );
    write(docs.path(), "features.md", "Not checked: 1.5 ms.\n");
    match check_sources(docs.path()) {
        Err(Error::InvalidDocument { problems, .. }) => assert_eq!(
            problems,
            [
                "benchmarks-methodology.md, line 1: '1.5 ms' is typed by hand",
                "benchmarks-table.md, line 3: '1.5' is typed by hand",
                "benchmarks.md, line 3: '12,345 req/s' is typed by hand",
            ]
        ),
        other => panic!("expected an invalid page, got {other:?}"),
    }
}

#[test]
fn should_refuse_a_page_without_the_tables() {
    let docs = tempfile::tempdir().expect("a temporary directory");
    assert!(check_sources(docs.path()).is_err());
    write(docs.path(), "benchmarks.md", "# Benchmarks\n");
    let error = check_sources(docs.path()).expect_err("no tables");
    assert!(error.to_string().contains("benchmarks.md has no line"), "{error}");
}

#[test]
fn should_not_leave_an_older_page_behind() {
    let docs = docs("Generated below.");
    let output = tempfile::tempdir().expect("a temporary directory");
    let output = output.path().join("page/results.md");
    let mut files = files();

    let built = page::build(publish(&files).path(), docs.path(), &output).expect("valid files");
    assert_eq!(
        built,
        Built {
            result_files: 4,
            sources: 1
        }
    );
    assert_eq!(fs::read_to_string(&output).expect("the output"), rendered());

    file(&mut files, Language::Ruby)["schema_version"] = json!(SCHEMA_VERSION + 1);
    assert!(page::build(publish(&files).path(), docs.path(), &output).is_err());
    assert!(!output.exists());
}

#[test]
fn should_build_the_page_of_this_repository() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = tempfile::tempdir().expect("a temporary directory");
    let output: PathBuf = output.path().join("results.md");
    let built = page::build(&repository.join(page::RESULTS), &repository.join("docs"), &output).expect("a valid page");
    assert_eq!(built.sources, 2);
    assert!(built.result_files == 0 || built.result_files == Language::ALL.len());
    assert!(output.exists());
}
