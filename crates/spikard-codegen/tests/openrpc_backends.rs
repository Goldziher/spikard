//! The JSON-RPC projects that the back ends generate, and how they answer.
//!
//! The snapshots are in `tests/fixtures/json_rpc_projects`. After an intended change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test openrpc_backends` and review the
//! diff.
//!
//! `tests/json_rpc` has a script for each language that loads a project and sends it messages. The
//! libraries of the project are stand-ins that refuse only a member named `refused`, so these tests show
//! what the dispatcher does and not what the models reject. A test of `spikard-cli` does the same for Rust, with the real
//! crates.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use spikard_codegen::backend::{Backend, Owner, Preview, Project, PythonModels};
use spikard_codegen::frontend::openrpc;

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";
const SPECS: [&str; 2] = ["calculator.json", "user_service.json"];

/// A back end for JSON-RPC methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Guaranteed(Backend),
    Preview(Preview),
}

/// How a project is generated and run.
const TARGETS: [(&str, Target); 7] = [
    ("rust", Target::Guaranteed(Backend::Rust)),
    (
        "python_dataclass",
        Target::Guaranteed(Backend::Python(PythonModels::Dataclass)),
    ),
    (
        "python_msgspec",
        Target::Guaranteed(Backend::Python(PythonModels::Msgspec)),
    ),
    ("typescript", Target::Guaranteed(Backend::TypeScript)),
    ("ruby", Target::Guaranteed(Backend::Ruby)),
    ("php", Target::Preview(Preview::Php)),
    ("elixir", Target::Preview(Preview::Elixir)),
];

impl Target {
    /// The interpreter and the script that loads a project. Rust has none.
    const fn runner(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Guaranteed(Backend::Rust) => None,
            Self::Guaranteed(Backend::Python(_)) => Some(("python3", "run.py")),
            Self::Guaranteed(Backend::TypeScript) => Some(("node", "run.mjs")),
            Self::Guaranteed(Backend::Ruby) => Some(("ruby", "run.rb")),
            Self::Preview(Preview::Php) => Some(("php", "run.php")),
            Self::Preview(Preview::Elixir) => Some(("elixir", "run.exs")),
        }
    }
}

fn package_file(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}

fn spec(name: &str) -> String {
    read(&package_file(&format!("../../testing_data/openrpc_schemas/{name}")))
}

fn generate(target: Target, document: &str) -> Project {
    let parsed = openrpc::parse(document).expect("a valid document");
    match target {
        Target::Guaranteed(backend) => backend.json_rpc(parsed),
        Target::Preview(preview) => preview.json_rpc(parsed),
    }
    .unwrap_or_else(|error| panic!("{target:?}: {error}"))
}

/// Write the files of `project` to `directory`.
fn write(project: &Project, directory: &Path) {
    fs::create_dir_all(directory).expect("create a directory");
    for file in &project.files {
        let path = directory.join(format!("{}.{}", file.name, file.extension));
        fs::write(path, &file.code).expect("write a file");
    }
}

/// A document with these methods.
fn document(methods: &Value) -> String {
    json!({
        "openrpc": "1.3.2",
        "info": { "title": "Test", "version": "1" },
        "methods": methods
    })
    .to_string()
}

/// Methods that the scripts implement in the mode `implemented`.
fn implemented() -> String {
    let text = json!({ "name": "result", "schema": { "type": "string" } });
    document(&json!([
        { "name": "ping", "params": [], "result": text },
        {
            "name": "repeat",
            "paramStructure": "by-position",
            "params": [{ "name": "text", "required": true, "schema": { "type": "string" } }],
            "result": text
        },
        {
            "name": "deny",
            "params": [],
            "result": text,
            "errors": [{ "code": -32001, "message": "Denied" }]
        },
        { "name": "crash", "params": [], "result": text },
        {
            "name": "note",
            "paramStructure": "by-name",
            "params": [{ "name": "text", "schema": { "type": "string" } }]
        }
    ]))
}

