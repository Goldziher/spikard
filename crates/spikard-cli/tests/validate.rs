//! `spikard validate` accepts what the generators accept, says where a schema is wrong and writes nothing.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;
#[path = "support/mcp_stdio.rs"]
mod mcp_stdio;

use cases::{document, read_tree, reset, run_cli};
use mcp_stdio::StdioServer;
use serde_json::{Value, json};
use spikard_cli::operations::{Language, SpecInput};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

const DDL: &str = "CREATE TABLE users (id BIGSERIAL PRIMARY KEY, email TEXT NOT NULL);\n";

/// A schema of the working directory in `support/cases.rs` for every kind, and the version it names.
const VALID: [(SpecInput, &str, &[&str], Option<&str>); 6] = [
    (SpecInput::Openapi, "openapi.yaml", &[], Some("3.1.0")),
    (SpecInput::Asyncapi, "asyncapi.yaml", &[], Some("3.0.0")),
    (SpecInput::Openrpc, "openrpc.json", &[], Some("1.3.2")),
    (SpecInput::Graphql, "schema.graphql", &[], None),
    (
        SpecInput::Protobuf,
        "echo.proto",
        &["--include", "proto"],
        Some("proto3"),
    ),
    (SpecInput::Sql, "queries.sql", &["--schema", "tables.sql"], None),
];

/// Where a schema is wrong.
#[derive(Debug, Clone, Copy)]
enum At {
    Line(u64),
    Pointer(&'static str),
}

/// A schema that no code can be generated from.
struct Invalid {
    kind: SpecInput,
    file: &'static str,
    content: &'static str,
    version: Option<&'static str>,
    at: At,
}

const INVALID: [Invalid; 14] = [
    Invalid {
        kind: SpecInput::Openapi,
        file: "syntax.json",
        content: "{\n  \"openapi\": [}\n",
        version: None,
        at: At::Line(2),
    },
    Invalid {
        kind: SpecInput::Asyncapi,
        file: "version.json",
        content: "{\n  \"asyncapi\": \"2.6.0\",\n  \"info\": { \"title\": \"A\", \"version\": \"1\" },\n  \"channels\": {}\n}",
        version: Some("2.6.0"),
        at: At::Pointer("/asyncapi"),
    },
    Invalid {
        kind: SpecInput::Asyncapi,
        file: "no_protocol.json",
        content: r#"{
  "asyncapi": "3.0.0",
  "info": { "title": "A", "version": "1" },
  "channels": { "a": { "address": "a", "messages": { "m": { "payload": { "type": "string" } } } } }
}"#,
        version: Some("3.0.0"),
        at: At::Pointer("/channels/a"),
    },
    Invalid {
        kind: SpecInput::Asyncapi,
        file: "protocol.json",
        content: r#"{
  "asyncapi": "3.0.0",
  "info": { "title": "A", "version": "1" },
  "servers": { "main": { "host": "localhost", "protocol": "kafka" } },
  "channels": { "a": { "address": "a", "messages": { "m": { "payload": { "type": "string" } } } } }
}"#,
        version: Some("3.0.0"),
        at: At::Pointer("/channels/a"),
    },
    Invalid {
        kind: SpecInput::Asyncapi,
        file: "info.json",
        content: r#"{ "asyncapi": "3.0.0", "info": { "title": "A" }, "channels": {} }"#,
        version: Some("3.0.0"),
        at: At::Pointer("/info"),
    },
    Invalid {
        kind: SpecInput::Openrpc,
        file: "version.json",
        content: r#"{ "openrpc": "2.0.0", "info": { "title": "A", "version": "1" }, "methods": [] }"#,
        version: Some("2.0.0"),
        at: At::Pointer("/openrpc"),
    },
    Invalid {
        kind: SpecInput::Openrpc,
        file: "methods.json",
        content: "{\n  \"openrpc\": \"1.3.2\",\n  \"info\": { \"title\": \"A\", \"version\": \"1\" },\n  \"methods\": 1\n}",
        version: Some("1.3.2"),
        at: At::Pointer("/methods"),
    },
    Invalid {
        kind: SpecInput::Graphql,
        file: "syntax.graphql",
        content: "type Query {\n  hello: String!\n  ]\n}\n",
        version: None,
        at: At::Line(3),
    },
    Invalid {
        kind: SpecInput::Graphql,
        file: "duplicate.graphql",
        content: "type Query {\n  user: User\n}\n\ntype User {\n  id: ID\n}\n\nenum User {\n  A\n}\n",
        version: None,
        at: At::Line(9),
    },
    Invalid {
        kind: SpecInput::Graphql,
        file: "no_query.graphql",
        content: "type User {\n  id: ID\n}\n",
        version: None,
        at: At::Line(1),
    },
    Invalid {
        kind: SpecInput::Protobuf,
        file: "syntax.proto",
        content: "// Old.\nsyntax = \"proto2\";\n\nmessage A {\n  required string a = 1;\n}\n",
        version: Some("proto2"),
        at: At::Line(2),
    },
    Invalid {
        kind: SpecInput::Protobuf,
        file: "number.proto",
        content: "syntax = \"proto3\";\n\nmessage A {\n  string a = first;\n}\n",
        version: Some("proto3"),
        at: At::Line(4),
    },
    Invalid {
        kind: SpecInput::Sql,
        file: "table.sql",
        content: "-- @name One\n-- @returns :one\n-- @http GET /one\nSELECT id FROM users;\n\n\
                  -- @name Two\n-- @returns :one\n-- @http GET /two\nSELECT id FROM missing;\n",
        version: None,
        at: At::Line(6),
    },
    Invalid {
        kind: SpecInput::Sql,
        file: "empty.sql",
        content: "SELECT 1;\n",
        version: None,
        at: At::Line(1),
    },
];

