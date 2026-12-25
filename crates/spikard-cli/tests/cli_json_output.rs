//! `--format json` prints one document of the published schema for every command, whether it succeeds or
//! fails. Diagnostics go to stderr, and every kind of failure has its own exit code.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;

use cases::{Case, document, generation_cases, json_args, report_cases, reset, run_cli};
use serde_json::Value;
use spikard_cli::operations::{OPERATIONS, schemas};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::{TempDir, tempdir};

/// Set this variable to write the published schemas instead of comparing them.
const UPDATE_SCHEMAS: &str = "SPIKARD_UPDATE_SCHEMAS";

fn schema(name: &str) -> Value {
    let (_, schema) = schemas::published()
        .into_iter()
        .find(|(published, _)| *published == name)
        .unwrap_or_else(|| panic!("no schema is published as {name}"));
    serde_json::to_value(schema).expect("a schema is JSON")
}

fn assert_valid(context: &str, name: &str, document: &Value) {
    let validator = jsonschema::validator_for(&schema(name)).expect("the published schema is valid");
    let errors: Vec<String> = validator.iter_errors(document).map(|error| error.to_string()).collect();
    assert!(
        errors.is_empty(),
        "{context} does not match {name}: {errors:?}\n{document}"
    );
}

fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().join("work");
    reset(&work);
    (directory, work)
}

