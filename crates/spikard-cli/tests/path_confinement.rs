//! No path of a request leaves the project root, through the CLI or the MCP server.
#![cfg(feature = "mcp")]
#![cfg(unix)]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{Case, document, generation_cases, read_tree, report_cases, reset, run_cli};
use mcp_stdio::StdioServer;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tempfile::{TempDir, tempdir};

/// How the command line spells a parameter: the first argument, or the value of an option.
enum Spelling {
    Positional,
    /// The second argument, after one that is not a path
    Second,
    Option(&'static str),
}

/// Every path parameter of every tool.
fn path_parameters() -> Vec<(&'static str, &'static str, Spelling)> {
    use Spelling::{Option, Positional, Second};
    vec![
        ("init_project", "directory", Option("--dir")),
        ("init_project", "from", Option("--from")),
        ("generate_openapi", "schema", Positional),
        ("generate_openapi", "out", Option("--out")),
        ("generate_asyncapi_handlers", "schema", Positional),
        ("generate_asyncapi_handlers", "out", Option("--out")),
        ("generate_jsonrpc", "schema", Positional),
        ("generate_jsonrpc", "out", Option("--out")),
        ("generate_graphql", "schema", Positional),
        ("generate_graphql", "out", Option("--out")),
        ("generate_protobuf", "schema", Positional),
        ("generate_protobuf", "out", Option("--out")),
        ("generate_protobuf", "include", Option("--include")),
        ("generate_php_dto", "out", Option("--out")),
        ("generate_sql", "queries", Positional),
        ("generate_sql", "schema", Option("--schema")),
        ("generate_sql", "out", Option("--out")),
        ("generate_asyncapi_fixtures", "schema", Positional),
        ("generate_asyncapi_fixtures", "out", Option("--out")),
        ("generate_asyncapi_test_app", "schema", Positional),
        ("generate_asyncapi_test_app", "out", Option("--out")),
        ("generate_asyncapi_bundle", "schema", Positional),
        ("generate_asyncapi_bundle", "out", Option("--out")),
        ("validate", "spec", Second),
        ("validate", "schema", Option("--schema")),
        ("validate", "include", Option("--include")),
        ("doctor", "directory", Option("--dir")),
    ]
}

/// String parameters that are not paths.
const PLAIN_STRINGS: [(&str, &str); 3] = [
    ("init_project", "name"),
    ("generate_sql", "api_title"),
    ("generate_sql", "api_version"),
];

/// A project with a link that leaves it, next to a directory with the same input files.
///
/// Without the confinement every refused request would find its input.
fn project() -> (TempDir, PathBuf, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let base = directory.path().canonicalize().expect("canonical path");
    let (work, outside) = (base.join("work"), base.join("outside"));
    reset(&work);
    reset(&outside);
    std::fs::write(outside.join("package.json"), "{}").expect("write manifest");
    std::os::unix::fs::symlink(&outside, work.join("link")).expect("link");
    (directory, work, outside)
}

fn cases() -> Vec<Case> {
    let mut cases = generation_cases();
    cases.extend(report_cases());
    cases
}

/// Spellings of `name` in the directory `outside`.
fn attacks(outside: &Path, name: &str) -> [String; 3] {
    [
        outside.join(name).display().to_string(),
        format!("../outside/{name}"),
        format!("link/{name}"),
    ]
}

fn command_line(case: &Case, spelling: &Spelling, path: &str) -> Vec<String> {
    let mut options: Vec<String> = case.options.iter().map(ToString::to_string).collect();
    match spelling {
        Spelling::Positional => options[0] = path.to_string(),
        Spelling::Second => options[1] = path.to_string(),
        Spelling::Option(option) => {
            if let Some(index) = options.iter().position(|value| value == option) {
                options[index + 1] = path.to_string();
            } else {
                options.extend([(*option).to_string(), path.to_string()]);
            }
        }
    }
    let mut args: Vec<String> = case.command.split(' ').map(ToString::to_string).collect();
    args.extend(options);
    args.extend(["--format".to_string(), "json".to_string()]);
    args
}

#[test]
fn every_path_parameter_is_confined_to_the_root() {
    let (_directory, work, outside) = project();
    let (work_before, outside_before) = (read_tree(&work), read_tree(&outside));
    let cases = cases();
    let mut server = StdioServer::start(&work);
    let mut exercised = BTreeSet::new();

    for (tool, parameter, spelling) in path_parameters() {
        let case = cases.iter().find(|case| case.tool == tool).expect("a case");
        let valid = &case.arguments[parameter];
        let name = valid.as_str().or_else(|| valid[0].as_str()).unwrap_or("new");
        for path in attacks(&outside, name) {
            let context = format!("{tool} {parameter}={path}");

            let mut arguments = case.arguments.clone();
            arguments[parameter] = if valid.is_array() || parameter == "include" {
                json!([path])
            } else {
                json!(path)
            };
            let error = server.call_tool_error(tool, &arguments);
            assert_eq!(error["code"], "path_outside_root", "MCP: {context}: {error}");

            let args = command_line(case, &spelling, &path);
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let output = run_cli(&work, &args);
            assert_eq!(output.status.code(), Some(2), "CLI: {context}");
            assert_eq!(
                document(&output)["error"]["code"],
                "path_outside_root",
                "CLI: {context}"
            );
        }
        assert!(
            exercised.insert((tool.to_string(), parameter.to_string())),
            "{tool} {parameter}"
        );
    }

    assert_eq!(read_tree(&work), work_before);
    assert_eq!(read_tree(&outside), outside_before);
    assert_eq!(exercised, declared(&server.describe_tools()));
    server.finish();
}

/// Path parameters in the input schemas of the tools.
///
/// Every other string parameter has to be listed in [`PLAIN_STRINGS`], so that a path which bypasses the
/// confined type fails here.
fn declared(tools: &[Value]) -> BTreeSet<(String, String)> {
    let mut paths = BTreeSet::new();
    let mut strings = BTreeSet::new();
    for tool in tools {
        let name = tool["name"].as_str().expect("tool name");
        let Some(properties) = tool["inputSchema"]["properties"].as_object() else {
            continue;
        };
        for (parameter, schema) in properties {
            let schema = schema.to_string();
            if schema.contains("#/$defs/ProjectPath") {
                paths.insert((name.to_string(), parameter.clone()));
            } else if schema.contains("\"string\"") && !schema.contains("\"enum\"") {
                strings.insert((name.to_string(), parameter.clone()));
            }
        }
    }
    let plain = PLAIN_STRINGS.map(|(tool, parameter)| (tool.to_string(), parameter.to_string()));
    assert_eq!(strings, BTreeSet::from(plain), "use ProjectPath for a path parameter");
    paths
}

#[test]
fn relative_paths_start_at_the_project_around_the_working_directory() {
    let (_directory, work, _outside) = project();
    std::fs::write(work.join("spikard.toml"), "").expect("mark the root");
    let below = work.join("src");
    std::fs::create_dir(&below).expect("create directory");

    let output = run_cli(
        &below,
        &[
            "generate",
            "openapi",
            "openapi.yaml",
            "--lang",
            "python",
            "--out",
            "code",
        ],
    );

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(work.join("code/openapi_handlers.py").is_file());
    assert!(!below.join("code").exists());
}

#[test]
fn the_server_uses_the_root_that_the_client_names() {
    let (_directory, work, _outside) = project();
    let elsewhere = tempdir().expect("temp dir");
    let root = format!("file://{}", work.display());
    let mut server = StdioServer::start_with_client_roots(elsewhere.path(), vec![root]);

    server.call_tool(
        "generate_openapi",
        &json!({ "schema": "openapi.yaml", "language": "python", "out": "code" }),
    );
    let error = server.call_tool_error("generate_php_dto", &json!({ "out": elsewhere.path() }));

    assert_eq!(error["code"], "path_outside_root");
    assert!(work.join("code/openapi_handlers.py").is_file());
    server.finish();
}

/// The working directory belongs to whatever started the server, so it is not a fallback.
#[test]
fn the_server_does_not_start_without_a_root() {
    let elsewhere = tempdir().expect("temp dir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_spikard"))
        .arg("mcp")
        .current_dir(elsewhere.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spikard mcp should start");
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "no-root", "version": "0.0.0" }
        }
    });
    writeln!(stdin, "{initialize}").expect("write message");
    stdin.flush().expect("flush message");

    // ~keep Stdin stays open: the server has to stop because of the missing root, not of the closed pipe.
    let output = child.wait_with_output().expect("the server should exit");
    drop(stdin);

    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Failed to start MCP server over stdio"), "{stderr}");
    assert!(stderr.contains("--root"), "{stderr}");
}

#[cfg(feature = "mcp-http")]
#[test]
fn the_http_server_does_not_start_without_a_root() {
    let elsewhere = tempdir().expect("temp dir");
    let output = run_cli(elsewhere.path(), &["mcp", "--transport", "http", "--format", "json"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(document(&output)["error"]["code"], "no_project_root");
}