fn project() -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().canonicalize().expect("canonical path").join("work");
    reset(&work);
    std::fs::create_dir(work.join("invalid")).expect("create directory");
    std::fs::write(work.join("invalid/tables.sql"), DDL).expect("write DDL");
    for case in INVALID {
        std::fs::write(work.join(path_of(&case)), case.content).expect("write schema");
    }
    (directory, work)
}

fn path_of(case: &Invalid) -> String {
    format!("invalid/{}_{}", case.kind.id(), case.file)
}

fn options_of(kind: SpecInput) -> &'static [&'static str] {
    if kind == SpecInput::Sql {
        &["--schema", "invalid/tables.sql"]
    } else {
        &[]
    }
}

/// Run `spikard validate`, which has to exit with `exit`, and return its document.
fn validate(work: &Path, kind: SpecInput, spec: &str, options: &[&str], exit: i32) -> Value {
    let mut args = vec!["validate", kind.id(), spec];
    args.extend(options);
    args.extend(["--format", "json"]);
    let output = run_cli(work, &args);
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    document(&output)
}

/// Every diagnostic has a line with a column, or a pointer.
fn assert_located(context: &str, result: &Value) {
    for diagnostic in result["diagnostics"].as_array().expect("a list of diagnostics") {
        let location = &diagnostic["location"];
        let has_line = location["line"].as_u64() > Some(0) && location["column"].as_u64() > Some(0);
        assert_ne!(has_line, location["pointer"].is_string(), "{context}: {diagnostic}");
        assert!(location["path"].is_string(), "{context}: {diagnostic}");
        assert!(diagnostic["message"].as_str().is_some_and(|text| !text.is_empty()));
    }
}

#[test]
fn a_valid_schema_of_every_kind_is_accepted() {
    let (_directory, work) = project();
    let kinds: Vec<SpecInput> = VALID.iter().map(|(kind, ..)| *kind).collect();
    assert_eq!(kinds, SpecInput::ALL);
    for (kind, spec, options, version) in VALID {
        let result = validate(&work, kind, spec, options, 0);
        assert_eq!(result["valid"], true, "{result}");
        assert_eq!(result["kind"], kind.id());
        assert_eq!(result["spec_version"].as_str(), version, "{spec}");
        // Some bindings lack the channels of an AsyncAPI document, and the JSON-RPC previews have no types. ~keep
        let warned: Vec<(Value, &str)> = match kind {
            SpecInput::Asyncapi => ["python", "typescript", "ruby"]
                .map(|language| (json!([language]), "/channels"))
                .into(),
            SpecInput::Openrpc => vec![(json!(["php", "elixir"]), "")],
            _ => Vec::new(),
        };
        let diagnostics = result["diagnostics"].as_array().expect("a list of diagnostics");
        assert_eq!(diagnostics.len(), warned.len(), "{spec}: {result}");
        for (diagnostic, (languages, pointer)) in diagnostics.iter().zip(warned) {
            assert_eq!(diagnostic["severity"], "warning", "{spec}: {diagnostic}");
            assert_eq!(diagnostic["languages"], languages, "{spec}");
            assert_eq!(diagnostic["location"]["pointer"], pointer, "{spec}");
        }
        assert_eq!(
            result["languages"].as_array().map(Vec::len),
            Some(kind.languages().len())
        );
    }
}

