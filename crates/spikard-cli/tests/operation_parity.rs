//! The CLI and the MCP server run the same operations: the same request writes the same files and
//! returns the same document.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{Case, document, generation_cases, json_args, read_tree, report_cases, reset, run_cli};
use mcp_stdio::StdioServer;
use serde_json::json;
use spikard_cli::operations::OPERATIONS;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use tempfile::tempdir;

/// Run a case through both front ends in the same directory and compare files and documents.
fn assert_parity(workdir: &Path, case: &Case) {
    let tool = case.tool;

    reset(workdir);
    let inputs = read_tree(workdir);
    let output = run_cli(workdir, &json_args(case));
    let cli_document = document(&output);
    // ~keep No tool is on PATH, so the doctor reports that no check ran and exits with an error.
    assert_eq!(output.status.success(), tool != "doctor", "{tool}: {}", output.status);
    let cli_tree = read_tree(workdir);
    for path in case.creates {
        assert!(workdir.join(path).exists(), "{tool} did not create {path}");
    }
    assert_eq!(cli_tree.len() > inputs.len(), !case.creates.is_empty(), "{tool}");

    reset(workdir);
    let mut server = StdioServer::start(workdir);
    let mcp_document = server.call_tool(tool, &case.arguments);
    server.finish();
    let mcp_tree = read_tree(workdir);

    assert_eq!(cli_document, mcp_document, "{tool}: the documents differ");
    assert_eq!(
        cli_tree.keys().collect::<Vec<_>>(),
        mcp_tree.keys().collect::<Vec<_>>(),
        "{tool}: the file lists differ"
    );
    for (path, content) in &cli_tree {
        assert!(content == &mcp_tree[path], "{tool}: {} differs", path.display());
    }
}

#[test]
fn generation_operations_write_the_same_files_and_documents() {
    let root = tempdir().expect("temp dir");
    for case in generation_cases() {
        assert_parity(&root.path().join("work"), &case);
    }
}

#[test]
fn reporting_operations_return_the_same_documents() {
    let root = tempdir().expect("temp dir");
    for case in report_cases() {
        assert_parity(&root.path().join("work"), &case);
    }
}

#[test]
fn the_server_lists_every_operation_and_every_operation_is_compared() {
    let workdir = tempdir().expect("temp dir");
    let mut server = StdioServer::start(workdir.path());
    let tools = server.list_tools();
    server.finish();

    let operations: BTreeSet<String> = OPERATIONS.iter().map(|operation| operation.tool.to_string()).collect();
    assert_eq!(tools, operations);

    let cases: BTreeSet<(&str, &str)> = generation_cases()
        .iter()
        .chain(&report_cases())
        .map(|case| (case.tool, case.command))
        .collect();
    let expected: BTreeSet<(&str, &str)> = OPERATIONS
        .iter()
        .map(|operation| (operation.tool, operation.command))
        .collect();
    assert_eq!(cases, expected);
}

/// The `--dto` values in the help text are the values the MCP tool accepts.
#[test]
fn mcp_accepts_every_dto_value_of_the_cli_help() {
    let workdir = tempdir().expect("temp dir");
    let work = workdir.path().join("work");
    reset(&work);

    let help = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .args(["generate", "openapi", "--help"])
        .output()
        .expect("spikard should start");
    let help = String::from_utf8(help.stdout).expect("help is UTF-8");
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    let (_, dto_help) = help.split_once("--dto").expect("help lists --dto");
    let (_, values) = dto_help
        .split_once("[possible values: ")
        .expect("--dto has possible values");
    let (values, _) = values.split_once(']').expect("the list of values ends");

    let mut server = StdioServer::start(&work);
    let mut accepted = 0;
    for dto in values.split(", ") {
        let language = match dto {
            "dataclass" | "msgspec" => "python",
            "zod" => "typescript",
            "dry-schema" => "ruby",
            "serde" => "rust",
            "readonly-class" => "php",
            other => panic!("add the language of the DTO style {other} to this test"),
        };
        let document = server.call_tool(
            "generate_openapi",
            &json!({ "schema": "openapi.yaml", "language": language, "dto": dto, "stdout": true }),
        );
        let code = document["inline_code"].as_str().expect("the code is returned");
        assert!(!code.trim().is_empty(), "{dto} generated nothing");
        accepted += 1;
    }
    server.finish();
    assert_eq!(accepted, 6, "help lists: {values}");
}