/// The answer to the call `id` whose params do not fit. Its data is the same problem document in every language.
fn invalid_params(id: u8, detail: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": -32602,
            "message": "Invalid params",
            "data": {
                "type": "https://goldziher.github.io/spikard/errors/validation-error",
                "title": "Request Validation Failed",
                "status": 422,
                "detail": detail
            }
        }
    })
}

/// `value` as an Elixir term.
fn elixir_term(value: &Value) -> String {
    match value {
        Value::Null => "nil".to_owned(),
        // The literals differ only in the interpolation.
        Value::String(_) => value.to_string().replace("#{", "\\#{"),
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(elixir_term).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Object(members) => {
            let members: Vec<_> = members
                .iter()
                .map(|(name, value)| format!("{} => {}", elixir_term(&Value::from(name.as_str())), elixir_term(value)))
                .collect();
            format!("%{{{}}}", members.join(", "))
        }
        value => value.to_string(),
    }
}

/// The answers of the project that `target` generates for `source`.
fn answers(name: &str, target: Target, directory: &str, source: &str, messages: &Value, mode: &str) -> Vec<Value> {
    let (program, script) = target.runner().expect("a script");
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("json_rpc")
        .join(name)
        .join(directory);
    write(&generate(target, source), &root.join("api"));

    let messages = if script == "run.exs" {
        elixir_term(messages)
    } else {
        messages.to_string()
    };
    let mut command = Command::new(program);
    command
        .arg(package_file("tests/json_rpc").join(script))
        .arg(&root)
        .args([messages.as_str(), mode]);
    if program == "node" {
        command.env("SPIKARD_TYPESCRIPT", typescript_compiler());
    }
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("{program} is needed to run the generated project: {error}"));
    assert!(
        output.status.success(),
        "{name} {directory}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{name} {directory}: {error}: {}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

/// The library of a TypeScript that has a parser API, as in `escape_corpus`.
fn typescript_compiler() -> PathBuf {
    if let Some(path) = std::env::var_os("SPIKARD_TYPESCRIPT") {
        return path.into();
    }
    let store = package_file("../../node_modules/.pnpm");
    let mut candidates: Vec<PathBuf> = fs::read_dir(&store)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("typescript@"))
        .map(|entry| entry.path().join("node_modules/typescript/lib/typescript.js"))
        .filter(|path| path.exists())
        .collect();
    candidates.sort();
    candidates.pop().unwrap_or_else(|| {
        panic!(
            "no TypeScript with a parser API in {}: run `pnpm install`, or set SPIKARD_TYPESCRIPT to the \
             lib/typescript.js of TypeScript 6 or older",
            store.display()
        )
    })
}

#[test]
fn every_project_matches_its_snapshot() {
    let snapshots = package_file("tests/fixtures/json_rpc_projects");
    let update = std::env::var_os(UPDATE_VARIABLE).is_some();
    let mut stale = String::new();
    let mut expected_files = BTreeSet::new();
    for (name, target) in TARGETS {
        for spec_name in SPECS {
            let project = generate(target, &spec(spec_name));
            for file in &project.files {
                let name = format!(
                    "{name}.{}.{}.{}.txt",
                    spec_name.trim_end_matches(".json"),
                    file.name,
                    file.extension
                );
                let path = snapshots.join(&name);
                if update {
                    fs::create_dir_all(&snapshots).expect("create the directory");
                    fs::write(&path, &file.code).expect("write snapshot");
                } else if !path.exists() {
                    writeln!(stale, "{name}: no snapshot").expect("write to a string");
                } else if read(&path) != file.code {
                    writeln!(stale, "{name}: differs").expect("write to a string");
                }
                expected_files.insert(name);
            }
        }
    }
    assert!(stale.is_empty(), "stale snapshots:\n{stale}");
    let files: BTreeSet<String> = fs::read_dir(&snapshots)
        .expect("the snapshots")
        .map(|entry| entry.expect("an entry").file_name().into_string().expect("UTF-8"))
        .collect();
    assert_eq!(files, expected_files);
}