#[test]
fn an_invalid_schema_of_every_kind_is_refused_with_its_location() {
    let (_directory, work) = project();
    let mut kinds = BTreeSet::new();
    for case in &INVALID {
        let spec = path_of(case);
        let result = validate(&work, case.kind, &spec, options_of(case.kind), 3);
        assert_eq!(result["valid"], false, "{spec}: {result}");
        assert_eq!(result["spec_version"].as_str(), case.version, "{spec}");
        assert_located(&spec, &result);

        let error = &result["diagnostics"][0];
        assert_eq!(error["severity"], "error", "{spec}: {result}");
        assert_eq!(
            error["languages"].as_array().map(Vec::len),
            Some(case.kind.languages().len()),
            "{spec}: the same finding is reported more than once: {result}"
        );
        let location = &error["location"];
        assert_eq!(location["path"].as_str(), work.join(&spec).to_str(), "{spec}");
        match case.at {
            At::Line(line) => assert_eq!(location["line"], line, "{spec}: {result}"),
            At::Pointer(pointer) => assert_eq!(location["pointer"], pointer, "{spec}: {result}"),
        }
        kinds.insert(case.kind.id());
    }
    assert_eq!(kinds.len(), SpecInput::ALL.len());
}

/// A generator reports the place that `validate` reports, on the command line and in the MCP tool.
#[test]
fn a_failed_generation_has_the_location_of_the_diagnostic() {
    let (_directory, work) = project();
    let mut server = StdioServer::start(&work);
    for case in &INVALID {
        let spec = path_of(case);
        let options = options_of(case.kind);
        let mut lang = options.to_vec();
        lang.extend(["--lang", "python"]);
        let expected = validate(&work, case.kind, &spec, &lang, 3)["diagnostics"][0]["location"].clone();

        let mut args = vec!["generate", case.kind.generator(), &spec, "--format", "json"];
        args.extend(&lang);
        let output = run_cli(&work, &args);
        assert_eq!(output.status.code(), Some(3), "{spec}");
        let printed = document(&output)["error"].clone();
        assert_eq!(printed["code"], "invalid_input", "{spec}: {printed}");
        assert_eq!(printed["location"], expected, "{spec}: {printed}");
        assert_ne!(printed["causes"], json!([]), "{spec}: {printed}");

        let (tool, arguments) = match case.kind {
            SpecInput::Openapi => ("generate_openapi", json!({ "schema": spec, "language": "python" })),
            SpecInput::Asyncapi => (
                "generate_asyncapi_handlers",
                json!({ "schema": spec, "language": "python" }),
            ),
            SpecInput::Openrpc => ("generate_jsonrpc", json!({ "schema": spec, "language": "python" })),
            SpecInput::Graphql => ("generate_graphql", json!({ "schema": spec, "language": "python" })),
            SpecInput::Protobuf => ("generate_protobuf", json!({ "schema": spec, "language": "python" })),
            SpecInput::Sql => (
                "generate_sql",
                json!({ "queries": spec, "schema": ["invalid/tables.sql"], "language": "python" }),
            ),
        };
        assert_eq!(server.call_tool_error(tool, &arguments), printed, "{spec}");
    }
    server.finish();
}

#[test]
fn the_text_of_a_failed_generation_names_the_place() {
    let (_directory, work) = project();
    for (generator, file, place) in [
        ("graphql", "graphql_syntax.graphql", "graphql_syntax.graphql:3:"),
        (
            "asyncapi",
            "asyncapi_protocol.json",
            "asyncapi_protocol.json#/channels/a",
        ),
    ] {
        let spec = format!("invalid/{file}");
        let output = run_cli(&work, &["generate", generator, &spec, "--lang", "python"]);
        assert_eq!(output.status.code(), Some(3), "{spec}");
        assert!(output.stdout.is_empty(), "{spec}");
        let text = String::from_utf8(output.stderr).expect("UTF-8");
        let line = text.lines().find(|line| line.starts_with("  at: ")).expect("a place");
        assert!(line.contains(place), "{text}");
    }
}

#[test]
fn the_text_names_a_file_that_is_not_text() {
    let (_directory, work) = project();
    std::fs::write(work.join("latin1.yaml"), b"openapi: 3.1.0\ninfo: {title: caf\xe9}\n").expect("write schema");
    let output = run_cli(&work, &["validate", "openapi", "latin1.yaml"]);
    assert_eq!(output.status.code(), Some(3));
    let text = String::from_utf8(output.stderr).expect("UTF-8");
    assert!(text.contains("Failed to read the schema"), "{text}");
    assert_eq!(text.matches("latin1.yaml").count(), 1, "{text}");
}

