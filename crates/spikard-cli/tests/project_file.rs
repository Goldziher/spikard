//! `spikard generate` without arguments generates what `spikard.toml` lists.
#![cfg(feature = "mcp")]

#[path = "support/cases.rs"]
mod cases;

use cases::{document, generation_cases, json_args, openapi_routes, read_tree, reset, run_cli};
use serde_json::Value;
use spikard_cli::operations::{Language, schemas};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::{TempDir, tempdir};

/// Set this variable to write the published schema instead of comparing it.
const UPDATE_SCHEMAS: &str = "SPIKARD_UPDATE_SCHEMAS";

/// The target in `spikard.toml` that is equivalent to the case of each tool in `support/cases.rs`.
const TARGETS: [(&str, &str); 6] = [
    (
        "generate_openapi",
        "[[generate.openapi]]\nschema = \"openapi.yaml\"\nlang = \"python\"\ndto = \"dataclass\"\nout = \"code\"\n",
    ),
    (
        "generate_asyncapi_handlers",
        "[[generate.asyncapi]]\nschema = \"asyncapi.yaml\"\nlang = \"typescript\"\ndto = \"zod\"\nout = \"code\"\n",
    ),
    (
        "generate_jsonrpc",
        "[generate]\nlang = \"elixir\"\n[[generate.jsonrpc]]\nschema = \"openrpc.json\"\n",
    ),
    (
        "generate_graphql",
        "[[generate.graphql]]\nschema = \"schema.graphql\"\nlang = \"ruby\"\ntarget = \"rbs\"\n",
    ),
    (
        "generate_protobuf",
        "[generate]\nlang = \"rust\"\nout = \"code\"\n\
         [[generate.protobuf]]\nschema = \"echo.proto\"\ntarget = \"all\"\ninclude = [\"proto\"]\n",
    ),
    (
        "generate_sql",
        "[[generate.sql]]\nqueries = \"queries.sql\"\nschema = [\"tables.sql\"]\nlang = \"python\"\n\
         dialect = \"postgresql\"\ndecimal-mode = \"number\"\nstrict = true\napi-title = \"Users\"\n\
         api-version = \"2.0.0\"\n",
    ),
];

fn project(text: &str) -> (TempDir, PathBuf) {
    let directory = tempdir().expect("temp dir");
    let work = directory.path().canonicalize().expect("canonical path").join("work");
    reset(&work);
    write_project_file(&work, text);
    (directory, work)
}

fn write_project_file(work: &Path, text: &str) {
    std::fs::write(work.join("spikard.toml"), text).expect("write project file");
}