fn all_cases() -> Vec<Case> {
    let mut cases = generation_cases();
    cases.extend(report_cases());
    cases
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

/// Run a command that has to fail and return its error report.
fn failure(work: &Path, args: &[&str], exit: i32) -> Value {
    let output = run_cli(work, args);
    assert_eq!(output.status.code(), Some(exit), "{args:?}: {}", stderr(&output));
    let document = document(&output);
    assert_valid(&args.join(" "), "error", &document);
    document["error"].clone()
}

#[test]
fn every_command_prints_a_document_of_its_schema() {
    for case in all_cases() {
        let (_directory, work) = project();
        let output = run_cli(&work, &json_args(&case));
        let operation = OPERATIONS
            .iter()
            .find(|operation| operation.tool == case.tool)
            .expect("the case is an operation");
        assert_valid(case.command, operation.schema, &document(&output));
    }
}

#[test]
fn every_command_reports_a_failure_as_a_document() {
    let (_directory, work) = project();
    let commands = all_cases().into_iter().map(|case| case.command).chain(["mcp"]);
    for command in commands {
        let mut args: Vec<&str> = command.split(' ').collect();
        args.extend(["--no-such-option", "--format", "json"]);
        assert_eq!(failure(&work, &args, 2)["code"], "usage_error", "{command}");
    }
}

#[test]
fn different_failures_have_their_documented_exit_codes() {
    let (_directory, work) = project();
    std::fs::create_dir(work.join("mine")).expect("create user directory");
    let mine = work.join("mine/routes.py");
    std::fs::write(&mine, "mine = True\n").expect("write user file");
    std::fs::write(work.join("broken.json"), "{\n  \"openapi\": [}\n").expect("write broken schema");

    let openapi = |schema: &'static str, out: &'static str| {
        [
            "generate", "openapi", schema, "--lang", "python", "--out", out, "--format", "json",
        ]
    };
    let refused = failure(&work, &openapi("openapi.yaml", "../code"), 2);
    assert_eq!(refused["code"], "path_outside_root");

    let missing = failure(&work, &openapi("missing.yaml", "code"), 3);
    assert_eq!(missing["code"], "input_not_found");
    assert!(
        missing["hint"]
            .as_str()
            .is_some_and(|hint| hint.contains("project root"))
    );

    let broken = failure(&work, &openapi("broken.json", "code"), 3);
    assert_eq!(broken["code"], "invalid_input");
    assert_ne!(broken["causes"].as_array().map(Vec::len), Some(0));
    assert_eq!(broken["location"]["line"], 2);

    // The output is a directory, so the name of a file is a wrong argument.
    let file = failure(&work, &openapi("openapi.yaml", "mine/routes.py"), 2);
    assert_eq!(file["code"], "usage_error");
    assert!(file["hint"].as_str().is_some_and(|hint| hint.contains("directory")));

    let conflict = failure(&work, &openapi("openapi.yaml", "mine"), 5);
    assert_eq!(conflict["code"], "write_conflict");
    assert_eq!(std::fs::read_to_string(&mine).expect("read user file"), "mine = True\n");
    assert!(conflict["hint"].as_str().is_some_and(|hint| hint.contains("--force")));

    // The report of the doctor is the document, even if it reports a failure.
    let unchecked = run_cli(&work, &["doctor", "--lang", "typescript", "--format", "json"]);
    assert_eq!(unchecked.status.code(), Some(6));
    assert_valid("doctor", "doctor", &document(&unchecked));
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_write_to_stdout_is_an_internal_error() {
    let full = std::fs::File::create("/dev/full").expect("open /dev/full");
    let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args(["features", "--format", "json"])
        .stdout(full)
        .output()
        .expect("spikard should start");
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("Failed to write the result to stdout"));
}

#[test]
fn diagnostics_go_to_stderr_and_leave_stdout_unchanged() {
    let run = |level: &str| {
        let (_directory, work) = project();
        let output = Command::new(env!("CARGO_BIN_EXE_spikard"))
            .current_dir(&work)
            .env("RUST_LOG", level)
            .args(["generate", "openapi", "openapi.yaml", "--lang", "python", "--stdout"])
            .args(["--format", "json"])
            .output()
            .expect("spikard should start");
        assert!(output.status.success(), "{}", stderr(&output));
        output
    };
    let silent = run("off");
    let verbose = run("debug");

    assert_eq!(stderr(&silent), "");
    assert!(stderr(&verbose).contains("generating OpenAPI handlers"));
    assert_eq!(silent.stdout, verbose.stdout);
}

#[test]
fn a_failed_init_prints_its_error_once() {
    let (_directory, work) = project();
    assert!(run_cli(&work, &["init", "demo"]).status.success());
    for args in [["init", "demo"], ["init", "my-api"]] {
        let output = run_cli(&work, &args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty(), "{args:?}");
        let text = stderr(&output);
        assert_eq!(text.matches("error:").count(), 1, "{text}");
        let message = text
            .lines()
            .find_map(|line| line.strip_prefix("error: "))
            .expect("the message");
        assert_eq!(text.matches(message).count(), 1, "{text}");
    }
}

#[test]
fn text_output_is_ascii() {
    for case in all_cases() {
        let (_directory, work) = project();
        let mut args: Vec<&str> = case.command.split(' ').collect();
        args.extend(case.options);
        let output = run_cli(&work, &args);
        for text in [&output.stdout, &output.stderr] {
            assert!(text.is_ascii(), "{}: {}", case.command, String::from_utf8_lossy(text));
        }
    }
}

/// The schemas are part of the interface: this fails if a field of a result is renamed or removed.
#[test]
fn the_published_schemas_are_those_of_the_results() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli/schemas");
    let update = std::env::var_os(UPDATE_SCHEMAS).is_some();
    if update {
        std::fs::create_dir_all(&directory).expect("create schema directory");
    }
    for (name, current) in schemas::published() {
        let path = directory.join(format!("{name}.schema.json"));
        if update {
            let text = serde_json::to_string_pretty(&current).expect("a schema is JSON");
            std::fs::write(&path, format!("{text}\n")).expect("write schema");
        }
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} ({error}): run this test with {UPDATE_SCHEMAS}=1", path.display()));
        let published: Value = serde_json::from_str(&text).expect("the published schema is JSON");
        let current = serde_json::to_value(current).expect("a schema is JSON");
        assert!(
            published == current,
            "{} differs from the result type. If the change is meant, run this test with {UPDATE_SCHEMAS}=1",
            path.display()
        );
    }
    for operation in OPERATIONS {
        schema(operation.schema);
    }
}
