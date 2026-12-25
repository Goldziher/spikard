//! Every operation that writes files can report its plan first, and never replaces a file of the user
//! unless it is forced to.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{Case, document, generation_cases, json_args, read_tree, reset, run_cli};
use mcp_stdio::StdioServer;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::{TempDir, tempdir};

const MINE: &str = "written by the user\n";

/// An empty project. The path has no links, so that it can be compared with the paths of a plan.
fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().canonicalize().expect("canonical path").join("work");
    reset(&work);
    (directory, work)
}

fn run(work: &Path, case: &Case, flags: &[&'static str]) -> Output {
    let mut args = json_args(case);
    args.extend(flags);
    run_cli(work, &args)
}

fn succeed(work: &Path, case: &Case, flags: &[&'static str]) -> Value {
    let output = run(work, case, flags);
    assert!(
        output.status.success(),
        "{} {flags:?}: {}",
        case.command,
        String::from_utf8_lossy(&output.stdout)
    );
    document(&output)
}

/// Paths of a result relative to the project, with the action for each.
fn actions(work: &Path, result: &Value) -> Vec<(PathBuf, String)> {
    let files = result["files"].as_array().expect("files");
    assert!(!files.is_empty(), "the result lists no files");
    files
        .iter()
        .map(|file| {
            let path = Path::new(file["path"].as_str().expect("path"));
            let action = file["action"].as_str().expect("action");
            (
                path.strip_prefix(work).expect("the path is in the project").into(),
                action.into(),
            )
        })
        .collect()
}

fn with_option(arguments: &Value, option: &str) -> Value {
    let mut arguments = arguments.clone();
    arguments[option] = json!(true);
    arguments
}

#[test]
fn a_dry_run_writes_nothing_and_lists_exactly_what_is_written() {
    for case in generation_cases() {
        let (_directory, work) = project();
        let before = read_tree(&work);

        let plan = succeed(&work, &case, &["--dry-run"]);
        assert_eq!(read_tree(&work), before, "{}: the dry run wrote files", case.command);
        assert_eq!(plan["dry_run"], true);

        let result = succeed(&work, &case, &[]);
        assert_eq!(result["dry_run"], false);
        assert_eq!(result["files"], plan["files"], "{}", case.command);
        let written: BTreeSet<PathBuf> = read_tree(&work)
            .into_keys()
            .filter(|path| !before.contains_key(path))
            .collect();
        let planned: Vec<(PathBuf, String)> = actions(&work, &plan);
        assert!(planned.iter().all(|(_, action)| action == "create"));
        let planned: BTreeSet<PathBuf> = planned.into_iter().map(|(path, _)| path).collect();
        assert_eq!(written, planned, "{}", case.command);
    }
}

#[test]
fn a_file_of_the_user_stops_the_run_unless_it_is_forced() {
    for case in generation_cases() {
        let (_directory, work) = project();
        let plan = actions(&work, &succeed(&work, &case, &["--dry-run"]));
        let (mine, _) = plan.last().expect("a planned file");
        std::fs::create_dir_all(work.join(mine).parent().expect("parent")).expect("create directory");
        std::fs::write(work.join(mine), MINE).expect("write user file");
        let before = read_tree(&work);

        let plan = actions(&work, &succeed(&work, &case, &["--dry-run"]));
        assert!(plan.contains(&(mine.clone(), "conflict".to_string())), "{plan:?}");

        let output = run(&work, &case, &[]);
        assert_eq!(output.status.code(), Some(5), "{}", case.command);
        assert_eq!(document(&output)["error"]["code"], "write_conflict");
        assert_eq!(read_tree(&work), before, "{}: a partial write", case.command);

        let forced = actions(&work, &succeed(&work, &case, &["--force"]));
        assert!(
            forced.contains(&(mine.clone(), "overwrite-forced".to_string())),
            "{forced:?}"
        );
        assert_ne!(std::fs::read(work.join(mine)).expect("read file"), MINE.as_bytes());
    }
}

/// Generated files are replaced, and handlers that the user completes are kept.
#[test]
fn a_second_run_keeps_the_handlers_of_the_user() {
    let skeletons = ["generate_asyncapi_handlers", "generate_jsonrpc"];
    let mut seen = 0;
    for case in generation_cases() {
        if case.tool == "init_project" {
            continue;
        }
        let (_directory, work) = project();
        let skeleton = skeletons.contains(&case.tool);
        let first = actions(&work, &succeed(&work, &case, &[]));
        if skeleton {
            // The user completes the handlers and leaves the header alone.
            let path = work.join(&first[0].0);
            let mut content = std::fs::read_to_string(&path).expect("read handlers");
            content.push_str(MINE);
            std::fs::write(&path, content).expect("complete handlers");
            seen += 1;
        }
        let before = read_tree(&work);

        let expected = if skeleton {
            "skip-user-owned"
        } else {
            "overwrite-generated"
        };
        let second = actions(&work, &succeed(&work, &case, &[]));
        for (path, action) in second {
            assert_eq!(action, expected, "{}: {}", case.command, path.display());
        }
        if skeleton {
            assert_eq!(read_tree(&work), before, "{}", case.command);
        }
    }
    assert_eq!(seen, skeletons.len());
}

/// The sidecar carries the marker for the spec as well, but only if the run wrote the spec.
#[test]
fn an_openapi_spec_of_the_user_is_not_replaced_after_a_run_without_one() {
    let cases = generation_cases();
    let case = cases.iter().find(|case| case.tool == "generate_sql").expect("a case");
    let (_directory, work) = project();
    succeed(&work, case, &["--no-openapi"]);
    let spec = work.join("generated/openapi.json");
    assert!(!spec.exists());
    std::fs::write(&spec, MINE).expect("write user file");
    let before = read_tree(&work);

    let output = run(&work, case, &[]);
    assert_eq!(output.status.code(), Some(5));
    assert_eq!(document(&output)["error"]["location"]["path"], json!(spec));
    let mut server = StdioServer::start(&work);
    let error = server.call_tool_error(case.tool, &case.arguments);
    server.finish();
    assert_eq!(error["code"], "write_conflict");
    assert_eq!(read_tree(&work), before);

    // The run without the spec still replaces its own files.
    let again = actions(&work, &succeed(&work, case, &["--no-openapi"]));
    assert!(
        again.iter().all(|(_, action)| action == "overwrite-generated"),
        "{again:?}"
    );
}

#[test]
fn the_tools_accept_the_options_and_return_the_same_plan() {
    for case in generation_cases() {
        let (_directory, work) = project();
        let mut server = StdioServer::start(&work);
        let before = read_tree(&work);

        let plan = server.call_tool(case.tool, &with_option(&case.arguments, "dry_run"));
        assert_eq!(read_tree(&work), before, "{}: the dry run wrote files", case.tool);
        assert_eq!(plan, succeed(&work, &case, &["--dry-run"]), "{}", case.tool);

        let (mine, _) = actions(&work, &plan).pop().expect("a planned file");
        std::fs::create_dir_all(work.join(&mine).parent().expect("parent")).expect("create directory");
        std::fs::write(work.join(&mine), MINE).expect("write user file");
        let error = server.call_tool_error(case.tool, &case.arguments);
        assert_eq!(error["code"], "write_conflict", "{}", case.tool);

        let forced = server.call_tool(case.tool, &with_option(&case.arguments, "force"));
        assert!(actions(&work, &forced).contains(&(mine, "overwrite-forced".to_string())));
        server.finish();
    }
}