#[test]
fn a_method_without_an_implementation_answers_with_an_error() {
    for (name, target) in TARGETS {
        if target.runner().is_none() {
            continue;
        }
        for spec_name in SPECS {
            let source = spec(spec_name);
            let description: Value = serde_json::from_str(&source).expect("JSON");
            let methods = description["methods"].as_array().expect("methods");
            let (calls, expected): (Vec<_>, Vec<_>) = methods
                .iter()
                .enumerate()
                .map(|(id, method)| {
                    let params: serde_json::Map<_, _> = method["params"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|param| (param["name"].as_str().expect("a name").to_owned(), Value::Null))
                        .collect();
                    let method = method["name"].as_str().expect("a name");
                    (
                        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": format!("Method not implemented: {method}") }
                        }),
                    )
                })
                .unzip();
            assert!(!calls.is_empty(), "{spec_name} has no methods");
            let directory = spec_name.trim_end_matches(".json");
            assert_eq!(
                answers(name, target, directory, &source, &Value::from(calls), "generated"),
                expected,
                "{name} {spec_name}"
            );
        }
    }
}

#[test]
fn the_dispatcher_follows_json_rpc() {
    let call = |id: u8, method: &str| json!({ "jsonrpc": "2.0", "id": id, "method": method });
    let with = |mut call: Value, params: Value| {
        call["params"] = params;
        call
    };
    let result = |id: u8, result: &Value| json!({ "jsonrpc": "2.0", "id": id, "result": result });
    let error = |id: &Value, code: i32, message: &str| json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } });
    let invalid = |id: u8| invalid_params(id, "The method does not accept params of this structure");
    let mut denied = error(&json!(3), -32001, "Denied");
    denied["error"]["data"] = json!({ "reason": "test" });
    let nothing = json!({ "status": 204 });
    let invalid_request = error(&Value::Null, -32600, "Invalid Request");

    let cases = [
        (call(1, "ping"), result(1, &json!("pong"))),
        (with(call(1, "ping"), json!({})), result(1, &json!("pong"))),
        (with(call(1, "ping"), json!(["extra"])), invalid(1)),
        (with(call(1, "ping"), json!(null)), invalid(1)),
        (with(call(2, "repeat"), json!(["hi"])), result(2, &json!("hi"))),
        (with(call(2, "repeat"), json!({ "text": "hi" })), invalid(2)),
        (with(call(2, "repeat"), json!(["hi", "extra"])), invalid(2)),
        (call(3, "deny"), denied),
        // The caller does not see the message of an unexpected error.
        (call(4, "crash"), error(&json!(4), -32603, "Internal error")),
        (with(call(5, "note"), json!({ "text": "hi" })), result(5, &Value::Null)),
        (with(call(5, "note"), json!(["hi"])), invalid(5)),
        (json!({ "jsonrpc": "2.0", "method": "note" }), nothing.clone()),
        (json!({ "jsonrpc": "2.0", "method": "unknown" }), nothing.clone()),
        (call(6, "unknown"), error(&json!(6), -32601, "Method not found")),
        (
            json!({ "id": "a", "method": "ping" }),
            error(&json!("a"), -32600, "Invalid Request"),
        ),
        (
            json!({ "jsonrpc": "2.0", "id": true, "method": "ping" }),
            invalid_request.clone(),
        ),
        (json!(1), invalid_request.clone()),
        (json!([]), invalid_request.clone()),
        (json!([{ "jsonrpc": "2.0", "method": "note" }]), nothing),
        (
            json!([1, call(7, "ping"), { "jsonrpc": "2.0", "method": "ping" }]),
            json!([invalid_request, result(7, &json!("pong"))]),
        ),
    ];
    let messages: Value = cases.iter().map(|(message, _)| message.clone()).collect();
    for (name, target) in TARGETS {
        if target.runner().is_none() {
            continue;
        }
        let found = answers(name, target, "dispatcher", &implemented(), &messages, "implemented");
        assert_eq!(found.len(), cases.len(), "{name}");
        for ((message, expected), found) in cases.iter().zip(&found) {
            assert_eq!(found, expected, "{name}: {message}");
        }
    }
}