#[test]
fn an_error_in_the_ddl_is_located_there() {
    let (_directory, work) = project();
    std::fs::write(work.join("broken.sql"), "CREATE TABLE a (id INT);\nCREATE TABLE (;\n").expect("write DDL");
    let options = ["--schema", "tables.sql", "--schema", "broken.sql"];
    let result = validate(&work, SpecInput::Sql, "queries.sql", &options, 3);
    let location = &result["diagnostics"][0]["location"];
    assert_eq!(location["path"].as_str(), work.join("broken.sql").to_str());
    assert_eq!(location["line"], 2, "{result}");
}

#[test]
fn a_construct_that_is_left_out_is_a_warning() {
    let (_directory, work) = project();
    let schema = json!({
        "openapi": "3.1.0",
        "info": { "title": "Notes", "version": "1.0.0" },
        "paths": {
            "/notes": {
                "get": { "operationId": "listNotes", "responses": { "204": { "description": "No notes" } } },
                "head": { "operationId": "checkNotes", "responses": { "200": { "description": "There are notes" } } }
            }
        }
    });
    std::fs::write(work.join("head.json"), schema.to_string()).expect("write schema");
    let result = validate(&work, SpecInput::Openapi, "head.json", &[], 0);
    assert_eq!(result["valid"], true);
    assert_located("head.json", &result);
    let has_head_warning = result["diagnostics"]
        .as_array()
        .expect("a list of diagnostics")
        .iter()
        .filter(|diagnostic| diagnostic["severity"] == "warning")
        .any(|diagnostic| diagnostic["location"]["pointer"] == "/paths/~1notes/head");
    assert!(has_head_warning, "{result}");
}

/// Schemas of this repository, by the directory in `testing_data` and the kind of its files.
fn fixtures() -> Vec<(SpecInput, String)> {
    let root = testing_data();
    let mut fixtures = Vec::new();
    for directory in ["openapi_schemas", "asyncapi_schemas", "openrpc_schemas", "schemas"] {
        for entry in std::fs::read_dir(root.join(directory)).expect("read fixtures") {
            let name = entry
                .expect("directory entry")
                .file_name()
                .into_string()
                .expect("UTF-8");
            let extension = std::path::Path::new(&name).extension();
            let kind = match directory {
                "openapi_schemas" => SpecInput::Openapi,
                "asyncapi_schemas" => SpecInput::Asyncapi,
                "openrpc_schemas" => SpecInput::Openrpc,
                _ if name.contains(".openapi.") => SpecInput::Openapi,
                _ if name.contains(".asyncapi.") => SpecInput::Asyncapi,
                _ if name.contains(".openrpc.") => SpecInput::Openrpc,
                _ if extension.is_some_and(|extension| extension == "proto") => SpecInput::Protobuf,
                "schemas" if extension.is_some_and(|extension| extension == "md") => continue,
                _ => panic!("what is {directory}/{name}?"),
            };
            fixtures.push((kind, format!("{directory}/{name}")));
        }
    }
    fixtures.push((SpecInput::Sql, "sql_handlers/users.sql".to_string()));
    fixtures.sort_by(|left, right| left.1.cmp(&right.1));
    fixtures
}

fn testing_data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data")
}

/// Whether `generate` and `validate` accept a schema for `language`.
fn verdicts(root: &Path, kind: SpecInput, spec: &str, options: &[&str], language: Language) -> (bool, bool) {
    let mut generate = vec!["generate", kind.generator(), spec, "--lang", language.id(), "--dry-run"];
    generate.extend(options);
    let generated = run_cli(root, &generate);
    let mut arguments = options.to_vec();
    arguments.extend(["--lang", language.id()]);
    let exit = if generated.status.success() { 0 } else { 3 };
    let result = validate(root, kind, spec, &arguments, exit);
    assert_located(spec, &result);
    let has_errors = result["diagnostics"]
        .as_array()
        .expect("a list of diagnostics")
        .iter()
        .any(|diagnostic| diagnostic["severity"] == "error");
    assert_eq!(result["valid"], !has_errors, "{spec}: {result}");
    (generated.status.success(), !has_errors)
}

