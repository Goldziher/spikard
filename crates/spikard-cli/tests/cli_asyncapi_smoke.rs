//! The repository generators for AsyncAPI fixtures and test applications.

#[path = "support/schemas.rs"]
mod schemas;

use schemas::copy_schema;
use spikard_cli::repository_tools;
use std::path::Path;

fn count_json_files(dir: &Path) -> usize {
    let mut count = 0;
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            count += count_json_files(&path);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            count += 1;
        }
    }

    count
}

#[test]
fn fixtures_are_generated_from_the_examples() {
    let dir = tempfile::tempdir().expect("tempdir");
    let output_dir = dir.path().join("testing_data");

    let schema = copy_schema(dir.path(), "chat-service.asyncapi.yaml");

    repository_tools::run_from([
        "repository-tools",
        "asyncapi-fixtures",
        schema.to_str().unwrap(),
        "--out",
        output_dir.to_str().unwrap(),
        "--root",
        dir.path().to_str().unwrap(),
    ])
    .expect("generate fixtures");

    assert!(
        count_json_files(&output_dir) > 0,
        "expected generated fixture json files"
    );
}

#[test]
fn a_test_app_and_the_bundle_are_generated() {
    let dir = tempfile::tempdir().expect("tempdir");
    let schema = copy_schema(dir.path(), "chat-service.asyncapi.yaml");
    let run = |command: &str, options: &[&str]| {
        let mut args = vec!["repository-tools", command, schema.to_str().unwrap()];
        args.extend(options);
        args.extend(["--root", dir.path().to_str().unwrap()]);
        repository_tools::run_from(args).unwrap_or_else(|error| panic!("{command}: {error}"));
    };

    run("asyncapi-test-app", &["--lang", "python", "--out", "app"]);
    assert!(dir.path().join("app/asyncapi_test_app.py").is_file());

    run("asyncapi-bundle", &["--out", "bundle"]);
    assert!(count_json_files(&dir.path().join("bundle/testing_data")) > 0);
    let apps = std::fs::read_dir(dir.path().join("bundle/apps")).expect("the test applications");
    assert!(apps.count() > 0);
}

#[test]
fn the_php_classes_are_generated() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().to_str().unwrap();
    repository_tools::run_from(["repository-tools", "php-dto", "--out", "dto", "--root", root])
        .expect("generate the classes");
    for file in ["Request.php", "Response.php"] {
        assert!(dir.path().join("dto").join(file).is_file(), "{file}");
    }
}

/// The released binary has none of these commands.
#[test]
fn spikard_does_not_have_the_repository_generators() {
    for args in [
        ["testing", "asyncapi", "fixtures"],
        ["testing", "asyncapi", "all"],
        ["generate", "php-dto", "--dry-run"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_spikard"))
            .args(args)
            .output()
            .expect("spikard should start");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("unrecognized subcommand"), "{args:?}: {stderr}");
    }
}
