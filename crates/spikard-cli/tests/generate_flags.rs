//! The `generate` subcommands share their flags, and the old flag names still work.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;

use cases::{document, read_tree, reset, run_cli};
use std::path::PathBuf;
use std::process::Output;
use tempfile::{TempDir, tempdir};

const DEPRECATION: &str = "`--output` and `-o` are deprecated";

fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().canonicalize().expect("canonical path").join("work");
    reset(&work);
    (directory, work)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn an_unknown_value_is_a_usage_error_that_lists_the_values() {
    let (_directory, work) = project();
    for (args, value) in [
        (
            ["generate", "graphql", "schema.graphql", "--target", "nope"],
            "resolvers",
        ),
        (["generate", "protobuf", "echo.proto", "--target", "nope"], "services"),
        (["generate", "graphql", "schema.graphql", "--lang", "nope"], "elixir"),
        (["generate", "openapi", "openapi.yaml", "--dto", "nope"], "msgspec"),
    ] {
        let output = run_cli(&work, &args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).contains(value), "{args:?}: {}", stderr(&output));
    }
}

#[test]
fn a_missing_language_is_a_usage_error() {
    let (_directory, work) = project();
    for args in [
        ["generate", "openapi", "openapi.yaml"],
        ["generate", "asyncapi", "asyncapi.yaml"],
        ["generate", "jsonrpc", "openrpc.json"],
        ["generate", "graphql", "schema.graphql"],
        ["generate", "protobuf", "echo.proto"],
    ] {
        let before = read_tree(&work);
        let output = run_cli(&work, &args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(stderr(&output).contains("--lang"), "{args:?}: {}", stderr(&output));
        assert_eq!(read_tree(&work), before, "{args:?}");
    }
}

#[test]
fn the_deprecated_output_names_the_file_and_warns() {
    for flag in ["--output", "-o"] {
        let (_directory, work) = project();
        let output = run_cli(
            &work,
            &[
                "generate",
                "graphql",
                "schema.graphql",
                "--lang",
                "python",
                flag,
                "api/schema.py",
            ],
        );
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stderr(&output).matches(DEPRECATION).count(), 1, "{}", stderr(&output));
        assert!(!String::from_utf8_lossy(&output.stdout).contains(DEPRECATION));
        assert!(work.join("api/schema.py").is_file());

        let both = [
            "generate",
            "graphql",
            "schema.graphql",
            "--lang",
            "python",
            flag,
            "schema.py",
            "--out",
            "code",
        ];
        assert_eq!(run_cli(&work, &both).status.code(), Some(2), "{flag} and --out");
    }
}

#[test]
fn the_deprecated_output_is_still_a_directory_where_it_was_one() {
    let (_directory, work) = project();
    let command = [
        "generate",
        "sql",
        "queries.sql",
        "--schema",
        "tables.sql",
        "--lang",
        "python",
    ];
    for flag in ["--output", "-o"] {
        let mut args = command.to_vec();
        args.extend([flag, "data", "--force"]);
        let output = run_cli(&work, &args);
        assert!(output.status.success(), "{}", stderr(&output));
        assert_eq!(stderr(&output).matches(DEPRECATION).count(), 1, "{}", stderr(&output));
        assert!(work.join("data/spikard-sql.json").is_file(), "{flag}");
    }
}

#[test]
fn out_does_not_warn() {
    let (_directory, work) = project();
    let args = [
        "generate",
        "jsonrpc",
        "openrpc.json",
        "--lang",
        "python",
        "--out",
        "code",
    ];
    let output = run_cli(&work, &args);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!stderr(&output).contains("deprecated"), "{}", stderr(&output));
    assert!(work.join("code/handlers.py").is_file());
}

#[test]
fn stdout_prints_the_code_and_writes_nothing() {
    let (_directory, work) = project();
    let before = read_tree(&work);
    let args = ["generate", "graphql", "schema.graphql", "--lang", "python", "--stdout"];
    let text = run_cli(&work, &args);
    assert!(text.status.success(), "{}", stderr(&text));
    assert_eq!(read_tree(&work), before);

    let mut json_args = args.to_vec();
    json_args.extend(["--format", "json"]);
    let json = document(&run_cli(&work, &json_args));
    let code = json["inline_code"].as_str().expect("the code");
    assert!(!code.trim().is_empty());
    assert!(String::from_utf8_lossy(&text.stdout).contains(code.trim_end()));

    for directory in ["--out", "--output"] {
        let mut conflict = args.to_vec();
        conflict.extend([directory, "code"]);
        assert_eq!(run_cli(&work, &conflict).status.code(), Some(2), "{directory}");
    }
}

/// They write several files, of which the user edits one.
#[test]
fn the_commands_that_write_a_directory_have_no_stdout() {
    let (_directory, work) = project();
    for args in [
        ["generate", "asyncapi", "asyncapi.yaml", "--lang", "python", "--stdout"],
        ["generate", "jsonrpc", "openrpc.json", "--lang", "python", "--stdout"],
    ] {
        assert_eq!(run_cli(&work, &args).status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn an_option_in_front_of_a_subcommand_is_not_ignored() {
    let (_directory, work) = project();
    let before = read_tree(&work);
    for option in ["--dry-run", "--check", "--diff", "--force"] {
        let args = [
            "generate",
            option,
            "jsonrpc",
            "openrpc.json",
            "--lang",
            "python",
            "--format",
            "json",
        ];
        let output = run_cli(&work, &args);
        assert_eq!(output.status.code(), Some(2), "{option}");
        assert_eq!(document(&output)["error"]["code"], "usage_error", "{option}");
    }
    assert_eq!(read_tree(&work), before);
}