#[test]
fn a_schema_is_valid_if_and_only_if_code_can_be_generated_from_it() {
    let (mut accepted, mut refused) = (0, 0);
    let mut check = |root: &Path, kind: SpecInput, spec: &str, options: &[&str]| {
        for language in kind.languages().iter().copied() {
            let (generated, valid) = verdicts(root, kind, spec, options, language);
            assert_eq!(generated, valid, "{language}: {spec}");
            if valid {
                accepted += 1;
            } else {
                refused += 1;
            }
        }
    };

    let root = testing_data();
    for (kind, spec) in fixtures() {
        let options: &[&str] = if kind == SpecInput::Sql {
            &["--schema", "sql_handlers/schema.sql"]
        } else {
            &[]
        };
        check(&root, kind, &spec, options);
    }
    let (_directory, work) = project();
    for (kind, spec, options, _) in VALID {
        check(&work, kind, spec, options);
    }
    for case in &INVALID {
        check(&work, case.kind, &path_of(case), options_of(case.kind));
    }

    assert!(accepted >= 15 * Language::ALL.len(), "only {accepted} runs succeeded");
    let invalid: usize = INVALID.iter().map(|case| case.kind.languages().len()).sum();
    assert!(refused >= invalid, "only {refused} runs failed");
}

#[test]
fn the_tool_is_read_only_and_writes_nothing() {
    let (_directory, work) = project();
    let before = read_tree(&work);
    let mut server = StdioServer::start(&work);

    let tools = server.describe_tools();
    let named: Vec<&Value> = tools
        .iter()
        .filter(|tool| tool["name"].as_str().is_some_and(|name| name.starts_with("validate")))
        .collect();
    assert_eq!(named.len(), 1, "one tool validates every kind");
    assert_eq!(named[0]["name"], "validate");
    assert_eq!(named[0]["annotations"]["readOnlyHint"], true);

    for (kind, spec, valid) in VALID
        .iter()
        .map(|(kind, spec, ..)| (*kind, (*spec).to_string(), true))
        .chain(INVALID.iter().map(|case| (case.kind, path_of(case), false)))
    {
        let mut arguments = json!({ "kind": kind.id(), "spec": spec });
        match kind {
            SpecInput::Sql => arguments["schema"] = json!(["tables.sql"]),
            SpecInput::Protobuf => arguments["include"] = json!(["proto"]),
            _ => {}
        }
        // A schema that is not valid is a result, not a failure of the tool.
        let result = server.call_tool("validate", &arguments);
        assert_eq!(result["valid"], valid, "{spec}: {result}");
    }
    server.finish();
    assert_eq!(read_tree(&work), before);
}

#[test]
fn an_option_of_another_kind_is_a_usage_error() {
    let (_directory, work) = project();
    for options in [
        ["--schema", "tables.sql"],
        ["--dialect", "mysql"],
        ["--include", "proto"],
    ] {
        let failure = validate(&work, SpecInput::Openapi, "openapi.yaml", &options, 2);
        assert_eq!(failure["error"]["code"], "usage_error", "{options:?}");
    }
    let failure = validate(&work, SpecInput::Sql, "queries.sql", &[], 2);
    assert_eq!(failure["error"]["code"], "usage_error");
    let failure = validate(&work, SpecInput::Openapi, "missing.yaml", &[], 3);
    assert_eq!(failure["error"]["code"], "input_not_found");
}

#[test]
fn a_language_without_a_generator_for_the_kind_is_a_usage_error() {
    let (_directory, work) = project();
    for language in ["php", "elixir"] {
        let options = ["--lang", language];
        let failure = validate(&work, SpecInput::Asyncapi, "asyncapi.yaml", &options, 2);
        assert_eq!(failure["error"]["code"], "usage_error", "{language}: {failure}");
    }
}

#[test]
fn the_text_names_the_place_of_every_error() {
    let (_directory, work) = project();
    let output = run_cli(&work, &["validate", "graphql", "invalid/graphql_syntax.graphql"]);
    assert_eq!(output.status.code(), Some(3));
    let text = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(text.contains("GraphQL schema is not valid"), "{text}");
    assert!(text.contains("invalid/graphql_syntax.graphql:3:"), "{text}");
}

#[test]
fn the_deprecated_alias_still_works() {
    let (_directory, work) = project();
    let output = run_cli(&work, &["validate-asyncapi", "asyncapi.yaml", "--format", "json"]);
    assert!(output.status.success());
    assert_eq!(document(&output)["spec_version"], "3.0.0");
    let help = run_cli(&work, &["--help"]);
    let help = String::from_utf8(help.stdout).expect("UTF-8");
    assert!(help.contains("  validate "), "{help}");
    assert!(!help.contains("validate-asyncapi"), "{help}");
}