/// The guaranteed languages answer with what their model reports, the previews with the missing param.
#[test]
fn params_that_the_schema_refuses_answer_with_a_problem_document() {
    let messages = json!([
        { "jsonrpc": "2.0", "id": 1, "method": "note", "params": { "refused": true } },
        { "jsonrpc": "2.0", "id": 2, "method": "repeat", "params": [] }
    ]);
    for (name, target) in TARGETS {
        if target.runner().is_none() {
            continue;
        }
        let found = answers(name, target, "refused", &implemented(), &messages, "implemented");
        assert_eq!(found.len(), 2, "{name}");
        let (answer, expected) = match target {
            Target::Guaranteed(Backend::TypeScript) => {
                (&found[0], invalid_params(1, "refused: refused by the stand-in"))
            }
            Target::Guaranteed(_) => (&found[0], invalid_params(1, "refused by the stand-in")),
            Target::Preview(_) => (&found[1], invalid_params(2, "Missing: text")),
        };
        assert_eq!(answer, &expected, "{name}");
    }
}

#[test]
fn no_file_contains_a_placeholder() {
    let sources = SPECS.map(spec).into_iter().chain([implemented()]);
    for source in sources {
        for (name, target) in TARGETS {
            let project = generate(target, &source);
            assert!(!project.files.is_empty());
            for file in &project.files {
                for placeholder in ["TODO", "todo!", "unimplemented!", "FIXME"] {
                    assert!(
                        !file.code.contains(placeholder),
                        "{name}: `{placeholder}` in {}.{}",
                        file.name,
                        file.extension
                    );
                }
            }
        }
    }
}

#[test]
fn only_the_handlers_belong_to_the_user() {
    for (name, target) in TARGETS {
        let project = generate(target, &implemented());
        let mine: Vec<_> = project
            .files
            .iter()
            .filter(|file| file.owner == Owner::User)
            .map(|file| file.name.to_ascii_lowercase())
            .collect();
        assert_eq!(mine, ["handlers"], "{name}");
    }
}

#[test]
fn output_does_not_depend_on_the_run() {
    let source = spec("user_service.json");
    for (name, target) in TARGETS {
        assert_eq!(generate(target, &source), generate(target, &source), "{name}");
    }
}

/// Hostile names stay data. `syn` and the interpreters parse the result.
#[test]
fn names_of_the_document_are_escaped() {
    let source = json!({
        "openrpc": "1.3.2",
        "info": { "title": "End */ \"\"\" #{x}", "version": "1\n2" },
        "methods": [{
            "name": "say\"hi\" #{x} ${x}",
            "summary": "Ends */ \"\"\" here #{x}",
            "params": [{ "name": "a\"b #{x}", "required": true, "schema": { "type": "string" } }],
            "result": { "name": "r", "schema": { "type": "string" } }
        }]
    });
    let method = &source["methods"][0]["name"];
    let message = json!([{ "jsonrpc": "2.0", "id": 1, "method": method, "params": [null] }]);
    let expected = json!([{
        "jsonrpc": "2.0",
        "id": 1,
        "error": { "code": -32601, "message": format!("Method not implemented: {}", method.as_str().expect("text")) }
    }]);
    for (name, target) in TARGETS {
        if target.runner().is_none() {
            for file in generate(target, &source.to_string()).files {
                syn::parse_file(&file.code).unwrap_or_else(|error| panic!("{}: {error}\n{}", file.name, file.code));
            }
            continue;
        }
        let found = answers(name, target, "names", &source.to_string(), &message, "generated");
        assert_eq!(Value::from(found), expected, "{name}");
    }
}

#[test]
fn what_the_code_does_not_check_is_reported() {
    let limited = document(&json!([{
        "name": "limited",
        "params": [{ "name": "text", "schema": { "type": "string", "minLength": 2 } }]
    }]));
    for (name, target) in TARGETS {
        let messages: Vec<_> = generate(target, &limited)
            .diagnostics
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();
        let expected = match name {
            "rust" | "python_dataclass" => Some("minLength"),
            "php" | "elixir" => Some("preview"),
            _ => None,
        };
        match expected {
            Some(text) => assert!(
                messages.len() == 1 && messages[0].contains(text),
                "{name}: {messages:?}"
            ),
            None => assert!(messages.is_empty(), "{name}: {messages:?}"),
        }
    }
}