fn tree(work: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = read_tree(work);
    files.remove(Path::new("spikard.toml"));
    files
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_success(output: &Output) {
    assert!(output.status.success(), "{}", stderr(output));
}

/// Run `spikard generate`, which has to fail and write nothing, and return the error report.
fn failure(work: &Path, exit: i32) -> Value {
    let before = read_tree(work);
    let output = run_cli(work, &["generate", "--format", "json"]);
    assert_eq!(output.status.code(), Some(exit), "{}", stderr(&output));
    assert_eq!(read_tree(work), before, "a failed run wrote files");
    document(&output)["error"].clone()
}

/// A run for several targets names the schema at the start of each warning.
fn without_schema_names(mut report: Value) -> Value {
    for warning in report["warnings"].as_array_mut().into_iter().flatten() {
        let text = warning.as_str().expect("a warning is a string");
        let (_, message) = text.split_once("': ").expect("a warning names its schema");
        *warning = Value::from(message);
    }
    report
}

#[test]
fn a_target_writes_the_same_files_as_the_equivalent_command() {
    let cases: Vec<_> = generation_cases()
        .into_iter()
        .filter(|case| case.command.starts_with("generate "))
        .collect();
    assert_eq!(cases.len(), TARGETS.len(), "a kind of target is not compared");

    for case in cases {
        let (_, target) = TARGETS
            .iter()
            .find(|(tool, _)| *tool == case.tool)
            .unwrap_or_else(|| panic!("add a target for {}", case.tool));
        let (_directory, work) = project("");
        let inputs = tree(&work);
        let explicit = run_cli(&work, &json_args(&case));
        assert_success(&explicit);
        let explicit_tree = tree(&work);
        assert!(explicit_tree.len() > inputs.len(), "{} wrote nothing", case.tool);

        reset(&work);
        write_project_file(&work, target);
        let configured = run_cli(&work, &["generate", "--format", "json"]);
        assert_success(&configured);

        assert!(tree(&work) == explicit_tree, "{}: the files differ", case.tool);
        assert_eq!(
            without_schema_names(document(&configured)),
            document(&explicit),
            "{}",
            case.tool
        );
    }
}

#[test]
fn one_run_generates_every_target() {
    let text = "[generate]\nlang = \"python\"\nout = \"code\"\n\
                [[generate.openapi]]\nschema = \"openapi.yaml\"\n\
                [[generate.graphql]]\nschema = \"schema.graphql\"\n\
                [[generate.jsonrpc]]\nschema = \"openrpc.json\"\nlang = \"ruby\"\nout = \"lib\"\n";
    let (_directory, work) = project(text);
    let below = work.join("proto");

    let before = read_tree(&work);
    assert_success(&run_cli(&below, &["generate", "--dry-run"]));
    assert_eq!(read_tree(&work), before);

    assert_success(&run_cli(&below, &["generate"]));
    for file in ["code/routes.py", "code/graphql_schema.py", "lib/handlers.rb"] {
        assert!(work.join(file).is_file(), "{file}");
    }
}

#[test]
fn an_argument_overrides_the_file() {
    let (_directory, work) = project("[generate]\nlang = \"python\"\nout = \"code\"\n");

    assert_success(&run_cli(&work, &["generate", "jsonrpc", "openrpc.json"]));
    assert!(work.join("code/handlers.py").is_file());

    let args = ["generate", "jsonrpc", "openrpc.json", "--lang", "ruby", "--out", "lib"];
    assert_success(&run_cli(&work, &args));
    assert!(work.join("lib/handlers.rb").is_file());
}

#[test]
fn errors_in_the_file_name_the_key_and_the_line() {
    let target = "[generate]\nlang = \"python\"\n\n[[generate.openapi]]\nschema = \"openapi.yaml\"\n";
    for (line, key) in [
        ("output = \"api.py\"\n", "output"),
        ("lang = \"cobol\"\n", "lang"),
        ("dto = \"zod\"\n", "dto"),
    ] {
        let (_directory, work) = project(&format!("{target}{line}"));
        let error = failure(&work, 3);
        assert_eq!(error["code"], "invalid_input", "{error}");
        assert_eq!(error["location"]["line"], 6, "{error}");
        assert_eq!(error["location"]["path"], serde_json::json!(work.join("spikard.toml")));
        assert!(
            error["message"].as_str().is_some_and(|message| message.contains(key)),
            "{error}"
        );

        let text = stderr(&run_cli(&work, &["generate"]));
        assert!(text.contains(key) && text.contains('6'), "{text}");
    }
}

#[test]
fn a_project_without_a_file_or_a_target_says_what_to_do() {
    let (_directory, work) = project("");
    assert_eq!(failure(&work, 3)["code"], "invalid_input");

    std::fs::remove_file(work.join("spikard.toml")).expect("remove project file");
    let error = failure(&work, 2);
    assert_eq!(error["code"], "usage_error");
    assert!(error["hint"].as_str().is_some_and(|hint| hint.contains("spikard init")));
}

#[test]
fn a_conflict_in_one_target_stops_all_of_them() {
    let openapi = "[[generate.openapi]]\nschema = \"openapi.yaml\"\nlang = \"python\"\n";
    let (_directory, work) = project(&format!("{openapi}{openapi}"));
    let error = failure(&work, 2);
    assert!(
        error["hint"].as_str().is_some_and(|hint| hint.contains("`out`")),
        "{error}"
    );

    let jsonrpc = "[[generate.jsonrpc]]\nschema = \"openrpc.json\"\nlang = \"ruby\"\nout = \"lib\"\n";
    write_project_file(&work, &format!("{openapi}{jsonrpc}"));
    std::fs::create_dir(work.join("lib")).expect("create directory");
    std::fs::write(work.join("lib/routes.rb"), "# mine\n").expect("write user file");
    assert_eq!(failure(&work, 5)["code"], "write_conflict");
}

fn schema() -> Value {
    serde_json::to_value(schemas::project_file()).expect("a schema is JSON")
}

fn to_json(text: &str) -> Value {
    let table: toml::Table = toml::from_str(text).expect("valid TOML");
    serde_json::to_value(table).expect("TOML converts to JSON")
}

#[test]
fn init_writes_a_file_that_generate_accepts() {
    let validator = jsonschema::validator_for(&schema()).expect("the schema is valid");
    for language in Language::ALL {
        let directory = tempdir().expect("temp dir");
        let args = ["init", "demo", "--lang", language.id()];
        assert_success(&run_cli(directory.path(), &args));

        let project = directory.path().join("demo");
        let text = std::fs::read_to_string(project.join("spikard.toml")).expect("read project file");
        let errors: Vec<String> = validator
            .iter_errors(&to_json(&text))
            .map(|error| error.to_string())
            .collect();
        assert!(errors.is_empty(), "{language}: {errors:?}");

        assert_success(&run_cli(&project, &["generate"]));
        let routes = format!("generated/{}", openapi_routes(language.id()));
        assert!(project.join(&routes).is_file(), "{language}: {routes}");
    }
}

#[test]
fn the_schema_accepts_every_target_and_refuses_unknown_keys() {
    let validator = jsonschema::validator_for(&schema()).expect("the schema is valid");
    for (tool, target) in TARGETS {
        assert!(validator.is_valid(&to_json(target)), "{tool}");
        assert!(!validator.is_valid(&to_json(&format!("{target}nope = 1\n"))), "{tool}");
    }
    assert!(!validator.is_valid(&to_json("[generate]\nlang = \"cobol\"\n")));
}

#[test]
fn the_published_schema_is_that_of_the_file() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli/schemas/spikard-toml.schema.json");
    if std::env::var_os(UPDATE_SCHEMAS).is_some() {
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("create schema directory");
        let text = serde_json::to_string_pretty(&schema()).expect("a schema is JSON");
        std::fs::write(&path, format!("{text}\n")).expect("write schema");
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} ({error}): run this test with {UPDATE_SCHEMAS}=1", path.display()));
    let published: Value = serde_json::from_str(&text).expect("the published schema is JSON");
    assert!(
        published == schema(),
        "{} differs from the configuration type. If the change is meant, run this test with {UPDATE_SCHEMAS}=1",
        path.display()
    );
}
